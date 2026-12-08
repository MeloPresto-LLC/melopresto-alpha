#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Lookups in the tables the Kernel's chord grammar is built on.

The tables are not written here. They are read once per process from the
Kernel (`melo_api::chord_naming_tables_json`, pack `melo-canonical-solfa`)
and every function below answers a lookup from them: a note class's label,
a mode's tonic, a canonical stack, a generic degree, a tail number, a field
bound. No musical arithmetic is done here; the Kernel crate `melo-chord`
decides every rule.

Two fields: the inner field of 21 note classes (at most one flat or sharp)
and the whole field of 35. The lookups answer for the inner field unless
they run inside `extended_field()`, which selects the whole field.
"""

from __future__ import annotations

from contextlib import contextmanager
from contextvars import ContextVar
from typing import Any, Dict, Iterator, List, Tuple

from . import kernel

_TABLES: Dict[str, Any] = {}


def _load() -> Dict[str, Any]:
    if _TABLES:
        return _TABLES
    reply = kernel.ask("tables")
    classes = reply["note_classes"]
    t: Dict[str, Any] = {"reply": reply}
    t["inner"] = (reply["fields"]["inner"]["min"], reply["fields"]["inner"]["max"])
    t["whole"] = (reply["fields"]["whole"]["min"], reply["fields"]["whole"]["max"])
    t["by_ngen"] = {entry["n_gen"]: entry for entry in classes}
    t["by_label"] = {entry["label"]: entry["n_gen"] for entry in classes}
    t["order"] = [entry["n_gen"] for entry in classes]
    t["steps"] = tuple(step["label"] for step in reply["diatonic_steps"])
    t["modes"] = {mode["name"]: t["by_ngen"][mode["tonic"]]["label"] for mode in reply["modes"]}
    t["roots"] = {root["label"]: root for root in reply["shape_roots"]}
    t["tails"] = {row["numeral"]: row["simple_degrees"] for row in reply["tail_numbers"]}
    _TABLES.update(t)
    return _TABLES


def _constant(name: str) -> Any:
    t = _load()
    reply = t["reply"]
    inner_low, inner_high = t["inner"]
    whole_low, whole_high = t["whole"]
    values = {
        "NGEN_MIN": inner_low,
        "NGEN_MAX": inner_high,
        "NGEN_EXTENDED_MIN": whole_low,
        "NGEN_EXTENDED_MAX": whole_high,
        "FOLD_STEP": reply["fold_step"],
        "CLASS_NAMES_M5": tuple(t["by_ngen"][n]["label"] for n in t["order"] if inner_low <= n <= inner_high),
        "CLASS_NAMES_M5_EXTENDED": tuple(t["by_ngen"][n]["label"] for n in t["order"]),
        "NATURALS_BY_NGEN": tuple(t["by_ngen"][n]["label"] for n in t["order"] if t["by_ngen"][n]["accidental"] == "natural"),
        "DIATONIC_STEPS": t["steps"],
        "MODE_NAMES": tuple(mode["name"] for mode in reply["modes"]),
        "STACK_NUMERALS": tuple(reply["stack_numerals"]),
        "STACKED_INTERVALS": {i["label"]: i["n_gen"] for i in reply["stacked_intervals"]},
    }
    return values[name]


_CONSTANTS = {
    "NGEN_MIN", "NGEN_MAX", "NGEN_EXTENDED_MIN", "NGEN_EXTENDED_MAX", "FOLD_STEP", "CLASS_NAMES_M5",
    "CLASS_NAMES_M5_EXTENDED", "NATURALS_BY_NGEN", "DIATONIC_STEPS", "MODE_NAMES", "STACK_NUMERALS",
    "STACKED_INTERVALS",
}


def __getattr__(name: str) -> Any:
    """The table constants, read from the Kernel on first use."""
    if name in _CONSTANTS:
        return _constant(name)
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")


# --------------------------------------------------------------------------
# The field in force
# --------------------------------------------------------------------------

_EXTENDED_FIELD: ContextVar[bool] = ContextVar("melo_extended_field", default=False)


def extended_field_active() -> bool:
    """True while lookups answer for the whole field of 35 note classes."""
    return _EXTENDED_FIELD.get()


@contextmanager
def extended_field() -> Iterator[None]:
    """Answer lookups for the whole field of 35 note classes inside this block."""
    token = _EXTENDED_FIELD.set(True)
    try:
        yield
    finally:
        _EXTENDED_FIELD.reset(token)


def scope_bounds() -> Tuple[int, int]:
    """The `(low, high)` nGen bounds of the field in force."""
    t = _load()
    return t["whole"] if extended_field_active() else t["inner"]


def in_inner_scope(ngen: int) -> bool:
    low, high = _load()["inner"]
    return low <= ngen <= high


def in_scope(ngen: int) -> bool:
    """True when `ngen` lies inside the field in force."""
    low, high = scope_bounds()
    return low <= ngen <= high


def in_extended_scope(ngen: int) -> bool:
    """True when `ngen` lies inside the whole field of 35 note classes."""
    low, high = _load()["whole"]
    return low <= ngen <= high


# --------------------------------------------------------------------------
# Note classes
# --------------------------------------------------------------------------


def extended_class_name(ngen: int) -> str:
    """The canonical label of the note class at `ngen` in the whole field."""
    entry = _load()["by_ngen"].get(ngen)
    if entry is None:
        low, high = _load()["whole"]
        raise ValueError(f"nGen {ngen} is outside the 35 note classes [{low}, {high}]")
    return entry["label"]


def extended_class_ngen(name: str) -> int:
    """The nGen of a canonical note-class label of the whole field."""
    try:
        return _load()["by_label"][name]
    except KeyError as exc:
        raise ValueError(f"{name!r} is not one of the 35 MeloPresto note classes") from exc


def class_name(ngen: int) -> str:
    """The canonical label of the note class at `ngen` in the field in force."""
    if not in_scope(ngen):
        low, high = scope_bounds()
        raise ValueError(f"nGen {ngen} is outside the chord-naming field [{low}, {high}]")
    return extended_class_name(ngen)


def class_ngen(name: str) -> int:
    """The nGen of a canonical note-class label in the field in force."""
    ngen = extended_class_ngen(name)
    if not in_scope(ngen):
        raise ValueError(f"{name!r} is not in the chord-naming field in force")
    return ngen


def accidental_band(ngen: int) -> str:
    """The note class's accidental kind: `double_flat`, `flat`, `natural`, `sharp` or `double_sharp`."""
    entry = _load()["by_ngen"].get(ngen)
    if entry is None:
        raise ValueError(f"nGen {ngen} is outside the 35 note classes")
    return entry["accidental"]


