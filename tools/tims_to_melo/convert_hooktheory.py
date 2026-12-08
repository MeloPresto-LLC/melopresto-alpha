# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Convert the licensed Sheet Sage HookTheory release into MeloPresto records."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from dataclasses import replace
import gzip
import json
from pathlib import Path
from typing import Any, Mapping

from tools.tims_to_melo.canonical_records import (
    naming_provenance,
    _normalizer_fields,
    _replace_corpus_rows,
    _write_json,
    authority_overwrites_source_data,
    canonical_name_digest,
    canonical_structure_fields,
    emit_summary_report,
    summary_overwrites_authority_partition,
    summary_overwrites_source_data,
)
from tools.tims_to_melo.hooktheory import (
    HooktheoryInterpretation,
    interpret_harmony,
    mode_from_scale_intervals,
)
from tools.tims_to_melo.hooktheory_overlap import pair_identity_map, resolve_overlap
from tools.tims_to_melo.naming_pipeline import NamingOutcome, name_chord
from tools.tims_to_melo.naming_seam import (
    ChordNeighbourhood,
    NamingChord,
    NamingEvidence,
    next_chord_contexts,
)


CORPUS_ID = "hooktheory-sheetsage"
CITATION = "Donahue, Thickstun, and Liang (2022), Melody Transcription via Generative Pre-training, ISMIR"
RIGHTS = "CC-BY-NC-SA-3.0; restricted local derived partition"


def _provenance() -> dict[str, str]:
    return {
        "corpus_id": CORPUS_ID,
        "citation": CITATION,
        "rights": RIGHTS,
        "transformation_version": "tims-to-melo/v1",
        "consumer": "independent_analytical_comparison",
    }


def _read_source(path: Path) -> dict[str, Any]:
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt", encoding="utf-8") as handle:
        payload = json.load(handle)
    if not isinstance(payload, dict):
        raise ValueError("HookTheory release must be an object keyed by excerpt ID")
    return payload


def _active_key(keys: list[Mapping[str, Any]], onset: float) -> Mapping[str, Any] | None:
    eligible = [key for key in keys if float(key.get("beat", 0)) <= onset]
    return max(eligible, key=lambda key: float(key.get("beat", 0))) if eligible else None


def _name_analysis(
    rows: list[HooktheoryInterpretation], locations: list[str]
) -> tuple[list[HooktheoryInterpretation], list[NamingOutcome]]:
    chords = tuple(
        NamingChord(
            location=location,
            ordinal=index,
            interpretation=row.interpretation,
            reinterpret=row.reinterpret,
        )
        for index, (row, location) in enumerate(zip(rows, locations, strict=True))
    )
    outcomes = [
        name_chord(ChordNeighbourhood(chords, index), NamingEvidence.empty())
        for index in range(len(chords))
    ]
    return (
        [
            replace(row, interpretation=outcome.interpretation)
            for row, outcome in zip(rows, outcomes, strict=True)
        ],
        outcomes,
    )


def _token(
    row: HooktheoryInterpretation,
    *,
    excerpt_id: str,
    work_id: str,
    analysis_id: str,
    region_id: str,
    chord_index: int,
) -> dict[str, Any]:
    interpretation = row.interpretation
    result = (
        {"kind": "Unparseable", "detail": row.failure or "adapter refusal", "folds": 0}
        if interpretation is None
        else interpretation.normalizer_result
    )
    structure = canonical_structure_fields(interpretation)
    source = row.source
    root_pc = source.get("root_pitch_class")
    intervals = list(source.get("root_position_intervals", ()))
    inversion = int(source.get("inversion", 0))
    return {
        "token_id": f"{analysis_id}:harmony:{chord_index}",
        "analysis_id": analysis_id,
        "region_id": region_id,
        "work_id": work_id,
        "corpus_id": CORPUS_ID,
        "source_location": f"hooktheory:{excerpt_id}:harmony={chord_index}",
        "duration": float(source["offset"]) - float(source["onset"]),
        "source_function_label": None,
        "source_chord_symbol": (
            f"HTPC:{root_pc}|{','.join(str(value) for value in intervals)}|{inversion}"
        ),
        "source_bass_evidence": f"inversion={inversion}",
        "mode": row.mode,
        "analytical_root_sounded": None if structure["analytical_root_ngen"] is None else True,
        **structure,
        "borrowed_from_mode": (
            None if interpretation is None else interpretation.borrowed_from_mode
        ),
        "linear_status": "unknown",
        **_normalizer_fields(result),
        "evidence_status": {
            "analytical_root": "source_stated_pitch_class_spelling_inferred",
            "application_base": "defaulted_to_analytical_root",
            "bass": "source_inversion_spelling_inferred",
            "membership": row.membership_status,
            "spelling": row.spelling_status,
            "shape_root": (
                "unknown" if interpretation is None else interpretation.function_status
            ),
            "mode": "source_scale_intervals",
        },
        "confidence": "medium" if result["kind"] == "Named" else "low",
        "alternatives": [
            {
                "kind": "enharmonic_spelling_candidates",
                "pitch_class": pitch_class,
                "ngens": list(candidates),
            }
            for pitch_class, candidates in row.spelling_alternatives
        ],
        "provenance": _provenance(),
    }


