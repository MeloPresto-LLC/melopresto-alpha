# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Interpret the published de Clercq--Temperley RockCorpus format."""

from __future__ import annotations

from dataclasses import dataclass
import re
from typing import Iterable, Mapping

from tools.chord_normalizer import tables
from tools.chord_normalizer.adapter import TiMSChordInput
from tools.chord_normalizer.normalize import FunctionalStatement
from tools.tims_to_melo.naming_seam import (
    ChordInterpretation,
    Reinterpret,
    function_shape,
    next_chord_contexts,
    interpret_chord,
    mode_relative_numeral,
)
from tools.tims_to_melo.source_frame import interpret_global_key, interpret_local_key


_STREAM_RE = re.compile(r"\[[^]]+\]|\||\.|[^\s|.]+")
_PITCH_MARKER_RE = re.compile(r"^\[([A-G](?:#|b)?)\]$")
_ROMAN_RE = re.compile(r"^([#b]*)([ivIV]+)([^/]*?)(?:/([#b]*[ivIV]+(?:/[#b]*[ivIV]+)*))?$")
@dataclass(frozen=True)
class RockToken:
    """One expanded published chord annotation and its source frame."""

    ordinal: int
    source_key_claim: str
    label: str


@dataclass(frozen=True)
class ModeDecision:
    """An inferred MeloPresto mode for a RockCorpus token."""

    mode: str
    status: str
    alternatives: tuple[str, ...]


@dataclass(frozen=True)
class RockInterpretation:
    """A parsed RockCorpus chord or an explicit adapter refusal."""

    token: RockToken
    mode_decision: ModeDecision
    interpretation: ChordInterpretation | None
    failure: str | None
    reinterpret: Reinterpret | None = None


@dataclass(frozen=True)
class RockSuffix:
    """One typed reading of the Corpus's subcategorical suffix dialect."""

    quality: str
    seventh: str | None
    inversion: int | None
    extension: str | None
    added_extension: int | None
    alterations: tuple[str, ...]
    special_surface: str | None = None


def parse_expanded(text: str) -> list[RockToken]:
    """Extract chord annotations while retaining bracketed pitch-frame changes."""
    text = "\n".join(
        line for line in text.splitlines()
        if not line.startswith("Warning:") and not line.lstrip().startswith("%")
    )
    current_key: str | None = None
    rows: list[RockToken] = []
    ordinal = 0
    for raw in _STREAM_RE.findall(text):
        marker = _PITCH_MARKER_RE.fullmatch(raw)
        if marker is not None:
            current_key = marker.group(1)
            continue
        if raw in {"|", ".", "R"} or raw.startswith("["):
            continue
        if current_key is None:
            raise ValueError("expanded analysis has a chord before its first pitch-frame marker")
        rows.append(RockToken(ordinal=ordinal, source_key_claim=current_key, label=raw))
        ordinal += 1
    return rows


def _tonic_quality(label: str) -> str | None:
    match = _ROMAN_RE.fullmatch(label)
    if match is None or match.group(1) or match.group(4):
        return None
    numeral = match.group(2)
    if numeral.upper() != "I":
        return None
    return "Do-mode" if numeral.isupper() else "La-mode"


def infer_modes(tokens: Iterable[RockToken]) -> list[ModeDecision]:
    """Infer mode from nearest published tonic-quality evidence within each key span.

    RockCorpus's own format declares that bracketed pitch names do not encode
    major/minor. A tie or a span with no tonic-quality evidence remains explicit.
    """
    rows = list(tokens)
    decisions: list[ModeDecision] = []
    start = 0
    while start < len(rows):
        end = start + 1
        while end < len(rows) and rows[end].source_key_claim == rows[start].source_key_claim:
            end += 1
        span = rows[start:end]
        evidence = [(index, mode) for index, row in enumerate(span) if (mode := _tonic_quality(row.label))]
        for index, _ in enumerate(span):
            if not evidence:
                decisions.append(
                    ModeDecision("Do-mode", "inferred_without_tonic_evidence", ("Do-mode", "La-mode"))
                )
                continue
            distances = [(abs(index - evidence_index), evidence_index, mode) for evidence_index, mode in evidence]
            nearest_distance = min(item[0] for item in distances)
            nearest_modes = {item[2] for item in distances if item[0] == nearest_distance}
            if len(nearest_modes) == 1:
                decisions.append(ModeDecision(nearest_modes.pop(), "inferred_from_nearest_tonic_quality", ()))
            else:
                decisions.append(
                    ModeDecision("Do-mode", "contested_equidistant_tonic_quality", tuple(sorted(nearest_modes)))
                )
        start = end
    return decisions


