# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Interpret the simplified HookTheory format released with Sheet Sage.

HookTheory stores twelve-tone pitch classes and analytical chord intervals. It
does not preserve enharmonic spelling and it does not claim to transcribe every
sounding accompaniment note. This adapter therefore keeps both limitations in
its result instead of silently upgrading the annotations to score evidence.
"""

from __future__ import annotations

from dataclasses import dataclass, replace
from typing import Any, Mapping

from tools.chord_normalizer.adapter import TiMSChordInput
from tools.chord_normalizer.normalize import FunctionalStatement
from tools.tims_to_melo.naming_seam import (
    ChordInterpretation,
    Reinterpret,
    KERNEL_STATUSES,
    function_shape,
    interpret_chord,
    mode_relative_numeral,
)


_MODE_BY_INTERVALS = {
    (2, 2, 1, 2, 2, 2): "Do-mode",
    (2, 1, 2, 2, 2, 1): "Re-mode",
    (1, 2, 2, 2, 1, 2): "Mi-mode",
    (2, 2, 2, 1, 2, 2): "Fa-mode",
    (2, 2, 1, 2, 2, 1): "So-mode",
    (2, 1, 2, 2, 1, 2): "La-mode",
    (1, 2, 2, 1, 2, 2): "Ti-mode",
}

MEMBERSHIP_STATUS = "annotator_encoded_harmony_not_performed_surface"
SPELLING_STATUS = "inferred_from_pitch_class"


@dataclass(frozen=True)
class HooktheoryInterpretation:
    """One HookTheory harmony event and its explicitly qualified MeloPresto reading."""

    source: Mapping[str, Any]
    mode: str | None
    interpretation: ChordInterpretation | None
    failure: str | None
    membership_status: str = MEMBERSHIP_STATUS
    spelling_status: str = SPELLING_STATUS
    spelling_alternatives: tuple[tuple[int, tuple[int, ...]], ...] = ()
    reinterpret: Reinterpret | None = None


def mode_from_scale_intervals(intervals: list[int] | tuple[int, ...]) -> str | None:
    """Return the MeloPresto mode encoded by HookTheory's six successive steps."""
    return _MODE_BY_INTERVALS.get(tuple(int(value) for value in intervals))


def spelling_candidates(pitch_class: int) -> tuple[int, ...]:
    """Return every 35-class spelling that realizes one twelve-tone class."""
    pitch_class = int(pitch_class) % 12
    return tuple(
        sorted(
            (ngen for ngen in range(-17, 18) if (7 * ngen) % 12 == pitch_class),
            key=lambda value: (abs(value), value),
        )
    )


def _choose_spelling(pitch_class: int, *, near: int | None = None) -> int:
    candidates = spelling_candidates(pitch_class)
    if not candidates:
        raise ValueError(f"pitch class {pitch_class!r} has no 35-class spelling")
    if near is None:
        return candidates[0]
    return min(candidates, key=lambda value: (abs(value - near), abs(value), value))


def _source_species(intervals: tuple[int, ...]) -> tuple[str | None, str]:
    if intervals[:2] == (4, 3):
        return "major", "I"
    if intervals[:2] == (3, 4):
        return "minor", "i"
    if intervals[:2] == (3, 3):
        return "diminished", "i"
    if intervals[:2] == (4, 4):
        return "augmented", "I"
    return None, "I"


