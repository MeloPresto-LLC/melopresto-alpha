# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Shared interpretation of decoded published Roman-function evidence.

Source readers provide spelling coordinates, numeral, quality and inversion.
Both the Roman-text and harmony-table readers use these same established rules.
"""
from __future__ import annotations
import re
from typing import Mapping, Sequence
from tools.chord_normalizer import tables

_NUMERAL_RE = re.compile(r"^([#b]*)([ivIV]+)$")
_DEGREES = {"I": 1, "II": 2, "III": 3, "IV": 4, "V": 5, "VI": 6, "VII": 7}
_SEVENTH_FIGBASS = {"7", "65", "43", "2"}

#: Reviewed owner shape-root mappings (Jim Plamondon, 2026-08-04), keyed by
#: (accidental, degree, mode, source triad species). These adjudicate the
#: three label families that exhausted the adapter_function_mapping_missing
#: class; evidence, resolution behavior, and the Cadence-of-Change rationale
#: are recorded in research/tims_to_melopresto/reports/adapter-label-mappings.md.
#: Per naming rule 15 these are owner decisions, never guesses: families
#: outside this table remain contested.
_REVIEWED_OWNER_MAPPINGS: dict[tuple[str, int, str, str], tuple[str, str | None]] = {
    # vii: the subtonic minor triad So-Te-Re in La-mode is Phrygian material;
    # shape Re borrowed from Mi-mode, the parallel mode whose one differing
    # note (Te for Ti) makes the triad minor (naming rule 16).
    ("", 7, "La-mode", "minor"): ("Re", "Mi-mode"),
    # #vii: the chromatic minor triad Si-Ti-Ri is the tonic-minor shape one
    # chromatic step below the tonic (i -> #vii -> i planing); no mode borrow.
    ("#", 7, "La-mode", "minor"): ("La", None),
    # II: the major triad on degree 2 is the dominant-of-the-dominant shape;
    # the applied-dominant and Fa-mode-borrow readings converge on So.
    ("", 2, "Do-mode", "major"): ("So", None),
    ("", 2, "La-mode", "major"): ("So", None),
    # bvii: the corpus holds three chords in this family, and at the only one
    # where the family decides a name — Beethoven Op. 59 No. 1 first movement
    # m. 163 — the adopted score surface is the subtonic minor triad So-Te-Re
    # that the reviewed `vii` family names, so the family takes the same shape
    # (owner mapping of 2026-08-07; adapter-label-mappings.md).
    ("b", 7, "La-mode", "minor"): ("Re", "Mi-mode"),
}


def optional_int(value: object) -> int | None:
    if value is None or value == "":
        return None
    if isinstance(value, bool):
        raise ValueError("boolean is not a stack-of-fifths position")
    return int(value)


def integer_sequence(value: object) -> tuple[int, ...]:
    if isinstance(value, str):
        return tuple(int(part.strip()) for part in value.split(",") if part.strip())
    if isinstance(value, Sequence):
        return tuple(int(part) for part in value)
    raise ValueError("chord_tones must be a comma-separated string or sequence")


def _numeral_degree(numeral: str) -> tuple[str, int] | None:
    match = _NUMERAL_RE.fullmatch(numeral)
    if match is None:
        return None
    accidental, token = match.groups()
    degree = _DEGREES.get(token.upper())
    if degree is None:
        return None
    return accidental, degree


def _triad_species(shape_root: str) -> str:
    notes = tables.canonical_stack_ngen(shape_root, 5)
    intervals = tuple((7 * (note - notes[0])) % 12 for note in notes[1:])
    return {
        (4, 7): "major",
        (3, 7): "minor",
        (3, 6): "diminished",
        (4, 8): "augmented",
    }.get(intervals, "other")


def _triad_third_species(shape_root: str) -> str:
    notes = tables.canonical_stack_ngen(shape_root, 3)
    semitones = (7 * (notes[1] - notes[0])) % 12
    return "major" if semitones == 4 else "minor" if semitones == 3 else "other"


def _source_triad_species(row: Mapping[str, object]) -> str | None:
    label = str(row.get("label", ""))
    if str(row.get("special", "")) or "o" in label or "h" in label or "x" in label:
        return "other"
    if "s" in label:
        return None
    if str(row.get("form", "")) == "+":
        return "augmented"
    numeral = str(row.get("numeral", ""))
    match = _NUMERAL_RE.fullmatch(numeral)
    if match is None:
        return None
    return "major" if match.group(2).isupper() else "minor"


def _is_diminished_triad(row: Mapping[str, object]) -> bool:
    """Return whether the published row states an exact diminished triad."""
    if str(row.get("special", "")) != "o" and "o" not in str(row.get("label", "")):
        return False
    root = optional_int(row.get("root"))
    if root is None:
        return False
    tones = integer_sequence(row.get("chord_tones"))
    return len(tones) == 3 and {tone - root for tone in tones} == {0, -3, -6}


def _is_half_diminished_seventh(row: Mapping[str, object]) -> bool:
    """Return whether the published row states an exact half-diminished seventh."""
    if str(row.get("special", "")) != "%" and "%" not in str(row.get("label", "")):
        return False
    root = optional_int(row.get("root"))
    if root is None:
        return False
    tones = integer_sequence(row.get("chord_tones"))
    return len(tones) == 4 and {tone - root for tone in tones} == {0, -2, -3, -6}


def is_fully_diminished_seventh(row: Mapping[str, object]) -> bool:
    """Return whether the published row states an unaltered diminished seventh."""
    if str(row.get("form", "")) != "o" and "o" not in str(row.get("label", "")):
        return False
    root = optional_int(row.get("root"))
    if root is None:
        return False
    tones = integer_sequence(row.get("chord_tones"))
    return len(tones) == 4 and {(tone - root) % 12 for tone in tones} == {0, 3, 6, 9}



def published_shape(
    row: Mapping[str, object], mode: str
) -> tuple[str | None, str | None, str]:
    """Map published TiMS function evidence to a MeloPresto shape root.

    Applied uppercase V states a dominant shape directly. Degree-only mixture
    leaves the shape root to the Kernel. Reviewed mappings are explicit
    adjudications, not a general parallel-mode inference.
    """
    numeral = str(row.get("numeral", ""))
    parsed = _numeral_degree(numeral)
    special = str(row.get("special", ""))
    diminished_triad = _is_diminished_triad(row)
    half_diminished_seventh = _is_half_diminished_seventh(row)
    fully_diminished_seventh = is_fully_diminished_seventh(row)
    diminished_function = str(row.get("form", "")) == "o" or "o" in str(
        row.get("label", "")
    )
    half_diminished_function = str(row.get("form", "")) == "%" or "%" in str(
        row.get("label", "")
    )
    if fully_diminished_seventh:
        return None, None, "symmetric_no_shape_root"
    if special in {"It", "Fr", "Ger"}:
        return "Fa", None, "source_stated_augmented_sixth_function"
    if parsed is None or (
        special and not (diminished_triad or half_diminished_seventh)
    ):
        return None, None, "contested"
    accidental, degree = parsed
    relative_root = str(row.get("relativeroot", ""))
    numeral_token = _NUMERAL_RE.fullmatch(numeral)
    assert numeral_token is not None
    if diminished_triad:
        status = (
            "source_stated_applied_function"
            if relative_root
            else "source_stated_diminished_function"
        )
        return "Ti", None, status
    if half_diminished_seventh:
        status = (
            "source_stated_applied_function"
            if relative_root
            else "source_stated_half_diminished_function"
        )
        return "Ti", None, status
    if half_diminished_function:
        status = (
            "source_stated_applied_function"
            if relative_root
            else "source_stated_half_diminished_function"
        )
        return "Ti", None, status
    if diminished_function:
        status = (
            "source_stated_applied_function"
            if relative_root
            else "source_stated_diminished_function"
        )
        return "Ti", None, status
    if relative_root and numeral_token.group(2) == "V":
        return "So", None, "source_stated_applied_function"
    source_species = _source_triad_species(row)
    if source_species == "augmented":
        return None, None, "source_stated_augmented_triad"
    if (
        source_species == "major"
        and str(row.get("form", "")) == ""
        and str(row.get("figbass", "")) in _SEVENTH_FIGBASS
    ):
        return "So", None, "source_stated_seventh_shape"
    if accidental == "b" and degree == 2 and source_species == "major":
        return "Do", None, "source_stated_neapolitan_function"
    native = tables.degree_syllable(tables.mode_tonic(mode), degree)
    if not accidental and (source_species is None or source_species == _triad_species(native)):
        return native, None, "deterministically_derived"
    if row.get("changes") and not accidental and source_species in {"major", "minor"} and source_species == _triad_third_species(native):
        return native, None, "deterministically_derived"
    if source_species is not None:
        reviewed = _REVIEWED_OWNER_MAPPINGS.get((accidental, degree, mode, source_species))
        if reviewed is not None:
            shape, borrowed_mode = reviewed
            return shape, borrowed_mode, "reviewed_owner_mapping"
    from tools.tims_to_melo.naming_seam import SHAPE_ROOT_NOT_STATED
    return None, None, SHAPE_ROOT_NOT_STATED

