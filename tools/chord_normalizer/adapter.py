#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Translate TiMS pitch-frame evidence into native MeloPresto chord input.

This module is the one boundary where a TiMS tonic claim helps interpret source
pitch spellings. The output contains MeloPresto lattice note classes and a mode. It
contains no MeloPresto key because MeloPresto has no key.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Optional, Sequence

from . import tables
from .normalize import ChordInput, FunctionalStatement


@dataclass(frozen=True)
class TiMSChordInput:
    """One chord expressed in a TiMS stack-of-fifths pitch frame."""

    notes_ngen: Sequence[int]
    tonic_ngen: int
    mode: str
    bass_ngen: Optional[int] = None
    analytical_root_ngen: Optional[int] = None
    analytical_root_sounded: bool = True
    application_base_ngen: Optional[int] = None
    function: Optional[FunctionalStatement] = None
    out_of_scope_reason: Optional[str] = None
    # The application base of the next chord that is not a repeat of this chord.
    next_application_base_ngen: Optional[int] = None
    next_bass_ngen: Optional[int] = None


def to_melo_chord_input(record: TiMSChordInput) -> ChordInput:
    """Return the same interpretation in MeloPresto's Re-centered note frame.

    Moving every TiMS pitch spelling and the TiMS tonic claim by the same
    generator-axis distance leaves this result unchanged. Mode remains present
    because chord function depends on it.
    """
    if record.mode not in tables.MODE_NAMES:
        raise ValueError(f"mode must be one of {tables.MODE_NAMES}; got {record.mode!r}")
    if not isinstance(record.tonic_ngen, int):
        raise ValueError(f"TiMS tonic nGen must be an integer; got {record.tonic_ngen!r}")
    mode_tonic = tables.class_ngen(tables.mode_tonic(record.mode))
    frame_offset = record.tonic_ngen - mode_tonic

    def translate(value: Optional[int]) -> Optional[int]:
        if value is None:
            return None
        if not isinstance(value, int):
            raise ValueError(f"TiMS nGen values must be integers; got {value!r}")
        return value - frame_offset

    def translate_note(value: int) -> int:
        translated = translate(value)
        assert translated is not None
        return translated

    return ChordInput(
        notes_ngen=sorted(translate_note(note) for note in record.notes_ngen),
        mode=record.mode,
        bass_ngen=translate(record.bass_ngen),
        analytical_root_ngen=translate(record.analytical_root_ngen),
        analytical_root_sounded=record.analytical_root_sounded,
        application_base_ngen=translate(record.application_base_ngen),
        function=record.function,
        out_of_scope_reason=record.out_of_scope_reason,
        next_application_base_ngen=translate(record.next_application_base_ngen),
        next_bass_ngen=translate(record.next_bass_ngen),
    )
