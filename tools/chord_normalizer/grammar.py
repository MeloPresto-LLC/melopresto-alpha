#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Chord names read and written by the Kernel.

`parse` hands a name to `melo_api::chord_name_parse_json` and returns the
structure the Kernel read, with note classes as their labels in the pack
`melo-canonical-solfa`; `unparse` hands a structure to
`melo_api::chord_name_write_json`. The grammar itself (the signs, the tail,
the bass, what is refused) lives in the Kernel crate `melo-chord`; a name the
Kernel refuses raises `ChordNameError` with the Kernel's code and fields.
"""

from __future__ import annotations

from dataclasses import dataclass
from functools import lru_cache
from typing import Any, Dict, Optional, Tuple, Union

from . import kernel, tables


class ChordNameError(ValueError):
    """A chord name or structure the Kernel refuses: its code, fields and sentence."""

    def __init__(self, message: str, code: str = "", fields: Optional[Dict[str, Any]] = None):
        super().__init__(message)
        self.code = code
        self.fields = fields or {}


@dataclass(frozen=True)
class NumeralAdjunct:
    """A bare numeral in the tail: a degree of the shape root's mode."""

    degree: int


@dataclass(frozen=True)
class IntervalAdjunct:
    """An interval name in the tail: the note that interval above the shape root."""

    interval: str


Adjunct = Union[NumeralAdjunct, IntervalAdjunct]


@dataclass(frozen=True)
class TertianIdentity:
    """A truncated canonical stack with its adjunction tail."""

    shape_root: str
    numeral: Optional[int]
    tail: Tuple[Adjunct, ...] = ()


@dataclass(frozen=True)
class SymmetricIdentity:
    """A stack of identical intervals: the stacked interval and its count."""

    interval: str
    count: int


@dataclass(frozen=True)
class NonfunctionalSpelling:
    """A documented-unknown name (`?@`): its notes as written."""

    notes: Tuple[str, ...]


Identity = Union[TertianIdentity, SymmetricIdentity, NonfunctionalSpelling]

#: A bass: a modal degree 1 to 7, or an interval name measured from the shape root (from the first note of a stack of identical intervals).
BassSelector = Union[int, str]


@dataclass(frozen=True)
class ChordName:
    """One chord name as the Kernel reads it; note classes are canonical labels."""

    identity: Identity
    application_base: Optional[str] = None
    analytical_root: Optional[str] = None
    analytical_root_sounded: bool = True
    bass: Optional[BassSelector] = None

    @property
    def is_symmetric(self) -> bool:
        return isinstance(self.identity, SymmetricIdentity)

    def structure(self) -> Dict[str, Any]:
        """The structure `melo_api::chord_name_write_json` reads."""
        return _structure(self)

    def text(self) -> str:
        """The full name."""
        return _written(self)["name"]

    def identity_text(self) -> str:
        """The name without its bass."""
        return _written(self)["identity"]


def _refused(error: kernel.KernelRefusal) -> ChordNameError:
    return ChordNameError(f"{error.code}: {error.message}", error.code, error.fields)


def _label(ngen: Optional[int]) -> Optional[str]:
    return None if ngen is None else tables.extended_class_name(ngen)


def _ngen(label: Optional[str]) -> Optional[int]:
    return None if label is None else tables.extended_class_ngen(label)


def from_structure(structure: Dict[str, Any]) -> ChordName:
    """A `ChordName` from the structure the Kernel replies with."""
    if structure["kind"] == "documented_unknown":
        return ChordName(NonfunctionalSpelling(tuple(_label(n) for n in structure["notes"])))
    shape = structure["shape"]
    if shape["kind"] == "symmetric":
        identity: Identity = SymmetricIdentity(shape["interval"], shape["count"])
    else:
        tail = tuple(
            NumeralAdjunct(item["degree"]) if "degree" in item else IntervalAdjunct(item["interval"])
            for item in shape["tail"]
        )
        identity = TertianIdentity(_label(shape["shape_root"]), shape["numeral"], tail)
    bass = structure["bass"]
    return ChordName(
        identity=identity,
        application_base=_label(structure["application_base"]),
        analytical_root=_label(structure["analytical_root"]),
        analytical_root_sounded=structure["analytical_root_sounded"],
        bass=None if bass is None else bass.get("degree", bass.get("interval")),
    )


def _structure(chord: ChordName) -> Dict[str, Any]:
    identity = chord.identity
    if isinstance(identity, NonfunctionalSpelling):
        return {"kind": "documented_unknown", "notes": [_ngen(note) for note in identity.notes]}
    if isinstance(identity, SymmetricIdentity):
        shape: Dict[str, Any] = {"kind": "symmetric", "interval": identity.interval, "count": identity.count}
    else:
        shape = {
            "kind": "tertian",
            "shape_root": _ngen(identity.shape_root),
            "numeral": identity.numeral,
            "tail": [
                {"degree": item.degree} if isinstance(item, NumeralAdjunct) else {"interval": item.interval}
                for item in identity.tail
            ],
        }
    bass = chord.bass
    return {
        "kind": "functional",
        "analytical_root_sounded": chord.analytical_root_sounded,
        "analytical_root": _ngen(chord.analytical_root),
        "application_base": _ngen(chord.application_base),
        "shape": shape,
        "bass": None if bass is None else ({"degree": bass} if isinstance(bass, int) else {"interval": bass}),
    }


def _written(chord: ChordName) -> Dict[str, str]:
    try:
        return kernel.ask("write", structure=_structure(chord))
    except kernel.KernelRefusal as error:
        raise _refused(error) from None


@lru_cache(maxsize=65536)
def parse(name: str) -> ChordName:
    """The structure of a chord name, as the Kernel reads it; `ChordNameError` when it refuses."""
    if not isinstance(name, str):
        raise ChordNameError(f"a chord name is text; got {name!r}")
    try:
        return from_structure(kernel.ask("parse", name=name))
    except kernel.KernelRefusal as error:
        raise _refused(error) from None


def unparse(chord: ChordName) -> str:
    """The text of a chord name, as the Kernel writes it."""
    return chord.text()
