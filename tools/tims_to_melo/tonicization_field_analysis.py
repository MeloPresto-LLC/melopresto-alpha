# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Test whether return-supported tonicizations have exact MeloPresto constructions."""

from __future__ import annotations

import argparse
from collections import Counter
import csv
from fractions import Fraction
import json
from pathlib import Path
from typing import Any, Iterable, Mapping
import xml.etree.ElementTree as ET

from tools.chord_normalizer import tables
from tools.chord_normalizer.construct import fold_to_scope
from tools.tims_to_melo.canonical_records import _write_json
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.tonal_event_evidence import (
    adjudicate_evidence,
    music21_window_prediction,
)
from tools.tims_to_melo.work_failure_audit import (
    classify_failure,
    is_non_chord_annotation,
)


def fold_delta_pattern(positions: Iterable[int]) -> tuple[int, ...]:
    """Return every fold applied independently at the ingestion boundary."""
    return tuple(
        sorted(
            {
                fold_to_scope(position).ngen - position
                for position in set(positions)
            }
        )
    )


def field_status(positions: Iterable[int]) -> str:
    """Classify whether the exact lattice positions fit the current note field."""
    values = tuple(positions)
    if all(tables.in_scope(position) for position in values):
        return "exactly_representable"
    if len(fold_delta_pattern(values)) > 1:
        return "mixed_fold_would_change_lattice_intervals"
    return "uniform_ingestion_fold"


def spelling_evidence_status(
    remote_positions: set[int], observed_positions: set[int]
) -> str:
    """Classify whether the score uses the remote or folded spelling."""
    folded = {fold_to_scope(position).ngen for position in remote_positions}
    remote_seen = remote_positions.issubset(observed_positions)
    folded_seen = folded.issubset(observed_positions)
    if remote_seen and folded_seen:
        return "score_confirmed_remote_and_enharmonic"
    if remote_seen:
        return "score_confirmed_remote"
    if folded_seen:
        return "score_confirmed_near_enharmonic"
    return "expanded_tone_absent"


def absent_tone_diagnosis(
    *,
    remote_positions: set[int],
    expected_positions: set[int],
    observed_positions: set[int],
    analytical_root: int | None,
    adjacent_positions: set[int],
) -> str:
    """Classify why an expanded remote chord tone is absent from its span."""
    folded_remote = {fold_to_scope(position).ngen for position in remote_positions}
    if remote_positions.intersection(adjacent_positions) or folded_remote.intersection(
        adjacent_positions
    ):
        return "span_alignment_candidate"
    if analytical_root in remote_positions and analytical_root not in observed_positions:
        return "omitted_analytical_root"
    non_remote_expected = expected_positions - remote_positions
    observed_expected = non_remote_expected.intersection(observed_positions)
    if non_remote_expected and len(observed_expected) >= max(1, len(non_remote_expected) - 1):
        return "omitted_chord_member"
    return "analytical_skeleton_surface_mismatch"


def tonal_event_reaudit_status(adjudication: Mapping[str, object]) -> str:
    """Translate the counterfactual evidence result into a review status."""
    nature = adjudication.get("evidence_supported_nature")
    if nature == "tonicization_supported_by_score_return":
        return "return_confirmed_tonicization"
    if nature == "unnotated_modulation_supported_by_score":
        return "unnotated_modulation_candidate"
    return "tonal_event_evidence_unresolved"


def _number(value: object) -> Fraction:
    return Fraction(str(value or "0"))


def _observed_native_positions(
    notes: Iterable[Mapping[str, str]],
    *,
    start: Fraction,
    end: Fraction,
    frame_offset: int,
) -> set[int]:
    observed: set[int] = set()
    for note in notes:
        note_start = _number(note.get("quarterbeats"))
        note_end = note_start + _number(note.get("duration_qb"))
        if min(end, note_end) <= max(start, note_start):
            continue
        try:
            observed.add(int(note["tpc"]) - frame_offset)
        except (KeyError, TypeError, ValueError):
            continue
    return observed


