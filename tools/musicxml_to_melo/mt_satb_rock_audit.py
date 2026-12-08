# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Independent score-surface challenger for SATB M/T decisions."""

from __future__ import annotations

from collections import Counter
from fractions import Fraction
from pathlib import Path
from typing import Any, Iterable


VOICE_ROLES = ("soprano", "alto", "tenor", "bass")
UNRESOLVED = frozenset({"ambiguous", "insufficient-evidence"})


def _fraction(value: Any) -> Fraction:
    if isinstance(value, Fraction):
        return value
    return Fraction(str(value)).limit_denominator(10080)


def _fraction_text(value: Fraction) -> str:
    return f"{value.numerator}/{value.denominator}"


def _event_pitches(event: Any) -> list[str]:
    return sorted((pitch.nameWithOctave for pitch in getattr(event, "pitches", ())), key=str)


def _sounding_by_role(score: Any, point: Fraction) -> dict[str, list[str]]:
    sounding: dict[str, list[str]] = {}
    for index, part in enumerate(score.parts):
        role = VOICE_ROLES[index] if index < len(VOICE_ROLES) else f"part-{index + 1}"
        pitches: list[str] = []
        for event in part.flatten().notes:
            start = _fraction(event.offset)
            end = start + _fraction(event.duration.quarterLength)
            if start <= point < end:
                pitches.extend(_event_pitches(event))
        sounding[role] = sorted(set(pitches))
    return sounding


def _combined_pitches(sounding: dict[str, list[str]]) -> list[str]:
    return [pitch for role in sounding.values() for pitch in role]


def _analysis_state(event: dict[str, Any]) -> tuple[str, int]:
    tonic = event["tonic"]
    return f"{tonic.step}:{tonic.alter}", int(event["mode_rotation"])


def load_aligned_transition_context(
    score_path: Path, analysis_path: Path
) -> tuple[Any, list[dict[str, Any]], dict[str, Any]]:
    """Load the same reconciled score timeline used by the converter."""
    from music21 import converter

    from .preanalyzed_satb import (
        _align_scaled_events_to_score,
        _analysis_pitch_transposition,
        _analysis_events,
        _measure_spans,
        _reconcile_analysis_timing,
        _resolve_musicxml_source,
    )

    resolved_score, source_resolution = _resolve_musicxml_source(score_path)
    score = converter.parse(resolved_score, forceSource=True)
    if len(score.parts) != 4:
        raise ValueError(f"SATB evidence requires four parts, found {len(score.parts)}")
    analysis = converter.parse(analysis_path, format="romanText")
    measure_count = len(score.parts[0].getElementsByClass("Measure"))
    spans = _measure_spans(score, measure_count)
    events, timing = _reconcile_analysis_timing(
        score, analysis, spans, _analysis_events(analysis)
    )
    events, pitch_alignment = _analysis_pitch_transposition(score, events)
    events, harmonic_alignment = _align_scaled_events_to_score(score, events, timing)
    boundaries = [
        index
        for index in range(1, len(events))
        if _analysis_state(events[index]) != _analysis_state(events[index - 1])
    ]
    transitions = []
    for ordinal, start in enumerate(boundaries, start=1):
        end = next((index for index in boundaries if index > start), len(events))
        transitions.append(
            {
                "ordinal": ordinal,
                "offset": events[start]["offset"],
                "prior_state": (
                    f"{events[start - 1]['conventional_tonic']} {events[start - 1]['mode']}"
                ),
                "candidate_state": (
                    f"{events[start]['conventional_tonic']} {events[start]['mode']}"
                ),
                "region_duration": sum(
                    (event["duration"] for event in events[start:end]), Fraction(0)
                ),
            }
        )
    alignment = {
        "scale": _fraction_text(timing["scale"]),
        "raw_duration": _fraction_text(timing["raw_duration"]),
        "transformed_duration": _fraction_text(timing["transformed_duration"]),
        "harmonic_alignment_applied": harmonic_alignment is not None,
        "pitch_alignment": pitch_alignment,
        "source_resolution": source_resolution,
    }
    return score, transitions, alignment


