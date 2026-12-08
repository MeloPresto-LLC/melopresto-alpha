# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Compare HookTheory excerpts with the two Rock Corpus analyses."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from dataclasses import asdict, dataclass
import json
from pathlib import Path
import re
from typing import Any, Iterable, Mapping

from tools.chord_normalizer import tables
from tools.tims_to_melo.canonical_records import _write_json
from tools.tims_to_melo.hooktheory_rock_comparison import (
    alignment_is_accepted,
    classify_name_difference,
    classify_pair,
    local_align_roots,
)
from tools.tims_to_melo.source_frame import pitch_spelling_ngen


@dataclass(frozen=True)
class Signature:
    token_id: str
    root_pc: int
    members_pc: frozenset[int]
    bass_pc: int | None
    mode: str | None
    tonic_pc: int | None
    name: str | None
    shape_root_ngen: int | None


def _rows(path: Path) -> list[dict[str, Any]]:
    from .stream_rows import rows
    return [{key: value for key, value in row.items() if key != "chord_evidence"} for row in rows(path)]


def _ordinal(row: Mapping[str, Any]) -> int:
    match = re.search(r"(?:token|harmony)[=:](\d+)$", str(row["source_location"]))
    if match is None:
        raise ValueError(f"location has no terminal ordinal: {row['source_location']!r}")
    return int(match.group(1))


def _named(row: Mapping[str, Any]) -> str | None:
    return str(row["canonical_melo_name"]) if row["normalizer_result"] in {"Named", "DocumentedUnknown"} else None


def _hooktheory_signature(
    row: Mapping[str, Any], region: Mapping[str, Any]
) -> Signature:
    key_claim = str(region.get("source_tims_key_claim") or "")
    tonic_pc = int(key_claim.split(":", 1)[1]) % 12 if key_claim.startswith("pitch-class:") else None
    mode = str(row["mode"])
    mode_tonic = tables.class_ngen(tables.mode_tonic(mode))

    def absolute_pc(value: int) -> int:
        if tonic_pc is None:
            raise ValueError(f"HookTheory region lacks a pitch-class tonic: {key_claim!r}")
        return (tonic_pc + 7 * (int(value) - mode_tonic)) % 12

    root = absolute_pc(int(row["analytical_root_ngen"]))
    members = frozenset(absolute_pc(value) for value in row["member_ngens"])
    bass_ngen = row.get("bass_ngen")
    bass = None if bass_ngen is None else absolute_pc(int(bass_ngen))
    return Signature(
        str(row["token_id"]), root, members, bass, mode, tonic_pc,
        _named(row), row.get("shape_root_ngen"),
    )


def _hooktheory_interval_pattern(row: Mapping[str, Any]) -> str:
    symbol = str(row.get("source_chord_symbol") or "")
    if not symbol.startswith("HTPC:") or symbol.count("|") != 2:
        raise ValueError(f"malformed HookTheory source symbol {symbol!r}")
    return symbol.split("|", 2)[1]


def _rock_signature(
    row: Mapping[str, Any], region: Mapping[str, Any]
) -> Signature | None:
    if row.get("analytical_root_ngen") is None:
        return None
    key_claim = region.get("source_tims_key_claim")
    mode = row.get("mode")
    if not key_claim or not mode:
        return None
    source_tonic = pitch_spelling_ngen(str(key_claim))
    mode_tonic = tables.class_ngen(tables.mode_tonic(str(mode)))
    offset = source_tonic - mode_tonic

    def pitch_class(value: int) -> int:
        return (7 * (int(value) + offset)) % 12

    bass = row.get("bass_ngen")
    return Signature(
        str(row["token_id"]),
        pitch_class(int(row["analytical_root_ngen"])),
        frozenset(pitch_class(value) for value in row["member_ngens"]),
        None if bass is None else pitch_class(int(bass)),
        str(mode),
        (7 * source_tonic) % 12,
        _named(row),
        row.get("shape_root_ngen"),
    )