def is_diatonic(ngen: int) -> bool:
    """True for the seven naturals."""
    entry = _load()["by_ngen"].get(ngen)
    return entry is not None and entry["accidental"] == "natural"


def nominal_ngen(ngen: int) -> int:
    """The natural that the note class at `ngen` is an inflected form of."""
    entry = _load()["by_ngen"].get(ngen)
    if entry is None:
        raise ValueError(f"nGen {ngen} is outside the 35 note classes")
    return entry["natural"]


# --------------------------------------------------------------------------
# Modes, degrees and stacks
# --------------------------------------------------------------------------


def mode_tonic(mode: str) -> str:
    """The tonic label of a MeloPresto mode name, for example `Do` from `Do-mode`."""
    try:
        return _load()["modes"][mode]
    except KeyError as exc:
        raise ValueError(f"{mode!r} is not a MeloPresto mode name; expected one of {_constant('MODE_NAMES')}") from exc


def mode_of(tonic_syllable: str) -> str:
    """The MeloPresto mode name whose tonic is `tonic_syllable`."""
    for name, tonic in _load()["modes"].items():
        if tonic == tonic_syllable:
            return name
    raise ValueError(f"{tonic_syllable!r} is not a diatonic syllable")


def degree_syllable(tonic_syllable: str, degree: int) -> str:
    """The natural standing on `degree` (one-based, compound allowed) of the mode on `tonic_syllable`."""
    steps = _load()["steps"]
    if tonic_syllable not in steps:
        raise ValueError(f"{tonic_syllable!r} is not a diatonic syllable")
    if degree < 1:
        raise ValueError(f"degree {degree} is not a scale degree")
    return steps[(steps.index(tonic_syllable) + degree - 1) % len(steps)]


def generic_degree(tonic_syllable: str, ngen: int) -> int:
    """The simple generic degree, 1 to 7, of the note class at `ngen` above the natural `tonic_syllable`."""
    t = _load()
    root = t["roots"].get(tonic_syllable)
    if root is None:
        raise ValueError(f"{tonic_syllable!r} is not a diatonic syllable")
    if ngen not in t["by_ngen"]:
        raise ValueError(f"nGen {ngen} is outside the 35 note classes")
    return root["generic_degrees"][t["order"].index(ngen)]


def canonical_stack_ngen(shape_root: str, numeral: int) -> List[int]:
    """The note classes (nGen) of `shape_root`'s canonical stack truncated at `numeral` (1: the bare shape root)."""
    root = _load()["roots"].get(shape_root)
    if root is None:
        raise ValueError(f"{shape_root!r} is not a diatonic shape root")
    stack = root["stacks"].get(str(numeral))
    if stack is None:
        raise ValueError(f"{numeral} is not a stack numeral; expected 1 or one of {_constant('STACK_NUMERALS')}")
    return list(stack)


def adjunct_degree(numeral: int, simple_degree: int) -> int:
    """The number a tail element is written with after a stack truncated at `numeral` (1 for a bare shape root)."""
    numbers = _load()["tails"].get(numeral)
    if numbers is None or not 1 <= simple_degree <= len(numbers):
        raise ValueError(f"no tail number for numeral {numeral} and simple degree {simple_degree}")
    return numbers[simple_degree - 1]
