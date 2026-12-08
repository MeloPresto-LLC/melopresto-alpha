#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The notes a chord name denotes, and the fold into a naming field, from the Kernel.

`realize` and `notes_of` ask `melo_api::chord_name_notes_json`;
`fold_to_scope` and `fold_notes` ask `melo_api::chord_notes_fold_json`,
which folds exactly as the Kernel's normalizer reads a record. A name whose
construction the Kernel refuses raises `ConstructionError` (or
`ChordNameError` when the grammar itself refuses it).
"""

from __future__ import annotations

from dataclasses import dataclass
from functools import lru_cache
from typing import FrozenSet, List, Sequence, Tuple, Union

from . import kernel, tables
from .grammar import ChordName, ChordNameError

#: The Kernel's codes for a name the grammar reads but whose construction it refuses.
CONSTRUCTION_CODES = frozenset(
    {"chord.name.tail_repeats_note", "chord.name.outside_field", "chord.name.silent_root_sounds"}
)


class ConstructionError(ValueError):
    """A name the grammar reads but whose construction the Kernel refuses."""

    def __init__(self, message: str, code: str = "", fields=None):
        super().__init__(message)
        self.code = code
        self.fields = fields or {}


@dataclass(frozen=True)
class FoldResult:
    """One note brought into the field in force, and its folds."""

    ngen: int
    folds: int


def _field() -> str:
    return "whole" if tables.extended_field_active() else "inner"


@lru_cache(maxsize=65536)
def _fold(ngens: Tuple[int, ...], field: str) -> Tuple[Tuple[int, ...], int]:
    reply = kernel.ask("fold", notes_nGen=list(ngens), field=field)
    return tuple(reply["notes_nGen"]), reply["folds"]


def fold_to_scope(ngen: int) -> FoldResult:
    """Bring `ngen` into the field in force by whole folds, as the Kernel's normalizer reads it."""
    notes, folds = _fold((int(ngen),), _field())
    return FoldResult(ngen=notes[0], folds=folds)


def fold_notes(ngens: Sequence[int]) -> Tuple[List[int], int]:
    """Bring a note list into the field in force; each distinct position is folded and counted once."""
    notes, folds = _fold(tuple(int(ngen) for ngen in ngens), _field())
    return list(notes), folds


@dataclass(frozen=True)
class SoundedChord:
    """A name's construction, its bass and its sounding note classes (nGen)."""

    analytical_identity: FrozenSet[int]
    bass: int
    sounded: FrozenSet[int]
    bass_is_member: bool
    stack: Tuple[int, ...] = ()
    sounding_order: Tuple[int, ...] = ()


@lru_cache(maxsize=65536)
def _notes(name: str) -> SoundedChord:
    try:
        reply = kernel.ask("notes", name=name)
    except kernel.KernelRefusal as error:
        message = f"{error.code}: {error.message}"
        if error.code in CONSTRUCTION_CODES:
            raise ConstructionError(message, error.code, error.fields) from None
        raise ChordNameError(message, error.code, error.fields) from None
    stack = tuple(note["n_gen"] for note in reply["stack"])
    sounding = tuple(note["n_gen"] for note in reply["sounding"])
    return SoundedChord(
        analytical_identity=frozenset(stack),
        bass=reply["bass"]["n_gen"],
        sounded=frozenset(sounding),
        bass_is_member=reply["bass_is_member"],
        stack=stack,
        sounding_order=sounding,
    )


def _text(name_or_chord: Union[str, ChordName]) -> str:
    return name_or_chord if isinstance(name_or_chord, str) else name_or_chord.text()


def realize(name_or_chord: Union[str, ChordName]) -> SoundedChord:
    """Everything a chord name denotes, as the Kernel constructs it."""
    return _notes(_text(name_or_chord))


def identity_notes(name_or_chord: Union[str, ChordName]) -> List[int]:
    """The construction's note classes (nGen) in written order, on the application base."""
    return list(realize(name_or_chord).stack)


def notes_of(name_or_chord: Union[str, ChordName]) -> List[str]:
    """The sounding note-class labels of a name, by generic degree above the application base."""
    return [tables.extended_class_name(ngen) for ngen in realize(name_or_chord).sounding_order]


def documented_unknown_name(bass: int, notes: Sequence[int]) -> str:
    """The documented-unknown name (`?@`) of `notes` over `bass`, written by the Kernel.

    The notes follow the bass by their generic degree above the bass's natural,
    as the Kernel's table gives it; the Kernel refuses a list that is not in
    that order.
    """
    natural = tables.extended_class_name(tables.nominal_ngen(bass))
    rest = sorted({int(n) for n in notes} - {bass}, key=lambda n: (tables.generic_degree(natural, n), n))
    try:
        reply = kernel.ask("write", structure={"kind": "documented_unknown", "notes": [bass, *rest]})
    except kernel.KernelRefusal as error:
        raise ChordNameError(f"{error.code}: {error.message}", error.code, error.fields) from None
    return reply["name"]