def _nearby_remote_timing(
    notes: Iterable[Mapping[str, str]],
    *,
    start: Fraction,
    end: Fraction,
    frame_offset: int,
    remote_positions: set[int],
) -> dict[str, Any]:
    targets = remote_positions | {
        fold_to_scope(position).ngen for position in remote_positions
    }
    before: list[Fraction] = []
    after: list[Fraction] = []
    for note in notes:
        try:
            position = int(note["tpc"]) - frame_offset
        except (KeyError, TypeError, ValueError):
            continue
        if position not in targets:
            continue
        note_start = _number(note.get("quarterbeats"))
        note_end = note_start + _number(note.get("duration_qb"))
        if note_end <= start and start - note_end <= 1:
            before.append(start - note_end)
        if note_start >= end and note_start - end <= 1:
            after.append(note_start - end)
    direction = (
        "before_and_after"
        if before and after
        else "before"
        if before
        else "after"
        if after
        else "none"
    )
    distances = before + after
    return {
        "direction": direction,
        "nearest_gap_qb": float(min(distances)) if distances else None,
    }


def _raw_score_status(
    source_root: Path,
    relative_harmony: str,
    measure_count: int,
    expected_absolute_tpcs: set[int],
) -> str:
    corpus_id, remainder = relative_harmony.split("/harmonies/", 1)
    basename = remainder.removesuffix(".harmonies.tsv")
    score_path = source_root / corpus_id / "MS3" / f"{basename}.mscx"
    if not score_path.is_file():
        return "raw_score_unavailable"
    observed: set[int] = set()
    root = ET.parse(score_path).getroot()
    for staff in root.findall(".//Score/Staff"):
        measures = staff.findall("Measure")
        if 0 < measure_count <= len(measures):
            observed.update(
                int(element.text) - 14
                for element in measures[measure_count - 1].findall(".//Note/tpc")
                if element.text is not None
            )
    return (
        "expected_score_tpc_present_in_raw_mscx_measure"
        if expected_absolute_tpcs.issubset(observed)
        else "expected_score_tpc_absent_from_raw_mscx_measure"
    )


def _is_return_supported_field_refusal(record: Mapping[str, Any]) -> bool:
    return (
        record.get("normalizer_result") == "Unparseable"
        and record.get("ambiguity_dimension") == "note_field"
        and record.get("tonal_event_decision_status") in {"source_established", "resolved"}
        and record.get("tonal_context_nature") == "tonicization_supported_by_return"
    )


def _row_ordinal(record: Mapping[str, Any]) -> int:
    return int(str(record["token_id"]).rsplit(":", 1)[-1])


def _source_positions(row: Mapping[str, str]) -> tuple[int, ...]:
    native = interpret_harmony_row(row).native_input
    positions = list(native["notes_ngen"])
    positions.extend(
        value
        for value in (native["analytical_root_ngen"], native["bass_ngen"])
        if value is not None
    )
    return tuple(sorted(set(positions)))


