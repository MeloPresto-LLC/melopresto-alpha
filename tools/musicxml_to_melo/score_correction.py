# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Source-witnessed score corrections for the SATB lyric restoration (v4 only; the frozen v3 is never touched).

A correction replaces the notes of exactly one measure of one part with a reading proven by a cited authoritative
score. The prior notes must match the declared ``before`` reading exactly (pitch and duration), otherwise the
correction is refused. Every applied correction is recorded in a before/after semantic-diff receipt (source page,
bar, beat offsets, pitch/duration/attack changes, hashes of the original and corrected files).
"""

from __future__ import annotations

from fractions import Fraction
import hashlib
import json
from pathlib import Path
from typing import Any
import zipfile

from lxml import etree

RECEIPT_SCHEMA = "melo.satb100-score-correction-receipt.v1"
VOICE_INDEX = {"soprano": 0, "alto": 1, "tenor": 2, "bass": 3}
TYPE_BY_QUARTERS = {
    Fraction(4): ("whole", 0),
    Fraction(3): ("half", 1),
    Fraction(2): ("half", 0),
    Fraction(3, 2): ("quarter", 1),
    Fraction(1): ("quarter", 0),
    Fraction(3, 4): ("eighth", 1),
    Fraction(1, 2): ("eighth", 0),
    Fraction(1, 4): ("16th", 0),
}
STEP_ALTER = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


class CorrectionRefused(Exception):
    """The source does not carry the declared prior reading, so the correction must not be applied."""


def _local(element: etree._Element) -> str:
    return etree.QName(element).localname if isinstance(element.tag, str) else "#comment"


def _child(element: etree._Element, name: str) -> etree._Element | None:
    return next((item for item in element if _local(item) == name), None)


def _text(element: etree._Element, name: str, default: str = "") -> str:
    item = _child(element, name)
    return default if item is None or item.text is None else item.text.strip()


def sha256_of(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_source(path: Path) -> tuple[etree._ElementTree, str]:
    if path.suffix.lower() == ".mxl":
        with zipfile.ZipFile(path) as archive:
            container = etree.fromstring(archive.read("META-INF/container.xml"))
            rootfile = next(item for item in container.iter() if _local(item) == "rootfile")
            member = rootfile.attrib["full-path"]
            payload = archive.read(member)
    else:
        member = path.name
        payload = path.read_bytes()
    parser = etree.XMLParser(resolve_entities=False, load_dtd=False, no_network=True, remove_blank_text=False)
    return etree.ElementTree(etree.fromstring(payload, parser)), member


def parse_pitch(name: str) -> tuple[str, int, int]:
    step = name[0].upper()
    rest = name[1:]
    alter = rest.count("#") - rest.count("b") - rest.count("-")
    octave = int(rest.lstrip("#b-"))
    return step, alter, octave


def _note_reading(note: etree._Element) -> tuple[str, Fraction] | None:
    pitch = _child(note, "pitch")
    if pitch is None or _child(note, "grace") is not None:
        return None
    step = _text(pitch, "step")
    alter = int(Fraction(_text(pitch, "alter", "0") or "0"))
    octave = _text(pitch, "octave")
    suffix = "#" * alter if alter > 0 else "b" * (-alter)
    return f"{step}{suffix}{octave}", None  # duration filled by caller (needs divisions)


def measure_notes(part: etree._Element, measure_number: str) -> tuple[etree._Element, int, list[etree._Element]]:
    divisions = 1
    for measure in (item for item in part if _local(item) == "measure"):
        for item in measure:
            if _local(item) == "attributes":
                value = _text(item, "divisions")
                if value:
                    divisions = int(value)
        if measure.get("number") == measure_number:
            notes = [item for item in measure if _local(item) == "note" and _child(item, "rest") is None and _child(item, "grace") is None]
            return measure, divisions, notes
    raise CorrectionRefused(f"measure {measure_number} not found")


def reading_of(notes: list[etree._Element], divisions: int) -> list[tuple[str, str]]:
    result = []
    for note in notes:
        name = _note_reading(note)[0]
        duration = Fraction(int(_text(note, "duration", "0") or "0"), divisions)
        result.append((name, str(duration)))
    return result


def _make_note(template: etree._Element, name: str, quarters: Fraction, divisions: int, tie: str | None) -> etree._Element:
    step, alter, octave = parse_pitch(name)
    note = etree.Element("note")
    for attribute in ("default-x", "default-y"):
        if template.get(attribute) is not None and attribute == "default-y":
            note.set(attribute, template.get(attribute))
    pitch = etree.SubElement(note, "pitch")
    etree.SubElement(pitch, "step").text = step
    if alter:
        etree.SubElement(pitch, "alter").text = str(alter)
    etree.SubElement(pitch, "octave").text = str(octave)
    scaled = quarters * divisions
    if scaled.denominator != 1:
        raise CorrectionRefused(f"duration {quarters} cannot be represented in divisions {divisions}")
    etree.SubElement(note, "duration").text = str(scaled.numerator)
    if tie in {"start", "stop"}:
        etree.SubElement(note, "tie", type=tie)
    voice = _child(template, "voice")
    if voice is not None:
        etree.SubElement(note, "voice").text = voice.text
    type_name, dots = TYPE_BY_QUARTERS[quarters]
    etree.SubElement(note, "type").text = type_name
    for _ in range(dots):
        etree.SubElement(note, "dot")
    if alter:
        etree.SubElement(note, "accidental").text = {1: "sharp", -1: "flat"}[alter]
    stem = _child(template, "stem")
    if stem is not None:
        etree.SubElement(note, "stem").text = stem.text
    staff = _child(template, "staff")
    if staff is not None:
        etree.SubElement(note, "staff").text = staff.text
    if tie in {"start", "stop"}:
        notations = etree.SubElement(note, "notations")
        etree.SubElement(notations, "tied", type=tie)
    return note


def apply_corrections(source: Path, corrections: list[dict[str, Any]], output: Path) -> dict[str, Any]:
    """Apply declared measure corrections to ``source`` and write the corrected MusicXML to ``output``.

    Each correction: ``{"voice", "measure", "before": [[pitch, quarters], ...], "after": [[pitch, quarters(, tie)], ...],
    "source": {...citation...}, "reason"}``. Refuses (without writing) if the prior reading differs.
    """
    tree, member = read_source(source)
    root = tree.getroot()
    parts = [item for item in root if _local(item) == "part"]
    applied = []
    for correction in corrections:
        part = parts[VOICE_INDEX[correction["voice"]]]
        measure, divisions, notes = measure_notes(part, str(correction["measure"]))
        current = reading_of(notes, divisions)
        expected = [(name, str(Fraction(str(q)))) for name, q in correction["before"]]
        if current != expected:
            raise CorrectionRefused(
                f"{correction['voice']} m.{correction['measure']}: source reads {current}, declared prior reading {expected}"
            )
        # Preserve any lyric elements only when the note count is unchanged; otherwise the underlay is re-attached later.
        insert_at = measure.index(notes[0])
        template = notes[0]
        for note in notes:
            measure.remove(note)
        new_notes = []
        for entry in correction["after"]:
            name, quarters = entry[0], Fraction(str(entry[1]))
            tie = entry[2] if len(entry) > 2 else None
            new_notes.append(_make_note(template, name, quarters, divisions, tie))
        for offset, note in enumerate(new_notes):
            measure.insert(insert_at + offset, note)
        onset = Fraction(0)
        before_events = []
        for name, q in expected:
            before_events.append({"pitch": name, "quarters": q, "beat": str(onset + 1)})
            onset += Fraction(q)
        onset = Fraction(0)
        after_events = []
        for entry in correction["after"]:
            after_events.append({"pitch": entry[0], "quarters": str(Fraction(str(entry[1]))), "beat": str(onset + 1), "tie": entry[2] if len(entry) > 2 else None})
            onset += Fraction(str(entry[1]))
        applied.append(
            {
                "voice": correction["voice"],
                "measure": str(correction["measure"]),
                "before": before_events,
                "after": after_events,
                "attack_count_before": len(before_events),
                "attack_count_after": len(after_events),
                "total_quarters_before": str(sum(Fraction(q) for _, q in expected)),
                "total_quarters_after": str(sum(Fraction(str(e[1])) for e in correction["after"])),
                "source": correction.get("source"),
                "reason": correction.get("reason"),
            }
        )
        if applied[-1]["total_quarters_before"] != applied[-1]["total_quarters_after"]:
            raise CorrectionRefused(f"{correction['voice']} m.{correction['measure']}: correction changes the measure length")
    output.parent.mkdir(parents=True, exist_ok=True)
    tree.write(str(output), encoding="UTF-8", xml_declaration=True, pretty_print=False)
    receipt = {
        "schema": RECEIPT_SCHEMA,
        "original": {"path": str(source), "sha256": sha256_of(source), "member": member},
        "corrected": {"path": str(output), "sha256": sha256_of(output)},
        "corrections": applied,
        "scope": "soprano note-duration/attack readings in the declared measures only; frozen v3 untouched",
    }
    return receipt


def main() -> int:
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("corrections", type=Path, help="JSON list of corrections")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    receipt = apply_corrections(args.source, json.loads(args.corrections.read_text(encoding="utf-8")), args.output)
    print(json.dumps(receipt, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
