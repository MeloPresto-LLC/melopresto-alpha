# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Shared symmetric-stack evidence helpers for the converter and the census.

A symmetric sounding set admits several rotations, and each rotation is a
different spelled chord, so the interval-pattern application base is evidence
in its own right and must never be derived from the analytical root. These
helpers recognize the two symmetric families, find the written base of one
exact contiguous lattice stack, and recover each member's unique spelling from
a score span. `tools/tims_to_melo/symmetric_stack_analysis.py` and
`tools/tims_to_melo/score_spelling_repair.py` both build on them.
"""

from __future__ import annotations

from fractions import Fraction
from typing import Any, Iterable, Mapping, Sequence

FAMILY_STEP = {"M3²": 4, "m3³": -3}
FAMILY_SIZE = {"M3²": 3, "m3³": 4}


def integer_sequence(value: object) -> tuple[int, ...]:
    return tuple(
        int(part.strip())
        for part in str(value or "").split(",")
        if part.strip()
    )


def fraction(value: object) -> Fraction:
    return Fraction(str(value or "0"))


def symmetric_family(member_ngens: Sequence[int]) -> str | None:
    """Return the exact symmetric pitch-class family, if any."""
    members = tuple(dict.fromkeys(int(value) for value in member_ngens))
    residues = {value % 12 for value in members}
    if len(members) == 3 and len(residues) == 3:
        first = next(iter(residues))
        if {(value - first) % 12 for value in residues} == {0, 4, 8}:
            return "M3²"
    if len(members) == 4 and len(residues) == 4:
        first = next(iter(residues))
        if {(value - first) % 12 for value in residues} == {0, 3, 6, 9}:
            return "m3³"
    return None


def contiguous_stack_base(
    member_ngens: Sequence[int], family: str
) -> int | None:
    """Return the written base of one exact contiguous lattice stack.

    The base is the note the signed generator steps start from. The `m3` step
    moves three positions left, so a contiguous `m3³` stack is based at its
    right endpoint; the `M3` step moves four positions right, so a contiguous
    `M3²` stack is based at its left endpoint.
    """
    members = set(int(value) for value in member_ngens)
    if len(members) != FAMILY_SIZE[family]:
        return None
    step = FAMILY_STEP[family]
    for candidate in sorted(members):
        generated = {
            candidate + index * step for index in range(FAMILY_SIZE[family])
        }
        if generated == members:
            return candidate
    return None


def overlapping_notes(
    row: Mapping[str, str], score_notes: Iterable[Mapping[str, str]]
) -> list[Mapping[str, str]]:
    start = fraction(row.get("quarterbeats"))
    end = start + fraction(row.get("duration_qb"))
    return [
        note
        for note in score_notes
        if min(
            end,
            fraction(note.get("quarterbeats"))
            + fraction(note.get("duration_qb")),
        )
        > max(start, fraction(note.get("quarterbeats")))
    ]


def score_spelled_members(
    row: Mapping[str, str],
    score_notes: Sequence[Mapping[str, str]],
    *,
    interpretation: Any,
) -> tuple[tuple[int, ...] | None, str, int | None]:
    """Recover each analytical member's unique spelling from the score span."""
    from tools.chord_normalizer import tables

    mode_tonic = tables.class_ngen(tables.mode_tonic(interpretation.mode))
    frame_offset = interpretation.source_local_tonic_ngen - mode_tonic
    overlapping = overlapping_notes(row, score_notes)
    if not overlapping:
        return None, "no_overlapping_score_notes", None
    observed = {
        int(str(note["tpc"])) - frame_offset
        for note in overlapping
        if str(note.get("tpc", ""))
    }
    mapped: list[int] = []
    for pitch_class in {
        value % 12 for value in interpretation.native_input["notes_ngen"]
    }:
        candidates = {value for value in observed if value % 12 == pitch_class}
        if not candidates:
            return None, "one_or_more_members_absent_from_score_span", None
        if len(candidates) > 1:
            return None, "enharmonic_spelling_ambiguous_in_score_span", None
        mapped.append(next(iter(candidates)))
    start = fraction(row.get("quarterbeats"))
    sounding_at_start = [
        note
        for note in overlapping
        if fraction(note.get("quarterbeats")) <= start
        < fraction(note.get("quarterbeats"))
        + fraction(note.get("duration_qb"))
    ]
    score_bass = None
    if sounding_at_start:
        bass_note = min(sounding_at_start, key=lambda note: int(str(note["midi"])))
        score_bass = int(str(bass_note["tpc"])) - frame_offset
    return tuple(sorted(mapped)), "complete_unique_score_spelling", score_bass
