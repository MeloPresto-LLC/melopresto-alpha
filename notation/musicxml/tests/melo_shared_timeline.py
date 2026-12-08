#!/usr/bin/env python3
"""Historical version-4 validation only; current V5 uses its canonical document oracle.

Check that every MeloPresto part declares shared states at identical score times."""

import copy
import sys
import xml.etree.ElementTree as ET

from melo_timing import timed_music_data

MELO = "urn:melopresto:musicxml:4"
J = f"{{{MELO}}}"


def shared_state_signature(state):
    projected = copy.deepcopy(state)
    extent = projected.find(J + "extent")
    if extent is not None:
        projected.remove(extent)
    return ET.canonicalize(ET.tostring(projected, encoding="unicode"), strip_text=True)


def timeline(part):
    events = []
    for measure_index, _, child, offset in timed_music_data(part):
        if child.tag != "attributes":
            continue
        for state in child.findall(J + "staff-state"):
            events.append((measure_index, offset, state.get("number", "1"), shared_state_signature(state)))
    return events


def main():
    if len(sys.argv) < 2:
        print("usage: melo_shared_timeline.py <fixture.musicxml>...")
        return 2
    failures = []
    for path in sys.argv[1:]:
        root = ET.parse(path).getroot()
        parts = [part for part in root.findall("part") if part.find(".//" + J + "staff-state") is not None]
        if len(parts) < 2:
            continue
        expected = timeline(parts[0])
        for part in parts[1:]:
            if timeline(part) != expected:
                failures.append(f"{path}: MeloPresto part {part.get('id')} differs in exact shared staff-state timeline")
    for failure in failures:
        print(failure)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
