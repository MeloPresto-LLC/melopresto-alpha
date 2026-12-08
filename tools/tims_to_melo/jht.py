# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Interpret chord-symbol leaves from the published Jazz Harmony Treebank."""

from __future__ import annotations

from dataclasses import dataclass, replace
import re
from typing import Any, Mapping, Sequence

from tools.chord_normalizer.adapter import TiMSChordInput
from tools.chord_normalizer.normalize import FunctionalStatement
from tools.tims_to_melo.naming_seam import (
    ChordInterpretation,
    Reinterpret,
    KERNEL_STATUSES,
    function_shape,
    next_chord_contexts,
    interpret_chord,
    mode_relative_numeral,
)
from tools.tims_to_melo.source_frame import interpret_global_key, pitch_spelling_ngen


_SYMBOL_RE = re.compile(r"^([A-G](?:#|b)?)(.*)$")


@dataclass(frozen=True)
class JhtInterpretation:
    """One tree leaf interpreted as an inferred functional MeloPresto chord."""

    symbol: str
    mode: str
    interpretation: ChordInterpretation | None
    failure: str | None
    reinterpret: Reinterpret | None = None


def tree_leaves(node: Mapping[str, Any]) -> list[str]:
    children = node.get("children", [])
    if not children:
        return [str(node["label"])]
    leaves: list[str] = []
    for child in children:
        leaves.extend(tree_leaves(child))
    return leaves


def _intervals(suffix: str) -> tuple[list[int], str, bool]:
    """Return nGen intervals, Roman quality case, and dominant-shape inference."""
    if suffix in {"", "^"}:
        return [0, 4, 1], "I", False
    if suffix == "7":
        return [0, 4, 1, -2], "I", True
    if suffix == "^7":
        return [0, 4, 1, 5], "I", False
    if suffix == "6":
        return [0, 4, 1, 3], "I", False
    if suffix == "m":
        return [0, -3, 1], "i", False
    if suffix == "m7":
        return [0, -3, 1, -2], "i", False
    if suffix == "m6":
        return [0, -3, 1, 3], "i", False
    if suffix == "m^7":
        return [0, -3, 1, 5], "i", False
    if suffix == "%7":
        return [0, -3, -6, -2], "i", False
    if suffix == "o7":
        return [0, -3, -6, -9], "i", False
    if suffix == "sus":
        return [0, -1, 1], "I", False
    raise ValueError(f"unsupported Jazz Harmony Treebank suffix {suffix!r}")


def interpret_symbols(symbols: Sequence[str], key_claim: str) -> list[JhtInterpretation]:
    """Interpret the chords of one tune in order, each with its next chord."""
    rows = [interpret_symbol(symbol, key_claim) for symbol in symbols]
    following = next_chord_contexts([row.interpretation for row in rows])
    return [
        row if next_base is None else interpret_symbol(symbol, key_claim, next_application_base_ngen=next_base, next_bass_ngen=next_bass)
        for row, symbol, (next_base, next_bass) in zip(rows, symbols, following, strict=True)
    ]


def interpret_symbol(
    symbol: str, key_claim: str, *, next_application_base_ngen: int | None = None,
    next_bass_ngen: int | None = None,
) -> JhtInterpretation:
    normalized_key = key_claim.replace("-", "b")
    tonic_ngen, mode = interpret_global_key(normalized_key)
    match = _SYMBOL_RE.fullmatch(symbol)
    if match is None:
        return JhtInterpretation(symbol, mode, None, "invalid absolute chord symbol")
    root_spelling, suffix = match.groups()
    try:
        intervals, roman_case, dominant = _intervals(suffix)
        root_ngen = pitch_spelling_ngen(root_spelling)
        numeral = mode_relative_numeral(root_ngen, tonic_ngen, mode, roman_case)
        notes = [root_ngen + interval for interval in intervals]
        half_diminished = suffix == "%7"
        diminished = suffix == "o7"
        source_species = (
            "diminished"
            if diminished or half_diminished
            else "minor"
            if roman_case.islower()
            else "major"
        )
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
            elif diminished:
                # A diminished seventh chord is a stack of three m3s; the
                # symbol states no shape root.
                shape_root, borrowed, status = None, None, "symmetric_no_shape_root"
            elif dominant:
                shape_root, borrowed, status = (
                    "So",
                    None,
                    "inferred_applied_dominant_from_symbol_and_tonic",
                )
            else:
                shape_root, borrowed, status = function_shape(
                    numeral=numeral,
                    mode=str(frame_mode),
                    source_species=source_species,
                    diminished=diminished,
                    half_diminished=half_diminished,
                )
            function = (
                None
                if shape_root is None
                else FunctionalStatement(shape_root=shape_root)
            )
            interpretation = interpret_chord(
                TiMSChordInput(
                    notes_ngen=notes,
                    tonic_ngen=int(frame_tonic),
                    mode=str(frame_mode),
                    bass_ngen=root_ngen,
                    analytical_root_ngen=root_ngen,
                    analytical_root_sounded=True,
                    application_base_ngen=root_ngen,
                    function=function,
                    next_application_base_ngen=next_application_base_ngen,
                    next_bass_ngen=next_bass_ngen,
                ),
                source_global_key_claim=normalized_key,
                source_local_key_claim="i" if mode == "La-mode" else "I",
                source_function_label=symbol,
                source_local_tonic_ngen=int(frame_tonic),
                mode=str(frame_mode),
                shape_root=shape_root,
                borrowed_from_mode=borrowed,
                function_status=status,
                source_function_claimed=True,
            )
            if dominant:
                return replace(
                    interpretation,
                    function_status=(
                        "inferred_applied_dominant_from_symbol_and_tonic"
                    ),
                )
            if interpretation.function_status not in {
                "symmetric_no_shape_root",
                "contested",
                *KERNEL_STATUSES,
            }:
                return replace(
                    interpretation,
                    function_status="inferred_from_absolute_symbol_and_tonic",
                )
            return interpretation

        return JhtInterpretation(
            symbol, mode, reinterpret(), None, reinterpret=reinterpret
        )
    except ValueError as exc:
        return JhtInterpretation(symbol, mode, None, str(exc))
