# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""JSON subprocess boundary around unchanged Harmalysis 0.9.1 and Lark 0.8.9."""
import json
import sys

import harmalysis
from harmalysis.classes.harmalysis import Harmalysis


def spelling(value):
    return dict(step=value.note_letter, alter=value.alterations.get(value.alteration, 0), octave=4)


def key_value(value):
    return None if value is None else dict(tonic=spelling(value.tonic), mode=value.scale)


def encode(value):
    chord = value.chord
    chord.get_pitch_spellings()
    return dict(main_key=key_value(value.main_key), governing_key=key_value(Harmalysis.established_key),
        tonicized_keys=[key_value(k) for k in value.tonicized_keys],
        secondary_key=key_value(value.secondary_key), root=spelling(chord.root),
        members=[spelling(p) for p in chord.pitch_spellings], inversion=getattr(chord, 'inversion', 0),
        descriptive_chord=str(chord), implicit=value.implicit,
        alternative=None if value.alternative is None else encode(value.alternative))


def main():
    labels = json.load(sys.stdin)
    Harmalysis.established_key = None
    output = []
    for label in labels:
        if not output and '=>:' not in label:
            raise ValueError('opening annotation must establish a key explicitly')
        value = harmalysis.parse(label)
        if Harmalysis.established_key is None:
            raise ValueError('source lacks an established governing key')
        output.append(encode(value))
    json.dump(output, sys.stdout)


if __name__ == '__main__':
    main()