def _degree_root(tonic_ngen: int, mode: str, accidental: str, numeral: str) -> int:
    token = accidental + numeral
    return interpret_local_key(tonic_ngen, mode, token)[0]


def _parse_suffix(numeral: str, suffix: str) -> tuple[RockSuffix | None, str | None]:
    """Parse quality, inversion, extension, and alteration without erasing them."""
    if any(character in suffix for character in "(){}[]@"):
        return None, "nonstandard suffix delimiter"
    if suffix == "11" and numeral == "V":
        return RockSuffix("major", None, None, None, None, (), "documented_v11"), None
    added = None
    added_match = re.search(r"\+(9|11)$", suffix)
    if added_match:
        added = int(added_match.group(1))
        suffix = suffix[: added_match.start()]
    elif "+" in suffix:
        return None, "unsupported plus-sign suffix"
    alteration = None
    for marker in ("#9", "b9", "b5"):
        if suffix.endswith(marker):
            alteration = marker
            suffix = suffix[: -len(marker)]
            break
    extension = None
    if suffix.endswith("11"):
        extension = "11"
        suffix = suffix[:-2]
    elif suffix.endswith("9"):
        extension = "9"
        suffix = suffix[:-1]
    diminished = "o" in suffix or "x" in suffix or "h" in suffix
    augmented = "a" in suffix
    suspended = "s" in suffix
    if sum((diminished, augmented, suspended)) > 1:
        return None, "conflicting quality markers"
    seventh_figure = next((figure for figure in ("65", "43", "42", "7") if figure in suffix), None)
    inversion = None
    if "65" in suffix or ("6" in suffix and "64" not in suffix):
        inversion = 1
    elif "43" in suffix or "64" in suffix:
        inversion = 2
    elif "42" in suffix:
        inversion = 3
    cleaned = suffix
    for marker in ("65", "64", "43", "42", "7", "6", "o", "x", "h", "a", "d", "s2", "s4", "s"):
        cleaned = cleaned.replace(marker, "")
    if cleaned:
        return None, f"unsupported suffix residue {cleaned!r}"
    quality = (
        "suspended2" if suspended and "2" in suffix
        else "suspended4" if suspended and "4" in suffix
        else "diminished" if diminished
        else "augmented" if augmented
        else "major" if numeral.isupper()
        else "minor"
    )
    if suspended and quality not in {"suspended2", "suspended4"}:
        return None, "suspension lacks a supported degree"
    seventh = None
    implies_seventh = seventh_figure is not None or extension in {"9", "11"} or alteration in {"#9", "b9"}
    if implies_seventh:
        seventh = (
            "diminished" if "x" in suffix
            else "minor" if "h" in suffix or numeral.islower() or "d" in suffix or numeral.upper() == "V" or alteration in {"#9", "b9"}
            else "major"
        )
    return RockSuffix(
        quality=quality,
        seventh=seventh,
        inversion=inversion,
        extension=extension,
        added_extension=added,
        alterations=() if alteration is None else (alteration,),
    ), None


def _quality_intervals(numeral: str, suffix: str) -> tuple[list[int], int | None, str | None]:
    """Return spelled nGen intervals, inversion member index, and refusal reason."""
    parsed, failure = _parse_suffix(numeral, suffix)
    if parsed is None:
        return [], None, failure
    if parsed.special_surface == "documented_v11":
        return [-2, 2, -1, 0], None, None
    intervals = {
        "suspended2": [0, 2, 1],
        "suspended4": [0, -1, 1],
        "diminished": [0, -3, -6],
        "augmented": [0, 4, 8],
        "major": [0, 4, 1],
        "minor": [0, -3, 1],
    }[parsed.quality]
    if "b5" in parsed.alterations:
        intervals = [-6 if value == 1 else value for value in intervals]
    if parsed.seventh is not None:
        intervals.append({"major": 5, "minor": -2, "diminished": -9}[parsed.seventh])
    if parsed.extension in {"9", "11"}:
        intervals.append(2)
    if parsed.extension == "11":
        intervals.append(-1)
    if "#9" in parsed.alterations:
        intervals.append(9)
    if "b9" in parsed.alterations:
        intervals.append(-5)
    if parsed.added_extension == 9:
        intervals.append(2)
    if parsed.added_extension == 11:
        intervals.append(-1)
    return intervals, parsed.inversion, None


