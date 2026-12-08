# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build complete persistent and nested tonal-event timelines for DCML pieces."""

from __future__ import annotations

import argparse
from collections import Counter
import csv
import json
from pathlib import Path
from typing import Any, Mapping, Sequence

from tools.chord_normalizer import tables
from tools.tims_to_melo.dcml import interpret_harmony_row, interpret_tonal_region
from tools.tims_to_melo.source_frame import interpret_local_key


_FIELD_CROSSING_DETAIL = "legacy-source-field-crossing-changes-lattice-intervals"


def _write_json(path: Path, payload: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(
        json.dumps(payload, ensure_ascii=False, separators=(",", ":"), sort_keys=True)
        + "\n",
        encoding="utf-8",
    )
    temporary.replace(path)


def _read_rows(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _state(row: Mapping[str, object]) -> tuple[int, str]:
    return interpret_tonal_region(
        str(row.get("globalkey", "")), str(row.get("localkey", ""))
    )


def _target_state(row: Mapping[str, object]) -> tuple[int, str]:
    tonic, mode = _state(row)
    return interpret_local_key(tonic, mode, str(row.get("relativeroot", "")))


def _reference_pitch_re0_spelling_ngen(tonic_ngen: int, mode: str) -> int:
    return (
        tonic_ngen
        + tables.class_ngen("Re")
        - tables.class_ngen(tables.mode_tonic(mode))
    )


def _state_record(state: tuple[int, str]) -> dict[str, Any]:
    return {
        "source_tonic_spelling_ngen": state[0],
        "mode": state[1],
        "reference_pitch_re0_spelling_ngen": (
            _reference_pitch_re0_spelling_ngen(*state)
        ),
    }


def _timeline_change(
    previous: tuple[int, str] | None, current: tuple[int, str]
) -> str:
    if previous is None:
        return "initial_state"
    previous_reference = _reference_pitch_re0_spelling_ngen(*previous)
    current_reference = _reference_pitch_re0_spelling_ngen(*current)
    reference_changed = previous_reference != current_reference
    mode_changed = previous[1] != current[1]
    if reference_changed and mode_changed:
        return "reference_pitch_and_mode_change"
    if reference_changed:
        return "reference_pitch_change"
    if mode_changed:
        return "mode_change"
    return "no_change"


def _absolute_chord_tones(
    row: Mapping[str, object], parent_state: tuple[int, str]
) -> tuple[int, ...]:
    values = str(row.get("chord_tones", ""))
    return tuple(
        parent_state[0] + int(part.strip())
        for part in values.split(",")
        if part.strip()
    )


def _diatonic_pitch_classes(state: tuple[int, str]) -> frozenset[int]:
    tonic_ngen, mode = state
    mode_tonic = tables.mode_tonic(mode)
    mode_tonic_ngen = tables.class_ngen(mode_tonic)
    return frozenset(
        (
            tonic_ngen
            + tables.class_ngen(tables.degree_syllable(mode_tonic, degree))
            - mode_tonic_ngen
        )
        % 12
        for degree in range(1, 8)
    )


def _compatibility(
    row: Mapping[str, object],
    parent_state: tuple[int, str],
    target_state: tuple[int, str],
) -> tuple[int, int, int]:
    tones = _absolute_chord_tones(row, parent_state)
    parent_classes = _diatonic_pitch_classes(parent_state)
    target_classes = _diatonic_pitch_classes(target_state)
    parent_count = sum(tone % 12 in parent_classes for tone in tones)
    target_count = sum(tone % 12 in target_classes for tone in tones)
    return parent_count, target_count, target_count - parent_count


def _phrase_bounds(
    rows: Sequence[Mapping[str, object]], start: int, end: int,
    region_start: int, region_end: int,
) -> tuple[int, int]:
    phrase_start = region_start
    for index in range(start - 1, region_start - 1, -1):
        if "}" in str(rows[index].get("phraseend", "")):
            phrase_start = index + 1
            break
    phrase_end = region_end
    for index in range(end, region_end + 1):
        if "}" in str(rows[index].get("phraseend", "")):
            phrase_end = index
            break
    return phrase_start, phrase_end


def _support_bounds(
    rows: Sequence[Mapping[str, object]], start: int, end: int,
    phrase_start: int, phrase_end: int, parent_state: tuple[int, str],
    target_state: tuple[int, str],
) -> tuple[int, int]:
    earliest = start
    for index in range(start - 1, phrase_start - 1, -1):
        relative_root = str(rows[index].get("relativeroot", ""))
        if relative_root and _target_state(rows[index]) != target_state:
            break
        _, _, advantage = _compatibility(rows[index], parent_state, target_state)
        if advantage < 0:
            break
        earliest = index
    latest = end
    for index in range(end + 1, phrase_end + 1):
        relative_root = str(rows[index].get("relativeroot", ""))
        if relative_root and _target_state(rows[index]) != target_state:
            break
        _, _, advantage = _compatibility(rows[index], parent_state, target_state)
        if advantage < 0:
            break
        latest = index
    return earliest, latest


def _nature(
    *, published_persistence: bool, parent_favored_after: int,
    has_cadence: bool, has_phrase_boundary: bool,
) -> tuple[str, str]:
    if published_persistence:
        return (
            "modulation_preparation",
            "published_at_next_row; earlier_onset_unresolved",
        )
    if parent_favored_after:
        return "tonicization_supported_by_return", "not_applicable"
    if has_cadence or has_phrase_boundary:
        return "tonicization_or_unnotated_modulation", "not_established"
    return "source_notated_tonicization_candidate", "not_applicable"


def analyze_piece_rows(
    rows: Sequence[Mapping[str, object]], *, piece_id: str = "piece"
) -> dict[str, Any]:
    """Build an exhaustive persistent timeline and nested applied events."""
    if not rows:
        return {
            "piece_id": piece_id,
            "persistent_events": [],
            "applied_events": [],
            "row_contexts": [],
            "invariant_violations": [],
        }
    persistent_events: list[dict[str, Any]] = []
    applied_events: list[dict[str, Any]] = []
    row_contexts: list[dict[str, Any]] = [
        {
            "row": index,
            "persistent_event_id": None,
            "applied_event_id": None,
            "candidate_applied_event_ids": [],
        }
        for index in range(len(rows))
    ]
    previous_state: tuple[int, str] | None = None
    region_start = 0
    region_number = 0
    while region_start < len(rows):
        region_state = _state(rows[region_start])
        region_end = region_start
        while region_end + 1 < len(rows) and _state(rows[region_end + 1]) == region_state:
            region_end += 1
        region_number += 1
        persistent_id = f"persistent:{region_number}"
        persistent_events.append(
            {
                "event_id": persistent_id,
                "event_kind": "persistent_region",
                "source_start_row": region_start,
                "source_end_row": region_end,
                "state": _state_record(region_state),
                "timeline_change": _timeline_change(previous_state, region_state),
                "boundary_status": "source_explicit",
            }
        )
        for index in range(region_start, region_end + 1):
            row_contexts[index]["persistent_event_id"] = persistent_id
        applied_index = region_start
        while applied_index <= region_end:
            relative_root = str(rows[applied_index].get("relativeroot", ""))
            if not relative_root:
                applied_index += 1
                continue
            target_state = _target_state(rows[applied_index])
            applied_start = applied_index
            while (
                applied_index + 1 <= region_end
                and str(rows[applied_index + 1].get("relativeroot", ""))
                and _target_state(rows[applied_index + 1]) == target_state
            ):
                applied_index += 1
            applied_end = applied_index
            event_id = f"{persistent_id}:applied:{len(applied_events) + 1}"
            phrase_start, phrase_end = _phrase_bounds(
                rows, applied_start, applied_end, region_start, region_end
            )
            inferred_start, inferred_end = _support_bounds(
                rows,
                applied_start,
                applied_end,
                phrase_start,
                phrase_end,
                region_state,
                target_state,
            )
            after_rows = rows[applied_end + 1 : phrase_end + 1]
            advantages_after = [
                _compatibility(row, region_state, target_state)[2]
                for row in after_rows
                if row.get("chord_tones")
            ]
            parent_favored_after = sum(value < 0 for value in advantages_after)
            target_favored_inside = sum(
                _compatibility(rows[index], region_state, target_state)[2] > 0
                for index in range(applied_start, applied_end + 1)
                if rows[index].get("chord_tones")
            )
            next_region_state = (
                _state(rows[region_end + 1])
                if region_end + 1 < len(rows)
                else None
            )
            published_persistence = (
                applied_end == region_end and next_region_state == target_state
            )
            has_cadence = any(
                bool(str(rows[index].get("cadence", "")))
                for index in range(applied_start, applied_end + 1)
            )
            has_phrase_boundary = any(
                "}" in str(rows[index].get("phraseend", ""))
                for index in range(applied_start, applied_end + 1)
            )
            nature, onset_status = _nature(
                published_persistence=published_persistence,
                parent_favored_after=parent_favored_after,
                has_cadence=has_cadence,
                has_phrase_boundary=has_phrase_boundary,
            )
            applied_events.append(
                {
                    "event_id": event_id,
                    "event_kind": "applied_target_event",
                    "parent_event_id": persistent_id,
                    "source_relative_root": relative_root,
                    "source_start_row": applied_start,
                    "source_end_row": applied_end,
                    "start_boundary_range": [inferred_start, applied_start],
                    "end_boundary_range": [applied_end, inferred_end],
                    "start_boundary_status": (
                        "source_exact; musical_onset_range_only"
                    ),
                    "end_boundary_status": "range_only",
                    "target_state": _state_record(target_state),
                    "tonal_nature": nature,
                    "modulation_onset_status": onset_status,
                    "evidence": {
                        "target_favored_inside": target_favored_inside,
                        "parent_favored_after": parent_favored_after,
                        "has_cadence": has_cadence,
                        "has_phrase_boundary": has_phrase_boundary,
                        "published_persistent_target_after": published_persistence,
                    },
                }
            )
            for index in range(applied_start, applied_end + 1):
                row_contexts[index]["applied_event_id"] = event_id
            for index in range(inferred_start, inferred_end + 1):
                row_contexts[index]["candidate_applied_event_ids"].append(event_id)
            applied_index += 1
        previous_state = region_state
        region_start = region_end + 1
    violations: list[str] = []
    if any(context["persistent_event_id"] is None for context in row_contexts):
        violations.append("row_without_persistent_event")
    persistent_ids = {event["event_id"] for event in persistent_events}
    if any(event["parent_event_id"] not in persistent_ids for event in applied_events):
        violations.append("applied_event_without_parent")
    return {
        "piece_id": piece_id,
        "persistent_events": persistent_events,
        "applied_events": applied_events,
        "row_contexts": row_contexts,
        "invariant_violations": violations,
    }


def analyze_corpus(source_root: Path) -> dict[str, Any]:
    """Build tonal events for every harmony row in every acquired DLC piece."""
    persistent_counts: Counter[str] = Counter()
    applied_counts: Counter[str] = Counter()
    boundary_nature_counts: Counter[str] = Counter()
    normalizer_counts: Counter[str] = Counter()
    pieces: list[dict[str, Any]] = []
    row_count = 0
    chord_row_count = 0
    boundary_count = 0
    invariant_violations: list[dict[str, Any]] = []
    for harmony_path in sorted(source_root.glob("*/harmonies/*.harmonies.tsv")):
        relative = str(harmony_path.relative_to(source_root))
        rows = _read_rows(harmony_path)
        result = analyze_piece_rows(rows, piece_id=relative)
        pieces.append(result)
        row_count += len(rows)
        persistent_counts.update(
            event["timeline_change"] for event in result["persistent_events"]
        )
        applied_counts.update(
            event["tonal_nature"] for event in result["applied_events"]
        )
        if result["invariant_violations"]:
            invariant_violations.append(
                {"piece_id": relative, "violations": result["invariant_violations"]}
            )
        event_by_id = {
            event["event_id"]: event for event in result["applied_events"]
        }
        for index, row in enumerate(rows):
            if not row.get("chord_tones"):
                continue
            chord_row_count += 1
            interpretation = interpret_harmony_row(row)
            kind = str(interpretation.normalizer_result.get("kind"))
            normalizer_counts[kind] += 1
            if interpretation.normalizer_result.get("detail") != _FIELD_CROSSING_DETAIL:
                continue
            boundary_count += 1
            event_id = result["row_contexts"][index]["applied_event_id"]
            nature = (
                "no_applied_event"
                if event_id is None
                else str(event_by_id[event_id]["tonal_nature"])
            )
            boundary_nature_counts[nature] += 1
    return {
        "schema_version": "melo-tonal-event-analysis/v1",
        "population": "all Distant Listening Corpus harmony rows",
        "piece_count": len(pieces),
        "harmony_row_count": row_count,
        "chord_row_count": chord_row_count,
        "persistent_event_count": sum(persistent_counts.values()),
        "persistent_timeline_change_counts": dict(sorted(persistent_counts.items())),
        "applied_event_count": sum(applied_counts.values()),
        "applied_tonal_nature_counts": dict(sorted(applied_counts.items())),
        "normalizer_result_counts_under_published_persistent_timeline": dict(
            sorted(normalizer_counts.items())
        ),
        "boundary_token_count": boundary_count,
        "boundary_token_tonal_nature_counts": dict(
            sorted(boundary_nature_counts.items())
        ),
        "invariant_violation_count": len(invariant_violations),
        "invariant_violations": invariant_violations,
        "pieces": pieces,
        "interpretation": (
            "Every row has one source-derived persistent state. Applied targets are "
            "nested events whose musical boundaries and nature may remain ranges or "
            "ambiguities; duration never promotes them to modulation."
        ),
        "restricted_token_data_committed": False,
    }


def public_summary(result: Mapping[str, Any]) -> dict[str, Any]:
    return {
        key: value
        for key, value in result.items()
        if key not in {"pieces", "invariant_violations"}
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--summary-output", type=Path)
    args = parser.parse_args(argv)
    result = analyze_corpus(args.source_root)
    if args.output is not None:
        _write_json(args.output, result)
    if args.summary_output is not None:
        _write_json(args.summary_output, public_summary(result))
    print(json.dumps(public_summary(result), indent=2, sort_keys=True))
    return 1 if result["invariant_violation_count"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
