# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Convert the restricted RockCorpus expanded analyses into MeloPresto records."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from dataclasses import replace
from itertools import groupby
import json
from pathlib import Path
import re
from typing import Any

from tools.tims_to_melo.canonical_records import (
    naming_provenance,
    _normalizer_fields,
    _replace_corpus_rows,
    _write_json,
    canonical_name_digest,
    canonical_structure_fields,
    emit_summary_report,
    attach_adjudications,
    authority_overwrites_source_data,
    summary_overwrites_authority_partition,
    summary_overwrites_source_data,
)
from tools.tims_to_melo.naming_pipeline import (
    AdoptedEvidence,
    NamingOutcome,
    build_adopted_evidence,
    name_chord,
)
from tools.tims_to_melo.naming_seam import (
    ChordNeighbourhood,
    EvidenceResult,
    NamingChord,
    NamingEvidence,
)
from tools.tims_to_melo.rock import (
    RockInterpretation,
    adopted_source_surface,
    interpret_expanded,
)


CORPUS_ID = "rock-corpus"
CITATION = "Trevor de Clercq and David Temperley (2011), A Corpus Analysis of Rock Harmony, Popular Music 30(1), 47-70"
RIGHTS = "No reusable-data license stated; restricted local derived partition"
TRANSFORMATION_VERSION = "tims-to-melo/v1"


def _provenance() -> dict[str, str]:
    return {
        "corpus_id": CORPUS_ID,
        "citation": CITATION,
        "rights": RIGHTS,
        "transformation_version": TRANSFORMATION_VERSION,
        "consumer": "compression_and_transcription",
    }


def _file_parts(path: Path) -> tuple[str, str]:
    match = re.fullmatch(r"(.+)_(dt|tdc)\.txt", path.name)
    if match is None:
        raise ValueError(f"unexpected RockCorpus filename {path.name!r}")
    return match.group(1), match.group(2)


def _analyst(code: str) -> str:
    return "David Temperley" if code == "dt" else "Trevor de Clercq"


def _title(slug: str) -> str:
    return slug.replace("_", " ").title()


def _result_fields(row: RockInterpretation) -> dict[str, Any]:
    if row.interpretation is None:
        return _normalizer_fields(
            {"kind": "Unparseable", "detail": row.failure or "adapter refusal", "folds": 0}
        )
    return _normalizer_fields(row.interpretation.normalizer_result)


def _token_record(
    row: RockInterpretation, *, work_id: str, analysis_id: str, region_id: str,
    source_file: str,
) -> dict[str, Any]:
    interpretation = row.interpretation
    if interpretation is None:
        root_sounded = None
        borrowed = None
        shape_status = "unknown"
        equivalent = False
    else:
        native = interpretation.native_input
        root = native.get("analytical_root_ngen")
        root_sounded = (
            None if root is None else bool(native.get("analytical_root_sounded", True))
        )
        borrowed = interpretation.borrowed_from_mode
        shape_status = interpretation.function_status
        equivalent = interpretation.transposition_equivalent
    structure = canonical_structure_fields(interpretation)
    root = structure["analytical_root_ngen"]
    bass = structure["bass_ngen"]
    alternatives = [{"mode": mode} for mode in row.mode_decision.alternatives]
    if row.failure:
        alternatives.append({"adapter_failure": row.failure})
    return {
        "token_id": f"{analysis_id}:token:{row.token.ordinal}",
        "analysis_id": analysis_id,
        "region_id": region_id,
        "work_id": work_id,
        "corpus_id": CORPUS_ID,
        "source_location": f"{source_file}:token={row.token.ordinal}",
        "duration": None,
        "source_function_label": row.token.label,
        "source_chord_symbol": None,
        "source_bass_evidence": row.token.label,
        "mode": row.mode_decision.mode,
        "analytical_root_sounded": root_sounded,
        **structure,
        "borrowed_from_mode": borrowed,
        "linear_status": "suspension" if "s" in row.token.label else "unknown",
        **_result_fields(row),
        "evidence_status": {
            "analytical_root": "derived" if root is not None else "unknown",
            "application_base": (
                "defaulted_to_analytical_root" if root is not None else "unknown"
            ),
            "bass": "derived" if bass is not None else "unknown",
            "shape_root": shape_status,
            "mode": row.mode_decision.status,
            "membership": "analyst_encoded_quality_not_performed_surface",
            "spelling": "analyst_encoded_spelling_not_performed_surface",
        },
        "confidence": "medium" if not alternatives and row.failure is None else "low",
        "alternatives": alternatives,
        "provenance": _provenance(),
        "_equivalent": equivalent,
    }


def _take_equivalences(tokens: list[dict[str, Any]]) -> list[bool]:
    """Remove the private conversion marker from every emitted token."""
    equivalences: list[bool] = []
    for token in tokens:
        equivalent = token.pop("_equivalent")
        if token["normalizer_result"] != "Unparseable":
            equivalences.append(equivalent)
    return equivalences


