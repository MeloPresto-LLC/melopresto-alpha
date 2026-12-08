# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Lossless occurrence indexing in exact written-score whole-note coordinates.

This module reads MusicXML timing and identity, never musical pitch arithmetic.
Adapters retain the original XML; the index does not reconstruct the score.
"""

from __future__ import annotations

from dataclasses import asdict, dataclass, replace
from fractions import Fraction
import re
from typing import Any

from lxml import etree


class ScoreMapError(ValueError):
    """The source cannot supply an unambiguous exact occurrence map."""


def rational(value: Fraction) -> dict[str, int]:
    return {"numerator": value.numerator, "denominator": value.denominator}


def read_rational(value: dict[str, int]) -> Fraction:
    if set(value) != {"numerator", "denominator"} or any(type(v) is not int for v in value.values()):
        raise ScoreMapError("time requires integer numerator and denominator")
    if value["denominator"] <= 0:
        raise ScoreMapError("time denominator must be positive")
    result = Fraction(value["numerator"], value["denominator"])
    if rational(result) != value:
        raise ScoreMapError("time must be reduced")
    return result


@dataclass(frozen=True)
class NoteAnchor:
    id: str
    part: str
    voice: str
    staff: int
    measure: int
    measure_number: str
    order: int
    at: Fraction
    duration: Fraction
    kind: str
    grace: bool
    chord: bool
    ties: tuple[str, ...]
    pitch: dict[str, Any] | None


class SoundingNotes:
    """Visit half-open intervals in onset order, retaining original part and note order."""

    def __init__(self, notes):
        self.pending = sorted(
            ((n.at, i, n.at + n.duration, n) for i, n in enumerate(notes)
             if n.kind == 'pitch' and n.duration > 0), reverse=True)
        self.active = {}
        self.start = None

    def __call__(self, start, stop):
        if self.start is not None and start < self.start:
            raise ValueError("sounding-note queries must advance in onset order")
        self.start = start
        while self.pending and self.pending[-1][0] < stop:
            _, i, end, note = self.pending.pop()
            self.active[i] = (end, note)
        self.active = {i: pair for i, pair in self.active.items() if pair[0] > start}
        return [note for _, (_, note) in sorted(self.active.items()) if note.at < stop]


@dataclass(frozen=True)
class MeasureAnchor:
    part: str
    ordinal: int
    number: str
    at: Fraction
    duration: Fraction


@dataclass(frozen=True)
class ScoreMap:
    notes: tuple[NoteAnchor, ...]
    measures: tuple[MeasureAnchor, ...]
    duration: Fraction

    def to_json(self) -> dict[str, Any]:
        def encode(value: Any) -> Any:
            if isinstance(value, Fraction):
                return rational(value)
            if isinstance(value, dict):
                return {k: encode(v) for k, v in value.items()}
            if isinstance(value, (tuple, list)):
                return [encode(v) for v in value]
            return value
        return encode(asdict(self))


def _integer(text: str | None, field: str, *, minimum: int | None = None) -> int:
    if text is None or not re.fullmatch(r"[+-]?\d+", text.strip()):
        raise ScoreMapError(f"{field} requires an integer")
    value = int(text)
    if minimum is not None and value < minimum:
        raise ScoreMapError(f"{field} must be at least {minimum}")
    return value


def index_musicxml(source: bytes) -> ScoreMap:
    parser = etree.XMLParser(resolve_entities=False, no_network=True)
    try:
        root = etree.fromstring(source, parser)
    except etree.XMLSyntaxError as exc:
        raise ScoreMapError(f"invalid MusicXML: {exc}") from exc
    if root.tag != "score-partwise":
        raise ScoreMapError("exact map requires standard score-partwise MusicXML")
    if any(isinstance(e, etree._Entity) for e in root.iter()):
        raise ScoreMapError("unexpanded entity in score")
    parts = root.findall("part")
    if not parts:
        raise ScoreMapError("score has no parts")
    part_ids = [p.get("id") for p in parts]
    if any(not p for p in part_ids) or len(set(part_ids)) != len(parts):
        raise ScoreMapError("missing or duplicate part identity")
    declared = [p.get("id") for p in root.findall("part-list/score-part")]
    if declared != part_ids:
        raise ScoreMapError("part-list does not match score parts")
    measure_numbers = [m.get("number", "") for m in parts[0].findall("measure")]
    if not measure_numbers:
        raise ScoreMapError("score has no measures")
    note_ids: set[str] = set()
    part_data = []
    widths = [Fraction(0) for _ in measure_numbers]
    for part in parts:
        part_id = part.get("id")
        measures = part.findall("measure")
        if [m.get("number", "") for m in measures] != measure_numbers:
            raise ScoreMapError(f"measure alignment differs in part {part_id}; normalize explicitly")
        divisions = None
        indexed = []
        for mi, measure in enumerate(measures, 1):
            cursor = Fraction(0)
            extent = Fraction(0)
            previous_note = None
            order = 0
            for element in measure:
                if element.tag == "attributes":
                    values = element.findall("divisions")
                    if len(values) > 1:
                        raise ScoreMapError("duplicate divisions")
                    if values:
                        divisions = _integer(values[0].text, "divisions", minimum=1)
                elif element.tag in {"backup", "forward", "note"}:
                    if divisions is None:
                        raise ScoreMapError("missing divisions before timed event")
                    grace = element.find("grace") is not None
                    duration_text = element.findtext("duration")
                    if grace and duration_text is not None:
                        raise ScoreMapError("grace note must not acquire a duration")
                    duration = Fraction(0) if grace else Fraction(_integer(duration_text, "duration", minimum=1), 4 * divisions)
                    if element.tag in {"backup", "forward"}:
                        cursor += duration * (-1 if element.tag == "backup" else 1)
                        if cursor < 0:
                            raise ScoreMapError("backup moves before measure beginning")
                        extent = max(extent, cursor)
                        previous_note = None
                        continue
                    order += 1
                    voice = element.findtext("voice", "1")
                    staff = _integer(element.findtext("staff", "1"), "staff", minimum=1)
                    chord = element.find("chord") is not None
                    if chord:
                        if previous_note is None or previous_note.voice != voice or previous_note.grace != grace:
                            raise ScoreMapError("chord note has no preceding note in the same voice and grace group")
                        at = previous_note.at
                        if duration > previous_note.duration:
                            raise ScoreMapError("chord member exceeds preceding note duration")
                    else:
                        at = cursor
                        cursor += duration
                    kinds = [kind for kind in ("pitch", "rest", "unpitched") if element.find(kind) is not None]
                    if len(kinds) != 1:
                        raise ScoreMapError("note requires exactly one pitch, rest or unpitched identity")
                    kind = kinds[0]
                    pitch = None
                    if kind == "pitch":
                        pitch = {"step": element.findtext("pitch/step"), "alter": element.findtext("pitch/alter", "0"), "octave": element.findtext("pitch/octave")}
                        if pitch["step"] not in set("ABCDEFG") or pitch["octave"] is None:
                            raise ScoreMapError("incomplete standard pitch")
                    identity = element.get("id") or f"{part_id}:m{mi}:n{order}"
                    if identity in note_ids:
                        raise ScoreMapError(f"duplicate note identity {identity}")
                    note_ids.add(identity)
                    note = NoteAnchor(identity, part_id, voice, staff, mi, measure_numbers[mi - 1], order, at, duration, kind, grace, chord, tuple(t.get("type", "") for t in element.findall("tie")), pitch)
                    indexed.append(note)
                    previous_note = note
                    extent = max(extent, at + duration, cursor)
            widths[mi - 1] = max(widths[mi - 1], extent)
        part_data.append((part_id, indexed))
    starts = []
    total = Fraction(0)
    for width in widths:
        if width <= 0:
            raise ScoreMapError("empty measure requires explicit timing normalization")
        starts.append(total)
        total += width
    notes = []
    mapped_measures = []
    for part_id, indexed in part_data:
        notes.extend(replace(n, at=n.at + starts[n.measure - 1]) for n in indexed)
        mapped_measures.extend(MeasureAnchor(part_id, i + 1, number, start, width) for i, (number, start, width) in enumerate(zip(measure_numbers, starts, widths)))
    return ScoreMap(tuple(notes), tuple(mapped_measures), total)
