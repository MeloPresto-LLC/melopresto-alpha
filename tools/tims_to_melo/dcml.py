# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Adapter pilot for Distant Listening Corpus harmony rows."""

from __future__ import annotations

import re
from typing import Mapping, Sequence

from tools.chord_normalizer import tables
from tools.chord_normalizer.adapter import TiMSChordInput
from tools.chord_normalizer.normalize import FunctionalStatement
from tools.tims_to_melo.naming_seam import ChordInterpretation, interpret_chord
from tools.tims_to_melo.source_frame import (
    interpret_global_key,
    interpret_local_key,
)


from tools.tims_to_melo.published_harmony import (
    published_shape, integer_sequence, optional_int, is_fully_diminished_seventh,
)


def _analytical_root_offset(row: Mapping[str, object]) -> int | None:
    """Translate the source's chord root into the MeloPresto analytical root.

    DCML roots Italian and German sixths on the raised fourth and French
    sixths on scale degree two. MeloPresto names the whole family from the lowered
    sixth, as specified by Chord Naming section 7.
    """
    root = optional_int(row.get("root"))
    if is_fully_diminished_seventh(row):
        return root
    special = str(row.get("special", ""))
    if root is not None and special in {"It", "Ger"}:
        return root - 10
    if root is not None and special == "Fr":
        return root - 6
    return root


def interpret_tonal_region(global_claim: str, local_claim: str) -> tuple[int, str]:
    """Interpret Distant Listening global/local tonal evidence.

    A tonic `i` inside an explicitly named non-Aeolian mode reiterates that
    tonic; its lower-case spelling must not collapse the explicit mode to the
    TiMS catch-all minor category.
    """
    global_tonic, global_mode = interpret_global_key(global_claim)
    if "." in global_claim and local_claim == "i":
        return global_tonic, global_mode
    return interpret_local_key(global_tonic, global_mode, local_claim)


def declared_tones(row: Mapping) -> tuple[int, ...]:
    from tools.tims_to_melo.chord_evidence import complete_members
    return complete_members(integer_sequence(row.get("chord_tones") or ()),
                            integer_sequence(row.get("added_tones") or ()))


def interpret_harmony_row(
    row: Mapping[str, object], *, shape_root_override: str | None = None,
    mode_override: str | None = None,
    frame_override: tuple[int, str] | None = None,
    next_application_base_ngen: int | None = None,
    next_bass_ngen: int | None = None,
) -> ChordInterpretation:
    """Interpret one already-published Distant Listening harmony row.

    The row's numeric chord tones, root, and bass are positions relative to its
    local TiMS tonic. Chromatic and named-special functions require an explicit
    reviewed shape-root override; the adapter does not invent one.

    `frame_override` re-measures the row from a different tonal frame — the
    `(source tonic spelling, mode)` of an established applied tonicization
    event — while the source spellings themselves stay exactly as published:
    the offsets remain relative to the declared local tonic, and only the
    frame the resulting absolute spellings are measured from changes.
    """
    global_claim = str(row.get("globalkey", ""))
    local_claim = str(row.get("localkey", ""))
    if not global_claim or not local_claim:
        raise ValueError("globalkey and localkey source claims are required")
    local_tonic, declared_mode = interpret_tonal_region(global_claim, local_claim)
    mode = declared_mode if mode_override is None else mode_override
    frame_tonic = local_tonic
    if frame_override is not None:
        frame_tonic, mode = int(frame_override[0]), str(frame_override[1])
    offsets = declared_tones(row)
    source_notes = tuple(local_tonic + offset for offset in offsets)
    root_offset = _analytical_root_offset(row)
    bass_offset = optional_int(row.get("bass_note"))
    base_offset = optional_int(row.get("_melo_application_base"))
    source_root = None if root_offset is None else local_tonic + root_offset
    source_bass = None if bass_offset is None else local_tonic + bass_offset
    source_base = None if base_offset is None else local_tonic + base_offset
    numeral = str(row.get("numeral", ""))
    special = str(row.get("special", ""))
    borrowed_from_mode = None
    if shape_root_override is not None:
        shape_root = shape_root_override
        function_status = "reviewed_override"
    else:
        shape_root, borrowed_from_mode, function_status = published_shape(row, mode)
    function = None if shape_root is None else FunctionalStatement(shape_root=shape_root)
    return interpret_chord(
        TiMSChordInput(
            notes_ngen=source_notes,
            tonic_ngen=frame_tonic,
            mode=mode,
            bass_ngen=source_bass,
            analytical_root_ngen=source_root,
            analytical_root_sounded=(
                True if source_root is None else source_root in source_notes
            ),
            application_base_ngen=source_base,
            function=function,
            next_application_base_ngen=next_application_base_ngen,
            next_bass_ngen=next_bass_ngen,
        ),
        source_global_key_claim=global_claim,
        source_local_key_claim=local_claim,
        source_function_label=str(row.get("label", "")),
        source_local_tonic_ngen=frame_tonic,
        mode=mode,
        shape_root=shape_root,
        borrowed_from_mode=borrowed_from_mode,
        function_status=function_status,
        source_function_claimed=bool(numeral or special),
    )
