# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The alignment evidence-rule (owner decision 2a, 2026-08-05).

A chord-member pitch class that sounds only within one quarterbeat of the
annotated span counts as sounding in the span, using its unique staff
spelling. The rule admits and respells only: it never substitutes a
different pitch class (the Medtner semitone-neighbor repair remains
adjudication territory), it refuses ambiguous spellings and absent pitch
classes, and it abstains when every member already sounds strictly in the
span. Names produced under it are marked inferred alignment at medium
confidence, preserving the declared-frame refusal trail.
"""

from __future__ import annotations

from fractions import Fraction
from typing import Any, Mapping, Sequence

from tools.tims_to_melo.dcml import declared_tones
from tools.chord_normalizer import tables
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.symmetric_evidence import fraction

NEARBY_QUARTERBEATS = Fraction(1)


def _sounding_sets(
    score_notes: Sequence[Mapping[str, Any]],
    start: Fraction,
    end: Fraction,
    frame_offset: int,
) -> tuple[set[int], set[int]]:
    """Native-frame note classes sounding in the span and in the widened window."""
    in_span: set[int] = set()
    in_window: set[int] = set()
    lo, hi = start - NEARBY_QUARTERBEATS, end + NEARBY_QUARTERBEATS
    for note in score_notes:
        raw = str(note.get("tpc", "") or "")
        if not raw:
            continue
        onset = fraction(note.get("quarterbeats"))
        offset = onset + fraction(note.get("duration_qb"))
        if min(hi, offset) <= max(lo, onset):
            continue
        native = int(raw) - frame_offset
        in_window.add(native)
        if min(end, offset) > max(start, onset):
            in_span.add(native)
    return in_span, in_window


def _resolve(value: int, in_span: set[int], in_window: set[int]) -> tuple[int | None, str]:
    span_candidates = {t for t in in_span if (t - value) % 12 == 0}
    if span_candidates:
        if len(span_candidates) == 1:
            return next(iter(span_candidates)), "in_span"
        return None, "ambiguous_staff_spelling"
    window_candidates = {t for t in in_window if (t - value) % 12 == 0}
    if len(window_candidates) == 1:
        return next(iter(window_candidates)), "admitted"
    if window_candidates:
        return None, "ambiguous_staff_spelling"
    return None, "member_pitch_class_absent"


def alignment_admitted_row(
    row: Mapping[str, str], score_notes: Sequence[Mapping[str, Any]]
) -> tuple[dict[str, str] | None, Any]:
    """Return (corrected row, marker) under the alignment rule, or (None, reason)."""
    if not str(row.get("chord_tones", "") or "").strip():
        return None, "no_chord_tones"
    try:
        interpretation = interpret_harmony_row(dict(row))
    except Exception:
        return None, "uninterpretable"
    mode_tonic = tables.class_ngen(tables.mode_tonic(interpretation.mode))
    frame_offset = interpretation.source_local_tonic_ngen - mode_tonic
    start = fraction(row.get("quarterbeats"))
    end = start + fraction(row.get("duration_qb"))
    in_span, in_window = _sounding_sets(score_notes, start, end, frame_offset)
    members: list[int] = []
    admitted = 0
    respelled = 0
    for token in declared_tones(row):
        native = token + mode_tonic
        resolved, status = _resolve(native, in_span, in_window)
        if resolved is None:
            return None, status
        if status == "admitted":
            admitted += 1
        if resolved != native:
            respelled += 1
        members.append(resolved)
    if admitted == 0:
        return None, "no_nearby_member"
    if len(set(members)) != len(members):
        return None, "duplicate_after_respelling"

    corrected = dict(row)
    corrected["_melo_published_chord_tones"] = str(row["chord_tones"])
    corrected["_melo_published_added_tones"] = str(row.get("added_tones") or "")
    corrected["added_tones"] = ""
    corrected["chord_tones"] = ",".join(str(v - mode_tonic) for v in members)

    def resolve_reference(field: str) -> None:
        raw = str(row.get(field, "") or "").strip()
        if not raw:
            return
        native = int(raw) + mode_tonic
        resolved, status = _resolve(native, in_span, in_window)
        if resolved is not None and resolved != native:
            corrected[f"_melo_published_{field}"] = raw
            corrected[field] = str(resolved - mode_tonic)

    resolve_reference("root")
    resolve_reference("bass_note")
    return corrected, {"admitted": admitted, "respelled": respelled}
