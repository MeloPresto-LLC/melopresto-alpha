# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Lyric enrichment for the pre-analyzed SATB converter.

Restores the sung text of a fixed work from a manifest-selected source: either an encoded donor
setting (MuseScore 3 ``.mscx`` or MusicXML) whose musical events are proven equivalent to the target,
or a syllabified text whose syllables are aligned to one voice under hard musical constraints.
The layer never searches for sources itself; every source arrives hashed from the lyric-source manifest.
"""

from __future__ import annotations

from dataclasses import dataclass, field, replace
from fractions import Fraction
import hashlib
import json
import math
from pathlib import Path

import re
from typing import Any, Iterable
import zipfile

from lxml import etree


RECEIPT_SCHEMA = "melo.satb100-lyric-alignment-receipt.v1"
VOICE_NAMES = ("soprano", "alto", "tenor", "bass")
DEFAULT_TEXT_THRESHOLDS: dict[str, float] = {
    # Fixed before the corpus run from the reviewed examples (Goudimel psalms 1, 3, 54 and the synthetic tests):
    # only melismas carry gating cost (0.75 when the covered note is rhythmically subordinate, 3.0 otherwise), so at
    # most two evidenced melismas pass; line-boundary evidence only breaks ties and is reported as flags; the
    # runner-up path must be at least one full melisma-unit worse; confidence is 1 / (1 + gating cost).
    "maximum_cost": 1.5,
    "minimum_margin": 1.0,
    "minimum_confidence": 0.4,
}
MSCX_DURATIONS = {
    "longa": Fraction(16),
    "breve": Fraction(8),
    "whole": Fraction(4),
    "half": Fraction(2),
    "quarter": Fraction(1),
    "eighth": Fraction(1, 2),
    "16th": Fraction(1, 4),
    "32nd": Fraction(1, 8),
    "64th": Fraction(1, 16),
}
STEP_SEMITONES = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


class LyricRefusal(Exception):
    """A lyric restoration that must be refused rather than forced."""


@dataclass(frozen=True)
class Lyric:
    verse: int
    text: str
    syllabic: str = "single"
    extend: bool = False


@dataclass(frozen=True)
class SoundedEvent:
    """One sounded musical event (tied notes merged) or rest in one voice."""

    index: int
    onset: Fraction
    duration: Fraction
    midis: tuple[int, ...]
    lyrics: tuple[Lyric, ...] = ()
    notated_count: int = 1
    fermata: bool = False
    measure: int = 0

    @property
    def is_rest(self) -> bool:
        return not self.midis

    @property
    def midi(self) -> int | None:
        return max(self.midis) if self.midis else None


@dataclass
class PartEvents:
    events: list[SoundedEvent]
    carriers: list[etree._Element | None]
    notes: list[list[etree._Element]]
    repeats: list[dict[str, Any]] = field(default_factory=list)
    existing_lyric_count: int = 0
    voices: set[str] = field(default_factory=set)


@dataclass
class DonorScore:
    path: Path
    sha256: str
    voices: dict[str, list[SoundedEvent]]
    voice_mapping: dict[str, str]
    repeats: list[dict[str, Any]]
    unfolded: bool
    verse_structure: dict[str, Any]
    normalizations: list[dict[str, Any]] = field(default_factory=list)


@dataclass
class EventAlignment:
    accepted: bool
    refusal: str | None
    transposition: int
    duration_scale: Fraction
    pairs: list[tuple[int, int]]
    event_count: int
    notation_differences: list[str]
    diagnostics: dict[str, Any]

    def as_dict(self) -> dict[str, Any]:
        return {
            "accepted": self.accepted,
            "refusal": self.refusal,
            "transposition_semitones": self.transposition,
            "duration_scale": str(self.duration_scale),
            "matched_event_count": len(self.pairs),
            "event_count": self.event_count,
            "notation_differences": list(self.notation_differences),
            **self.diagnostics,
        }


@dataclass(frozen=True)
class InsertedLyric:
    note: etree._Element
    lyric: Lyric


@dataclass(frozen=True)
class Syllable:
    text: str
    syllabic: str
    line: int
    word: str
    elided_final_vowel: bool = False


@dataclass
class Stanza:
    lines: list[list[Syllable]]
    normalizations: list[dict[str, Any]]

    @property
    def syllables(self) -> list[Syllable]:
        return [syllable for line in self.lines for syllable in line]


@dataclass
class TextAlignment:
    accepted: bool
    refusal: str | None
    assignments: list[tuple[int, int]]
    cost: float
    runner_up_cost: float | None
    margin: float
    confidence: float
    melisma_events: list[int]
    alternatives: list[dict[str, Any]]
    constraint_report: list[dict[str, Any]]

    def as_dict(self) -> dict[str, Any]:
        return {
            "accepted": self.accepted,
            "refusal": self.refusal,
            "assignment_count": len(self.assignments),
            "cost": round(self.cost, 4),
            "runner_up_cost": None if self.runner_up_cost is None else round(self.runner_up_cost, 4),
            "margin": round(self.margin, 4) if math.isfinite(self.margin) else "infinite",
            "confidence": round(self.confidence, 4),
            "melisma_events": list(self.melisma_events),
            "alternatives": list(self.alternatives),
            "constraints": list(self.constraint_report),
        }


# --- hashing and source authority -------------------------------------------


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def verify_source_hash(path: Path, expected_sha256: str) -> str:
    actual = sha256_of(path)
    if actual != expected_sha256:
        raise LyricRefusal(f"lyric source sha256 mismatch for {path}: manifest {expected_sha256}, file {actual}")
    return actual


# --- MuseScore 3 donor reading ------------------------------------------------


def _mscx_duration(element: etree._Element, measure_quarters: Fraction) -> Fraction:
    duration_type = (element.findtext("durationType") or "").strip()
    if duration_type == "measure":
        return measure_quarters
    if duration_type not in MSCX_DURATIONS:
        raise LyricRefusal(f"unsupported MuseScore duration type {duration_type!r}")
    base = MSCX_DURATIONS[duration_type]
    dots = int((element.findtext("dots") or "0").strip() or "0")
    total = base
    part = base
    for _ in range(dots):
        part /= 2
        total += part
    return total


def _mscx_lyrics(chord: etree._Element) -> tuple[Lyric, ...]:
    lyrics = []
    for item in chord.findall("Lyrics"):
        text = "".join(item.find("text").itertext()) if item.find("text") is not None else ""
        verse = int((item.findtext("no") or "0").strip() or "0") + 1
        syllabic = (item.findtext("syllabic") or "single").strip()
        ticks = (item.findtext("ticks") or item.findtext("ticks_f") or "").strip()
        extend = False
        if ticks:
            try:
                extend = Fraction(ticks) > 0
            except (ValueError, ZeroDivisionError):
                extend = True
        lyrics.append(Lyric(verse=verse, text=text.strip(), syllabic=syllabic, extend=extend))
    return tuple(sorted(lyrics, key=lambda lyric: lyric.verse))


def _read_mscx_staff(staff: etree._Element) -> tuple[list[list[dict[str, Any]]], list[dict[str, Any]], list[Fraction]]:
    """Return per-voice notated event lists, repeat marks, and measure lengths for one MSCX staff."""
    voices: list[list[dict[str, Any]]] = [[], []]
    repeats: list[dict[str, Any]] = []
    measure_lengths: list[Fraction] = []
    time_signature = Fraction(4)
    measure_start = Fraction(0)
    for measure_index, measure in enumerate(item for item in staff if item.tag == "Measure"):
        for signature in measure.iter("TimeSig"):
            time_signature = Fraction(4) * Fraction(int(signature.findtext("sigN")), int(signature.findtext("sigD")))
        length = time_signature
        if measure.get("len"):
            length = Fraction(4) * Fraction(measure.get("len"))
        measure_lengths.append(length)
        if measure.find("startRepeat") is not None:
            repeats.append({"kind": "start", "measure": measure_index})
        end_repeat = measure.find("endRepeat")
        if end_repeat is not None:
            repeats.append({"kind": "end", "measure": measure_index, "count": int((end_repeat.text or "2").strip() or "2")})
        if measure.find(".//Volta") is not None or measure.find(".//Tuplet") is not None:
            raise LyricRefusal("donor uses voltas or tuplets, which the lyric transfer does not model")
        for voice_index, voice in enumerate(item for item in measure if item.tag == "voice"):
            while len(voices) <= voice_index:
                voices.append([])
            cursor = measure_start
            for element in voice:
                if element.tag == "Chord":
                    duration = _mscx_duration(element, length)
                    notes = element.findall("Note")
                    midis = tuple(sorted(int(note.findtext("pitch")) for note in notes))
                    tie_start = any(note.find("Spanner[@type='Tie']/next") is not None for note in notes)
                    tie_stop = any(note.find("Spanner[@type='Tie']/prev") is not None for note in notes)
                    voices[voice_index].append(
                        {
                            "onset": cursor,
                            "duration": duration,
                            "midis": midis,
                            "lyrics": _mscx_lyrics(element),
                            "tie_start": tie_start,
                            "tie_stop": tie_stop,
                            "fermata": False,
                            "measure": measure_index,
                        }
                    )
                    cursor += duration
                elif element.tag == "Rest":
                    duration = _mscx_duration(element, length)
                    voices[voice_index].append(
                        {
                            "onset": cursor,
                            "duration": duration,
                            "midis": (),
                            "lyrics": (),
                            "tie_start": False,
                            "tie_stop": False,
                            "fermata": False,
                            "measure": measure_index,
                        }
                    )
                    cursor += duration
                elif element.tag == "Fermata" and voices[voice_index]:
                    pass
                elif element.tag in {"Tuplet", "Volta"}:
                    raise LyricRefusal(f"donor uses {element.tag}, which the lyric transfer does not model")
        measure_start += length
    return voices, repeats, measure_lengths


def _merge_ties(notated: list[dict[str, Any]]) -> list[SoundedEvent]:
    events: list[SoundedEvent] = []
    pending_tie = False
    for item in notated:
        if pending_tie and events and not events[-1].is_rest and item["midis"] and set(item["midis"]) == set(events[-1].midis):
            previous = events[-1]
            events[-1] = SoundedEvent(
                index=previous.index,
                onset=previous.onset,
                duration=previous.duration + item["duration"],
                midis=previous.midis,
                lyrics=previous.lyrics + tuple(lyric for lyric in item["lyrics"] if lyric not in previous.lyrics),
                notated_count=previous.notated_count + 1,
                fermata=previous.fermata or item["fermata"],
                measure=previous.measure,
            )
        else:
            events.append(
                SoundedEvent(
                    index=len(events),
                    onset=item["onset"],
                    duration=item["duration"],
                    midis=tuple(item["midis"]),
                    lyrics=tuple(item["lyrics"]),
                    notated_count=1,
                    fermata=item["fermata"],
                    measure=item["measure"],
                )
            )
        pending_tie = bool(item["tie_start"])
    return events


_STANZA_PREFIX = re.compile(r"^(\d{1,2})\.\s*")


def _strip_stanza_prefixes(voices: dict[str, list[dict[str, Any]]]) -> list[dict[str, Any]]:
    """Breitkopf prints the stanza number inside the first syllable ("1. Mache"); strip it and record the fact."""
    normalizations = []
    for name, notated in voices.items():
        seen: set[int] = set()
        for item in notated:
            rewritten = []
            for lyric in item["lyrics"]:
                text = lyric.text
                if lyric.verse not in seen:
                    seen.add(lyric.verse)
                    match = _STANZA_PREFIX.match(text)
                    if match:
                        text = text[match.end():]
                        normalizations.append(
                            {"voice": name, "verse_line": lyric.verse, "token": lyric.text, "normalized": text, "kind": "stanza-number-prefix-removed", "stanza_number": int(match.group(1))}
                        )
                rewritten.append(Lyric(lyric.verse, text, lyric.syllabic, lyric.extend))
            item["lyrics"] = tuple(rewritten)
    return normalizations


def _stanza_structure(voices: dict[str, list[dict[str, Any]]], repeats: list[dict[str, Any]]) -> dict[str, Any]:
    """Describe how the donor's printed verse lines map to stanzas across an opening repeat.

    Breitkopf interleaves the repeated span's lines (stanza k occupies lines 2k-1 and 2k for the two passes) while the
    unrepeated continuation carries one line per stanza; the populated line numbers, not their maxima, define the mapping.
    """
    ends = [item for item in repeats if item["kind"] == "end"]
    if len(ends) > 1:
        raise LyricRefusal("donor has more than one repeat; the lyric transfer models a single opening repeat only")
    if ends and ends[0].get("count", 2) != 2:
        raise LyricRefusal("donor repeat count other than two is not modelled")
    span = None
    if ends:
        start = next((item["measure"] for item in repeats if item["kind"] == "start"), 0)
        span = (start, ends[0]["measure"])
    repeated_lines: set[int] = set()
    other_lines: set[int] = set()
    for notated in voices.values():
        for item in notated:
            inside = span is not None and span[0] <= item["measure"] <= span[1]
            for lyric in item["lyrics"]:
                (repeated_lines if inside else other_lines).add(lyric.verse)
    repeated = sorted(repeated_lines)
    other = sorted(other_lines)
    if span is None:
        return {"repeat_span": None, "repeated_lines": [], "other_lines": other, "stanza_count": len(other), "layout": "no-repeat"}
    if other and len(repeated) == 2 * len(other):
        return {"repeat_span": list(span), "repeated_lines": repeated, "other_lines": other, "stanza_count": len(other), "layout": "interleaved-passes"}
    if other and repeated == other:
        return {"repeat_span": list(span), "repeated_lines": repeated, "other_lines": other, "stanza_count": len(other), "layout": "same-text-both-passes"}
    if not other and len(repeated) in (1, 2):
        return {"repeat_span": list(span), "repeated_lines": repeated, "other_lines": [], "stanza_count": 1, "layout": "repeat-only"}
    raise LyricRefusal(
        f"donor stanza structure across the repeat is ambiguous (repeated-span lines {repeated}, elsewhere {other})"
    )


def _line_mapping(structure: dict[str, Any], stanza: int | None, unfold: bool) -> dict[str, dict[int, int]]:
    """Verse-line -> output-verse maps for the repeated span (per pass) and the rest of the donor."""
    repeated = structure["repeated_lines"]
    other = structure["other_lines"]
    layout = structure["layout"]
    count = structure["stanza_count"]
    stanzas = [stanza] if stanza is not None else list(range(1, count + 1))
    for item in stanzas:
        if item < 1 or item > count:
            raise LyricRefusal(f"donor carries {count} stanza(s); stanza {item} was requested")
    out_number = {item: (1 if stanza is not None else item) for item in stanzas}
    pass_maps: list[dict[int, int]] = [{}, {}]
    other_map: dict[int, int] = {}
    for item in stanzas:
        if other:
            other_map[other[item - 1]] = out_number[item]
        if layout == "interleaved-passes":
            first, second = repeated[2 * item - 2], repeated[2 * item - 1]
        elif layout == "same-text-both-passes":
            first = second = repeated[item - 1]
        elif layout == "repeat-only":
            first, second = repeated[0], repeated[-1]
        else:
            first = second = None
        if first is not None:
            if unfold:
                pass_maps[0][first] = out_number[item]
                pass_maps[1][second] = out_number[item]
            else:
                # Both passes stay printed under the repeated span: pass one as the odd line, pass two as the even line.
                pass_maps[0][first] = 2 * out_number[item] - 1
                pass_maps[0][second] = 2 * out_number[item]
    return {"pass_0": pass_maps[0], "pass_1": pass_maps[1], "other": other_map}


def _remap_voice(
    notated: list[dict[str, Any]],
    structure: dict[str, Any],
    mapping: dict[str, dict[int, int]],
    measure_lengths: list[Fraction],
    unfold: bool,
) -> list[dict[str, Any]]:
    span = structure["repeat_span"]

    def relabel(item: dict[str, Any], table: dict[int, int]) -> dict[str, Any]:
        copy = dict(item)
        copy["lyrics"] = tuple(
            Lyric(table[lyric.verse], lyric.text, lyric.syllabic, lyric.extend) for lyric in item["lyrics"] if lyric.verse in table
        )
        return copy

    if span is None:
        return [relabel(item, mapping["other"]) for item in notated]
    start, end = span
    if not unfold:
        return [relabel(item, mapping["pass_0"] if start <= item["measure"] <= end else mapping["other"]) for item in notated]
    span_quarters = sum(measure_lengths[start : end + 1], Fraction(0))
    span_measures = end - start + 1
    result = [relabel(item, mapping["other"]) for item in notated if item["measure"] < start]
    repeated = [item for item in notated if start <= item["measure"] <= end]
    for pass_index in range(2):
        for item in repeated:
            copy = relabel(item, mapping[f"pass_{pass_index}"])
            copy["onset"] = item["onset"] + span_quarters * pass_index
            copy["measure"] = item["measure"] + span_measures * pass_index
            result.append(copy)
    for item in notated:
        if item["measure"] > end:
            copy = relabel(item, mapping["other"])
            copy["onset"] = item["onset"] + span_quarters
            copy["measure"] = item["measure"] + span_measures
            result.append(copy)
    return result


def read_mscx_donor(path: Path, *, unfold_repeats: bool = False, stanza: int | None = None) -> DonorScore:
    """Read an MSCX four-voice chorale (two staves of two voices, or four single-voice staves).

    ``stanza`` selects one printed stanza (1-based) and renumbers its lines to output verse 1 (both passes of a
    repeated span become verses 1 and 2 when the repeat is kept, or one verse when ``unfold_repeats`` writes it out).
    """
    root = etree.parse(str(path)).getroot()
    score = root.find("Score")
    if score is None:
        raise LyricRefusal(f"{path} is not a MuseScore score")
    staves = [item for item in score if item.tag == "Staff"]
    per_staff = [_read_mscx_staff(staff) for staff in staves]
    voices: dict[str, list[dict[str, Any]]] = {}
    if len(staves) == 2:
        for staff_index, (staff_voices, _repeats, _lengths) in enumerate(per_staff):
            populated = [voice for voice in staff_voices if voice]
            if len(populated) != 2:
                raise LyricRefusal(f"donor staff {staff_index + 1} does not carry exactly two voices")
            for voice_index, voice in enumerate(populated):
                voices[VOICE_NAMES[2 * staff_index + voice_index]] = voice
        mapping = {name: f"staff {index // 2 + 1} voice {index % 2 + 1}" for index, name in enumerate(VOICE_NAMES)}
    elif len(staves) == 4:
        for staff_index, (staff_voices, _repeats, _lengths) in enumerate(per_staff):
            populated = [voice for voice in staff_voices if voice]
            if len(populated) != 1:
                raise LyricRefusal(f"donor staff {staff_index + 1} does not carry exactly one voice")
            voices[VOICE_NAMES[staff_index]] = populated[0]
        mapping = {name: f"staff {index + 1} voice 1" for index, name in enumerate(VOICE_NAMES)}
    else:
        raise LyricRefusal(f"donor has {len(staves)} staves; expected two (S/A, T/B) or four")
    repeats = per_staff[0][1]
    measure_lengths = per_staff[0][2]
    normalizations = _strip_stanza_prefixes(voices)
    structure = _stanza_structure(voices, repeats)
    if unfold_repeats and structure["repeat_span"] is None:
        unfold_repeats = False
    line_mapping = _line_mapping(structure, stanza, unfold_repeats)
    result = {
        name: _merge_ties(_remap_voice(notated, structure, line_mapping, measure_lengths, unfold_repeats))
        for name, notated in voices.items()
    }
    structure = {
        **structure,
        "unfolded": unfold_repeats,
        "selected_stanza": stanza,
        "line_mapping": {key: {str(k): v for k, v in value.items()} for key, value in line_mapping.items()},
    }
    return DonorScore(
        path=path,
        sha256=sha256_of(path),
        voices=result,
        voice_mapping=mapping,
        repeats=repeats,
        unfolded=unfold_repeats,
        verse_structure=structure,
        normalizations=normalizations,
    )


def reassign_donor_lyric_carriers(voices: dict[str, list[SoundedEvent]], declarations: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Apply source-pinned lyric-carrier corrections from a condensed donor score.

    A condensed score may attach a syllable to another voice solely to place it under a sustained melody note. Each
    declaration names the immutable, hash-pinned source and destination events and the exact lyric text, so this step
    performs no musical inference.
    """
    receipts: list[dict[str, Any]] = []

    def locate(voice: str, event_index: int) -> tuple[int, SoundedEvent]:
        if voice not in voices:
            raise LyricRefusal(f"carrier reassignment names absent donor voice {voice!r}")
        matches = [(position, event) for position, event in enumerate(voices[voice]) if event.index == event_index]
        if len(matches) != 1:
            raise LyricRefusal(f"carrier reassignment names absent or duplicate {voice} event {event_index}")
        return matches[0]

    for declaration in declarations:
        from_voice = declaration["from_voice"]
        to_voice = declaration["to_voice"]
        from_position, source = locate(from_voice, int(declaration["from_event"]))
        to_position, destination = locate(to_voice, int(declaration["to_event"]))
        requested = declaration.get("lyrics") or []
        if not requested:
            raise LyricRefusal("carrier reassignment must name at least one lyric")
        moved: list[Lyric] = []
        moved_keys: set[tuple[int, str]] = set()
        changes: list[dict[str, Any]] = []
        for item in requested:
            key = (int(item["verse"]), item["text"])
            matches = [lyric for lyric in source.lyrics if (lyric.verse, lyric.text) == key]
            if len(matches) != 1:
                raise LyricRefusal(f"carrier reassignment expected lyric {key!r} exactly once on {from_voice} event {source.index}")
            original = matches[0]
            if any(lyric.verse == original.verse for lyric in destination.lyrics + tuple(moved)):
                raise LyricRefusal(f"carrier reassignment would duplicate verse {original.verse} on {to_voice} event {destination.index}")
            normalized = Lyric(original.verse, original.text, item.get("syllabic", original.syllabic), item.get("extend", original.extend))
            moved.append(normalized)
            moved_keys.add(key)
            changes.append(
                {
                    "verse": original.verse,
                    "text": original.text,
                    "from_syllabic": original.syllabic,
                    "to_syllabic": normalized.syllabic,
                }
            )
        voices[from_voice][from_position] = replace(source, lyrics=tuple(lyric for lyric in source.lyrics if (lyric.verse, lyric.text) not in moved_keys))
        voices[to_voice][to_position] = replace(destination, lyrics=tuple(sorted(destination.lyrics + tuple(moved), key=lambda lyric: lyric.verse)))
        receipts.append(
            {
                "from_voice": from_voice,
                "from_event": source.index,
                "from_onset": str(source.onset),
                "to_voice": to_voice,
                "to_event": destination.index,
                "to_onset": str(destination.onset),
                "lyrics": changes,
                "reason": declaration.get("reason"),
            }
        )
    return receipts