def analyze_corpus(
    source_root: Path,
    canonical_chords_path: Path,
    tonal_event_evidence_path: Path | None = None,
) -> dict[str, Any]:
    """Audit every exact source span containing a confirmed tonicization refusal."""
    payload = json.loads(canonical_chords_path.read_text(encoding="utf-8"))
    records = [
        record
        for record in payload["rows"]
        if record.get("corpus_id") == "distant-listening-corpus"
    ]
    candidates = [record for record in records if _is_return_supported_field_refusal(record)]
    event_ids = {str(record["applied_tonal_event_id"]) for record in candidates}
    span_records = [
        record
        for record in records
        if record.get("applied_tonal_event_id") in event_ids
        and not is_non_chord_annotation(record)
    ]
    boundary_range_records = [
        record
        for record in records
        if event_ids.intersection(record.get("candidate_applied_tonal_event_ids") or [])
        and not is_non_chord_annotation(record)
    ]
    candidate_token_ids = {str(record["token_id"]) for record in candidates}
    event_lookup: dict[tuple[str, str], tuple[Mapping[str, Any], Mapping[str, Any]]] = {}
    if tonal_event_evidence_path is not None:
        event_payload = json.loads(tonal_event_evidence_path.read_text(encoding="utf-8"))
        for piece in event_payload["pieces"]:
            persistent = {
                str(event["event_id"]): event for event in piece["persistent_events"]
            }
            for event in piece["applied_events"]:
                event_lookup[(str(piece["piece_id"]), str(event["event_id"]))] = (
                    event,
                    persistent[str(event["parent_event_id"])],
                )
    source_cache: dict[Path, list[dict[str, str]]] = {}
    note_cache: dict[Path, list[dict[str, str]]] = {}
    status_counts: Counter[str] = Counter()
    fold_patterns: Counter[str] = Counter()
    crossing_directions: Counter[str] = Counter()
    root_outside = 0
    bass_outside = 0
    details: list[dict[str, Any]] = []
    for record in span_records:
        relative = str(record["source_location"]).split(":mc=", 1)[0]
        path = source_root / relative
        if path not in source_cache:
            with path.open(newline="", encoding="utf-8") as handle:
                source_cache[path] = list(csv.DictReader(handle, delimiter="\t"))
        row = source_cache[path][_row_ordinal(record)]
        interpretation = interpret_harmony_row(row)
        native = interpretation.native_input
        positions = _source_positions(row)
        status = field_status(positions)
        pattern = fold_delta_pattern(positions)
        status_counts[status] += 1
        fold_patterns[str(pattern)] += 1
        is_candidate = str(record["token_id"]) in candidate_token_ids
        if is_candidate and status == "mixed_fold_would_change_lattice_intervals":
            direction = "flatward" if any(delta > 0 for delta in pattern) else "sharpward"
            crossing_directions[direction] += 1
        root = native["analytical_root_ngen"]
        bass = native["bass_ngen"]
        if is_candidate:
            root_outside += root is not None and not tables.in_scope(root)
            bass_outside += bass is not None and not tables.in_scope(bass)
        spelling_status = None
        absent_diagnosis = None
        raw_score_status = None
        tonal_event_audit = None
        nearby_remote_timing = None
        target_recentered_field_status = None
        remote_positions = {position for position in positions if not tables.in_scope(position)}
        observed_positions: set[int] = set()
        mode_tonic = tables.class_ngen(tables.mode_tonic(interpretation.mode))
        frame_offset = interpretation.source_local_tonic_ngen - mode_tonic
        event_pair = None
        if event_lookup:
            event_suffix = "persistent:" + str(record["applied_tonal_event_id"]).split(
                ":persistent:", 1
            )[1]
            event_pair = event_lookup[(relative, event_suffix)]
            target_state_record = event_pair[0]["target_state"]
            target_mode = str(target_state_record["mode"])
            target_frame_offset = int(
                target_state_record["source_tonic_spelling_ngen"]
            ) - tables.class_ngen(tables.mode_tonic(target_mode))
            absolute_positions = {
                position + frame_offset for position in positions
            }
            target_recentered_field_status = field_status(
                position - target_frame_offset for position in absolute_positions
            )
        if is_candidate:
            corpus_id, remainder = relative.split("/harmonies/", 1)
            basename = remainder.removesuffix(".harmonies.tsv")
            note_path = source_root / corpus_id / "notes" / f"{basename}.notes.tsv"
            if note_path not in note_cache:
                with note_path.open(newline="", encoding="utf-8") as handle:
                    note_cache[note_path] = list(csv.DictReader(handle, delimiter="\t"))
            start = _number(row.get("quarterbeats"))
            end = start + _number(row.get("duration_qb"))
            observed_positions = _observed_native_positions(
                note_cache[note_path], start=start, end=end, frame_offset=frame_offset
            )
            spelling_status = spelling_evidence_status(remote_positions, observed_positions)
            folded_absolute = {
                fold_to_scope(position).ngen + frame_offset for position in remote_positions
            }
            if spelling_status == "score_confirmed_near_enharmonic":
                raw_score_status = _raw_score_status(
                    source_root,
                    relative,
                    int(str(row.get("mc", "0"))),
                    folded_absolute,
                )
            if spelling_status == "expanded_tone_absent":
                nearby_remote_timing = _nearby_remote_timing(
                    note_cache[note_path],
                    start=start,
                    end=end,
                    frame_offset=frame_offset,
                    remote_positions=remote_positions,
                )
                adjacent = (
                    remote_positions
                    if nearby_remote_timing["direction"] != "none"
                    else set()
                )
                absent_diagnosis = absent_tone_diagnosis(
                    remote_positions=remote_positions,
                    expected_positions=set(native["notes_ngen"]),
                    observed_positions=observed_positions,
                    analytical_root=root,
                    adjacent_positions=adjacent,
                )
            if spelling_status in {
                "score_confirmed_remote",
                "score_confirmed_remote_and_enharmonic",
            } and event_pair is not None:
                event, persistent = event_pair
                score_evidence = event["score_evidence"]
                post_start, post_end = score_evidence["post_window"]
                parent_state_record = persistent["state"]
                target_state_record = event["target_state"]
                parent_state = (
                    int(parent_state_record["source_tonic_spelling_ngen"]),
                    str(parent_state_record["mode"]),
                )
                target_state = (
                    int(target_state_record["source_tonic_spelling_ngen"]),
                    str(target_state_record["mode"]),
                )
                independent = music21_window_prediction(
                    note_cache[note_path],
                    start=float(post_start),
                    end=float(post_end),
                    parent_state=parent_state,
                    target_state=target_state,
                )
                post_score = dict(score_evidence["post"])
                post_score.setdefault(
                    "window_duration", max(0.0, float(post_end) - float(post_start))
                )
                counterfactual = adjudicate_evidence(
                    original_nature=str(event["tonal_nature"]),
                    cadence=score_evidence["cadence_destination"],
                    post_score=post_score,
                    independent_prediction=str(independent["classification"]),
                    form_parallel_prediction=str(
                        score_evidence.get("form_parallel", {}).get(
                            "prediction", score_evidence["form_repeat_corroboration"]
                        )
                    ),
                )
                tonal_event_audit = {
                    "status": tonal_event_reaudit_status(counterfactual),
                    "counterfactual_adjudication": counterfactual,
                    "independent_music21": independent,
                    "start_boundary_status": event["start_boundary_status"],
                    "start_boundary_range": event["start_boundary_range"],
                    "source_start_row": event["source_start_row"],
                    "end_boundary_status": event["end_boundary_status"],
                    "end_boundary_range": event["end_boundary_range"],
                    "source_end_row": event["source_end_row"],
                }
        details.append(
            {
                "token_id": record["token_id"],
                "work_id": record["work_id"],
                "applied_tonal_event_id": record["applied_tonal_event_id"],
                "source_location": record["source_location"],
                "source_function_label": record["source_function_label"],
                "normalizer_result": record["normalizer_result"],
                "source_positions": list(positions),
                "fold_delta_pattern": list(pattern),
                "field_status": status,
                "remote_positions": sorted(remote_positions),
                "observed_score_positions": sorted(observed_positions),
                "score_spelling_status": spelling_status,
                "raw_score_status": raw_score_status,
                "absent_tone_diagnosis": absent_diagnosis,
                "tonal_event_reaudit": tonal_event_audit,
                "nearby_remote_timing": nearby_remote_timing,
                "target_recentered_field_status": target_recentered_field_status,
            }
        )
    candidate_details = {
        str(detail["token_id"]): detail
        for detail in details
        if str(detail["token_id"]) in candidate_token_ids
    }
    exact_event_chord_counts = Counter(
        str(record["applied_tonal_event_id"]) for record in span_records
    )
    exact_event_named_counts = Counter(
        str(record["applied_tonal_event_id"])
        for record in span_records
        if record.get("normalizer_result") in {"Named", "DocumentedUnknown"}
    )
    exact_token_ids = {str(record["token_id"]) for record in span_records}
    boundary_only_records = [
        record
        for record in boundary_range_records
        if str(record["token_id"]) not in exact_token_ids
    ]
    candidate_rows = list(candidate_details.values())
    spelling_counts = Counter(
        str(detail["score_spelling_status"]) for detail in candidate_rows
    )
    absent_counts = Counter(
        str(detail["absent_tone_diagnosis"])
        for detail in candidate_rows
        if detail["absent_tone_diagnosis"] is not None
    )
    raw_score_counts = Counter(
        str(detail["raw_score_status"])
        for detail in candidate_rows
        if detail["raw_score_status"] is not None
    )
    alignment_direction_counts = Counter(
        str(detail["nearby_remote_timing"]["direction"])
        for detail in candidate_rows
        if detail["absent_tone_diagnosis"] == "span_alignment_candidate"
    )
    alignment_exact_boundary_count = sum(
        detail["nearby_remote_timing"]["nearest_gap_qb"] == 0.0
        for detail in candidate_rows
        if detail["absent_tone_diagnosis"] == "span_alignment_candidate"
    )
    remote_event_rows = [
        detail for detail in candidate_rows if detail["tonal_event_reaudit"] is not None
    ]
    unique_remote_events = {
        str(detail["applied_tonal_event_id"]): detail["tonal_event_reaudit"]
        for detail in remote_event_rows
    }
    remote_event_ids = set(unique_remote_events)
    remote_event_span_rows = [
        detail
        for detail in details
        if str(detail["applied_tonal_event_id"]) in remote_event_ids
    ]
    remote_event_complete_target_recenter_count = sum(
        all(
            detail["target_recentered_field_status"] == "exactly_representable"
            for detail in remote_event_span_rows
            if str(detail["applied_tonal_event_id"]) == event_id
        )
        for event_id in remote_event_ids
    )
    return {
        "schema_version": "melo-tonicization-field-analysis/v2",
        "population": "exact source spans of return-supported tonicizations containing a note-field refusal",
        "candidate_token_count": len(candidates),
        "candidate_work_count": len({str(record["work_id"]) for record in candidates}),
        "applied_event_count": len(event_ids),
        "exact_span_chord_count": len(span_records),
        "exact_span_named_chord_count": sum(
            record.get("normalizer_result") in {"Named", "DocumentedUnknown"} for record in span_records
        ),
        "exact_span_event_with_named_chord_count": sum(
            exact_event_named_counts[event_id] > 0 for event_id in event_ids
        ),
        "exact_span_event_with_every_chord_refused_count": sum(
            exact_event_named_counts[event_id] == 0 for event_id in event_ids
        ),
        "exact_span_event_chord_count_distribution": dict(
            sorted(Counter(exact_event_chord_counts.values()).items())
        ),
        "exact_span_status_counts": dict(sorted(status_counts.items())),
        "boundary_range_unique_chord_count": len(boundary_range_records),
        "boundary_range_named_chord_count": sum(
            record.get("normalizer_result") in {"Named", "DocumentedUnknown"}
            for record in boundary_range_records
        ),
        "boundary_only_chord_count": len(boundary_only_records),
        "boundary_only_named_chord_count": sum(
            record.get("normalizer_result") in {"Named", "DocumentedUnknown"}
            for record in boundary_only_records
        ),
        "boundary_only_failure_class_counts": dict(
            sorted(
                Counter(
                    classify_failure(record)
                    for record in boundary_only_records
                    if record.get("normalizer_result") not in {"Named", "DocumentedUnknown"}
                ).items()
            )
        ),
        "candidate_fold_pattern_counts": dict(
            sorted(
                Counter(
                    str(tuple(detail["fold_delta_pattern"]))
                    for detail in candidate_details.values()
                ).items()
            )
        ),
        "candidate_crossing_direction_counts": dict(
            sorted(crossing_directions.items())
        ),
        "candidate_analytical_root_outside_field_count": root_outside,
        "candidate_bass_outside_field_count": bass_outside,
        "candidate_exact_construction_count": sum(
            detail["field_status"] == "exactly_representable"
            for detail in candidate_details.values()
        ),
        "candidate_interval_damaging_fold_count": sum(
            detail["field_status"] == "mixed_fold_would_change_lattice_intervals"
            for detail in candidate_details.values()
        ),
        "candidate_score_spelling_status_counts": dict(sorted(spelling_counts.items())),
        "absent_tone_diagnosis_counts": dict(sorted(absent_counts.items())),
        "near_enharmonic_raw_score_status_counts": dict(sorted(raw_score_counts.items())),
        "span_alignment_direction_counts": dict(
            sorted(alignment_direction_counts.items())
        ),
        "span_alignment_exact_boundary_count": alignment_exact_boundary_count,
        "remote_spelling_tonal_event_token_status_counts": dict(
            sorted(
                Counter(
                    str(detail["tonal_event_reaudit"]["status"])
                    for detail in remote_event_rows
                ).items()
            )
        ),
        "remote_spelling_unique_tonal_event_count": len(unique_remote_events),
        "remote_spelling_target_recentered_field_status_counts": dict(
            sorted(
                Counter(
                    str(detail["target_recentered_field_status"])
                    for detail in remote_event_rows
                ).items()
            )
        ),
        "remote_spelling_event_span_chord_count": len(remote_event_span_rows),
        "remote_spelling_complete_event_target_recentered_count": (
            remote_event_complete_target_recenter_count
        ),
        "remote_spelling_tonal_event_status_counts": dict(
            sorted(
                Counter(
                    str(audit["status"]) for audit in unique_remote_events.values()
                ).items()
            )
        ),
        "conclusion": (
            "The 179 source expansions are not one homogeneous note-field population. "
            "Score-confirmed remote spellings require complete tonal-event re-audit; nearer score spellings require analytical-expansion-versus-score review; absent expanded tones require omission, analytical-skeleton, or span-alignment review."
        ),
        "restricted_token_data_committed": False,
        "details": details,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source_root", type=Path)
    parser.add_argument("canonical_chords", type=Path)
    parser.add_argument("public_summary", type=Path)
    parser.add_argument("--restricted-detail", type=Path)
    parser.add_argument("--tonal-event-evidence", type=Path)
    args = parser.parse_args()
    result = analyze_corpus(
        args.source_root, args.canonical_chords, args.tonal_event_evidence
    )
    if args.restricted_detail is not None:
        _write_json(args.restricted_detail, result)
    public = {key: value for key, value in result.items() if key != "details"}
    _write_json(args.public_summary, public)


if __name__ == "__main__":
    main()