def convert(
    source_path: Path,
    authority_root: Path,
    *,
    include_pairs: set[tuple[str, str]] | None = None,
    identity_by_pair: Mapping[tuple[str, str], str] | None = None,
    rock_overlap_list: Path | None = None,
) -> dict[str, Any]:
    source = _read_source(source_path)
    identity_metadata: dict[str, tuple[str, str]] = {}
    if rock_overlap_list is not None:
        if include_pairs is not None or identity_by_pair is not None:
            raise ValueError("Rock overlap resolution cannot be combined with manual filters")
        overlap = resolve_overlap(rock_overlap_list, source.values())
        identity_by_pair = pair_identity_map(overlap)
        include_pairs = set(identity_by_pair)
        identity_metadata = {
            song.rock_song_id: (song.title, song.artist) for song in overlap
        }
    grouped: dict[str, list[tuple[str, tuple[str, str], Mapping[str, Any]]]] = defaultdict(list)
    for excerpt_id, item in source.items():
        metadata = item.get("hooktheory", {})
        pair = (str(metadata.get("artist", "")), str(metadata.get("song", "")))
        if include_pairs is not None and pair not in include_pairs:
            continue
        if include_pairs is None and "HARMONY" not in item.get("tags", ()):
            continue
        identity = (
            identity_by_pair[pair]
            if identity_by_pair is not None and pair in identity_by_pair
            else f"{pair[0]}:{pair[1]}"
        )
        grouped[identity].append((str(excerpt_id), pair, item))

    works: list[dict[str, Any]] = []
    regions: list[dict[str, Any]] = []
    chords: list[dict[str, Any]] = []
    counts: Counter[str] = Counter()
    for identity, excerpts in sorted(grouped.items()):
        source_pairs = sorted({pair for _, pair, _ in excerpts})
        artist, song = source_pairs[0]
        work_id = (
            f"hooktheory:rock-overlap:{identity}"
            if identity_by_pair is not None
            else f"hooktheory:{artist}:{song}"
        )
        analyses: list[dict[str, Any]] = []
        for excerpt_id, source_pair, item in sorted(excerpts):
            analysis_id = f"{work_id}:excerpt:{excerpt_id}"
            annotations = item.get("annotations") or {}
            harmony = list(annotations.get("harmony") or ())
            keys = list(annotations.get("keys") or ())
            rows: list[HooktheoryInterpretation] = []
            row_regions: list[str] = []
            row_keys: list[Mapping[str, Any]] = []
            key_region_ids: dict[float, str] = {}
            for key_index, key in enumerate(keys):
                key_beat = float(key.get("beat", 0))
                next_beat = (
                    float(keys[key_index + 1].get("beat", annotations.get("num_beats", 0)))
                    if key_index + 1 < len(keys)
                    else float(annotations.get("num_beats", 0))
                )
                region_id = f"{analysis_id}:region:{key_index}"
                key_region_ids[key_beat] = region_id
                region_mode = mode_from_scale_intervals(key.get("scale_degree_intervals") or ())
                regions.append(
                    {
                        "region_id": region_id,
                        "work_id": work_id,
                        "analysis_id": analysis_id,
                        "source_start": f"beat={key_beat:g}",
                        "source_end": f"beat={next_beat:g}",
                        "source_tims_key_claim": f"pitch-class:{key.get('tonic_pitch_class')}",
                        "diatonic_pitch_set_evidence": [
                            f"source scale intervals={key.get('scale_degree_intervals')}"
                        ],
                        "mode": region_mode,
                        "reference_pitch_re0": None,
                        "status": "inferred" if region_mode is not None else "unknown",
                        "confidence": "medium" if region_mode is not None else "unknown",
                        "alternatives": [],
                        "direct_transposition_equivalence": "not_tested",
                        "provenance": _provenance(),
                    }
                )
            for chord in harmony:
                key = _active_key(keys, float(chord.get("onset", 0)))
                if key is None:
                    raise ValueError(
                        f"HookTheory excerpt {excerpt_id} has harmony before its first key"
                    )
                rows.append(
                    interpret_harmony(
                        chord,
                        tonic_pitch_class=int(key["tonic_pitch_class"]),
                        scale_degree_intervals=key["scale_degree_intervals"],
                    )
                )
                row_keys.append(key)
                row_regions.append(key_region_ids[float(key.get("beat", 0))])
            # The Kernel reads the next chord when the source states no shape root.
            following = next_chord_contexts([row.interpretation for row in rows])
            rows = [
                row
                if next_base is None
                else interpret_harmony(
                    row.source,
                    tonic_pitch_class=int(key["tonic_pitch_class"]),
                    scale_degree_intervals=key["scale_degree_intervals"],
                    next_application_base_ngen=next_base,
                    next_bass_ngen=next_bass,
                )
                for row, key, (next_base, next_bass) in zip(rows, row_keys, following, strict=True)
            ]
            locations = [
                f"hooktheory:{excerpt_id}:harmony={index}"
                for index in range(len(rows))
            ]
            rows, outcomes = _name_analysis(rows, locations)
            youtube = item.get("youtube") or {}
            recording_id = (
                None if not youtube.get("id") else f"youtube:{youtube['id']}"
            )
            for index, (row, region_id) in enumerate(zip(rows, row_regions, strict=True)):
                token = _token(
                    row,
                    excerpt_id=excerpt_id,
                    work_id=work_id,
                    analysis_id=analysis_id,
                    region_id=region_id,
                    chord_index=index,
                )
                chords.append(token)
                counts[f"result:{token['normalizer_result']}"] += 1
            for outcome in outcomes:
                if outcome.selected_route:
                    counts[f"final_route:{outcome.selected_route}"] += 1
            analyses.append(
                {
                    "analysis_id": analysis_id,
                    "analyst": ", ".join(item.get("hooktheory", {}).get("annotators", ()))
                    or "HookTheory contributors",
                    "citation": (
                        f"{CITATION}; HookTheory {source_pair[0]}/{source_pair[1]} "
                        f"excerpt {excerpt_id}; "
                        f"recording {recording_id or 'not supplied'}"
                    ),
                    "source_tims_key_claims": [
                        f"pitch-class:{key.get('tonic_pitch_class')}" for key in keys
                    ],
                    "source_mode_claims": ["scale-degree interval sequence"],
                    "location_system": "excerpt harmony-event ordinal",
                }
            )
        display_title, display_artist = identity_metadata.get(
            identity, (song, artist)
        )
        works.append(
            {
                "work_id": work_id,
                "corpus_id": CORPUS_ID,
                "source_work_id": identity,
                "title": display_title,
                "composer": display_artist,
                "stratum": "popular",
                "source_files": [
                    source_path.name,
                    *(f"hooktheory:{pair[0]}/{pair[1]}" for pair in source_pairs),
                ],
                "rights": RIGHTS,
                "analyses": analyses,
            }
        )
    _replace_corpus_rows(authority_root / "data" / "works.json", works, corpus_id=CORPUS_ID)
    _replace_corpus_rows(authority_root / "data" / "regions.json", regions, corpus_id=CORPUS_ID)
    _replace_corpus_rows(
        authority_root / "data" / "chord-tokens.json", chords, corpus_id=CORPUS_ID
    )
    works_with_harmony = {row["work_id"] for row in chords}
    return {
        "schema_version": "melo-tims-to-melo-hooktheory-conversion/v1",
        "corpus_id": CORPUS_ID,
        "work_count": len(works),
        "excerpt_count": sum(len(work["analyses"]) for work in works),
        "region_count": len(regions),
        "chord_token_count": len(chords),
        "naming_provenance": naming_provenance(),
        "canonical_name_digest": canonical_name_digest(chords),
        "counts": dict(sorted(counts.items())),
        "membership_claim": "analytical encoding, not verified performed surface",
        "spelling_claim": "inferred from pitch class with alternatives retained",
        "restricted_token_data_committed": False,
        "zero_harmony_work_count": sum(
            work["work_id"] not in works_with_harmony
            for work in works
        ),
    }


