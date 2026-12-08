# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Reproduce the released Key Modulation Dataset reference streams."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass
from fractions import Fraction
from pathlib import Path
import re
from typing import Any, Iterable


SOURCE_FAMILIES = (
    "aldwell",
    "kostka-payne",
    "reger",
    "rimsky-korsakov",
    "tchaikovsky",
)
_KEY_PREFIX = re.compile(r"^([A-Ga-g][#b-]*)(?:=>)?:([\s\S]+)$")


@dataclass(frozen=True)
class BenchmarkRecord:
    """One onset-aligned modulation and tonicization reference pair."""

    source_family: str
    example_id: str
    source_file: str
    ordinal: int
    offset: Fraction
    duration: Fraction
    annotation: str
    figure: str
    modulation_key: str
    tonicization_key: str
    key_declaration: bool
    initial_label: bool
    local_key_change: bool

    @property
    def is_tonicized(self) -> bool:
        return self.modulation_key != self.tonicization_key


def _fraction(value: Any) -> Fraction:
    if isinstance(value, Fraction):
        return value
    numerator = getattr(value, "numerator", None)
    denominator = getattr(value, "denominator", None)
    if numerator is not None and denominator is not None:
        return Fraction(int(numerator), int(denominator))
    return Fraction(str(value))


def _key_from_token(token: str) -> Any:
    from music21 import key

    if not token or token[0].upper() not in "ABCDEFG":
        raise ValueError(f"invalid benchmark key token {token!r}")
    mode = "minor" if token[0].islower() else "major"
    pitch_name = token[0].upper() + token[1:].replace("b", "-")
    return key.Key(pitch_name, mode)


def _annotated_onsets(score: Any, source: Path) -> list[tuple[Fraction, str]]:
    by_offset: dict[Fraction, str] = {}
    for item in score.flatten().notesAndRests:
        if not item.lyric:
            continue
        offset = _fraction(item.getOffsetInHierarchy(score))
        annotation = str(item.lyric).strip()
        previous = by_offset.get(offset)
        if previous is not None and previous != annotation:
            raise ValueError(
                f"conflicting benchmark labels at {source}:{offset}: {previous!r} and {annotation!r}"
            )
        by_offset[offset] = annotation
    if not by_offset:
        raise ValueError(f"benchmark file contains no harmonic labels: {source}")
    return sorted(by_offset.items())


def _parse_file(path: Path, family: str, root: Path) -> list[BenchmarkRecord]:
    from music21 import converter, roman

    score = converter.parse(str(path))
    labeled = _annotated_onsets(score, path)
    score_end = _fraction(score.highestTime)
    persistent_key = None
    previous_local_key = None
    records: list[BenchmarkRecord] = []
    for ordinal, (offset, annotation) in enumerate(labeled):
        figure = annotation
        match = _KEY_PREFIX.match(annotation)
        declaration = match is not None
        if match is not None:
            token, figure = match.groups()
            local_key = _key_from_token(token)
            if persistent_key is None or "=>:" in annotation:
                persistent_key = local_key
        else:
            if persistent_key is None:
                raise ValueError(f"benchmark file does not establish an initial key: {path}")
            local_key = persistent_key
        modulation_key = str(local_key)
        local_key_change = previous_local_key is not None and modulation_key != previous_local_key
        tonicization_key = modulation_key
        if "/" in figure:
            numeral = roman.RomanNumeral(figure, local_key)
            secondary = numeral.secondaryRomanNumeralKey
            if secondary is not None:
                tonicization_key = str(secondary)
        next_offset = labeled[ordinal + 1][0] if ordinal + 1 < len(labeled) else score_end
        duration = next_offset - offset
        if duration <= 0:
            raise ValueError(f"nonpositive benchmark label duration at {path}:{offset}")
        records.append(
            BenchmarkRecord(
                source_family=family,
                example_id=path.stem,
                source_file=str(path.relative_to(root)),
                ordinal=ordinal,
                offset=offset,
                duration=duration,
                annotation=annotation,
                figure=figure,
                modulation_key=modulation_key,
                tonicization_key=tonicization_key,
                key_declaration=declaration,
                initial_label=ordinal == 0,
                local_key_change=local_key_change,
            )
        )
        previous_local_key = modulation_key
    if not records[0].key_declaration:
        raise ValueError(f"first benchmark label is not a key declaration: {path}")
    return records


def parse_key_modulation_dataset(root: Path) -> tuple[BenchmarkRecord, ...]:
    """Parse every released Humdrum example into exact onset references."""
    root = root.resolve()
    records: list[BenchmarkRecord] = []
    for family in SOURCE_FAMILIES:
        folder = root / family
        if not folder.is_dir():
            raise FileNotFoundError(f"missing benchmark source family: {folder}")
        files = sorted(folder.glob("*.krn"))
        if not files:
            raise FileNotFoundError(f"benchmark source family has no kern files: {folder}")
        for path in files:
            records.extend(_parse_file(path, family, root))
    return tuple(records)


def _empty_counts() -> dict[str, int]:
    return {
        "files": 0,
        "onset_labels": 0,
        "key_declarations": 0,
        "post_initial_key_declarations": 0,
        "local_key_changes": 0,
        "tonicized_onsets": 0,
    }


def summarize_benchmark(records: Iterable[BenchmarkRecord]) -> dict[str, Any]:
    """Count released examples and the reference events encoded in them."""
    items = tuple(records)
    by_family: dict[str, dict[str, int]] = {
        family: _empty_counts() for family in SOURCE_FAMILIES
    }
    files: dict[str, set[str]] = defaultdict(set)
    for record in items:
        counts = by_family[record.source_family]
        files[record.source_family].add(record.source_file)
        counts["onset_labels"] += 1
        counts["key_declarations"] += int(record.key_declaration)
        counts["post_initial_key_declarations"] += int(
            record.key_declaration and not record.initial_label
        )
        counts["local_key_changes"] += int(record.local_key_change)
        counts["tonicized_onsets"] += int(record.is_tonicized)
    for family, family_files in files.items():
        by_family[family]["files"] = len(family_files)
    totals = _empty_counts()
    for counts in by_family.values():
        for name, value in counts.items():
            totals[name] += value
    return {"totals": totals, "by_source_family": by_family}
