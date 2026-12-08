# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Enrich unresolved tonal events with aligned score and comparator evidence."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import csv
from fractions import Fraction
import hashlib
import json
from pathlib import Path
from typing import Any, Mapping, Sequence

from tools.tims_to_melo.tonal_events import (
    _diatonic_pitch_classes,
    analyze_piece_rows,
)


TonalState = tuple[int, str]


def _number(value: object) -> float:
    text = str(value or "0")
    try:
        return float(Fraction(text))
    except (ValueError, ZeroDivisionError):
        return 0.0


def _advantage(positive: float, negative: float) -> float:
    total = abs(positive) + abs(negative)
    return (positive - negative) / total if total else 0.0


def _center_weight(pitch_class: int, state: TonalState) -> int:
    tonic = state[0] % 12
    if pitch_class == tonic:
        return 2
    if pitch_class in {(tonic + 1) % 12, (tonic - 1) % 12}:
        return 1
    return 0


def score_window_evidence(
    notes: Sequence[Mapping[str, object]],
    *,
    start: float,
    end: float,
    parent_state: TonalState,
    target_state: TonalState,
) -> dict[str, Any]:
    """Measure parent-versus-target support in one score-time window."""
    parent_scale = _diatonic_pitch_classes(parent_state)
    target_scale = _diatonic_pitch_classes(target_state)
    scale_target = 0.0
    scale_parent = 0.0
    center_target = 0.0
    center_parent = 0.0
    onset_notes: dict[float, list[tuple[int, int, float]]] = defaultdict(list)
    total_duration = 0.0
    for row in notes:
        onset = _number(row.get("quarterbeats"))
        duration = _number(row.get("duration_qb"))
        overlap = max(0.0, min(end, onset + duration) - max(start, onset))
        if overlap <= 0:
            continue
        try:
            pitch_class = int(str(row.get("tpc", ""))) % 12
            midi = int(str(row.get("midi", "")))
        except ValueError:
            continue
        total_duration += overlap
        if pitch_class in target_scale and pitch_class not in parent_scale:
            scale_target += overlap
        elif pitch_class in parent_scale and pitch_class not in target_scale:
            scale_parent += overlap
        target_weight = _center_weight(pitch_class, target_state)
        parent_weight = _center_weight(pitch_class, parent_state)
        if target_weight > parent_weight:
            center_target += overlap * (target_weight - parent_weight)
        elif parent_weight > target_weight:
            center_parent += overlap * (parent_weight - target_weight)
        onset_notes[onset].append((midi, pitch_class, overlap))
    bass_target = 0.0
    bass_parent = 0.0
    melody_target = 0.0
    melody_parent = 0.0
    for group in onset_notes.values():
        for role, values in (
            ("bass", min(group)),
            ("melody", max(group)),
        ):
            _, pitch_class, overlap = values
            target_weight = _center_weight(pitch_class, target_state)
            parent_weight = _center_weight(pitch_class, parent_state)
            difference = overlap * abs(target_weight - parent_weight)
            if target_weight > parent_weight:
                if role == "bass":
                    bass_target += difference
                else:
                    melody_target += difference
            elif parent_weight > target_weight:
                if role == "bass":
                    bass_parent += difference
                else:
                    melody_parent += difference
    return {
        "available": total_duration > 0,
        "window_duration": max(0.0, end - start),
        "total_note_duration": total_duration,
        "discriminating_duration": scale_target + scale_parent,
        "scale_target_advantage": _advantage(scale_target, scale_parent),
        "center_target_advantage": _advantage(center_target, center_parent),
        "bass_target_center_advantage": _advantage(bass_target, bass_parent),
        "melody_target_center_advantage": _advantage(
            melody_target, melody_parent
        ),
    }