def interpret_token(
    token: RockToken,
    decision: ModeDecision,
    *,
    analyst_code: str | None = None,
    next_application_base_ngen: int | None = None,
    next_bass_ngen: int | None = None,
) -> RockInterpretation:
    match = _ROMAN_RE.fullmatch(token.label)
    if match is None:
        return RockInterpretation(token, decision, None, "label is outside documented Roman syntax")
    accidental, numeral, suffix, relative_root = match.groups()
    if token.label == "I#9":
        return RockInterpretation(
            token,
            decision,
            None,
            "I#9 requires song-specific reviewed surface evidence",
        )
    if "+" in suffix and token.label not in {"V+11", "bIII+9"}:
        return RockInterpretation(
            token,
            decision,
            None,
            "added extensions are limited to reviewed Rock dialect forms",
        )
    if (
        "+" not in suffix
        and suffix.endswith("11")
        and token.label not in {"V11", "V11/IV", "ii11", "v11"}
    ):
        return RockInterpretation(
            token,
            decision,
            None,
            "bare elevenths are limited to reviewed Rock dialect forms",
        )
    accepted_alterations = {
        "Id7#9": "#9",
        "V7b9": "b9",
        "bVIb5": "b5",
        "bVb5": "b5",
    }
    alteration = next(
        (marker for marker in ("#9", "b9", "b5") if marker in suffix), None
    )
    if alteration is not None and accepted_alterations.get(token.label) != alteration:
        return RockInterpretation(
            token,
            decision,
            None,
            "altered extensions are limited to reviewed Rock dialect forms",
        )
    if "+" in suffix and analyst_code != "tdc":
        return RockInterpretation(
            token,
            decision,
            None,
            "plus extensions are scoped to Trevor de Clercq's Rock dialect",
        )
    if suffix == "11" and numeral == "ii" and analyst_code != "tdc":
        return RockInterpretation(
            token,
            decision,
            None,
            "ii11 is scoped to Trevor de Clercq's Rock dialect",
        )
    if suffix == "11" and numeral == "v" and analyst_code != "dt":
        return RockInterpretation(
            token,
            decision,
            None,
            "v11 is scoped to David Temperley's Rock dialect",
        )
    try:
        source_key = token.source_key_claim.lower() if decision.mode == "La-mode" else token.source_key_claim
        tonic_ngen, mode = interpret_global_key(source_key)
        harmonic_tonic = tonic_ngen
        harmonic_mode = "Do-mode"
        if relative_root:
            harmonic_tonic, harmonic_mode = interpret_local_key(tonic_ngen, "Do-mode", relative_root)
        root = _degree_root(harmonic_tonic, harmonic_mode, accidental, numeral)
        intervals, inversion, failure = _quality_intervals(numeral, suffix)
        if failure:
            return RockInterpretation(token, decision, None, failure)
        notes = [root + interval for interval in intervals]
        bass = root if inversion is None else notes[inversion]
        functional_numeral = (
            accidental + numeral
            if relative_root
            else mode_relative_numeral(root, tonic_ngen, mode, numeral)
        )
        diminished = any(marker in suffix for marker in ("o", "x"))
        half_diminished = "h" in suffix
        augmented = "a" in suffix
        source_species = (
            "diminished"
            if diminished or half_diminished
            else "augmented"
            if augmented
            else "major"
            if numeral.isupper()
            else "minor"
        )
        seventh_shape = (
            numeral.isupper()
            and any(figure in suffix for figure in ("7", "65", "43", "42"))
        )
        # A diminished seventh chord is a stack of three m3s; the source
        # states no shape root for it.
        fully_diminished_seventh = sorted(set(intervals)) == [-9, -6, -3, 0]

        def reinterpret(
            *,
            frame_override: tuple[int, str] | None = None,
            shape_root_override: str | None = None,
        ) -> ChordInterpretation:
            frame_tonic, frame_mode = (
                (tonic_ngen, mode) if frame_override is None else frame_override
            )
            if shape_root_override is None and fully_diminished_seventh:
                shape_root, borrowed, status = None, None, "symmetric_no_shape_root"
            elif shape_root_override is None:
                shape_root, borrowed, status = function_shape(
                    numeral=functional_numeral,
                    mode=frame_mode,
                    source_species=source_species,
                    relative_root=bool(relative_root),
                    diminished=diminished,
                    half_diminished=half_diminished,
                    augmented=augmented,
                    seventh_shape=seventh_shape,
                )
            else:
                shape_root, borrowed, status = (
                    shape_root_override,
                    None,
                    "reviewed_override",
                )
            function = (
                None
                if shape_root is None
                else FunctionalStatement(shape_root=shape_root)
            )
            return interpret_chord(
                TiMSChordInput(
                    notes_ngen=notes,
                    tonic_ngen=int(frame_tonic),
                    mode=str(frame_mode),
                    bass_ngen=bass,
                    analytical_root_ngen=root,
                    analytical_root_sounded=root in notes,
                    application_base_ngen=root,
                    function=function,
                    next_application_base_ngen=next_application_base_ngen,
                    next_bass_ngen=next_bass_ngen,
                ),
                source_global_key_claim=source_key,
                source_local_key_claim="i" if decision.mode == "La-mode" else "I",
                source_function_label=token.label,
                source_local_tonic_ngen=int(frame_tonic),
                mode=str(frame_mode),
                shape_root=shape_root,
                borrowed_from_mode=borrowed,
                function_status=status,
                source_function_claimed=True,
            )

        return RockInterpretation(
            token, decision, reinterpret(), None, reinterpret=reinterpret
        )
    except (IndexError, KeyError, ValueError) as exc:
        return RockInterpretation(token, decision, None, str(exc))


