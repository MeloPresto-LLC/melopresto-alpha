#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The normal form, from the Kernel: one chord record in, one typed result out.

`normalize` hands a `ChordInput` to `melo_api::chord_name_normalize_json`
(pack `melo-canonical-solfa`) and returns its reply as one of five results:

- `Named(name, identity, folds)`
- `DocumentedUnknown(name, candidates, folds)`
- `InsufficientInterpretation(field, candidates, folds, detail)`
- `OutOfScope(reason, note_classes)`
- `Unparseable(detail, fields)`, where `detail` is the Kernel's code

When a record states no analytical root, the Kernel's rules give one from
the notes, the bass, the mode and the next chord, and the result says which
rule gave it (`analytical_root_from`).

Every rule, including the two passes (the inner field of 21 note classes
first, then the whole field of 35), the shortest-name rule and the folds,
is decided by the Kernel crate `melo-chord`.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from functools import lru_cache
from typing import Any, Dict, Optional, Sequence, Tuple, Union

from . import kernel


# --------------------------------------------------------------------------
# Input
# --------------------------------------------------------------------------


@dataclass(frozen=True)
class FunctionalStatement:
    """What the composer or a published analysis says about the chord's function:
    the shape root outright, or the mode a simple mixture was borrowed from."""

    shape_root: Optional[str] = None
    borrowed_from_mode: Optional[str] = None


@dataclass(frozen=True)
class ChordInput:
    """One chord as a source states it: note classes (nGen from Re), the mode,
    the bass, the analytical root, whether it sounds, the application base,
    the functional statement, or a stated out-of-scope reason."""

    notes_ngen: Sequence[int]
    mode: str
    bass_ngen: Optional[int] = None
    analytical_root_ngen: Optional[int] = None
    analytical_root_sounded: bool = True
    application_base_ngen: Optional[int] = None
    function: Optional[FunctionalStatement] = None
    out_of_scope_reason: Optional[str] = None
    # The application base and the bass of the next chord that is not a repeat of this chord.
    next_application_base_ngen: Optional[int] = None
    next_bass_ngen: Optional[int] = None


# --------------------------------------------------------------------------
# The result taxonomy
# --------------------------------------------------------------------------


@dataclass(frozen=True)
class Named:
    name: str
    identity: str
    folds: int
    kind: str = "Named"
    # Where the shape root came from: "notes", "stated", "next-chord",
    # "parallel-mode" or "fifths-above-tonic".
    # Two results with the same name and folds are the same name.
    shape_root_from: str = field(default="notes", compare=False)
    # The shape roots a source could state, when a rule chose the shape root.
    candidates: Tuple[str, ...] = field(default=(), compare=False)
    # Where the analytical root came from: "stated", "six-four-over-dominant",
    # "augmented-sixth", "stack-of-thirds" or "bass".
    analytical_root_from: str = field(default="stated", compare=False)
    # The analytical root, as the Kernel's canonical label.
    analytical_root: Optional[str] = field(default=None, compare=False)

    @property
    def chosen_by_rule(self) -> bool:
        return self.shape_root_from not in ("notes", "stated")


@dataclass(frozen=True)
class DocumentedUnknown:
    """The `?@` note-list name of a chord whose shape root is not stated and
    that no rule names; `candidates` are the shape roots a source could state."""

    name: str
    candidates: Tuple[str, ...]
    folds: int
    kind: str = "DocumentedUnknown"
    # The analytical root the name was looked for from, and where that root came from.
    analytical_root: Optional[str] = field(default=None, compare=False)
    analytical_root_from: str = field(default="stated", compare=False)


@dataclass(frozen=True)
class InsufficientInterpretation:
    field: str
    candidates: Tuple[str, ...]
    folds: int
    detail: str
    kind: str = "InsufficientInterpretation"


@dataclass(frozen=True)
class OutOfScope:
    reason: str
    note_classes: Tuple[str, ...] = ()
    kind: str = "OutOfScope"


@dataclass(frozen=True)
class Unparseable:
    detail: str
    fields: Dict[str, Any] = field(default_factory=dict, compare=False, hash=False)
    kind: str = "Unparseable"