def cadence_destination(
    rows: Sequence[Mapping[str, object]],
    *,
    source_start: int,
    source_end: int,
    parent_state: TonalState,
    target_state: TonalState,
) -> dict[str, Any]:
    """Identify whether an analyzed cadence closes on the parent or target tonic."""
    cadential = [
        row
        for row in rows[source_start : source_end + 1]
        if str(row.get("cadence", ""))
    ]
    if not cadential:
        return {"destination": "none", "cadence": None}
    row = cadential[-1]
    try:
        root = (parent_state[0] + int(str(row.get("root", "")))) % 12
        bass = (parent_state[0] + int(str(row.get("bass_note", "")))) % 12
    except ValueError:
        return {"destination": "indeterminate", "cadence": row.get("cadence")}
    parent_tonic = parent_state[0] % 12
    target_tonic = target_state[0] % 12
    if root == target_tonic and bass == target_tonic:
        destination = "target"
    elif root == parent_tonic and bass == parent_tonic:
        destination = "parent"
    else:
        destination = "other"
    return {
        "destination": destination,
        "cadence": str(row.get("cadence", "")),
        "root_pitch_class": root,
        "bass_pitch_class": bass,
    }


def adjudicate_evidence(
    *,
    original_nature: str,
    cadence: Mapping[str, object],
    post_score: Mapping[str, object],
    independent_prediction: str,
    form_parallel_prediction: str,
) -> dict[str, Any]:
    """Resolve only when independent evidence families converge."""
    discriminating = float(post_score.get("discriminating_duration", 0.0))
    window_duration = float(post_score.get("window_duration", 0.0))
    total_note_duration = float(post_score.get("total_note_duration", 0.0))
    scale = float(post_score.get("scale_target_advantage", 0.0))
    bass = float(post_score.get("bass_target_center_advantage", 0.0))
    melody = float(post_score.get("melody_target_center_advantage", 0.0))
    sufficient_score = (
        bool(post_score.get("available"))
        and window_duration >= 4.0
        and total_note_duration >= 8.0
    )
    score_target = sufficient_score and (
        (discriminating >= 4.0 and scale >= 0.25)
        or bass >= 0.25
        or melody >= 0.25
    )
    score_parent = sufficient_score and (
        (discriminating >= 4.0 and scale <= -0.25)
        or bass <= -0.25
        or melody <= -0.25
    )
    target_convergence = (
        cadence.get("destination") == "target"
        and score_target
        and independent_prediction == "target"
        and form_parallel_prediction not in {"parent", "conflicting"}
    )
    parent_convergence = (
        score_parent
        and independent_prediction == "parent"
        and form_parallel_prediction not in {"target", "conflicting"}
    )
    if target_convergence:
        nature = original_nature
        supported_nature = "unnotated_modulation_supported_by_score"
        status = "nature_supported_boundaries_unresolved"
    elif parent_convergence:
        nature = "tonicization_supported_by_score_return"
        supported_nature = nature
        status = "resolved"
    else:
        nature = original_nature
        supported_nature = nature
        status = "unresolved"
    return {
        "decision_status": status,
        "adjudicated_nature": nature,
        "evidence_supported_nature": supported_nature,
        "score_target_support": score_target,
        "score_parent_support": score_parent,
        "independent_prediction": independent_prediction,
        "form_parallel_prediction": form_parallel_prediction,
        "rule": (
            "target cadence plus post-event score support plus independent target; "
            "or post-event score return plus independent parent"
        ),
    }


