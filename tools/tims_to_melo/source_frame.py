# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Interpret TiMS tonal frames without introducing a MeloPresto key."""

from __future__ import annotations

from dataclasses import asdict, dataclass
import re
from typing import Any, Optional

from tools.chord_normalizer import tables
from tools.chord_normalizer.adapter import TiMSChordInput, to_melo_chord_input
from tools.chord_normalizer.construct import fold_to_scope
from tools.chord_normalizer.normalize import normalize


_LETTER_NGEN = {"C": 0, "G": 1, "D": 2, "A": 3, "E": 4, "B": 5, "F": -1}
_MODE_SUFFIXES = {
    "ionian": "Do-mode",
    "dorian": "Re-mode",
    "phrygian": "Mi-mode",
    "lydian": "Fa-mode",
    "mixolydian": "So-mode",
    "aeolian": "La-mode",
    "locrian": "Ti-mode",
}
_ROMAN_DEGREES = {"I": 1, "II": 2, "III": 3, "IV": 4, "V": 5, "VI": 6, "VII": 7}
_PITCH_RE = re.compile(r"^([A-Ga-g])([#b]*)(?:\.([A-Za-z]+))?$")
_ROMAN_RE = re.compile(r"^([#b]*)([ivIV]+)$")


@dataclass(frozen=True)
class TranspositionProof:
    """Evidence that direct and mechanically transposed routes agree."""

    transposition_ngen: int
    direct_input: dict[str, Any]
    via_c_input: dict[str, Any]
    direct_result: dict[str, Any]
    via_c_result: dict[str, Any]
    equivalent: bool


def pitch_spelling_ngen(spelling: str) -> int:
    """Return a TiMS pitch spelling's stack-of-fifths position."""
    match = _PITCH_RE.fullmatch(spelling)
    if match is None:
        raise ValueError(f"unsupported TiMS tonic spelling {spelling!r}")
    letter, accidentals, _ = match.groups()
    return _LETTER_NGEN[letter.upper()] + 7 * (
        accidentals.count("#") - accidentals.count("b")
    )


def interpret_global_key(claim: str) -> tuple[int, str]:
    """Extract source tonic evidence and a MeloPresto mode from a TiMS key claim."""
    match = _PITCH_RE.fullmatch(claim)
    if match is None:
        raise ValueError(f"unsupported TiMS key claim {claim!r}")
    letter, accidentals, suffix = match.groups()
    tonic = pitch_spelling_ngen(letter + accidentals)
    if suffix is not None:
        try:
            mode = _MODE_SUFFIXES[suffix.lower()]
        except KeyError as exc:
            raise ValueError(f"unsupported TiMS mode suffix {suffix!r}") from exc
    else:
        mode = "Do-mode" if letter.isupper() else "La-mode"
    return tonic, mode


def _roman_target(tonic_ngen: int, mode: str, token: str) -> tuple[int, str]:
    match = _ROMAN_RE.fullmatch(token)
    if match is None:
        raise ValueError(f"unsupported TiMS local-key token {token!r}")
    accidental_text, numeral = match.groups()
    try:
        degree = _ROMAN_DEGREES[numeral.upper()]
    except KeyError as exc:
        raise ValueError(f"unsupported Roman numeral {numeral!r}") from exc
    tonic_syllable = tables.mode_tonic(mode)
    degree_syllable = tables.degree_syllable(tonic_syllable, degree)
    offset = tables.class_ngen(degree_syllable) - tables.class_ngen(tonic_syllable)
    offset += 7 * (accidental_text.count("#") - accidental_text.count("b"))
    target_mode = "Do-mode" if numeral.isupper() else "La-mode"
    return tonic_ngen + offset, target_mode


def interpret_local_key(
    global_tonic_ngen: int, global_mode: str, local_claim: str
) -> tuple[int, str]:
    """Evaluate a possibly applied TiMS local-key claim right to left."""
    tonic_ngen = global_tonic_ngen
    mode = global_mode
    for token in reversed(local_claim.split("/")):
        tonic_ngen, mode = _roman_target(tonic_ngen, mode, token)
    return tonic_ngen, mode


def _shift_optional(value: int | None, shift: int) -> int | None:
    return None if value is None else value + shift


def _result_dict(value: Any) -> dict[str, Any]:
    return asdict(value)


def _source_field_crossing_result(record: Any) -> Optional[dict[str, Any]]:
    """Refuse an independent fold that would alter source lattice intervals."""
    positions = list(record.notes_ngen)
    positions.extend(
        value
        for value in (
            record.bass_ngen,
            record.analytical_root_ngen,
            record.application_base_ngen,
        )
        if value is not None
    )
    fold_deltas = {
        fold_to_scope(position).ngen - position for position in set(positions)
    }
    if len(fold_deltas) <= 1:
        return None
    return {
        "kind": "Unparseable",
        "detail": "legacy-source-field-crossing-changes-lattice-intervals",
        "folds": sum(fold_to_scope(position).folds for position in set(positions)),
    }


def normalize_direct_and_via_c(source: TiMSChordInput) -> TranspositionProof:
    """Normalize directly and after moving the source tonic to TiMS C."""
    direct_input = to_melo_chord_input(source)
    shift = -source.tonic_ngen
    transposed = TiMSChordInput(
        notes_ngen=tuple(note + shift for note in source.notes_ngen),
        tonic_ngen=0,
        mode=source.mode,
        bass_ngen=_shift_optional(source.bass_ngen, shift),
        analytical_root_ngen=_shift_optional(source.analytical_root_ngen, shift),
        analytical_root_sounded=source.analytical_root_sounded,
        application_base_ngen=_shift_optional(source.application_base_ngen, shift),
        function=source.function,
        out_of_scope_reason=source.out_of_scope_reason,
        next_application_base_ngen=_shift_optional(source.next_application_base_ngen, shift),
        next_bass_ngen=_shift_optional(source.next_bass_ngen, shift),
    )
    via_c_input = to_melo_chord_input(transposed)
    direct_refusal = _source_field_crossing_result(direct_input)
    via_c_refusal = _source_field_crossing_result(via_c_input)
    direct_result = direct_refusal or _result_dict(normalize(direct_input))
    via_c_result = via_c_refusal or _result_dict(normalize(via_c_input))
    direct_input_dict = asdict(direct_input)
    via_c_input_dict = asdict(via_c_input)
    return TranspositionProof(
        transposition_ngen=shift,
        direct_input=direct_input_dict,
        via_c_input=via_c_input_dict,
        direct_result=direct_result,
        via_c_result=via_c_result,
        equivalent=(
            direct_input_dict == via_c_input_dict
            and direct_result == via_c_result
        ),
    )
