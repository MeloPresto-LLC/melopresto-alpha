#!/usr/bin/env python3
"""Pinned oracle for current V5 documents and historical V3 change tuples.

V5 compares the complete canonical document with vectors/melo_enrichment_v5.json;
its spelled root, relative events, configurations and notes remain distinct.
The tuple rules below apply only to historical V3 fixtures.

For every melo:change in a fixture, the triple (the melo:staff-state before
the one the change follows, the melo:staff-state it follows, the melo:change
itself) must equal — after XML canonicalization — exactly one case in the
Kernel-pinned vectors (vectors/melo_change_events_v3.json). Pure lookup: this
script never classifies a change, never diffs states, and never derives a
key vector, tonic, or rotation; the Kernel wrote every expected value.

A hand-corrupted summary (e.g. a flipped direction) fails because the change
element no longer matches; a state hand-corrupted while its summary is left
stale fails because the state half of the tuple no longer matches — the two
corruption vectors named by the owner's oracle ruling.

Usage: melo_change_events.py <vectors.json> <fixture.musicxml>...
Exit 0 when every change in every fixture matches a pinned tuple and at least
one change was checked; nonzero otherwise.
"""
import json, sys
import xml.etree.ElementTree as ET

MELO = "urn:melopresto:musicxml:4"

NS = {"melo": MELO}


def canonical(xml_text):
    """Whitespace-insensitive canonical form of an XML fragment."""
    return ET.canonicalize(xml_text, strip_text=True)


def wrap(fragment):
    """Vectors and fixture fragments both use the melo: prefix; bind it."""
    return f'<root xmlns:melo="{MELO}">{fragment}</root>'


def canonical_element(element):
    return canonical(wrap(ET.tostring(element, encoding="unicode")))


def main():
    vectors = json.load(open(sys.argv[1]))
    if vectors.get("schema") == "melo.musicxml-enrichment-vectors.v5":
        # Compare the complete document, including exact event placement and
        # unchanged source content. The Kernel supplies every expected value.
        # This branch neither upgrades historical data nor derives intervals.
        ET.register_namespace("melo", "urn:melopresto:musicxml:5")
        signature = lambda source: canonical(ET.tostring(ET.fromstring(source), encoding="unicode"))
        pinned = {signature(case["musicxml"]) for case in vectors["cases"]}
        if len(sys.argv) < 3 or not pinned:
            print("no version-5 fixture or vector was supplied")
            return 1
        failures = []
        for path in sys.argv[2:]:
            with open(path, encoding="utf-8") as source:
                if signature(source.read()) not in pinned:
                    failures.append(f"{path}: canonical document does not match a Kernel-pinned V5 enrichment vector")
        for failure in failures:
            print(failure)
        return 1 if failures else 0
    if vectors.get("schema") != "melo.musicxml-change-events.v3":
        print("vectors file is not melo.musicxml-change-events.v3")
        return 2
    pinned = set()
    for case in vectors["cases"]:
        pinned.add((
            canonical(wrap(case["old_state_xml"])),
            canonical(wrap(case["new_state_xml"])),
            canonical(wrap(case["change_xml"])),
        ))
    ET.register_namespace("melo", MELO)
    checked = 0
    failures = []
    for path in sys.argv[2:]:
        root = ET.parse(path).getroot()
        # Document-order list of every staff-state; a change's own state is
        # the staff-state immediately before it, and the previous state is
        # the one before that in document order (single-lane contract).
        states = list(root.iter(f"{{{MELO}}}staff-state"))
        for attributes in root.iter("attributes"):
            children = list(attributes)
            for index, child in enumerate(children):
                if child.tag != f"{{{MELO}}}change":
                    continue
                checked += 1
                if index == 0 or children[index - 1].tag != f"{{{MELO}}}staff-state":
                    failures.append(f"{path}: melo:change not immediately after a melo:staff-state")
                    continue
                own = children[index - 1]
                position = states.index(own)
                if position == 0:
                    failures.append(f"{path}: melo:change follows the first state; no previous state")
                    continue
                previous = states[position - 1]
                triple = (canonical_element(previous), canonical_element(own), canonical_element(child))
                if triple not in pinned:
                    failures.append(f"{path}: (previous state, own state, melo:change) tuple #{checked} is not a Kernel-pinned vector")
    for f in failures:
        print(f)
    if checked == 0:
        print("no melo:change elements were checked")
        return 1
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