def _root_estimate(pitch_names: list[str]) -> dict[str, Any]:
    from music21 import chord

    if not pitch_names:
        return {
            "status": "unknown",
            "reason": "no_sounding_pitches",
            "distinct_pitch_class_count": 0,
            "estimated_root": None,
            "estimated_root_pitch_class": None,
            "common_name": None,
        }
    sonority = chord.Chord(pitch_names)
    distinct = len({int(pitch.pitchClass) for pitch in sonority.pitches})
    complete_tertian = distinct >= 3 and (sonority.isTriad() or sonority.isSeventh())
    root = sonority.root()
    return {
        "status": "reliable" if complete_tertian else "unknown",
        "reason": "complete_tertian_sonority" if complete_tertian else "incomplete_or_nontertian_sonority",
        "distinct_pitch_class_count": distinct,
        "estimated_root": root.name,
        "estimated_root_pitch_class": int(root.pitchClass),
        "common_name": sonority.commonName,
    }


def extract_score_evidence(
    score: Any,
    *,
    boundary: Fraction,
    region_duration: Fraction,
    before: Fraction = Fraction(8),
    after: Fraction = Fraction(24),
) -> dict[str, Any]:
    """Extract source-answer-free SATB notes and sonorities around a boundary."""
    boundary = _fraction(boundary)
    region_end = boundary + _fraction(region_duration)
    window_start = max(Fraction(0), boundary - _fraction(before))
    window_end = boundary + _fraction(after)
    quantum = Fraction(1, 10080)
    part_rows = []
    onset_offsets: set[Fraction] = set()
    for index, part in enumerate(score.parts):
        role = VOICE_ROLES[index] if index < len(VOICE_ROLES) else f"part-{index + 1}"
        events = []
        for event in part.flatten().notesAndRests:
            start = _fraction(event.offset)
            duration = _fraction(event.duration.quarterLength)
            end = start + duration
            if start >= window_end or end <= window_start:
                continue
            if not event.isRest:
                onset_offsets.add(start)
            events.append(
                {
                    "relative_offset": _fraction_text(start - boundary),
                    "duration_quarter_notes": _fraction_text(duration),
                    "pitches": _event_pitches(event),
                    "rest": bool(event.isRest),
                    "tie": getattr(getattr(event, "tie", None), "type", None),
                }
            )
        part_rows.append({"role": role, "events": events})

    sonorities = []
    for onset in sorted(offset for offset in onset_offsets if window_start <= offset < window_end):
        sounding = _sounding_by_role(score, onset)
        sonorities.append(
            {
                "relative_offset": _fraction_text(onset - boundary),
                "sounding": sounding,
                "root_estimate": _root_estimate(_combined_pitches(sounding)),
            }
        )
    return {
        "window_before_quarter_notes": _fraction_text(boundary - window_start),
        "window_after_quarter_notes": _fraction_text(window_end - boundary),
        "sounding_immediately_before": _sounding_by_role(score, max(Fraction(0), boundary - quantum)),
        "sounding_at_boundary": _sounding_by_role(score, boundary),
        "sounding_immediately_before_region_end": _sounding_by_role(
            score, max(boundary, region_end - quantum)
        ),
        "boundary_root_estimate": _root_estimate(
            _combined_pitches(_sounding_by_role(score, boundary))
        ),
        "sonorities": sonorities,
        "parts": part_rows,
    }


def score_surface_outcome(candidate: dict[str, Any], evidence: dict[str, Any]) -> dict[str, Any]:
    """Apply the Rock-derived onset-root rule without using RomanText figures."""
    from music21 import key

    prior_name, prior_mode = candidate["prior_state"].rsplit(" ", 1)
    candidate_name, candidate_mode = candidate["candidate_state"].rsplit(" ", 1)
    prior_tonic = int(key.Key(prior_name, prior_mode).tonic.pitchClass)
    candidate_tonic = int(key.Key(candidate_name, candidate_mode).tonic.pitchClass)
    estimate = evidence["boundary_root_estimate"]
    if prior_tonic == candidate_tonic:
        outcome = "tonicization"
        reason = "mode_only_transition_not_decidable_by_root"
        status = "unknown"
    elif estimate["status"] != "reliable":
        outcome = "tonicization"
        reason = estimate["reason"]
        status = "unknown"
    elif estimate["estimated_root_pitch_class"] == candidate_tonic:
        outcome = "modulation"
        reason = "reliable_onset_root_matches_candidate_tonic"
        status = "decided"
    else:
        outcome = "tonicization"
        reason = "reliable_onset_root_does_not_match_candidate_tonic"
        status = "decided"
    return {
        "outcome": outcome,
        "operational_state_change": outcome == "modulation",
        "decision_status": status,
        "reason": reason,
        "prior_tonic_pitch_class": prior_tonic,
        "candidate_tonic_pitch_class": candidate_tonic,
        "root_estimate": estimate,
    }


