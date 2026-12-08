#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Independently decode coordinates returned by a plug-in input callback."""
import argparse
import json
from pathlib import Path


def decode(data):
    assert len(data) == 49 and data[:14] == b'\xf0\x7dMeloPrestoL\x01' and data[-1] == 247
    assert all(b < 128 for b in data[1:-1]) and sum(data[1:-1]) % 128 == 0
    def integer(start, count, bits):
        value = sum(data[start + i] << (7 * i) for i in range(count))
        assert value < 1 << bits
        return value
    def signed(start):
        n = integer(start, 5, 32)
        return n if n < (1 << 31) else n - (1 << 32)
    result = dict(group=data[14], channel=data[15], key=data[16], voice=integer(17, 10, 64),
                  sequence=integer(27, 10, 64), nPer=signed(37), nGen=signed(42))
    assert result['group'] < 16 and result['channel'] < 16 and result['key'] < 128 and result['voice']
    return result


def verify(path, expected):
    found = []
    last_on = None
    pending = bytearray()
    group = None
    for line in Path(path).read_text().splitlines():
        fields = line.split()
        frame, kind, note_id, channel, key = int(fields[0]), fields[1], *map(int, fields[2:5])
        data = bytes(int(b, 16) for b in fields[5:])
        payload = None
        if kind == 'N':
            last_on = (frame, 0, channel, key, note_id)
        elif kind == 'M' and data[0] & 240 == 144 and data[2]:
            last_on = (frame, 0, data[0] & 15, data[1], None)
        elif kind == 'S':
            payload = data
        elif kind == 'U':
            w = int.from_bytes(data[:4], 'big')
            if w >> 28 == 4 and (w >> 20) & 15 == 9:
                last_on = (frame, (w >> 24) & 15, (w >> 16) & 15, (w >> 8) & 127, None)
            elif w >> 28 == 3:
                status, count = data[1] >> 4, data[1] & 15
                assert status <= 3 and count <= 6 and all(b < 128 for b in data[2:2+count])
                if status in (0, 1):
                    assert not pending
                    group = w >> 24 & 15
                else:
                    assert pending and group == w >> 24 & 15
                pending.extend(data[2:2+count])
                if status in (0, 3):
                    payload = b'\xf0' + pending + b'\xf7'
                    pending.clear()
        if payload is not None:
            identity = decode(payload)
            assert last_on is not None and (frame, identity['group'], identity['channel'], identity['key']) == last_on[:4]
            if last_on[4] is not None:
                assert last_on[4] == identity['voice'], 'fixture source voice must match its VST3 note id'
            found.append(identity)
    assert not pending
    wanted = [{k: row[k] for k in ('group', 'channel', 'key', 'voice', 'sequence', 'nPer', 'nGen')} for row in expected]
    assert found == wanted, (found, wanted)
    return {'pass': True, 'retrieved_coordinate_pairs': found, 'receipt_file': str(path)}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('receipts', type=Path)
    parser.add_argument('expected', type=Path)
    args = parser.parse_args()
    print(json.dumps(verify(args.receipts, json.loads(args.expected.read_text())), indent=2))
