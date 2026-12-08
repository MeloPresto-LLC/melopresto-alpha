# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Check the saved result of NativeScoreTests on a fresh, matching MeloPresto staff."""
import argparse
from fractions import Fraction
from pathlib import Path

from verify_capture import read_score


def performance(path):
    staff, = read_score(path).findall("./Score/Staff")
    attacks = []
    tied = {}
    durations = {"whole": 4, "half": 2, "quarter": 1, "eighth": Fraction(1, 2), "16th": Fraction(1, 4)}
    for chord in staff.findall("./Measure/voice/Chord"):
        beats = Fraction(durations[chord.findtext("durationType")])
        dots = int(chord.findtext("dots", "0"))
        beats *= 2 - Fraction(1, 2 ** dots)
        for note in chord.findall("Note"):
            identity = tuple(int(note.findtext(key)) for key in ("meloNPer", "meloNGen", "pitch", "tpc"))
            ties = note.findall("Spanner[@type='Tie']")
            if any(tie.find("prev") is not None for tie in ties):
                index = tied.pop(identity)
                attacks[index][1] += beats
            else:
                index = len(attacks)
                attacks.append([identity, beats])
            if any(tie.find("next") is not None for tie in ties):
                tied[identity] = index
    if tied:
        raise ValueError(f"Unfinished tie(s): {list(tied)}")
    return attacks


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("score", type=Path)
    args = parser.parse_args()
    actual = performance(args.score)
    expected = [[(0, 0, 62, 16), 2], [(-4, 7, 63, 23), 2], [(3, -5, 63, 11), 2]]
    if actual != expected:
        raise SystemExit(f"FAIL: expected (period,generator,key,spelling) and quarter beats {expected}; got {actual}")
    print("PASS: Re0, Ri0, Me0; D4, D-sharp4, E-flat4; exact coordinates and two quarter beats per attack")
