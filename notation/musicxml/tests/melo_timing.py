#!/usr/bin/env python3
"""MusicXML music-data cursor traversal shared by MeloPresto semantic checks."""

from fractions import Fraction


def timed_music_data(part):
    """Yield (measure index, measure, child, score offset) in document order."""
    divisions = 1
    for measure_index, measure in enumerate(part.findall("measure")):
        cursor = Fraction(0)
        last_onset = {}
        for child in list(measure):
            if child.tag == "attributes":
                yield measure_index, measure, child, cursor
                value = child.findtext("divisions")
                if value is not None:
                    divisions = int(value)
                continue
            if child.tag == "note":
                voice = child.findtext("voice", "1")
                onset = last_onset.get(voice, cursor) if child.find("chord") is not None else cursor
                yield measure_index, measure, child, onset
                if child.find("chord") is None:
                    last_onset[voice] = onset
                    duration = int(child.findtext("duration", "0"))
                    cursor += Fraction(duration, divisions)
                continue
            yield measure_index, measure, child, cursor
            duration = int(child.findtext("duration", "0"))
            if child.tag == "forward":
                cursor += Fraction(duration, divisions)
            elif child.tag == "backup":
                cursor -= Fraction(duration, divisions)
                if cursor < 0:
                    raise ValueError(f"measure {measure.get('number')}: backup moves before measure start")