class RockScoreEvidence:
    """Expose reviewed Rock surfaces through the format-neutral score seam."""

    def __init__(self, row: RockInterpretation) -> None:
        self.row = row

    def markers(self) -> dict[str, str]:
        return {}

    def surface(self, chord: NamingChord | None, adoption: Any) -> EvidenceResult | None:
        if adoption is None:
            return None
        interpretation = adopted_source_surface(self.row, adoption)
        kind = interpretation.normalizer_result.get("kind", "unknown")
        return EvidenceResult(
            interpretation,
            {},
            {f"adjudicated_source_surface:{kind}": 1},
        )

    def symmetric(self, chord: NamingChord | None) -> None:
        return None

    def field_spelling(self, chord: NamingChord | None) -> None:
        return None

    def recenter(self, chord: NamingChord | None, adoption: Any) -> None:
        return None

    def respell(self, neighbourhood: ChordNeighbourhood | None) -> None:
        return None

    def adopted_reading(self, chord: NamingChord | None, adoption: Any) -> None:
        return None

    def alignment(self, chord: NamingChord | None) -> None:
        return None

    def arpeggiation(self, chord: NamingChord | None) -> None:
        return None


def _name_analysis(
    rows: list[RockInterpretation],
    locations: list[str],
    *,
    adopted: AdoptedEvidence | None = None,
) -> tuple[list[RockInterpretation], list[NamingOutcome]]:
    """Run one ordered RockCorpus analysis through the shared cascade."""
    if len(rows) != len(locations):
        raise ValueError("each RockCorpus chord requires one stable location")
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
        name_chord(
            ChordNeighbourhood(chords, index),
            NamingEvidence(
                adjudications=adopted,
                score=RockScoreEvidence(rows[index]),
            ),
        )
        for index in range(len(chords))
    ]
    return (
        [
            replace(row, interpretation=outcome.interpretation)
            for row, outcome in zip(rows, outcomes, strict=True)
        ],
        outcomes,
    )