def adopted_source_surface(
    row: RockInterpretation, adoption: Mapping[str, object]
) -> ChordInterpretation:
    """Interpret a reviewed exact surface without inventing a function."""
    members = tuple(sorted(set(int(value) for value in adoption["members_relative"])))
    root = adoption.get("root_relative")
    bass = adoption.get("bass_relative")
    root = None if root is None else int(root)
    bass = None if bass is None else int(bass)
    shape_root = adoption.get("shape_root")
    source_key = (
        row.token.source_key_claim.lower()
        if row.mode_decision.mode == "La-mode"
        else row.token.source_key_claim
    )
    tonic_ngen, mode = interpret_global_key(source_key)
    frame_offset = tonic_ngen - tables.class_ngen(tables.mode_tonic(mode))

    def source_value(value: int | None) -> int | None:
        return None if value is None else value + frame_offset

    function = (
        None
        if shape_root is None
        else FunctionalStatement(shape_root=str(shape_root))
    )
    return interpret_chord(
        TiMSChordInput(
            notes_ngen=[value + frame_offset for value in members],
            tonic_ngen=tonic_ngen,
            mode=mode,
            bass_ngen=source_value(bass),
            analytical_root_ngen=source_value(root),
            analytical_root_sounded=root in members if root is not None else False,
            application_base_ngen=source_value(root),
            function=function,
        ),
        source_global_key_claim=source_key,
        source_local_key_claim="i" if row.mode_decision.mode == "La-mode" else "I",
        source_function_label=row.token.label,
        source_local_tonic_ngen=tonic_ngen,
        mode=mode,
        shape_root=None if shape_root is None else str(shape_root),
        borrowed_from_mode=None,
        function_status=(
            "adjudicated_source_surface"
            if shape_root is not None
            else "adjudicated_surface_no_shape"
        ),
        source_function_claimed=True,
    )


def interpret_expanded(
    text: str,
    *,
    mode_overrides: Mapping[int, str] | None = None,
    analyst_code: str | None = None,
) -> list[RockInterpretation]:
    tokens = parse_expanded(text)
    decisions = infer_modes(tokens)
    if mode_overrides:
        decisions = [
            decision
            if token.ordinal not in mode_overrides
            else ModeDecision(
                mode_overrides[token.ordinal],
                "adjudicated_contextual_mode",
                tuple(
                    sorted(
                        {
                            *decision.alternatives,
                            decision.mode,
                        }
                        - {mode_overrides[token.ordinal]}
                    )
                ),
            )
            for token, decision in zip(tokens, decisions, strict=True)
        ]
    rows = [
        interpret_token(token, decision, analyst_code=analyst_code)
        for token, decision in zip(tokens, decisions, strict=True)
    ]
    # The Kernel reads the next chord when the source states no shape root.
    following = next_chord_contexts([row.interpretation for row in rows])
    return [
        row
        if next_base is None
        else interpret_token(token, decision, analyst_code=analyst_code, next_application_base_ngen=next_base, next_bass_ngen=next_bass)
        for row, token, decision, (next_base, next_bass) in zip(rows, tokens, decisions, following, strict=True)
    ]