def _include_pairs(path: Path | None) -> set[tuple[str, str]] | None:
    if path is None:
        return None
    payload = json.loads(path.read_text(encoding="utf-8"))
    return {(str(row["artist"]), str(row["song"])) for row in payload["pairs"]}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--authority-root", type=Path, required=True)
    parser.add_argument("--summary-output", type=Path, required=True)
    parser.add_argument("--include-pairs", type=Path)
    parser.add_argument("--rock-overlap-list", type=Path)
    args = parser.parse_args(argv)
    if summary_overwrites_authority_partition(args.summary_output, args.authority_root):
        parser.error("--summary-output must not overwrite an authority partition")
    if summary_overwrites_source_data(
        args.summary_output,
        args.source,
        source_is_directory=False,
    ):
        parser.error("--summary-output must not overwrite source data")
    if authority_overwrites_source_data(
        args.authority_root,
        args.source,
        source_is_directory=False,
    ):
        parser.error("--authority-root must not overwrite source data")
    summary = convert(
        args.source,
        args.authority_root,
        include_pairs=_include_pairs(args.include_pairs),
        rock_overlap_list=args.rock_overlap_list,
    )
    _write_json(args.summary_output, summary)
    return emit_summary_report(summary)


if __name__ == "__main__":
    from tools.tims_to_melo.__main__ import deprecated_entry_point

    deprecated_entry_point("convert_hooktheory", "convert --format hooktheory")
    raise SystemExit(main())