def apply_layout_directives(parts: list[etree._Element], declarations: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Apply publication-only MusicXML layout directives to the score's first part and receipt them."""
    receipts: list[dict[str, Any]] = []
    for declaration in declarations:
        measure_number = str(declaration["measure"])
        measures = [measure for measure in parts[0] if _local(measure) == "measure" and measure.get("number") == measure_number]
        if len(measures) != 1:
            raise LyricRefusal(f"layout directive names absent or duplicate measure {measure_number}")
        measure = measures[0]
        print_elements = [element for element in measure if _local(element) == "print"]
        if len(print_elements) > 1:
            raise LyricRefusal(f"measure {measure_number} has more than one print element")
        created = not print_elements
        if print_elements:
            print_element = print_elements[0]
        else:
            namespace = etree.QName(measure).namespace
            print_element = etree.Element(f"{{{namespace}}}print" if namespace else "print")
            insert_at = 1 if len(measure) and _local(measure[0]) == "attributes" else 0
            measure.insert(insert_at, print_element)
        if declaration.get("new_system"):
            print_element.set("new-system", "yes")
        receipts.append({"measure": measure_number, "new_system": bool(declaration.get("new_system")), "reason": declaration.get("reason"), "created": created})
    return receipts


# --- MusicXML part reading ----------------------------------------------------


def _local(element: etree._Element) -> str:
    return etree.QName(element).localname if isinstance(element.tag, str) else "#comment"


def _child(element: etree._Element, name: str) -> etree._Element | None:
    return next((item for item in element if _local(item) == name), None)


def _text(element: etree._Element, name: str, default: str = "") -> str:
    item = _child(element, name)
    return default if item is None or item.text is None else item.text.strip()


def _note_midi(note: etree._Element) -> int | None:
    pitch = _child(note, "pitch")
    if pitch is None:
        return None
    step = _text(pitch, "step")
    alter = int(Fraction(_text(pitch, "alter", "0") or "0"))
    octave = int(_text(pitch, "octave", "4") or "4")
    return 12 * (octave + 1) + STEP_SEMITONES[step] + alter


def _note_lyrics(note: etree._Element) -> tuple[Lyric, ...]:
    lyrics = []
    for item in note:
        if _local(item) != "lyric":
            continue
        number = item.get("number", "1")
        try:
            verse = int(number)
        except ValueError:
            verse = 1
        pieces = []
        syllabic = "single"
        extend = False
        for child in item:
            local = _local(child)
            if local == "text":
                pieces.append(child.text or "")
            elif local == "elision":
                pieces.append(child.text or " ")
            elif local == "syllabic":
                syllabic = (child.text or "single").strip()
            elif local == "extend":
                extend = True
        lyrics.append(Lyric(verse=verse, text="".join(pieces), syllabic=syllabic, extend=extend))
    return tuple(sorted(lyrics, key=lambda lyric: lyric.verse))


def _note_has_tie(note: etree._Element, kind: str) -> bool:
    for item in note:
        if _local(item) == "tie" and item.get("type") == kind:
            return True
        if _local(item) == "notations":
            for child in item:
                if _local(child) == "tied" and child.get("type") == kind:
                    return True
    return False


def _note_has_fermata(note: etree._Element) -> bool:
    for item in note:
        if _local(item) == "notations" and any(_local(child) == "fermata" for child in item):
            return True
    return False


def part_events(part: etree._Element) -> PartEvents:
    """Sounded events of one MusicXML part (single voice), tied notes merged, with carrier notes."""
    divisions = 1
    measure_start = Fraction(0)
    notated: list[dict[str, Any]] = []
    repeats: list[dict[str, Any]] = []
    voices: set[str] = set()
    existing = 0
    for measure_index, measure in enumerate(item for item in part if _local(item) == "measure"):
        cursor = Fraction(0)
        max_cursor = Fraction(0)
        last_onset = Fraction(0)
        for item in measure:
            local = _local(item)
            if local == "attributes":
                value = _text(item, "divisions")
                if value:
                    divisions = int(value)
            elif local == "backup":
                cursor -= Fraction(int(_text(item, "duration", "0") or "0"), divisions)
            elif local == "forward":
                cursor += Fraction(int(_text(item, "duration", "0") or "0"), divisions)
                max_cursor = max(max_cursor, cursor)
            elif local == "barline":
                for child in item:
                    if _local(child) == "repeat":
                        repeats.append({"kind": "end" if child.get("direction") == "backward" else "start", "measure": measure_index})
            elif local == "note":
                if _child(item, "grace") is not None:
                    continue
                voice = _text(item, "voice", "1")
                voices.add(voice)
                duration = Fraction(int(_text(item, "duration", "0") or "0"), divisions)
                chord_member = _child(item, "chord") is not None
                midi = _note_midi(item)
                lyrics = _note_lyrics(item)
                existing += sum(1 for child in item if _local(child) == "lyric")
                if chord_member and notated:
                    previous = notated[-1]
                    if midi is not None:
                        previous["midis"] = tuple(sorted({*previous["midis"], midi}))
                    previous["notes"].append(item)
                    previous["lyrics"] = previous["lyrics"] + tuple(lyric for lyric in lyrics if lyric not in previous["lyrics"])
                    continue
                onset = measure_start + cursor
                notated.append(
                    {
                        "onset": onset,
                        "duration": duration,
                        "midis": () if midi is None else (midi,),
                        "lyrics": lyrics,
                        "tie_start": _note_has_tie(item, "start"),
                        "tie_stop": _note_has_tie(item, "stop"),
                        "fermata": _note_has_fermata(item),
                        "measure": measure_index,
                        "notes": [item],
                    }
                )
                last_onset = cursor
                cursor += duration
                max_cursor = max(max_cursor, cursor)
        measure_start += max_cursor
    if len(voices) > 1:
        raise LyricRefusal(f"part carries {len(voices)} voices; lyric alignment models one voice per part")
    events: list[SoundedEvent] = []
    carriers: list[etree._Element | None] = []
    notes: list[list[etree._Element]] = []
    pending_tie = False
    for item in notated:
        if pending_tie and events and not events[-1].is_rest and item["midis"] and set(item["midis"]) == set(events[-1].midis):
            previous = events[-1]
            events[-1] = SoundedEvent(
                index=previous.index,
                onset=previous.onset,
                duration=previous.duration + item["duration"],
                midis=previous.midis,
                lyrics=previous.lyrics + tuple(lyric for lyric in item["lyrics"] if lyric not in previous.lyrics),
                notated_count=previous.notated_count + 1,
                fermata=previous.fermata or item["fermata"],
                measure=previous.measure,
            )
            notes[-1].extend(item["notes"])
        else:
            events.append(
                SoundedEvent(
                    index=len(events),
                    onset=item["onset"],
                    duration=item["duration"],
                    midis=tuple(item["midis"]),
                    lyrics=tuple(item["lyrics"]),
                    notated_count=1,
                    fermata=item["fermata"],
                    measure=item["measure"],
                )
            )
            carriers.append(item["notes"][0] if item["midis"] else None)
            notes.append(list(item["notes"]))
        pending_tie = bool(item["tie_start"])
    return PartEvents(events=events, carriers=carriers, notes=notes, repeats=repeats, existing_lyric_count=existing, voices=voices)


def read_musicxml_source(path: Path) -> etree._Element:
    if path.suffix.lower() == ".mxl":
        with zipfile.ZipFile(path) as archive:
            container = etree.fromstring(archive.read("META-INF/container.xml"))
            rootfile = next(item for item in container.iter() if _local(item) == "rootfile")
            payload = archive.read(rootfile.attrib["full-path"])
    else:
        payload = path.read_bytes()
    parser = etree.XMLParser(resolve_entities=False, load_dtd=False, no_network=True)
    return etree.fromstring(payload, parser)


def musicxml_part_by_name(root: etree._Element, part_name: str) -> etree._Element:
    part_list = next(item for item in root if _local(item) == "part-list")
    wanted = None
    for score_part in part_list:
        if _local(score_part) == "score-part" and _text(score_part, "part-name").lower() == part_name.lower():
            wanted = score_part.get("id")
            break
    if wanted is None:
        raise LyricRefusal(f"donor MusicXML has no part named {part_name!r}")
    return next(item for item in root if _local(item) == "part" and item.get("id") == wanted)


# --- musical-event alignment --------------------------------------------------


def align_events(
    donor: list[SoundedEvent], target: list[SoundedEvent], *, compare_rests: bool = True, compare_durations: bool = True
) -> EventAlignment:
    """Prove donor and target voices musically equivalent up to transposition and notation differences.

    ``compare_rests=False`` compares sounded notes only (declared per donor when, for example, a full-score donor
    carries instrumental-interlude rests that a vocal-score target omits); the receipt records the choice.
    """
    differences: list[str] = []
    donor_index = list(range(len(donor)))
    target_index = list(range(len(target)))
    if not compare_durations:
        differences.append("durations not compared (declared meter re-notation); pitch sequence and event count must still agree")
    if not compare_rests:
        differences.append(f"rests not compared (donor {sum(1 for e in donor if e.is_rest)}, target {sum(1 for e in target if e.is_rest)})")
        donor_index = [index for index, event in enumerate(donor) if not event.is_rest]
        target_index = [index for index, event in enumerate(target) if not event.is_rest]
        donor = [donor[index] for index in donor_index]
        target = [target[index] for index in target_index]
    diagnostics: dict[str, Any] = {
        "donor_event_count": len(donor),
        "target_event_count": len(target),
        "donor_sounded_notes": sum(1 for event in donor if not event.is_rest),
        "target_sounded_notes": sum(1 for event in target if not event.is_rest),
    }

    def refuse(reason: str) -> EventAlignment:
        return EventAlignment(False, reason, 0, Fraction(1), [], len(target), differences, diagnostics)

    # Trailing rests are engraving, not music: an edition may or may not pad the final bar.
    trimmed = 0
    while donor and donor[-1].is_rest:
        donor = donor[:-1]
        donor_index = donor_index[:-1]
        trimmed += 1
    while target and target[-1].is_rest:
        target = target[:-1]
        target_index = target_index[:-1]
        trimmed += 1
    if trimmed:
        differences.append(f"{trimmed} trailing rest(s) ignored")
    if len(donor) != len(target):
        first = next(
            (index for index, (left, right) in enumerate(zip(donor, target)) if left.is_rest != right.is_rest or left.midi != right.midi),
            min(len(donor), len(target)),
        )
        diagnostics["first_divergence_event"] = first
        return refuse(f"event count differs (donor {len(donor)}, target {len(target)}); first divergence at event {first}")
    if not donor:
        return refuse("no events to align")
    scale = None
    transposition = None
    for index, (left, right) in enumerate(zip(donor, target)):
        if left.is_rest != right.is_rest:
            return refuse(f"rest/note mismatch at event {index} (measure {right.measure + 1})")
        if left.duration == 0 or right.duration == 0:
            return refuse(f"zero-length event at {index}")
        ratio = right.duration / left.duration
        if not compare_durations:
            scale = Fraction(1)
        elif scale is None:
            scale = ratio
        elif ratio != scale:
            return refuse(
                f"duration mismatch at event {index} (measure {right.measure + 1}): donor {left.duration}, target {right.duration}, scale {scale}"
            )
        if left.is_rest:
            continue
        delta = right.midi - left.midi
        if transposition is None:
            transposition = delta
        elif delta != transposition:
            return refuse(
                f"pitch interval not constant at event {index} (measure {right.measure + 1}): donor {left.midi}, target {right.midi}, expected transposition {transposition}"
            )
        if len(left.midis) != len(right.midis):
            differences.append(f"divisi difference at event {index}: donor {left.midis}, target {right.midis}")
        elif tuple(midi + transposition for midi in left.midis) != right.midis:
            return refuse(f"chord tones differ at event {index} (measure {right.measure + 1})")
        if left.notated_count != right.notated_count:
            differences.append(f"tie/notation difference at event {index}: donor {left.notated_count} notated notes, target {right.notated_count}")
    assert scale is not None
    if scale != 1:
        differences.append(f"constant duration scale {scale} (meter re-notation)")
    if transposition is None:
        return refuse("no pitched events to compare")
    return EventAlignment(
        accepted=True,
        refusal=None,
        transposition=transposition,
        duration_scale=scale,
        pairs=list(zip(donor_index, target_index)),
        event_count=len(target),
        notation_differences=differences,
        diagnostics=diagnostics,
    )


def transfer_lyrics(
    alignment: EventAlignment,
    donor: list[SoundedEvent],
    target: PartEvents,
    verse_selection: dict[int, int] | None = None,
    repairs: list[dict[str, Any]] | None = None,
) -> list[InsertedLyric]:
    """Move donor lyrics onto the target carrier notes by proven event identity.

    A donor syllable marked ``single`` while the previous syllable of the same verse left a word open (``begin`` or
    ``middle``) is a transcription slip that would print a dangling hyphen; it is re-marked ``end`` and the repair is
    appended to ``repairs`` so the receipt records it.
    """
    if not alignment.accepted:
        raise LyricRefusal(alignment.refusal or "alignment was refused")
    inserted: list[InsertedLyric] = []
    open_word: dict[int, str | None] = {}
    for donor_index, target_index in alignment.pairs:
        carrier = target.carriers[target_index]
        if carrier is None:
            continue
        for lyric in donor[donor_index].lyrics:
            if verse_selection is not None:
                if lyric.verse not in verse_selection:
                    continue
                lyric = Lyric(verse_selection[lyric.verse], lyric.text, lyric.syllabic, lyric.extend)
            previous = open_word.get(lyric.verse)
            if previous is not None and lyric.syllabic == "single":
                if repairs is not None:
                    repairs.append({"kind": "syllabic-role-repaired", "verse": lyric.verse, "previous": previous, "token": lyric.text, "from": "single", "to": "end", "target_event": target_index})
                lyric = Lyric(lyric.verse, lyric.text, "end", lyric.extend)
            open_word[lyric.verse] = lyric.text if lyric.syllabic in {"begin", "middle"} else None
            inserted.append(InsertedLyric(carrier, lyric))
    return inserted


# --- text tokenization and constraint alignment -------------------------------

_BRACKET = re.compile(r"\[([^\]]+)\]")
_PUNCT_EDGE = re.compile(r"^[\W_]+|[\W_]+$", re.UNICODE)
_VOWELS = "aeiouyàâäéèêëîïôöùûüÿœæAEIOUYÀÂÄÉÈÊËÎÏÔÖÙÛÜŒÆ"


def _split_strophes(text: str) -> list[list[str]]:
    strophes: list[list[str]] = []
    current: list[str] = []
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            if current:
                strophes.append(current)
                current = []
            continue
        current.append(line)
    if current:
        strophes.append(current)
    return strophes


def syllabify_lines(lines: list[str], *, line_offset: int = 0) -> Stanza:
    """Tokenize pre-syllabified text: whitespace separates words, hyphens separate syllables, [x] marks editorial accents."""
    result: list[list[Syllable]] = []
    normalizations: list[dict[str, Any]] = []
    for line_index, line in enumerate(lines, start=1 + line_offset):
        words = line.split()
        syllables: list[Syllable] = []
        for word_index, token in enumerate(words):
            normalized = token
            if "[" in token:
                normalized = _BRACKET.sub(lambda match: match.group(1), token)
                for raw_part in token.split("-"):
                    if "[" in raw_part:
                        normalizations.append(
                            {
                                "line": line_index,
                                "token": raw_part,
                                "normalized": _BRACKET.sub(lambda match: match.group(1), raw_part),
                                "kind": "bracketed-accent",
                            }
                        )
            parts = [part for part in normalized.split("-") if part != ""]
            if not parts:
                continue
            bare = _PUNCT_EDGE.sub("", normalized)
            next_word = words[word_index + 1] if word_index + 1 < len(words) else ""
            next_bare = _PUNCT_EDGE.sub("", next_word)
            elided = bool(bare) and bare[-1] in "eE" and bool(next_bare) and (next_bare[0] in _VOWELS or next_bare[0] in "hH")
            for part_index, part in enumerate(parts):
                if len(parts) == 1:
                    syllabic = "single"
                elif part_index == 0:
                    syllabic = "begin"
                elif part_index == len(parts) - 1:
                    syllabic = "end"
                else:
                    syllabic = "middle"
                syllables.append(
                    Syllable(
                        text=part,
                        syllabic=syllabic,
                        line=line_index,
                        word=normalized,
                        elided_final_vowel=elided and part_index == len(parts) - 1,
                    )
                )
        result.append(syllables)
    return Stanza(lines=result, normalizations=normalizations)


def _syllable_texts(line: list[Syllable]) -> list[str]:
    """Re-join a tokenized line into hyphenated words so it can be re-tokenized after an override."""
    words: list[str] = []
    current: list[str] = []
    for syllable in line:
        current.append(syllable.text)
        if syllable.syllabic in {"single", "end"}:
            words.append("-".join(current))
            current = []
    if current:
        words.append("-".join(current))
    return words


def syllabify_stanza(text: str) -> Stanza:
    """Tokenize one strophe (blank lines inside the text are ignored)."""
    lines = [line.strip() for line in text.splitlines() if line.strip()]
    return syllabify_lines(lines)


def syllabify_strophes(text: str) -> list[Stanza]:
    stanzas = []
    offset = 0
    for strophe in _split_strophes(text):
        stanzas.append(syllabify_lines(strophe, line_offset=offset))
        offset += len(strophe)
    return stanzas


def _phrase_end_evidence(events: list[SoundedEvent], index: int) -> str | None:
    """Why note event ``index`` may end a text line: rest follows, final note, fermata, or a longer note."""
    event = events[index]
    if index + 1 >= len(events):
        return "final-note"
    following = events[index + 1]
    if following.is_rest:
        return "rest-follows"
    if event.fermata:
        return "fermata"
    if event.duration > following.duration and event.duration >= Fraction(2):
        return "long-note"
    return None


def align_text(
    stanza: Stanza,
    events: list[SoundedEvent],
    thresholds: dict[str, float] | None = None,
    witnesses: dict[str, Any] | None = None,
) -> TextAlignment:
    """Assign syllables to sounded notes in order under rest/cadence constraints; expose cost, margin, and alternatives.

    The gating cost counts only melismas (extra notes without a syllable); line-boundary evidence breaks ties and is
    reported per line so a reviewer can see where the text's lines and the music's phrases disagree.

    ``witnesses`` are narrow, source-derived hard constraints (a syllable pinned to a sounded event, or an event pinned
    as a melisma continuation) read from a cited page of the printed source; they never change the thresholds — the
    constrained search still refuses when the remaining choice is ambiguous.
    """
    thresholds = {**DEFAULT_TEXT_THRESHOLDS, **(thresholds or {})}
    syllables = stanza.syllables
    notes = [event for event in events if not event.is_rest]
    position_of = {event.index: position for position, event in enumerate(notes)}
    pinned_syllable: dict[int, int] = {}
    pinned_melisma: set[int] = set()
    for pin in (witnesses or {}).get("pins", []):
        if int(pin["event"]) not in position_of:
            return TextAlignment(False, f"witness pins syllable {pin['syllable']} to event {pin['event']}, which is not a sounded note", [], math.inf, None, 0.0, 0.0, [], [], [])
        pinned_syllable[int(pin["syllable"])] = position_of[int(pin["event"])]
    for index in (witnesses or {}).get("melismas", []):
        if int(index) not in position_of:
            return TextAlignment(False, f"witness pins event {index} as a melisma, which is not a sounded note", [], math.inf, None, 0.0, 0.0, [], [], [])
        pinned_melisma.add(position_of[int(index)])
    # A witnessed repeat ("eux. eux.") re-sings a syllable on an extra note: the note is consumed like a witnessed
    # melisma continuation here, and text_lyrics re-emits the syllable's text on it.
    for repeat in (witnesses or {}).get("repeats", []):
        if int(repeat["event"]) not in position_of:
            return TextAlignment(False, f"witness repeats a syllable on event {repeat['event']}, which is not a sounded note", [], math.inf, None, 0.0, 0.0, [], [], [])
        pinned_melisma.add(position_of[int(repeat["event"])])
    after_rest = set()
    for position, event in enumerate(notes):
        if event.index == 0 or events[event.index - 1].is_rest:
            after_rest.add(position)
    line_last = {sum(len(line) for line in stanza.lines[: index + 1]) - 1 for index in range(len(stanza.lines))}
    line_first = {sum(len(line) for line in stanza.lines[:index]) for index in range(len(stanza.lines))}
    N, S = len(notes), len(syllables)
    if S == 0:
        return TextAlignment(False, "no syllables", [], 0.0, None, 0.0, 0.0, [], [], [])
    if S > N:
        return TextAlignment(False, f"more syllables ({S}) than sounded notes ({N})", [], math.inf, None, 0.0, 0.0, [], [], [])

    def tie_break(syllable_index: int, position: int) -> float:
        cost = 0.0
        if syllable_index in line_last and _phrase_end_evidence(events, notes[position].index) is None:
            cost += 0.5
        if position in after_rest and syllable_index not in line_first and syllable_index != 0:
            cost += 0.5
        return cost

    def melisma_cost(position: int) -> float | None:
        if position in after_rest or position == 0:
            return None
        previous = notes[position - 1]
        current = notes[position]
        return 0.75 if current.duration < previous.duration else 3.0

    # k-best (k=2) dynamic programme over (syllables consumed, notes consumed): (total, gating, path).
    Best = list[tuple[float, float, tuple[int, ...]]]
    table: list[list[Best]] = [[[] for _ in range(N + 1)] for _ in range(S + 1)]
    table[0][0] = [(0.0, 0.0, ())]

    def push(cell: Best, candidate: tuple[float, float, tuple[int, ...]]) -> None:
        cell.append(candidate)
        cell.sort(key=lambda item: (item[0], item[1]))
        del cell[2:]

    for consumed in range(N):
        for assigned in range(S + 1):
            cell = table[assigned][consumed]
            if not cell:
                continue
            for total, gating, path in cell:
                if assigned < S and consumed not in pinned_melisma and pinned_syllable.get(assigned, consumed) == consumed:
                    push(table[assigned + 1][consumed + 1], (total + tie_break(assigned, consumed), gating, path + (consumed,)))
                if assigned > 0 and not any(position == consumed for position in pinned_syllable.values()):
                    extra = melisma_cost(consumed)
                    if extra is not None:
                        # A witnessed melisma continuation is source-encoded, not inferred: it carries no gating cost.
                        witnessed = consumed in pinned_melisma
                        push(table[assigned][consumed + 1], (total + (0.0 if witnessed else extra), gating + (0.0 if witnessed else extra), path))
    final = table[S][N]
    if not final:
        return TextAlignment(False, "no admissible assignment (a phrase would begin with a melisma continuation, or the witnesses contradict the note sequence)", [], math.inf, None, 0.0, 0.0, [], [], [])
    best_total, best_gating, best_path = final[0]
    runner = final[1] if len(final) > 1 else None
    runner_total = runner[0] if runner else None
    margin = (runner_total - best_total) if runner_total is not None else math.inf
    confidence = 1.0 / (1.0 + best_gating)
    assignments = [(syllable_index, notes[position].index) for syllable_index, position in enumerate(best_path)]
    used = set(best_path)
    melismas = [notes[position].index for position in range(N) if position not in used]
    alternatives = []
    if runner:
        differing = [
            {"syllable": index, "text": syllables[index].text, "best_event": notes[best_path[index]].index, "alternative_event": notes[runner[2][index]].index}
            for index in range(S)
            if best_path[index] != runner[2][index]
        ]
        alternatives.append({"cost": round(runner_total, 4), "gating_cost": round(runner[1], 4), "differences": differing[:12], "difference_count": len(differing)})
    constraint_report: list[dict[str, Any]] = []
    for line_index, line in enumerate(stanza.lines):
        last = sum(len(item) for item in stanza.lines[: line_index + 1]) - 1
        first = sum(len(item) for item in stanza.lines[:line_index])
        position = best_path[last]
        constraint_report.append(
            {
                "line": line_index + 1,
                "syllables": len(line),
                "first_syllable": syllables[first].text,
                "first_event": notes[best_path[first]].index,
                "starts_after_rest": best_path[first] in after_rest,
                "last_syllable": syllables[last].text,
                "last_event": notes[position].index,
                "phrase_end_evidence": _phrase_end_evidence(events, notes[position].index),
            }
        )
    refusal = None
    if best_gating > thresholds["maximum_cost"]:
        refusal = f"melisma cost {best_gating:.2f} exceeds the accepted maximum {thresholds['maximum_cost']}"
    elif math.isfinite(margin) and margin < thresholds["minimum_margin"]:
        refusal = f"competing alignment within margin {margin:.2f} (< {thresholds['minimum_margin']})"
    elif confidence < thresholds["minimum_confidence"]:
        refusal = f"confidence {confidence:.2f} below the accepted minimum {thresholds['minimum_confidence']}"
    return TextAlignment(
        accepted=refusal is None,
        refusal=refusal,
        assignments=assignments,
        cost=best_total,
        runner_up_cost=runner_total,
        margin=margin,
        confidence=confidence,
        melisma_events=melismas,
        alternatives=alternatives,
        constraint_report=constraint_report,
    )


def unfold_part_events(target: PartEvents) -> tuple[list[SoundedEvent], list[tuple[int, int]]]:
    """Write out a single opening repeat of a target part; returns events plus (original index, pass) per event."""
    ends = [item for item in target.repeats if item["kind"] == "end"]
    if not ends:
        return list(target.events), [(event.index, 0) for event in target.events]
    if len(ends) > 1:
        raise LyricRefusal("target has more than one repeat; text alignment models a single opening repeat only")
    start = next((item["measure"] for item in target.repeats if item["kind"] == "start"), 0)
    end = ends[0]["measure"]
    repeated = [event for event in target.events if start <= event.measure <= end]
    if not repeated:
        raise LyricRefusal("target repeat spans no events")
    span = sum(event.duration for event in repeated)
    span_measures = end - start + 1
    unfolded: list[SoundedEvent] = []
    origin: list[tuple[int, int]] = []

    def add(event: SoundedEvent, pass_index: int, shift: Fraction, measure_shift: int) -> None:
        unfolded.append(
            SoundedEvent(len(unfolded), event.onset + shift, event.duration, event.midis, event.lyrics, event.notated_count, event.fermata, event.measure + measure_shift)
        )
        origin.append((event.index, pass_index))

    for event in target.events:
        if event.measure < start:
            add(event, 0, Fraction(0), 0)
    for pass_index in range(2):
        for event in repeated:
            add(event, pass_index, span * pass_index, span_measures * pass_index)
    for event in target.events:
        if event.measure > end:
            add(event, 0, span, span_measures)
    return unfolded, origin


def text_lyrics(
    stanza: Stanza,
    alignment: TextAlignment,
    target: PartEvents,
    verse: int = 1,
    origin: list[tuple[int, int]] | None = None,
    repeats: list[dict[str, Any]] | None = None,
) -> list[InsertedLyric]:
    """Turn an accepted text alignment into carrier-note lyrics; a second repeat pass becomes the next verse number."""
    if not alignment.accepted:
        raise LyricRefusal(alignment.refusal or "text alignment was refused")
    syllables = stanza.syllables
    inserted: list[InsertedLyric] = []
    repeated_events = {int(item["event"]): int(item["syllable"]) for item in (repeats or [])}
    melisma = set(alignment.melisma_events) - set(repeated_events)
    for syllable_index, event_index in alignment.assignments:
        original, pass_index = origin[event_index] if origin is not None else (event_index, 0)
        carrier = target.carriers[original]
        if carrier is None:
            raise LyricRefusal(f"syllable {syllable_index} assigned to a rest")
        syllable = syllables[syllable_index]
        extend = (event_index + 1) in melisma
        inserted.append(InsertedLyric(carrier, Lyric(verse + pass_index, syllable.text, syllable.syllabic, extend)))
    for event_index, syllable_index in sorted(repeated_events.items()):
        original, pass_index = origin[event_index] if origin is not None else (event_index, 0)
        carrier = target.carriers[original]
        if carrier is None:
            raise LyricRefusal(f"repeated syllable {syllable_index} placed on a rest")
        syllable = syllables[syllable_index]
        inserted.append(InsertedLyric(carrier, Lyric(verse + pass_index, syllable.text, "single", False)))
    return inserted


# --- MusicXML mutation --------------------------------------------------------


def strip_lyrics(part: etree._Element) -> list[dict[str, Any]]:
    """Remove every existing lyric of a part and return what was removed, note by note."""
    removed = []
    for measure_index, measure in enumerate(item for item in part if _local(item) == "measure"):
        for note in (item for item in measure if _local(item) == "note"):
            for lyric in [item for item in note if _local(item) == "lyric"]:
                removed.append(
                    {
                        "measure": measure_index + 1,
                        "number": lyric.get("number", "1"),
                        "syllabic": _text(lyric, "syllabic", "single"),
                        "text": "".join(child.text or "" for child in lyric if _local(child) in {"text", "elision"}),
                    }
                )
                note.remove(lyric)
    return removed


def enrich_part_lyrics(part: etree._Element, inserted: Iterable[InsertedLyric]) -> list[etree._Element]:
    """Attach lyric elements to their carrier notes in MusicXML child order; return the created elements."""
    by_note: dict[int, list[InsertedLyric]] = {}
    order: list[etree._Element] = []
    for item in inserted:
        key = id(item.note)
        if key not in by_note:
            by_note[key] = []
            order.append(item.note)
        by_note[key].append(item)
    created: list[etree._Element] = []
    for note in order:
        entries = sorted(by_note[id(note)], key=lambda item: item.lyric.verse)
        insert_at = len(note)
        for index, child in enumerate(note):
            if _local(child) in {"play", "listen"}:
                insert_at = index
                break
        for entry in entries:
            lyric = etree.Element("lyric", number=str(entry.lyric.verse))
            etree.SubElement(lyric, "syllabic").text = entry.lyric.syllabic
            etree.SubElement(lyric, "text").text = entry.lyric.text
            if entry.lyric.extend:
                etree.SubElement(lyric, "extend", type="start")
            note.insert(insert_at, lyric)
            insert_at += 1
            created.append(lyric)
    return created


def lyric_counts(part: etree._Element) -> dict[str, Any]:
    verses: dict[str, int] = {}
    notes = 0
    with_lyric = 0
    for note in part.iter():
        if _local(note) != "note" or _child(note, "rest") is not None or _child(note, "grace") is not None:
            continue
        notes += 1
        found = False
        for child in note:
            if _local(child) == "lyric":
                found = True
                verses[child.get("number", "1")] = verses.get(child.get("number", "1"), 0) + 1
        with_lyric += found
    return {
        "sounded_notes": notes,
        "notes_with_lyric": with_lyric,
        "syllables": sum(verses.values()),
        "verses": {key: verses[key] for key in sorted(verses, key=lambda value: (len(value), value))},
    }


# --- manifest-driven enrichment ----------------------------------------------


def _fingerprint_text(inserted: list[InsertedLyric]) -> str:
    digest = hashlib.sha256()
    for item in inserted:
        digest.update(f"{item.lyric.verse}|{item.lyric.syllabic}|{item.lyric.text}|{int(item.lyric.extend)}\n".encode("utf-8"))
    return digest.hexdigest()


def enrich_score_lyrics(parts: list[etree._Element], record: dict[str, Any]) -> tuple[list[etree._Element], list[etree._Element], dict[str, Any]]:
    """Apply one manifest record to the four target parts.

    Returns (created lyric elements, removed lyric elements, receipt). Refusals are reported inside the receipt with
    ``status == "blocked"``; only source-authority failures (hash mismatch, unreadable source) raise.
    """
    policy = record.get("policy")
    receipt: dict[str, Any] = {
        "schema": RECEIPT_SCHEMA,
        "work_id": record.get("work_id"),
        "policy": policy,
        "status": "preserved",
        "source": None,
        "alignment": None,
        "parts": {},
        "removed_lyrics": [],
        "refusal": None,
        "focused_review": [],
        "rights": record.get("rights"),
        "layout_directives": [],
    }
    created: list[etree._Element] = []
    removed_elements: list[etree._Element] = []
    if len(parts) != 4:
        raise LyricRefusal(f"expected four parts, found {len(parts)}")
    targets = {name: part_events(part) for name, part in zip(VOICE_NAMES, parts)}
    if policy in (None, "preserve"):
        receipt["status"] = "preserved"
        receipt["parts"] = {name: lyric_counts(part) for name, part in zip(VOICE_NAMES, parts)}
        receipt["alignment"] = {"method": "source-underlay-preserved"}
        return created, removed_elements, receipt
    if policy == "blocked":
        receipt["status"] = "blocked"
        receipt["refusal"] = record.get("blocked_reason") or "blocked by manifest"
        receipt["focused_review"] = list(record.get("focused_review") or [receipt["refusal"]])
        receipt["parts"] = {name: lyric_counts(part) for name, part in zip(VOICE_NAMES, parts)}
        return created, removed_elements, receipt
    inserted: list[InsertedLyric] = []
    removed: list[dict[str, Any]] = []
    partial_refusal: str | None = None
    try:
        if policy == "encoded-donor":
            donor_spec = record["donor"]
            donor_path = Path(donor_spec["path"])
            verify_source_hash(donor_path, donor_spec["sha256"])
            receipt["source"] = {
                "kind": donor_spec.get("kind"),
                "path": str(donor_path),
                "sha256": donor_spec["sha256"],
                "repository": donor_spec.get("repository"),
                "revision": donor_spec.get("revision"),
                "license": donor_spec.get("license"),
                "setting": donor_spec.get("setting"),
                "stanza": donor_spec.get("stanza"),
            }
            if donor_spec.get("kind") == "mscx":
                donor = read_mscx_donor(
                    donor_path,
                    unfold_repeats=bool(donor_spec.get("unfold_repeats")),
                    stanza=donor_spec.get("stanza"),
                )
                donor_voices = donor.voices
                receipt["source"]["voice_mapping"] = donor.voice_mapping
                receipt["source"]["repeat_structure"] = donor.verse_structure
                receipt["source"]["normalizations"] = donor.normalizations
            elif donor_spec.get("kind") == "musicxml":
                donor_root = read_musicxml_source(donor_path)
                donor_voices = {}
                for name in VOICE_NAMES:
                    part_name = (donor_spec.get("part_names") or {}).get(name)
                    if part_name:
                        donor_voices[name] = part_events(musicxml_part_by_name(donor_root, part_name)).events
            else:
                raise LyricRefusal(f"unsupported donor kind {donor_spec.get('kind')!r}")
            receipt["source"]["carrier_reassignments"] = reassign_donor_lyric_carriers(
                donor_voices, list(donor_spec.get("carrier_reassignments") or [])
            )
            verse_selection = {int(key): int(value) for key, value in (donor_spec.get("verse_selection") or {}).items()} or None
            transfer_voices = list(donor_spec.get("voices") or [name for name in VOICE_NAMES if name in donor_voices])
            alignments: dict[str, Any] = {}
            repairs: list[dict[str, Any]] = []
            for name in transfer_voices:
                donor_events = donor_voices.get(name)
                if not donor_events or not any(event.lyrics for event in donor_events):
                    alignments[name] = {"accepted": False, "refusal": "donor voice carries no lyrics", "skipped": True}
                    continue
                alignment = align_events(
                    donor_events,
                    targets[name].events,
                    compare_rests=donor_spec.get("compare_rests", True),
                    compare_durations=donor_spec.get("compare_durations", True),
                )
                alignments[name] = alignment.as_dict()
                if not alignment.accepted:
                    raise LyricRefusal(f"{name}: {alignment.refusal}")
                inserted.extend(transfer_lyrics(alignment, donor_events, targets[name], verse_selection, repairs))
            receipt["alignment"] = {"method": "encoded-donor-event-alignment", "voices": alignments, "verse_selection": verse_selection, "syllabic_role_repairs": repairs}
        elif policy == "text-alignment":
            text_spec = record["text"]
            text_path = Path(text_spec["path"])
            verify_source_hash(text_path, text_spec["sha256"])
            strophes = syllabify_strophes(text_path.read_text(encoding="utf-8"))
            strophe_index = int(text_spec.get("strophe_index", 1))
            if strophe_index < 1 or strophe_index > len(strophes):
                raise LyricRefusal(f"strophe {strophe_index} is not in the text source ({len(strophes)} strophes)")
            stanza = strophes[strophe_index - 1]
            voices_requested = list(text_spec.get("voices") or [text_spec.get("voice", "soprano")])
            thresholds = {**DEFAULT_TEXT_THRESHOLDS, **(text_spec.get("thresholds") or {})}
            receipt["source"] = {
                "kind": "syllabified-text",
                "path": str(text_path),
                "sha256": text_spec["sha256"],
                "repository": text_spec.get("repository"),
                "revision": text_spec.get("revision"),
                "license": text_spec.get("license"),
                "language": text_spec.get("language"),
                "strophe_index": strophe_index,
                "strophes_supplied": [str(index) for index in range(1, len(strophes) + 1)],
                "line_count": len(stanza.lines),
                "syllable_count": len(stanza.syllables),
                "normalizations": stanza.normalizations,
                "facsimile": text_spec.get("facsimile"),
            }
            # Each voice is aligned independently against its own note/rest sequence; a refused voice keeps no lyrics
            # and carries its own refusal, so the work can be partially restored without guessing any underlay.
            voice_receipts: dict[str, Any] = {}
            accepted_voices: list[str] = []
            for voice in voices_requested:
                unfolded_events, origin = unfold_part_events(targets[voice])
                witness = (text_spec.get("witnesses") or {}).get(voice)
                voice_stanza = stanza
                if witness and witness.get("line_overrides"):
                    # The print sets this voice's words differently (for example an un-elided word on its extra
                    # notes); the override is a recorded, page-cited variant of the same strophe for this voice only.
                    lines = [" ".join(_syllable_texts(line)) for line in stanza.lines]
                    for number, replacement in witness["line_overrides"].items():
                        lines[int(number) - 1] = replacement
                    voice_stanza = syllabify_lines(lines)
                alignment = align_text(voice_stanza, unfolded_events, thresholds, witnesses=witness)
                voice_receipts[voice] = {
                    "target_repeat_unfolded": any(item["kind"] == "end" for item in targets[voice].repeats),
                    "sounded_notes": sum(1 for event in unfolded_events if not event.is_rest),
                    "witness": witness,
                    **alignment.as_dict(),
                }
                if alignment.accepted:
                    accepted_voices.append(voice)
                    inserted.extend(
                        text_lyrics(voice_stanza, alignment, targets[voice], verse=int(text_spec.get("verse_number", 1)), origin=origin, repeats=(witness or {}).get("repeats"))
                    )
                else:
                    receipt["focused_review"].append(f"{voice}: text alignment refused — {alignment.refusal}")
            receipt["alignment"] = {
                "method": "text-constraint-alignment",
                "voices_requested": voices_requested,
                "voices_restored": accepted_voices,
                "voices_refused": [voice for voice in voices_requested if voice not in accepted_voices],
                "thresholds": thresholds,
                "voices": voice_receipts,
            }
            if not accepted_voices:
                raise LyricRefusal("; ".join(f"{voice}: {voice_receipts[voice]['refusal']}" for voice in voices_requested))
            if len(accepted_voices) < len(voices_requested):
                partial_refusal = "; ".join(
                    f"{voice}: {voice_receipts[voice]['refusal']}" for voice in voices_requested if voice not in accepted_voices
                )
        elif policy == "transcribed-underlay":
            # An exact note-linked underlay transcribed by the adjudicator from a cited public score whose note reading
            # matches the target; every syllable names its target sounded event, so nothing is inferred.
            spec = record["underlay"]
            path = Path(spec["path"])
            verify_source_hash(path, spec["sha256"])
            transcription = json.loads(path.read_text(encoding="utf-8"))
            receipt["source"] = {
                "kind": "transcribed-underlay",
                "path": str(path),
                "sha256": spec["sha256"],
                "score": transcription.get("score"),
                "license": spec.get("license") or (transcription.get("score") or {}).get("rights"),
                "transcriber": transcription.get("transcriber"),
                "reading_check": transcription.get("reading_check"),
            }
            voices_done: dict[str, Any] = {}
            for voice, entries in transcription["voices"].items():
                events = targets[voice].events
                carriers = targets[voice].carriers
                seen: set[tuple[int, int]] = set()
                for entry in entries:
                    index = int(entry["event"])
                    if index < 0 or index >= len(events) or events[index].is_rest:
                        raise LyricRefusal(f"{voice}: transcription names event {index}, which is not a sounded note")
                    key = (index, int(entry.get("verse", 1)))
                    if key in seen:
                        raise LyricRefusal(f"{voice}: event {index} receives two syllables for verse {key[1]}")
                    seen.add(key)
                    inserted.append(InsertedLyric(carriers[index], Lyric(int(entry.get("verse", 1)), entry["text"], entry.get("syllabic", "single"), bool(entry.get("extend")))))
                voices_done[voice] = {"accepted": True, "assignment_count": len(entries), "sounded_notes": sum(1 for event in events if not event.is_rest), "melisma_events": sorted({int(e["event"]) + 1 for e in entries if e.get("extend")})}
            receipt["alignment"] = {"method": "transcribed-underlay", "voices": voices_done}
        else:
            raise LyricRefusal(f"unsupported lyric policy {policy!r}")
        layout_receipts = apply_layout_directives(parts, list(record.get("layout_directives") or []))
        if record.get("replace_existing_lyrics"):
            for name, part in zip(VOICE_NAMES, parts):
                removed.extend({"part": name, **item} for item in strip_lyrics(part))
        elif any(target.existing_lyric_count for target in targets.values()):
            raise LyricRefusal("target already carries lyrics and the manifest does not authorize replacement")
        by_part: dict[str, list[InsertedLyric]] = {name: [] for name in VOICE_NAMES}
        note_owner = {id(note): name for name, part in zip(VOICE_NAMES, parts) for note in part.iter() if _local(note) == "note"}
        for item in inserted:
            by_part[note_owner[id(item.note)]].append(item)
        for name, part in zip(VOICE_NAMES, parts):
            created.extend(enrich_part_lyrics(part, by_part[name]))
        # A work counts as restored only when every requested voice aligned; otherwise it is an explicit partial
        # restoration that stays out of the fully-restored publication set.
        receipt["status"] = "partial" if partial_refusal else "restored"
        receipt["refusal"] = partial_refusal
        receipt["removed_lyrics"] = removed
        receipt["inserted_lyric_count"] = len(inserted)
        receipt["inserted_text_sha256"] = _fingerprint_text(inserted)
        receipt["layout_directives"] = layout_receipts
    except LyricRefusal as error:
        # Restore nothing: the caller keeps the prior score and records the exact blocker.
        receipt["status"] = "blocked"
        receipt["refusal"] = str(error)
        receipt["focused_review"] = [str(error)]
        inserted = []
    receipt["parts"] = {name: lyric_counts(part) for name, part in zip(VOICE_NAMES, parts)}
    return created, removed_elements, receipt