def interpret_harmony(
    harmony: Mapping[str, Any],
    *,
    tonic_pitch_class: int,
    scale_degree_intervals: list[int] | tuple[int, ...],
    next_application_base_ngen: int | None = None,
    next_bass_ngen: int | None = None,
) -> HooktheoryInterpretation:
    """Interpret one analytical chord while preserving source limitations."""
    mode = mode_from_scale_intervals(scale_degree_intervals)
    if mode is None:
        return HooktheoryInterpretation(
            harmony,
            None,
            None,
            "HookTheory scale does not encode one of MeloPresto's seven diatonic modes",
        )
    try:
        root_pc = int(harmony["root_pitch_class"]) % 12
        intervals = tuple(int(value) for value in harmony["root_position_intervals"])
        inversion = int(harmony.get("inversion", 0))
    except (KeyError, TypeError, ValueError) as exc:
        return HooktheoryInterpretation(
            harmony, mode, None, f"malformed HookTheory harmony event: {exc}"
        )
    cumulative = [0]
    for interval in intervals:
        if interval <= 0:
            return HooktheoryInterpretation(
                harmony, mode, None, "root-position intervals must be positive"
            )
        cumulative.append(cumulative[-1] + interval)
    if inversion < 0 or inversion >= len(cumulative):
        return HooktheoryInterpretation(
            harmony, mode, None, f"inversion {inversion} is outside the chord"
        )

    tonic_ngen = _choose_spelling(int(tonic_pitch_class))
    root_ngen = _choose_spelling(root_pc, near=tonic_ngen)
    members = tuple(
        _choose_spelling((root_pc + semitones) % 12, near=root_ngen)
        for semitones in cumulative
    )
    bass_ngen = members[inversion]
    alternatives = tuple(
        sorted(
            {
                (pitch_class, spelling_candidates(pitch_class))
                for pitch_class in {
                    int(tonic_pitch_class) % 12,
                    root_pc,
                    *((root_pc + value) % 12 for value in cumulative),
                }
            }
        )
    )
    source_species, roman_case = _source_species(intervals)
    numeral = mode_relative_numeral(
        root_ngen, tonic_ngen, mode, roman_case
    )
    diminished = source_species == "diminished"
    half_diminished = intervals[:3] == (3, 3, 4)

    def reinterpret(
        *,
        frame_override: tuple[int, str] | None = None,
        shape_root_override: str | None = None,
    ) -> ChordInterpretation:
        frame_tonic, frame_mode = (
            (tonic_ngen, mode) if frame_override is None else frame_override
        )
        if shape_root_override is not None:
            shape_root, borrowed, status = (
                shape_root_override,
                None,
                "reviewed_override",
            )
        elif source_species is None or source_species == "augmented":
            shape_root, borrowed, status = None, None, "source_does_not_establish_shape"
        else:
            shape_root, borrowed, status = function_shape(
                numeral=numeral,
                mode=str(frame_mode),
                source_species=source_species,
                diminished=diminished,
                half_diminished=half_diminished,
            )
        function = (
            None if shape_root is None else FunctionalStatement(shape_root=shape_root)
        )
        interpreted = interpret_chord(
            TiMSChordInput(
                notes_ngen=members,
                tonic_ngen=int(frame_tonic),
                mode=str(frame_mode),
                bass_ngen=bass_ngen,
                analytical_root_ngen=root_ngen,
                analytical_root_sounded=True,
                application_base_ngen=root_ngen,
                function=function,
                next_application_base_ngen=next_application_base_ngen,
                    next_bass_ngen=next_bass_ngen,
            ),
            source_global_key_claim=f"pitch-class:{int(tonic_pitch_class) % 12}",
            source_local_key_claim="HookTheory key event",
            source_function_label="HookTheory analytical harmony",
            source_local_tonic_ngen=int(frame_tonic),
            mode=str(frame_mode),
            shape_root=shape_root,
            borrowed_from_mode=borrowed,
            function_status=status,
            source_function_claimed=False,
        )
        if interpreted.function_status not in {"symmetric_no_shape_root", "contested", *KERNEL_STATUSES}:
            return replace(interpreted, function_status=status)
        return interpreted

    try:
        interpretation = reinterpret()
    except ValueError as exc:
        return HooktheoryInterpretation(
            harmony,
            mode,
            None,
            str(exc),
            spelling_alternatives=alternatives,
        )
    return HooktheoryInterpretation(
        harmony,
        mode,
        interpretation,
        None,
        spelling_alternatives=alternatives,
        reinterpret=reinterpret,
    )