def _read_rows(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _write_json(path: Path, payload: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(
        json.dumps(payload, ensure_ascii=False, separators=(",", ":"), sort_keys=True)
        + "\n",
        encoding="utf-8",
    )
    temporary.replace(path)


def _state_from_record(record: Mapping[str, object]) -> TonalState:
    return int(record["source_tonic_spelling_ngen"]), str(record["mode"])


def _row_start(row: Mapping[str, object]) -> float:
    return _number(row.get("quarterbeats"))


def _row_end(row: Mapping[str, object]) -> float:
    return _row_start(row) + _number(row.get("duration_qb"))


def _post_window(
    rows: Sequence[Mapping[str, object]],
    *,
    start_row: int,
    maximum_row: int,
    maximum_duration: float = 16.0,
) -> tuple[float, float, int | None]:
    start = _row_end(rows[start_row])
    if start_row >= maximum_row:
        return start, start, None
    final_row = start_row
    for index in range(start_row + 1, maximum_row + 1):
        final_row = index
        if "}" in str(rows[index].get("phraseend", "")):
            break
        if _row_end(rows[index]) - start >= maximum_duration:
            break
    end = min(_row_end(rows[final_row]), start + maximum_duration)
    return start, max(start, end), final_row


def _pitch_class_from_tpc(tpc: int) -> int:
    return (7 * tpc) % 12


def music21_window_prediction(
    notes: Sequence[Mapping[str, object]],
    *,
    start: float,
    end: float,
    parent_state: TonalState,
    target_state: TonalState,
) -> dict[str, Any]:
    """Run music21's independent Krumhansl-Schmuckler estimate on a score window."""
    try:
        from music21 import analysis, note, stream
    except ImportError:
        return {"classification": "unavailable", "prediction": None}
    score = stream.Stream()
    for row in notes:
        onset = _number(row.get("quarterbeats"))
        duration = _number(row.get("duration_qb"))
        overlap_start = max(start, onset)
        overlap_end = min(end, onset + duration)
        if overlap_end <= overlap_start:
            continue
        try:
            value = note.Note(int(str(row.get("midi", ""))))
        except (TypeError, ValueError):
            continue
        value.offset = overlap_start - start
        value.quarterLength = overlap_end - overlap_start
        score.insert(value)
    if not score.notes:
        return {"classification": "abstain", "prediction": None}
    try:
        key = analysis.discrete.KrumhanslSchmuckler().getSolution(score)
    except Exception as exc:  # music21 exposes several corpus-dependent exceptions
        return {
            "classification": "abstain",
            "prediction": None,
            "error": type(exc).__name__,
        }
    predicted = (
        int(key.tonic.pitchClass),
        "La-mode" if key.mode == "minor" else "Do-mode",
    )
    parent = (_pitch_class_from_tpc(parent_state[0]), parent_state[1])
    target = (_pitch_class_from_tpc(target_state[0]), target_state[1])
    if predicted == target:
        classification = "target"
    elif predicted == parent:
        classification = "parent"
    else:
        classification = "other"
    return {
        "classification": classification,
        "prediction": {"pitch_class": predicted[0], "mode": predicted[1]},
    }


def _repeat_corroboration(
    measures: Sequence[Mapping[str, object]],
    rows: Sequence[Mapping[str, object]],
    start_row: int,
    end_row: int,
) -> str:
    measure_numbers = {
        str(rows[index].get("mc", "")) for index in range(start_row, end_row + 1)
    }
    repeated = any(
        str(row.get("mc", "")) in measure_numbers
        and bool(str(row.get("repeats", "")))
        for row in measures
    )
    return "same_written_material_repeated" if repeated else "unavailable"


def _form_fingerprint(
    rows: Sequence[Mapping[str, object]], event: Mapping[str, object]
) -> str:
    sequence = [
        [
            str(rows[index].get(field, ""))
            for field in (
                "numeral",
                "form",
                "figbass",
                "changes",
                "relativeroot",
                "cadence",
            )
        ]
        for index in range(
            int(event["source_start_row"]), int(event["source_end_row"]) + 1
        )
    ]
    return hashlib.sha256(
        json.dumps(sequence, separators=(",", ":")).encode("utf-8")
    ).hexdigest()


def attach_form_parallel_evidence(
    result: Mapping[str, Any], source_root: Path
) -> dict[str, Any]:
    """Compare exact transposition-invariant harmonic sequences across occurrences."""
    occurrences: dict[str, list[tuple[str, str, str]]] = defaultdict(list)
    prepared: list[dict[str, Any]] = []
    for piece in result["pieces"]:
        harmony_path = source_root / str(piece["piece_id"])
        rows = _read_rows(harmony_path)
        events: list[dict[str, Any]] = []
        for event in piece["applied_events"]:
            fingerprint = _form_fingerprint(rows, event)
            nature = str(event["tonal_nature"])
            established = (
                "parent"
                if nature == "tonicization_supported_by_return"
                else "target"
                if nature == "modulation_preparation"
                else "unresolved"
            )
            occurrences[fingerprint].append(
                (str(piece["piece_id"]), str(event["event_id"]), established)
            )
            events.append(dict(event) | {"form_fingerprint_sha256": fingerprint})
        prepared.append(dict(piece) | {"applied_events": events})
    pieces: list[dict[str, Any]] = []
    for piece in prepared:
        events = []
        for event in piece["applied_events"]:
            peers = [
                occurrence
                for occurrence in occurrences[event["form_fingerprint_sha256"]]
                if occurrence[:2]
                != (str(piece["piece_id"]), str(event["event_id"]))
            ]
            established = {peer[2] for peer in peers if peer[2] != "unresolved"}
            prediction = (
                next(iter(established))
                if len(established) == 1
                else "conflicting"
                if established
                else "unavailable"
            )
            parallel = {
                "prediction": prediction,
                "peer_count": len(peers),
                "source_established_peer_count": sum(
                    peer[2] != "unresolved" for peer in peers
                ),
                "method": (
                    "exact transposition-invariant numeral/form/figured-bass/"
                    "alteration/target/cadence sequence"
                ),
            }
            evidence = dict(event["score_evidence"]) | {
                "form_parallel": parallel
            }
            events.append(dict(event) | {"score_evidence": evidence})
        pieces.append(dict(piece) | {"applied_events": events})
    return dict(result) | {"pieces": pieces}


def enrich_piece(
    rows: Sequence[Mapping[str, object]],
    notes: Sequence[Mapping[str, object]],
    measures: Sequence[Mapping[str, object]],
    analysis: Mapping[str, Any],
) -> dict[str, Any]:
    """Attach score evidence and conservative adjudications to one piece."""
    persistent = {
        event["event_id"]: event for event in analysis["persistent_events"]
    }
    enriched_events: list[dict[str, Any]] = []
    for event in analysis["applied_events"]:
        parent = persistent[event["parent_event_id"]]
        parent_state = _state_from_record(parent["state"])
        target_state = _state_from_record(event["target_state"])
        inferred_start = int(event["start_boundary_range"][0])
        inferred_end = int(event["end_boundary_range"][1])
        inside_start = _row_start(rows[inferred_start])
        inside_end = _row_end(rows[inferred_end])
        maximum_row = int(parent["source_end_row"])
        if event["tonal_nature"] == "modulation_preparation":
            maximum_row = min(len(rows) - 1, maximum_row + 32)
        post_start, post_end, post_end_row = _post_window(
            rows,
            start_row=inferred_end,
            maximum_row=maximum_row,
        )
        inside_score = score_window_evidence(
            notes,
            start=inside_start,
            end=inside_end,
            parent_state=parent_state,
            target_state=target_state,
        )
        post_score = score_window_evidence(
            notes,
            start=post_start,
            end=post_end,
            parent_state=parent_state,
            target_state=target_state,
        )
        cadence = cadence_destination(
            rows,
            source_start=int(event["source_start_row"]),
            source_end=int(event["source_end_row"]),
            parent_state=parent_state,
            target_state=target_state,
        )
        original_nature = str(event["tonal_nature"])
        needs_decision = original_nature in {
            "source_notated_tonicization_candidate",
            "tonicization_or_unnotated_modulation",
        }
        calibration_key = (
            f"{analysis['piece_id']}:{event['event_id']}".encode("utf-8")
        )
        calibration_sample = (
            original_nature == "modulation_preparation"
            or int(hashlib.sha256(calibration_key).hexdigest()[:8], 16) % 16 == 0
        )
        independent = (
            music21_window_prediction(
                notes,
                start=post_start,
                end=post_end,
                parent_state=parent_state,
                target_state=target_state,
            )
            if needs_decision or calibration_sample
            else {"classification": "not_sampled", "prediction": None}
        )
        form_parallel = _repeat_corroboration(
            measures,
            rows,
            inferred_start,
            inferred_end,
        )
        counterfactual = adjudicate_evidence(
            original_nature=original_nature,
            cadence=cadence,
            post_score=post_score,
            independent_prediction=str(independent["classification"]),
            form_parallel_prediction=form_parallel,
        )
        adjudication = (
            counterfactual
            if needs_decision
            else {
                "decision_status": "source_established",
                "adjudicated_nature": original_nature,
                "rule": "published persistent or return evidence retained",
            }
        )
        enriched_events.append(
            dict(event)
            | {
                "score_evidence": {
                    "inside": inside_score,
                    "post": post_score,
                    "post_window": [post_start, post_end],
                    "post_end_row": post_end_row,
                    "cadence_destination": cadence,
                    "independent_music21": independent,
                    "form_repeat_corroboration": form_parallel,
                },
                "adjudication": adjudication,
                "calibration_counterfactual": (
                    counterfactual if calibration_sample and not needs_decision else None
                ),
            }
        )
    return dict(analysis) | {"applied_events": enriched_events}


def enrich_corpus(source_root: Path, maximum_pieces: int | None = None) -> dict[str, Any]:
    """Enrich every applied event in the Distant Listening Corpus."""
    pieces: list[dict[str, Any]] = []
    availability: Counter[str] = Counter()
    original: Counter[str] = Counter()
    adjudicated: Counter[str] = Counter()
    evidence_supported: Counter[str] = Counter()
    decision: Counter[str] = Counter()
    calibration: Counter[str] = Counter()
    harmony_paths = sorted(source_root.glob("*/harmonies/*.harmonies.tsv"))
    if maximum_pieces is not None:
        harmony_paths = harmony_paths[:maximum_pieces]
    for harmony_path in harmony_paths:
        stem = harmony_path.name.removesuffix(".harmonies.tsv")
        corpus_root = harmony_path.parent.parent
        note_path = corpus_root / "notes" / f"{stem}.notes.tsv"
        measure_path = corpus_root / "measures" / f"{stem}.measures.tsv"
        rows = _read_rows(harmony_path)
        notes = _read_rows(note_path) if note_path.is_file() else []
        measures = _read_rows(measure_path) if measure_path.is_file() else []
        availability["pieces"] += 1
        availability["pieces_with_notes"] += bool(notes)
        availability["pieces_with_measures"] += bool(measures)
        analysis = analyze_piece_rows(
            rows, piece_id=str(harmony_path.relative_to(source_root))
        )
        enriched = enrich_piece(rows, notes, measures, analysis)
        pieces.append(enriched)
        for event in enriched["applied_events"]:
            old = str(event["tonal_nature"])
            new = str(event["adjudication"]["adjudicated_nature"])
            status = str(event["adjudication"]["decision_status"])
            original[old] += 1
            adjudicated[new] += 1
            evidence_supported[
                str(event["adjudication"].get("evidence_supported_nature", new))
            ] += 1
            decision[status] += 1
            counterfactual = event.get("calibration_counterfactual")
            if old == "tonicization_supported_by_return" and counterfactual:
                calibration["known_tonicization_count"] += 1
                calibration["known_tonicization_false_modulation"] += (
                    counterfactual["evidence_supported_nature"]
                    == "unnotated_modulation_supported_by_score"
                )
            if old == "modulation_preparation" and counterfactual:
                calibration["known_modulation_count"] += 1
                calibration["known_modulation_target_convergence"] += (
                    counterfactual["evidence_supported_nature"]
                    == "unnotated_modulation_supported_by_score"
                )
    return {
        "schema_version": "melo-tonal-event-evidence/v1",
        "population": "all Distant Listening Corpus applied tonal events",
        "availability": dict(sorted(availability.items())),
        "original_nature_counts": dict(sorted(original.items())),
        "adjudicated_nature_counts": dict(sorted(adjudicated.items())),
        "evidence_supported_nature_counts": dict(sorted(evidence_supported.items())),
        "decision_status_counts": dict(sorted(decision.items())),
        "calibration": dict(sorted(calibration.items())),
        "pieces": pieces,
        "restricted_token_data_committed": False,
    }


def public_summary(result: Mapping[str, Any]) -> dict[str, Any]:
    return {key: value for key, value in result.items() if key != "pieces"}


def readjudicate_result(result: Mapping[str, Any]) -> dict[str, Any]:
    """Reapply the frozen decision rule to previously extracted evidence."""
    original: Counter[str] = Counter()
    adjudicated: Counter[str] = Counter()
    evidence_supported: Counter[str] = Counter()
    decision: Counter[str] = Counter()
    calibration: Counter[str] = Counter()
    form_parallel_counts: Counter[str] = Counter()
    pieces: list[dict[str, Any]] = []
    unresolved = {
        "source_notated_tonicization_candidate",
        "tonicization_or_unnotated_modulation",
    }
    for piece in result["pieces"]:
        events: list[dict[str, Any]] = []
        for event in piece["applied_events"]:
            old = str(event["tonal_nature"])
            evidence = event["score_evidence"]
            post_score = dict(evidence["post"])
            if "window_duration" not in post_score:
                post_window = evidence["post_window"]
                post_score["window_duration"] = max(
                    0.0, float(post_window[1]) - float(post_window[0])
                )
                evidence = dict(evidence) | {"post": post_score}
            counterfactual = adjudicate_evidence(
                original_nature=old,
                cadence=evidence["cadence_destination"],
                post_score=post_score,
                independent_prediction=str(
                    evidence["independent_music21"]["classification"]
                ),
                form_parallel_prediction=str(
                    evidence.get("form_parallel", {}).get(
                        "prediction", evidence["form_repeat_corroboration"]
                    )
                ),
            )
            form_parallel_counts[
                str(
                    evidence.get("form_parallel", {}).get(
                        "prediction", "not_computed"
                    )
                )
            ] += 1
            if old in unresolved:
                current = counterfactual
            else:
                current = {
                    "decision_status": "source_established",
                    "adjudicated_nature": old,
                    "rule": "published persistent or return evidence retained",
                }
            updated = dict(event) | {
                "score_evidence": evidence,
                "adjudication": current,
            }
            if event.get("calibration_counterfactual") is not None:
                updated["calibration_counterfactual"] = counterfactual
            events.append(updated)
            new = str(current["adjudicated_nature"])
            original[old] += 1
            adjudicated[new] += 1
            evidence_supported[
                str(current.get("evidence_supported_nature", new))
            ] += 1
            decision[str(current["decision_status"])] += 1
            sampled = updated.get("calibration_counterfactual")
            if old == "tonicization_supported_by_return" and sampled:
                calibration["known_tonicization_count"] += 1
                calibration["known_tonicization_false_modulation"] += (
                    sampled["evidence_supported_nature"]
                    == "unnotated_modulation_supported_by_score"
                )
            if old == "modulation_preparation" and sampled:
                calibration["known_modulation_count"] += 1
                calibration["known_modulation_target_convergence"] += (
                    sampled["evidence_supported_nature"]
                    == "unnotated_modulation_supported_by_score"
                )
        pieces.append(dict(piece) | {"applied_events": events})
    return dict(result) | {
        "independent_tool": {
            "name": "music21 Krumhansl-Schmuckler",
            "version": "10.5.0",
            "role": "post-event tonal comparator; never sufficient by itself",
        },
        "decision_rule": {
            "minimum_window_quarterbeats": 4.0,
            "minimum_note_quarterbeats": 8.0,
            "minimum_advantage": 0.25,
            "modulation_requires": [
                "target cadence",
                "target-favored post-event score",
                "independent target estimate",
                "no parent or conflicting established form parallel",
                "complete boundaries before state change",
            ],
        },
        "original_nature_counts": dict(sorted(original.items())),
        "adjudicated_nature_counts": dict(sorted(adjudicated.items())),
        "evidence_supported_nature_counts": dict(sorted(evidence_supported.items())),
        "decision_status_counts": dict(sorted(decision.items())),
        "calibration": dict(sorted(calibration.items())),
        "form_parallel_prediction_counts": dict(
            sorted(form_parallel_counts.items())
        ),
        "pieces": pieces,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path)
    parser.add_argument("--existing-evidence", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--summary-output", type=Path, required=True)
    parser.add_argument("--max-pieces", type=int)
    args = parser.parse_args(argv)
    if args.existing_evidence is not None:
        result = json.loads(args.existing_evidence.read_text(encoding="utf-8"))
        if args.source_root is not None:
            result = attach_form_parallel_evidence(result, args.source_root)
        result = readjudicate_result(result)
    elif args.source_root is not None:
        result = enrich_corpus(args.source_root, args.max_pieces)
    else:
        parser.error("one of --source-root or --existing-evidence is required")
    _write_json(args.output, result)
    _write_json(args.summary_output, public_summary(result))
    print(json.dumps(public_summary(result), indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":  # pragma: no cover - script entry point
    # Invoked as a module rather than through the single command line.
    # Still supported, because the reports and the progress ledger cite
    # this form by name and the record has to stay reproducible.
    from tools.tims_to_melo.__main__ import deprecated_entry_point

    deprecated_entry_point("tonal_event_evidence", "evidence")
    raise SystemExit(main())