def _pair_record(first: Signature, second: Signature) -> dict[str, Any]:
    surface = classify_pair(
        first.root_pc, set(first.members_pc), second.root_pc, set(second.members_pc)
    )
    name_relation = classify_name_difference(
        first.name, second.name, first.mode, second.mode,
        first.shape_root_ngen, second.shape_root_ngen,
        first.tonic_pc, second.tonic_pc,
    )
    if name_relation == "name_differs_spelling_or_frontend" and first.bass_pc != second.bass_pc:
        name_relation = "name_differs_bass_or_inversion"
    return {
        "first_token_id": first.token_id,
        "second_token_id": second.token_id,
        "surface_relation": surface,
        "bass_relation": (
            "bass_agrees" if first.bass_pc == second.bass_pc else "bass_differs"
        ),
        "name_relation": name_relation,
        "first_root_pc": first.root_pc,
        "second_root_pc": second.root_pc,
        "first_members_pc": sorted(first.members_pc),
        "second_members_pc": sorted(second.members_pc),
        "first_mode": first.mode,
        "second_mode": second.mode,
        "first_tonic_pc": first.tonic_pc,
        "second_tonic_pc": second.tonic_pc,
        "first_name": first.name,
        "second_name": second.name,
    }


def _compare_sequences(
    first: list[Signature], second: list[Signature]
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    alignment = local_align_roots(
        [row.root_pc for row in first], [row.root_pc for row in second]
    )
    accepted = alignment_is_accepted(alignment, excerpt_length=len(first))
    pairs = (
        [_pair_record(first[a], second[b]) for a, b in alignment.pairs]
        if accepted else []
    )
    return (
        {
            **asdict(alignment),
            "first_event_count": len(first),
            "second_event_count": len(second),
            "first_coverage": 0.0 if not first else len(alignment.pairs) / len(first),
            "accepted": accepted,
        },
        pairs,
    )


def compare(
    hooktheory_root: Path,
    rock_root: Path,
) -> tuple[dict[str, Any], dict[str, Any]]:
    """Return restricted pair details and a non-token aggregate summary."""
    hook_works = [row for row in _rows(hooktheory_root / "data" / "works.json")
                  if row.get("corpus_id") == "hooktheory-sheetsage"]
    hook_rows = [row for row in _rows(hooktheory_root / "data" / "chord-tokens.json")
                 if row.get("corpus_id") == "hooktheory-sheetsage"]
    hook_regions = {
        row["region_id"]: row for row in _rows(hooktheory_root / "data" / "regions.json")
    }
    rock_rows = [
        row for row in _rows(rock_root / "data" / "chord-tokens.json")
        if row.get("corpus_id") == "rock-corpus"
    ]
    rock_regions = {
        row["region_id"]: row for row in _rows(rock_root / "data" / "regions.json")
        if str(row.get("work_id", "")).startswith("rock:")
    }
    identity_by_hook_work = {
        work["work_id"]: str(work["source_work_id"]) for work in hook_works
    }
    hook_by_identity_analysis: dict[str, dict[str, list[Signature]]] = defaultdict(lambda: defaultdict(list))
    for row in sorted(hook_rows, key=lambda item: (item["analysis_id"], _ordinal(item))):
        identity = identity_by_hook_work[row["work_id"]]
        hook_by_identity_analysis[identity][row["analysis_id"]].append(
            _hooktheory_signature(row, hook_regions[row["region_id"]])
        )
    rock_by_identity_analysis: dict[str, dict[str, list[Signature]]] = defaultdict(lambda: defaultdict(list))
    for row in sorted(rock_rows, key=lambda item: (item["analysis_id"], _ordinal(item))):
        identity = str(row["work_id"]).split("rock:", 1)[1]
        signature = _rock_signature(row, rock_regions[row["region_id"]])
        if signature is not None:
            rock_by_identity_analysis[identity][row["analysis_id"]].append(signature)

    comparisons: list[dict[str, Any]] = []
    surface_counts: Counter[str] = Counter()
    name_counts: Counter[str] = Counter()
    bass_counts: Counter[str] = Counter()
    matched_works: set[str] = set()
    hook_internal_counts: Counter[str] = Counter()
    hook_internal_alignments = 0
    for identity in sorted(identity_by_hook_work.values()):
        hook_analyses = hook_by_identity_analysis.get(identity, {})
        rock_analyses = rock_by_identity_analysis.get(identity, {})
        for hook_analysis, hook_sequence in sorted(hook_analyses.items()):
            for rock_analysis, rock_sequence in sorted(rock_analyses.items()):
                alignment, pairs = _compare_sequences(hook_sequence, rock_sequence)
                comparisons.append(
                    {
                        "kind": "hooktheory_vs_rock",
                        "identity": identity,
                        "first_analysis": hook_analysis,
                        "second_analysis": rock_analysis,
                        "alignment": alignment,
                        "pairs": pairs,
                    }
                )
                if alignment["accepted"]:
                    matched_works.add(identity)
                    for pair in pairs:
                        surface_counts[pair["surface_relation"]] += 1
                        name_counts[pair["name_relation"]] += 1
                        bass_counts[pair["bass_relation"]] += 1
        hook_items = sorted(hook_analyses.items())
        for index, (first_id, first_sequence) in enumerate(hook_items):
            for second_id, second_sequence in hook_items[index + 1:]:
                local_first_id, local_first = first_id, first_sequence
                local_second_id, local_second = second_id, second_sequence
                if len(local_first) > len(local_second):
                    local_first_id, local_second_id = local_second_id, local_first_id
                    local_first, local_second = local_second, local_first
                alignment, pairs = _compare_sequences(local_first, local_second)
                if alignment["accepted"]:
                    hook_internal_alignments += 1
                    for pair in pairs:
                        hook_internal_counts[pair["surface_relation"]] += 1
                comparisons.append(
                    {
                        "kind": "hooktheory_internal",
                        "identity": identity,
                        "first_analysis": local_first_id,
                        "second_analysis": local_second_id,
                        "alignment": alignment,
                        "pairs": pairs,
                    }
                )

    hook_result_counts = Counter(row["normalizer_result"] for row in hook_rows)
    relation_work_counts: dict[str, set[str]] = defaultdict(set)
    name_relation_work_counts: dict[str, set[str]] = defaultdict(set)
    relation_first_events: dict[str, set[str]] = defaultdict(set)
    relation_second_events: dict[str, set[str]] = defaultdict(set)
    analyst_surface_counts: dict[str, Counter[str]] = defaultdict(Counter)
    analyst_name_counts: dict[str, Counter[str]] = defaultdict(Counter)
    for comparison in comparisons:
        if comparison["kind"] != "hooktheory_vs_rock" or not comparison["alignment"]["accepted"]:
            continue
        for pair in comparison["pairs"]:
            relation_work_counts[pair["surface_relation"]].add(comparison["identity"])
            name_relation_work_counts[pair["name_relation"]].add(comparison["identity"])
            relation_first_events[pair["surface_relation"]].add(pair["first_token_id"])
            relation_second_events[pair["surface_relation"]].add(pair["second_token_id"])
            analyst = str(comparison["second_analysis"]).rsplit(":", 1)[-1]
            analyst_surface_counts[analyst][pair["surface_relation"]] += 1
            analyst_name_counts[analyst][pair["name_relation"]] += 1
    all_identities = set(identity_by_hook_work.values())
    harmony_identities = set(hook_by_identity_analysis)
    unaligned_identities = sorted(all_identities - matched_works)
    no_harmony_identities = sorted(all_identities - harmony_identities)
    non_named_families = Counter(
        (
            row["normalizer_result"],
            _hooktheory_interval_pattern(row),
            str(row.get("mode")),
            str(row["evidence_status"]["shape_root"]),
        )
        for row in hook_rows
        if row["normalizer_result"] not in {"Named", "DocumentedUnknown"}
    )
    interval_patterns = Counter(
        _hooktheory_interval_pattern(row)
        for row in hook_rows
    )
    details = {
        "schema_version": "melo-hooktheory-rock-comparison-details/v1",
        "population": {
            "overlap_identity_count": len(identity_by_hook_work),
            "hooktheory_excerpt_count": sum(len(work["analyses"]) for work in hook_works),
            "hooktheory_chord_count": len(hook_rows),
        },
        "alignment_policy": {
            "method": "Smith-Waterman analytical-root pitch-class sequence",
            "minimum_aligned_pairs": 4,
            "minimum_excerpt_coverage": 0.75,
            "minimum_root_agreement": 0.80,
        },
        "comparisons": comparisons,
    }
    summary = {
        "schema_version": "melo-hooktheory-rock-comparison-summary/v1",
        "overlap_identity_count": len(identity_by_hook_work),
        "hooktheory_excerpt_count": sum(len(work["analyses"]) for work in hook_works),
        "hooktheory_chord_count": len(hook_rows),
        "hooktheory_result_counts": dict(sorted(hook_result_counts.items())),
        "rock_comparable_identity_count": len(matched_works),
        "unaligned_identity_count": len(unaligned_identities),
        "unaligned_identities": unaligned_identities,
        "no_harmony_identities": no_harmony_identities,
        "hooktheory_vs_rock_accepted_alignment_count": sum(
            comparison["alignment"]["accepted"]
            for comparison in comparisons
            if comparison["kind"] == "hooktheory_vs_rock"
        ),
        "hooktheory_vs_rock_aligned_pair_count": sum(surface_counts.values()),
        "hooktheory_vs_rock_surface_relation_counts": dict(sorted(surface_counts.items())),
        "hooktheory_vs_rock_surface_relation_work_counts": {
            key: len(value) for key, value in sorted(relation_work_counts.items())
        },
        "hooktheory_vs_rock_surface_relation_unique_event_counts": {
            key: {
                "hooktheory": len(relation_first_events[key]),
                "rock": len(relation_second_events[key]),
            }
            for key in sorted(relation_first_events)
        },
        "hooktheory_vs_rock_by_rock_analyst": {
            analyst: {
                "surface_relation_counts": dict(sorted(analyst_surface_counts[analyst].items())),
                "name_relation_counts": dict(sorted(analyst_name_counts[analyst].items())),
            }
            for analyst in sorted(analyst_surface_counts)
        },
        "hooktheory_vs_rock_name_relation_counts": dict(sorted(name_counts.items())),
        "hooktheory_vs_rock_name_relation_work_counts": {
            key: len(value) for key, value in sorted(name_relation_work_counts.items())
        },
        "hooktheory_vs_rock_bass_relation_counts": dict(sorted(bass_counts.items())),
        "hooktheory_internal_accepted_alignment_count": hook_internal_alignments,
        "hooktheory_internal_surface_relation_counts": dict(sorted(hook_internal_counts.items())),
        "hooktheory_interval_pattern_counts": dict(sorted(interval_patterns.items())),
        "hooktheory_explicit_root_fifth_count": interval_patterns.get("7", 0),
        "hooktheory_non_named_families": [
            {
                "result": key[0],
                "root_position_intervals": key[1],
                "mode": key[2],
                "shape_status": key[3],
                "count": count,
            }
            for key, count in sorted(non_named_families.items())
        ],
        "claim_limit": (
            "Both corpora encode analytical harmony. Agreement does not prove that a third "
            "sounded; disagreement localizes an analytical or alignment question."
        ),
        "restricted_pair_details_committed": False,
    }
    return details, summary


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--hooktheory-root", type=Path, required=True)
    parser.add_argument("--rock-root", type=Path, required=True)
    parser.add_argument("--details-output", type=Path, required=True)
    parser.add_argument("--summary-output", type=Path, required=True)
    args = parser.parse_args(argv)
    details, summary = compare(args.hooktheory_root, args.rock_root)
    _write_json(args.details_output, details)
    _write_json(args.summary_output, summary)
    print(json.dumps(summary, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
