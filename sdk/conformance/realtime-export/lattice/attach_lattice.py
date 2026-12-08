#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Attach source note identities to an offline MIDI capture for a plug-in host.

The sidecar lists note starts in capture order, with time/channel/key/voice/
sequence/nPer/nGen. Coordinates MUST come from the source note event, never
from the rounded MIDI key. Encoding uses the shared Rust wire codec.
"""
import argparse
import json
import math
import subprocess
from pathlib import Path


def attach(lines, identities, encoder):
    result = []
    index = 0
    for line in lines:
        result.append(line.rstrip())
        fields = line.split()
        if not fields or fields[0].startswith('#'):
            continue
        time = float(fields[0])
        assert math.isfinite(time) and time >= 0
        message = bytes(int(b, 16) for b in fields[1:])
        if len(message) != 3 or message[0] & 240 != 144 or not message[2]:
            continue
        assert index < len(identities), 'missing source note identity'
        identity = identities[index]
        assert abs(identity['time'] - time) <= 1e-9, 'source note time differs'
        assert identity['channel'] == message[0] & 15 and identity['key'] == message[1], 'source note address differs'
        args = [str(encoder), '0', str(identity['channel']), str(identity['key'])]
        args += [str(identity[k]) for k in ('voice', 'sequence', 'nPer', 'nGen')]
        payload = subprocess.check_output(args, text=True).strip()
        result.append(fields[0] + ' ' + payload)
        index += 1
    assert index == len(identities), 'unmatched source note identity'
    return '\n'.join(result) + '\n'


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('capture', type=Path)
    parser.add_argument('identities', type=Path)
    parser.add_argument('encoder', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    rendered = attach(args.capture.read_text().splitlines(), json.loads(args.identities.read_text()), args.encoder)
    args.output.write_text(rendered)
