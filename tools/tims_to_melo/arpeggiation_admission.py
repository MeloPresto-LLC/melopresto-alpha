# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The arpeggiation admission.

An arpeggio states a harmony across time rather than at an instant. Requiring
every member of a labelled chord to sound inside the annotator's span therefore
mistakes the notation for the music: the annotator marks where the harmony
begins, while the composer spells it out one note at a time.

Where a chord's labelled span lies inside a single continuous arpeggiation
figure, a member sounding anywhere within that figure counts as sounding, with
its own staff spelling. An arpeggiation figure is one unbroken run of single
notes in the same voice: every onset in it carries exactly one note, and no
silence separates one note from the next. A rest or a chordal attack ends the
run, which is what keeps this from becoming a general licence to reach
arbitrarily far -- a member on the far side of either is not admitted.

Like the alignment admission of owner decision 2a of 2026-08-05, whose shape
this rule follows deliberately, it admits and respells only. It never
substitutes a different pitch class, it refuses ambiguous spellings and absent
pitch classes, and it abstains when no member needs it. Names produced under it
are marked admitted by arpeggiation at medium confidence.
"""

from __future__ import annotations

from collections import defaultdict
from fractions import Fraction
from typing import Any, Mapping, Sequence

from tools.tims_to_melo.dcml import declared_tones
from tools.chord_normalizer import tables
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.symmetric_evidence import fraction

#: How far the staff had to be searched before every member was established.
#: The first three are ranked tiers; the last says the surface is not on the
#: staff at all. They share their two weaker names with `surface_check` so that
#: one vocabulary describes staff evidence everywhere in this corpus.
EVERY_MEMBER_IN_SPAN = "every_member_in_span"
SURVIVES_UNDER_ALIGNMENT_ADMISSION = "survives_under_alignment_admission"
ADMITTED_BY_ARPEGGIATION = "admitted_by_arpeggiation"
NOT_ESTABLISHED = "not_established"

#: Why the rule declined to act, in the vocabulary the alignment rule uses.
NO_CHORD_TONES = "no_chord_tones"
UNINTERPRETABLE = "uninterpretable"
NO_ARPEGGIATION_FIGURE = "no_arpeggiation_figure"
NO_MEMBER_ADMITTED = "no_member_admitted_by_arpeggiation"
AMBIGUOUS_STAFF_SPELLING = "ambiguous_staff_spelling"
MEMBER_PITCH_CLASS_ABSENT = "member_pitch_class_absent"
DUPLICATE_AFTER_RESPELLING = "duplicate_after_respelling"


def _voice_key(note: Mapping[str, Any]) -> tuple[str, str]:
    return str(note.get("staff", "") or ""), str(note.get("voice", "") or "")


def arpeggiation_figures(
    score_notes: Sequence[Mapping[str, Any]],
) -> list[tuple[Fraction, Fraction, list[Mapping[str, Any]]]]:
    """Every maximal single-note, gapless run, as (start, end, its notes).

    A run is grown per voice over onsets in time order. An onset carrying more
    than one note is a chordal attack: it belongs to no run and ends the run
    before it. A gap between one note's end and the next note's onset is a
    rest, and likewise ends the run.
    """
    figures: list[tuple[Fraction, Fraction, list[Mapping[str, Any]]]] = []
    by_voice: dict[tuple[str, str], list[Mapping[str, Any]]] = defaultdict(list)
    for note in score_notes:
        if not str(note.get("tpc", "") or ""):
            continue
        by_voice[_voice_key(note)].append(note)
    for notes in by_voice.values():
        at_onset: dict[Fraction, list[Mapping[str, Any]]] = defaultdict(list)
        for note in notes:
            at_onset[fraction(note.get("quarterbeats"))].append(note)
        run: list[Mapping[str, Any]] = []
        run_end: Fraction | None = None
        for onset in sorted(at_onset):
            sounding = at_onset[onset]
            if len(sounding) != 1:
                # A chordal attack. Close any open run and skip this onset.
                if run:
                    figures.append((fraction(run[0].get("quarterbeats")), run_end, run))
                run, run_end = [], None
                continue
            note = sounding[0]
            end = onset + fraction(note.get("duration_qb"))
            if run and run_end is not None and run_end < onset:
                # A rest. Close the run and start a new one at this note.
                figures.append((fraction(run[0].get("quarterbeats")), run_end, run))
                run, run_end = [], None
            run.append(note)
            run_end = end if run_end is None else max(run_end, end)
        if run and run_end is not None:
            figures.append((fraction(run[0].get("quarterbeats")), run_end, run))
    return figures


def _sounding_sets(
    score_notes: Sequence[Mapping[str, Any]],
    start: Fraction,
    end: Fraction,
    frame_offset: int,
) -> tuple[set[int], set[int]] | None:
    """Native-frame note classes sounding in the span and in its figure.

    Returns None when the span lies inside no arpeggiation figure at all. Where
    several voices arpeggiate across the span at once -- both hands of a piano
    texture, typically -- every figure containing the span contributes, because
    each of them is stating the same harmony across the same stretch of time.
    """
    containing = [
        notes
        for figure_start, figure_end, notes in arpeggiation_figures(score_notes)
        if figure_start <= start and figure_end >= end
    ]
    if not containing:
        return None
    in_span: set[int] = set()
    in_figure: set[int] = set()
    for note in score_notes:
        raw = str(note.get("tpc", "") or "")
        if not raw:
            continue
        onset = fraction(note.get("quarterbeats"))
        offset = onset + fraction(note.get("duration_qb"))
        if min(end, offset) > max(start, onset):
            in_span.add(int(raw) - frame_offset)
    for notes in containing:
        for note in notes:
            in_figure.add(int(str(note["tpc"])) - frame_offset)
    return in_span, in_figure | in_span


def _resolve(
    value: int, in_span: set[int], in_figure: set[int]
) -> tuple[int | None, str]:
    """The one staff spelling of this member, and where it was found."""
    span_candidates = {t for t in in_span if (t - value) % 12 == 0}
    if span_candidates:
        if len(span_candidates) == 1:
            return next(iter(span_candidates)), "in_span"
        return None, AMBIGUOUS_STAFF_SPELLING
    figure_candidates = {t for t in in_figure if (t - value) % 12 == 0}
    if len(figure_candidates) == 1:
        return next(iter(figure_candidates)), "admitted"
    if figure_candidates:
        return None, AMBIGUOUS_STAFF_SPELLING
    return None, MEMBER_PITCH_CLASS_ABSENT


def arpeggiation_admitted_row(
    row: Mapping[str, str], score_notes: Sequence[Mapping[str, Any]]
) -> tuple[dict[str, str] | None, Any]:
    """Return (corrected row, marker) under the arpeggiation rule, or (None, reason)."""
    if not str(row.get("chord_tones", "") or "").strip():
        return None, NO_CHORD_TONES
    try:
        interpretation = interpret_harmony_row(dict(row))
    except Exception:
        return None, UNINTERPRETABLE
    mode_tonic = tables.class_ngen(tables.mode_tonic(interpretation.mode))
    frame_offset = interpretation.source_local_tonic_ngen - mode_tonic
    start = fraction(row.get("quarterbeats"))
    end = start + fraction(row.get("duration_qb"))
    sounding = _sounding_sets(score_notes, start, end, frame_offset)
    if sounding is None:
        return None, NO_ARPEGGIATION_FIGURE
    in_span, in_figure = sounding
    members: list[int] = []
    admitted = 0
    for token in declared_tones(row):
        native = token + mode_tonic
        resolved, status = _resolve(native, in_span, in_figure)
        if resolved is None:
            return None, status
        if status == "admitted":
            admitted += 1
        members.append(resolved)
    if admitted == 0:
        return None, NO_MEMBER_ADMITTED
    if len(set(members)) != len(members):
        return None, DUPLICATE_AFTER_RESPELLING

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
        resolved, _status = _resolve(native, in_span, in_figure)
        if resolved is not None and resolved != native:
            corrected[f"_melo_published_{field}"] = raw
            corrected[field] = str(resolved - mode_tonic)

    resolve_reference("root")
    resolve_reference("bass_note")
    return corrected, {"admitted": admitted}


def surface_warrant(
    row: Mapping[str, str],
    score_notes: Sequence[Mapping[str, Any]],
    shift_ngen: int = 0,
) -> str:
    """How far the staff must be searched to establish this row's membership.

    Answers the evidential question an adopted score-surface record turns on:
    does the score actually sound every member this surface claims, and how far
    from the annotated span did we have to look to find it? The tiers are
    ordered, and the weakest tier any member needs is the answer.

    This is deliberately a question about pitch, not spelling. A member counts
    as sounding where the staff sounds its pitch class with exactly one
    spelling; which spelling the record should then write is a separate
    question that `note_class_counterpart` and `surface_check` already own.

    `shift_ngen` is the frame an adopted score surface states its membership is
    measured in. A shifted surface must be tested where it claims to live, not
    where the declared frame says, or the test reports it false for saying
    exactly what the score says.
    """
    if not str(row.get("chord_tones", "") or "").strip():
        return NOT_ESTABLISHED
    try:
        interpretation = interpret_harmony_row(dict(row))
    except Exception:
        return NOT_ESTABLISHED
    mode_tonic = tables.class_ngen(tables.mode_tonic(interpretation.mode))
    frame_offset = (
        interpretation.source_local_tonic_ngen + int(shift_ngen) - mode_tonic
    )
    start = fraction(row.get("quarterbeats"))
    end = start + fraction(row.get("duration_qb"))

    from tools.tims_to_melo.alignment_repair import NEARBY_QUARTERBEATS

    low, high = start - NEARBY_QUARTERBEATS, end + NEARBY_QUARTERBEATS
    in_span: set[int] = set()
    beside: set[int] = set()
    for note in score_notes:
        raw = str(note.get("tpc", "") or "")
        if not raw:
            continue
        onset = fraction(note.get("quarterbeats"))
        offset = onset + fraction(note.get("duration_qb"))
        native = int(raw) - frame_offset
        if min(end, offset) > max(start, onset):
            in_span.add(native)
        elif min(high, offset) > max(low, onset):
            beside.add(native)
    figure = _sounding_sets(score_notes, start, end, frame_offset)
    in_figure = set() if figure is None else figure[1]
    beside = beside | in_span

    warrant = EVERY_MEMBER_IN_SPAN
    for token in declared_tones(row):
        native = token + mode_tonic
        if any((t - native) % 12 == 0 for t in in_span):
            continue
        if any((t - native) % 12 == 0 for t in beside):
            if warrant == EVERY_MEMBER_IN_SPAN:
                warrant = SURVIVES_UNDER_ALIGNMENT_ADMISSION
            continue
        if any((t - native) % 12 == 0 for t in in_figure):
            warrant = ADMITTED_BY_ARPEGGIATION
            continue
        return NOT_ESTABLISHED
    return warrant