def _operational_ai(decision: dict[str, Any]) -> str:
    return "modulation" if decision["outcome"] == "modulation" else "tonicization"


def replay_state_timeline(
    candidates: Iterable[dict[str, Any]], outcomes: dict[str, str]
) -> dict[str, Any]:
    """Replay candidate judgments against the governing state, by work."""
    by_work: dict[str, list[dict[str, Any]]] = {}
    for item in candidates:
        by_work.setdefault(item["work_id"], []).append(item)
    emitted = []
    for work_id, rows in sorted(by_work.items()):
        rows.sort(key=lambda item: item["candidate_id"])
        governing = rows[0]["prior_state"]
        for item in rows:
            outcome = outcomes[item["candidate_id"]]
            changed = outcome == "modulation" and item["candidate_state"] != governing
            if changed:
                governing = item["candidate_state"]
            emitted.append(
                {
                    "candidate_id": item["candidate_id"],
                    "work_id": work_id,
                    "outcome": outcome,
                    "emitted_state_change": changed,
                    "governing_state_after": governing,
                }
            )
    return {
        "candidate_count": len(emitted),
        "emitted_state_change_count": sum(item["emitted_state_change"] for item in emitted),
        "candidates": emitted,
    }


def compare_decisions(
    candidates: list[dict[str, Any]], decisions: list[dict[str, Any]]
) -> dict[str, Any]:
    """Compare prior AI with the annotation-derived I/i proxy."""
    by_id = {item["candidate_id"]: item for item in decisions}
    if set(by_id) != {item["candidate_id"] for item in candidates}:
        raise ValueError("candidate and decision identifiers do not match")
    counts: Counter[str] = Counter()
    rows = []
    unresolved = 0
    for candidate in sorted(candidates, key=lambda item: item["candidate_id"]):
        decision = by_id[candidate["candidate_id"]]
        ai = _operational_ai(decision)
        proxy = "modulation" if candidate["boundary_on_tonic"] else "tonicization"
        unresolved += decision["outcome"] in UNRESOLVED
        counts[f"ai_{ai}__rock_{proxy}"] += 1
        rows.append(
            {
                "candidate_id": candidate["candidate_id"],
                "ai_outcome": ai,
                "annotation_proxy_outcome": proxy,
                "agreement": ai == proxy,
            }
        )
    keys = (
        "ai_modulation__rock_modulation",
        "ai_modulation__rock_tonicization",
        "ai_tonicization__rock_modulation",
        "ai_tonicization__rock_tonicization",
    )
    agreements = sum(item["agreement"] for item in rows)
    return {
        "method_warning": "The I/i proxy is inherited from RomanText and is not independent score evidence.",
        "agreement_count": agreements,
        "disagreement_count": len(rows) - agreements,
        "unresolved_defaulted_to_tonicization_count": unresolved,
        "comparison_counts": {key: counts[key] for key in keys},
        "candidates": rows,
    }


def build_blind_case(
    candidate: dict[str, Any], evidence: dict[str, Any], *, case_number: int
) -> dict[str, Any]:
    """Create a packet that withholds identities and inherited analytical answers."""
    blind_evidence = {
        key: value
        for key, value in evidence.items()
        if key not in {"boundary_root_estimate", "sounding_immediately_before_region_end"}
    }
    blind_evidence["sonorities"] = [
        {key: value for key, value in sonority.items() if key != "root_estimate"}
        for sonority in evidence.get("sonorities", ())
    ]
    return {
        "case_id": f"SATB-MT-{case_number:03d}",
        "prior_tonal_hypothesis": candidate["prior_state"],
        "candidate_tonal_hypothesis": candidate["candidate_state"],
        "score_evidence": blind_evidence,
        "required_response": {
            "outcome": "modulation | tonicization | ambiguous | insufficient-evidence",
            "modulation_reading": ["specific score evidence, or [] when no plausible modulation reading exists"],
            "tonicization_reading": ["specific score evidence, or [] when no plausible tonicization reading exists"],
            "critic_evidence": ["why the selected reading wins, or why neither wins"],
            "reason_codes": ["one or more concise codes"],
            "confidence": "0.0–1.0",
        },
        "rival_reading_rule": (
            "Test the strongest plausible rival; do not invent one. Both readings are required only for "
            "ambiguous or insufficient-evidence outcomes."
        ),
    }