def convert(
    source_root: Path,
    authority_root: Path,
    adjudications: Path | None = None,
) -> dict[str, Any]:
    adjudication_payload = (
        None
        if adjudications is None
        else json.loads(adjudications.read_text(encoding="utf-8"))
    )
    adopted = build_adopted_evidence(adjudication_payload)
    adjudication_entries = (
        [] if adjudication_payload is None else adjudication_payload.get("entries", [])
    )
    analyses_by_work: dict[str, list[tuple[Path, str, list[RockInterpretation]]]] = defaultdict(list)
    counts: Counter[str] = Counter()
    for path in sorted(source_root.glob("*.txt")):
        slug, analyst_code = _file_parts(path)
        relative = f"expanded/rs200_harmony_exp/{path.name}"
        prefix = f"{relative}:token="
        mode_overrides = {
            int(location.removeprefix(prefix)): mode
            for location, mode in adopted.modes.items()
            if location.startswith(prefix)
        }
        interpreted = interpret_expanded(
            path.read_text(encoding="utf-8"),
            mode_overrides=mode_overrides,
            analyst_code=analyst_code,
        )
        interpreted, outcomes = _name_analysis(
            interpreted,
            [f"{relative}:token={row.token.ordinal}" for row in interpreted],
            adopted=adopted,
        )
        for outcome in outcomes:
            for route in outcome.attempted_routes:
                counts[f"attempted_route:{route}"] += 1
            result = (
                None
                if outcome.interpretation is None
                else outcome.interpretation.normalizer_result
            )
            if result is not None and result.get("kind") == "Named":
                if outcome.selected_route is None:
                    raise ValueError("a Named RockCorpus row has no recognized route")
                counts[f"final_route:{outcome.selected_route}"] += 1
        analyses_by_work[slug].append(
            (path, analyst_code, interpreted)
        )
    works: list[dict[str, Any]] = []
    regions: list[dict[str, Any]] = []
    chords: list[dict[str, Any]] = []
    for slug, analyses in sorted(analyses_by_work.items()):
        work_id = f"rock:{slug}"
        work_analyses: list[dict[str, Any]] = []
        source_files: list[str] = []
        for path, analyst_code, interpreted in sorted(analyses, key=lambda item: item[1]):
            relative = f"expanded/rs200_harmony_exp/{path.name}"
            source_files.append(relative)
            analysis_id = f"{work_id}:{analyst_code}"
            work_analyses.append(
                {
                    "analysis_id": analysis_id,
                    "analyst": _analyst(analyst_code),
                    "citation": CITATION,
                    "source_tims_key_claims": list(dict.fromkeys(row.token.source_key_claim for row in interpreted)),
                    "source_mode_claims": ["not encoded by RockCorpus bracketed pitch-name syntax"],
                    "location_system": "expanded-token-ordinal",
                }
            )
            key = lambda row: (
                row.token.source_key_claim,
                row.mode_decision.mode,
                row.mode_decision.status,
                row.mode_decision.alternatives,
            )
            for region_number, (_, grouped) in enumerate(groupby(interpreted, key=key), start=1):
                group = list(grouped)
                region_id = f"{analysis_id}:region:{region_number}"
                tokens = [
                    _token_record(
                        row,
                        work_id=work_id,
                        analysis_id=analysis_id,
                        region_id=region_id,
                        source_file=relative,
                    )
                    for row in group
                ]
                equivalences = _take_equivalences(tokens)
                chords.extend(tokens)
                decision = group[0].mode_decision
                status = "contested" if decision.alternatives else "inferred"
                regions.append(
                    {
                        "region_id": region_id,
                        "work_id": work_id,
                        "analysis_id": analysis_id,
                        "source_start": f"token={group[0].token.ordinal}",
                        "source_end": f"token={group[-1].token.ordinal}",
                        "source_tims_key_claim": group[0].token.source_key_claim,
                        "diatonic_pitch_set_evidence": [
                            f"bracketed pitch-frame={group[0].token.source_key_claim}",
                            decision.status,
                        ],
                        "mode": decision.mode,
                        "reference_pitch_re0": None,
                        "status": status,
                        "confidence": "medium" if status == "inferred" else "low",
                        "alternatives": [{"mode": mode} for mode in decision.alternatives],
                        "direct_transposition_equivalence": (
                            "equivalent" if equivalences and all(equivalences)
                            else "disagrees" if equivalences else "not_tested"
                        ),
                        "provenance": _provenance(),
                    }
                )
                for token in tokens:
                    counts[f"result:{token['normalizer_result']}"] += 1
                    counts[f"mode:{token['mode']}"] += 1
                    counts[f"linear:{token['linear_status']}"] += 1
                    mode_status = token["evidence_status"]["mode"]
                    counts[f"mode_status:{mode_status}"] += 1
                    function_status = token["evidence_status"]["shape_root"]
                    counts[f"function_status:{function_status}"] += 1
        works.append(
            {
                "work_id": work_id,
                "corpus_id": CORPUS_ID,
                "source_work_id": slug,
                "title": _title(slug),
                "composer": None,
                "stratum": "popular",
                "source_files": source_files,
                "rights": RIGHTS,
                "analyses": work_analyses,
            }
        )
    known_locations = {str(chord["source_location"]) for chord in chords}
    stale_locations = sorted(
        {
            str(entry["attach"]["source_location"])
            for entry in adjudication_entries
            if "source_location" in (entry.get("attach") or {})
        }
        - known_locations
    )
    if stale_locations:
        raise ValueError(
            "Rock adjudications contain stale source locations: "
            + ", ".join(stale_locations[:5])
        )
    if adjudication_entries:
        attach_adjudications(adjudication_entries, works, chords)
        counts["adjudications_attached"] = sum(
            len(record.get("adjudications", ())) for record in works + chords
        )
    _replace_corpus_rows(authority_root / "data" / "works.json", works, corpus_id=CORPUS_ID)
    _replace_corpus_rows(authority_root / "data" / "regions.json", regions, corpus_id=CORPUS_ID)
    _replace_corpus_rows(authority_root / "data" / "chord-tokens.json", chords, corpus_id=CORPUS_ID)
    return {
        "schema_version": "melo-tims-to-melo-rock-conversion/v1",
        "corpus_id": CORPUS_ID,
        "work_count": len(works),
        "analysis_count": sum(len(work["analyses"]) for work in works),
        "region_count": len(regions),
        "chord_token_count": len(chords),
        "naming_provenance": naming_provenance(),
        "canonical_name_digest": canonical_name_digest(chords),
        "counts": dict(sorted(counts.items())),
        "transposition_disagreement_count": sum(
            region["direct_transposition_equivalence"] == "disagrees" for region in regions
        ),
        "restricted_token_data_committed": False,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--authority-root", type=Path, required=True)
    parser.add_argument("--summary-output", type=Path, required=True)
    parser.add_argument("--adjudications", type=Path)
    args = parser.parse_args(argv)
    if summary_overwrites_authority_partition(args.summary_output, args.authority_root):
        parser.error("--summary-output must not overwrite an authority partition")
    if summary_overwrites_source_data(
        args.summary_output,
        args.source_root,
        source_is_directory=True,
    ):
        parser.error("--summary-output must not overwrite source data")
    if authority_overwrites_source_data(
        args.authority_root,
        args.source_root,
        source_is_directory=True,
    ):
        parser.error("--authority-root must not overwrite source data")
    summary = convert(
        args.source_root,
        args.authority_root,
        adjudications=args.adjudications,
    )
    _write_json(args.summary_output, summary)
    return emit_summary_report(summary)


if __name__ == "__main__":
    from tools.tims_to_melo.__main__ import deprecated_entry_point

    deprecated_entry_point("convert_rock", "convert --format rock")
    raise SystemExit(main())