Result = Union[Named, DocumentedUnknown, InsufficientInterpretation, OutOfScope, Unparseable]


def record_of(chord: ChordInput) -> Dict[str, Any]:
    """The chord record `melo_api::chord_name_normalize_json` reads."""
    function = chord.function or FunctionalStatement()
    record: Dict[str, Any] = {
        "notes_nGen": list(chord.notes_ngen) if isinstance(chord.notes_ngen, (list, tuple)) else chord.notes_ngen,
        "mode": chord.mode,
        "bass_nGen": chord.bass_ngen,
        "analytical_root_nGen": chord.analytical_root_ngen,
        "analytical_root_sounded": chord.analytical_root_sounded,
        "application_base_nGen": chord.application_base_ngen,
        "shape_root": function.shape_root,
        "borrowed_from_mode": function.borrowed_from_mode,
        "next_application_base_nGen": chord.next_application_base_ngen,
        "next_bass_nGen": chord.next_bass_ngen,
        "out_of_scope_reason": chord.out_of_scope_reason,
    }
    return {key: value for key, value in record.items() if value is not None}


def result_of(reply: Dict[str, Any]) -> Result:
    """The typed result of one reply of `melo_api::chord_name_normalize_json`."""
    kind = reply["result"]
    if kind == "Named":
        return Named(reply["name"], reply["identity"], reply["folds"], shape_root_from=reply["shape_root_from"],
                     candidates=tuple(reply["shape_roots"]), analytical_root_from=reply["analytical_root_from"],
                     analytical_root=reply["analytical_root"])
    if kind == "DocumentedUnknown":
        return DocumentedUnknown(reply["name"], tuple(reply["shape_roots"]), reply["folds"],
                                 analytical_root=reply["analytical_root"],
                                 analytical_root_from=reply["analytical_root_from"])
    if kind == "InsufficientInterpretation":
        return InsufficientInterpretation(reply["missing"], tuple(reply["candidates"]), reply["folds"], reply["missing"])
    if kind == "OutOfScope":
        return OutOfScope(reply["reason"], tuple(reply["note_classes"]))
    return Unparseable(reply["code"], dict(reply.get("fields") or {}))


@lru_cache(maxsize=262144)
def _normalize_text(record_json: str) -> Result:
    try:
        return result_of(kernel.ask("normalize", record=json.loads(record_json)))
    except kernel.KernelRefusal as error:
        return Unparseable(error.code, dict(error.fields))


def normalize(record: ChordInput) -> Result:
    """One chord record, one MeloPresto name or one typed non-result, from the Kernel."""
    try:
        text = json.dumps(record_of(record), sort_keys=True, separators=(",", ":"))
    except (TypeError, ValueError) as error:
        return Unparseable("chord.record.unreadable", {"detail": str(error)})
    return _normalize_text(text)


def result_to_fields(result: Result) -> Dict[str, object]:
    """The census schema fields a result fills in."""
    empty = {"melo_identity": None, "melo_full": None, "candidates": [], "folds": 0}
    if isinstance(result, Named):
        return {"melo_result": "Named", "melo_identity": result.identity, "melo_full": result.name,
                "candidates": list(result.candidates), "folds": result.folds, "shape_root_from": result.shape_root_from,
                "analytical_root_from": result.analytical_root_from}
    if isinstance(result, DocumentedUnknown):
        return {"melo_result": "DocumentedUnknown", "melo_identity": result.name, "melo_full": result.name,
                "candidates": list(result.candidates), "folds": result.folds,
                "analytical_root": result.analytical_root, "analytical_root_from": result.analytical_root_from}
    if isinstance(result, InsufficientInterpretation):
        return {"melo_result": "InsufficientInterpretation", **empty, "candidates": list(result.candidates),
                "folds": result.folds, "detail": result.detail}
    if isinstance(result, OutOfScope):
        return {"melo_result": "OutOfScope", **empty, "detail": result.reason}
    if isinstance(result, Unparseable):
        return {"melo_result": "Unparseable", **empty, "detail": result.detail}
    raise TypeError(f"not a normalizer result: {result!r}")  # pragma: no cover
