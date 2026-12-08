# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build an exact-surface row when the digital score proves an enharmonic spelling."""

from __future__ import annotations

from fractions import Fraction
from typing import Any, Iterable, Mapping

from tools.chord_normalizer import tables
from tools.chord_normalizer.construct import fold_to_scope
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.symmetric_evidence import (
    contiguous_stack_base,
    score_spelled_members,
    symmetric_family,
)


#: Which authority established a symmetric row's exact surface.
SPAN_ESTABLISHED = "score_span"
ADJUDICATION_ESTABLISHED = "adjudicated_score_surface"

#: The statuses under which a symmetric row's surface counts as established.
ESTABLISHED_SYMMETRIC_SURFACE_STATUSES = frozenset(
    {
        "score_established_symmetric_surface",
        "adjudicated_established_symmetric_surface",
    }
)


def membership_is_adjudicated(row: Mapping[str, str]) -> bool:
    """Whether an adopted score-surface adjudication supplied this membership.

    `adjudicated_surface_row` stamps the row with this marker when it replaces
    the label's machine expansion with the members an owner-adopted
    `score_surface` record states.
    """
    return str(row.get("_melo_membership_evidence") or "").startswith(
        "adjudicated_score_surface"
    )


def _fraction(value: object) -> Fraction:
    return Fraction(str(value or "0"))


def _integer_values(value: object) -> list[int]:
    return [
        int(part.strip())
        for part in str(value or "").split(",")
        if part.strip()
    ]


def _overlapping_notes(
    row: Mapping[str, str], score_notes: Iterable[Mapping[str, str]]
) -> list[Mapping[str, str]]:
    start = _fraction(row.get("quarterbeats"))
    end = start + _fraction(row.get("duration_qb"))
    return [
        note
        for note in score_notes
        if min(
            end,
            _fraction(note.get("quarterbeats"))
            + _fraction(note.get("duration_qb")),
        )
        > max(start, _fraction(note.get("quarterbeats")))
    ]


def score_confirmed_field_spelling_row(
    row: Mapping[str, str],
    score_notes: Iterable[Mapping[str, str]],
    *,
    interpretation: Any | None = None,
) -> tuple[dict[str, str], str]:
    """Return a score-spelled exact-surface row only under complete evidence."""
    original = dict(row)
    interpretation = interpretation or interpret_harmony_row(original)
    if interpretation.normalizer_result.get("detail") != (
        "legacy-source-field-crossing-changes-lattice-intervals"
    ):
        return original, "not_a_source_field_crossing"
    mode_tonic = tables.class_ngen(tables.mode_tonic(interpretation.mode))
    members = set(interpretation.native_input["notes_ngen"])
    root = interpretation.native_input["analytical_root_ngen"]
    bass = interpretation.native_input["bass_ngen"]
    positions = set(members)
    positions.update(value for value in (root, bass) if value is not None)
    remote = {position for position in positions if not tables.in_scope(position)}
    folded = {position: fold_to_scope(position).ngen for position in remote}
    overlapping = _overlapping_notes(original, score_notes)
    frame_offset = interpretation.source_local_tonic_ngen - mode_tonic
    observed = {
        int(str(note["tpc"])) - frame_offset
        for note in overlapping
        if str(note.get("tpc", ""))
    }
    if remote.intersection(observed):
        return original, "published_remote_spelling_retained"
    if not set(folded.values()).issubset(observed):
        return original, "folded_spelling_not_established_by_score"
    if root in remote and root not in members:
        return original, "silent_analytical_root_not_score_repairable"
    sounding_positions = set(members)
    if bass is not None:
        sounding_positions.add(bass)
    spelling_map: dict[int, int] = {}
    for position in sounding_positions:
        candidates = {
            score_position
            for score_position in observed
            if (score_position - position) % 12 == 0
        }
        if not candidates:
            return original, "complete_score_spelling_not_established_by_score"
        if len(candidates) > 1:
            return original, "score_spelling_ambiguous_within_span"
        spelling_map[position] = next(iter(candidates))
    if bass is not None:
        start = _fraction(original.get("quarterbeats"))
        sounding_at_start = [
            note
            for note in overlapping
            if _fraction(note.get("quarterbeats")) <= start
            < _fraction(note.get("quarterbeats"))
            + _fraction(note.get("duration_qb"))
        ]
        bass_pool = sounding_at_start or overlapping
        if not bass_pool:
            return original, "score_bass_unavailable"
        score_bass = min(bass_pool, key=lambda note: int(str(note["midi"])))
        score_bass_native = int(str(score_bass["tpc"])) - frame_offset
        if score_bass_native != spelling_map[bass]:
            return original, "score_bass_disagrees_with_respelled_published_bass"

    def corrected_relative(value: int) -> int:
        native = value + mode_tonic
        return spelling_map.get(native, native) - mode_tonic

    published_members = str(original.get("chord_tones") or "")
    corrected_members = sorted(
        {corrected_relative(value) for value in _integer_values(published_members)}
    )
    original["_melo_published_added_tones"] = str(original.get("added_tones") or "")
    original["added_tones"] = ",".join(str(corrected_relative(value)) for value in
                                      _integer_values(original["_melo_published_added_tones"]))
    original["chord_tones"] = ",".join(str(value) for value in corrected_members)
    original["_melo_published_chord_tones"] = published_members
    original["_melo_membership_evidence"] = "score_span_spelling"
    root_text = str(original.get("root") or "")
    if root_text and root is not None and spelling_map.get(root, root) != root:
        original["_melo_published_root"] = root_text
        original["root"] = str(corrected_relative(int(root_text)))
        original["_melo_analytical_root_evidence"] = "score_span_spelling"
    bass_text = str(original.get("bass_note") or "")
    if bass_text and bass is not None and spelling_map.get(bass, bass) != bass:
        original["_melo_published_bass_note"] = bass_text
        original["bass_note"] = str(corrected_relative(int(bass_text)))
        original["_melo_bass_evidence"] = "score_span_spelling"
    original["_melo_structure_warning"] = (
        "published analytical expansion uses a remote enharmonic spelling; exact surface follows the digital score"
    )
    return original, "score_confirmed_field_spelling_repair"


