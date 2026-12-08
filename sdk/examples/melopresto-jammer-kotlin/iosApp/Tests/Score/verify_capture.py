# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Compare the physical-phone QA fixtures with the saved, single-staff Score document."""
import argparse
from collections import Counter
from fractions import Fraction
from pathlib import Path
import xml.etree.ElementTree as ET
from zipfile import ZipFile


def read_score(path):
    if path.suffix == ".mscz":
        with ZipFile(path) as archive:
            scores = [name for name in archive.namelist() if name.endswith(".mscx")]
            if len(scores) != 1:
                raise ValueError("Expected one score in the .mscz file")
            return ET.fromstring(archive.read(scores[0]))
    return ET.parse(path).getroot()


def played_chords(trace):
    active = set()
    chords = []
    for line in trace.read_text().splitlines():
        # Field probe format is Core MIDI host timestamp followed by UMP words.
        _, *words = line.split()
        for word in words:
            packet = bytes.fromhex(word)
            if len(packet) != 4 or packet[0] >> 4 != 2:
                raise ValueError(f"Expected a MIDI 1 channel voice UMP: {word}")
            status, pitch, velocity = packet[1:]
            key = (status % 16, pitch)
            if status >> 4 == 9 and velocity:
                if key in active:
                    raise ValueError(f"Repeated Note On without release: {key}")
                if not active:
                    chords.append([])
                active.add(key)
                chords[-1].append(pitch)
            elif status >> 4 == 8 or status >> 4 == 9 and not velocity:
                active.remove(key)
    if active or not chords:
        raise ValueError(f"Incomplete phone performance: {active=}, chords={len(chords)}")
    return [sorted(chord) for chord in chords]


def written_chords(root):
    staffs = root.findall("./Score/Staff")
    if len(staffs) != 1:
        raise ValueError("The test requires one staff")
    attacks = []
    held = {}
    duration = {"whole": 4, "half": 2, "quarter": 1, "eighth": Fraction(1, 2),
                "16th": Fraction(1, 4), "32nd": Fraction(1, 8)}
    for chord in staffs[0].findall("./Measure/voice/Chord"):
        group = {}
        quarter_beats = Fraction(duration[chord.findtext("durationType")])
        dots = int(chord.findtext("dots", "0"))
        quarter_beats *= 2 - Fraction(1, 2**dots)
        for note in chord.findall("Note"):
            pitch = int(note.findtext("pitch"))
            ties = note.findall("Spanner[@type='Tie']")
            continues = any(tie.find("prev") is not None for tie in ties)
            target = held.pop(pitch) if continues else group
            target[pitch] = target.get(pitch, 0) + quarter_beats
            if any(tie.find("next") is not None for tie in ties):
                held[pitch] = target
        if group:
            attacks.append(group)
    if held:
        raise ValueError(f"Score ends with unfinished ties on {list(held)}")
    return attacks


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    parser.add_argument("score", type=Path)
    parser.add_argument("--quarters-per-attack", type=Fraction)
    args = parser.parse_args()
    played = played_chords(args.trace)
    written = written_chords(read_score(args.score))
    actual = [sorted(group) for group in written]
    if played != actual:
        raise SystemExit(f"FAIL: phone played {played}, Score saved {actual}")
    if args.quarters_per_attack is not None:
        lengths = Counter(length for group in written for length in group.values())
        if set(lengths) != {args.quarters_per_attack}:
            raise SystemExit(f"FAIL: saved quarter-beat lengths {lengths}")
    print(f"PASS: {actual} with matched phone releases and Score ties checked")


if __name__ == "__main__":
    main()