def score_established_symmetric_row(
    row: Mapping[str, str],
    score_notes: Iterable[Mapping[str, str]],
    *,
    interpretation: Any | None = None,
) -> tuple[dict[str, str], str]:
    """Establish a symmetric row's exact surface and stack base from the score.

    A symmetric sounding set is exactly where generating the stack from the
    analytical root silently rotates the spelling, so the published expansion
    is checked against the score span. On complete unique score evidence the
    member spellings and the contiguous stack base follow the score, while the
    published analytical root is preserved verbatim — the `@` operator carries
    both facts downstream. A uniform twelve-position displacement between the
    published expansion and the score is an upstream disagreement between the
    harmony analysis and the digital score; it is marked and left unresolved,
    never silently decided either way.

    Where the annotated span alone cannot re-establish every member, but the
    row's membership has already been replaced by an adopted score-surface
    adjudication, the adopted members ARE the score-established surface: that
    adjudication is an owner decision built member by member from the corpus
    note table under the rebuild rule, which admits a member sounding within
    one quarterbeat beside the span (owner decision 2a of 2026-08-05).
    Demanding that the span re-derive it is a second gate the adjudication has
    already passed, and refusing there leaves a chord unnamed for want of
    evidence the project already holds. Only the contiguous stack base still
    has to be read off those members, and the status returned says which of
    the two authorities established the surface.
    """
    original = dict(row)
    published = [
        int(part.strip())
        for part in str(original.get("chord_tones") or "").split(",")
        if part.strip()
    ]
    if not published or symmetric_family(published) is None:
        return original, "not_a_symmetric_family"
    score_notes = list(score_notes)
    if not score_notes:
        return original, "score_notes_unavailable"
    interpretation = interpretation or interpret_harmony_row(original)
    mode_tonic = tables.class_ngen(tables.mode_tonic(interpretation.mode))
    members_native = sorted(set(interpretation.native_input["notes_ngen"]))
    score_members, score_status, score_bass = score_spelled_members(
        original, score_notes, interpretation=interpretation
    )
    established_by = SPAN_ESTABLISHED
    if score_members is None:
        if not membership_is_adjudicated(original):
            return original, score_status
        score_members = list(members_native)
        score_bass = None
        established_by = ADJUDICATION_ESTABLISHED
    for displacement in (-12, 12):
        if {value + displacement for value in members_native} == set(score_members):
            original["_melo_uniform_displacement_conflict"] = str(abs(displacement))
            return original, "uniform_displacement_conflict"
    family = symmetric_family(score_members)
    if family is None:  # pragma: no cover - pitch classes survive respelling
        return original, "score_spelling_not_in_a_symmetric_family"
    base_native = contiguous_stack_base(score_members, family)
    if base_native is None:
        return original, "score_spelling_has_no_contiguous_stack_base"

    spelling_map: dict[int, int] = {}
    for position in members_native:
        candidates = {
            value for value in score_members if (value - position) % 12 == 0
        }
        if len(candidates) != 1:  # pragma: no cover - uniqueness held above
            return original, "score_spelling_ambiguous_within_span"
        spelling_map[position] = next(iter(candidates))

    bass_offset = str(original.get("bass_note") or "")
    if bass_offset:
        bass_native = interpretation.native_input["bass_ngen"]
        if bass_native is not None:
            respelled_bass = spelling_map.get(bass_native, bass_native)
            if score_bass is not None and respelled_bass != score_bass:
                # The member spellings are established either way; which note
                # is lowest is the analyst's judgment against a lowest-note
                # heuristic, so the disagreement is preserved as evidence
                # rather than vetoing the surface repair.
                original["_melo_score_bass_disagreement"] = str(
                    score_bass - mode_tonic
                )
            if respelled_bass != bass_native:
                original["_melo_published_bass_note"] = bass_offset
                original["bass_note"] = str(respelled_bass - mode_tonic)
                original["_melo_bass_evidence"] = "score_span_spelling"

    corrected_relative = sorted(value - mode_tonic for value in score_members)
    published_text = str(row.get("chord_tones") or "")
    corrected_text = ",".join(str(value) for value in corrected_relative)
    if corrected_text != published_text:
        original["_melo_published_chord_tones"] = published_text
    original["_melo_published_added_tones"] = str(original.get("added_tones") or "")
    original["added_tones"] = ""
    original["chord_tones"] = corrected_text
    if established_by == SPAN_ESTABLISHED:
        original["_melo_membership_evidence"] = "score_span_spelling"
        original["_melo_application_base_evidence"] = "score_span_contiguous_stack"
        status = "score_established_symmetric_surface"
    else:
        original["_melo_application_base_evidence"] = (
            "adjudicated_score_surface_contiguous_stack"
        )
        status = "adjudicated_established_symmetric_surface"
    original["_melo_application_base"] = str(base_native - mode_tonic)
    return original, status
