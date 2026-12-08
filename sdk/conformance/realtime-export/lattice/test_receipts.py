# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Fault injection for the receiver-boundary oracle; no synth is required."""
import tempfile
import unittest
from pathlib import Path
from verify_receipts import decode, verify

GOLDEN = bytes.fromhex('f0 7d 4d 65 6c 6f 50 72 65 73 74 6f 4c 01 00 01 3f 01 00 00 00 00 00 00 00 00 00 01 00 00 00 00 00 00 00 00 00 7c 7f 7f 7f 0f 07 00 00 00 00 5b f7')
EXPECTED = dict(group=0, channel=1, key=63, voice=1, sequence=1, nPer=-4, nGen=7)

class ReceiptsTest(unittest.TestCase):
    def check(self, rows, expected=None):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'receipts.txt'
            path.write_text('\n'.join(rows) + '\n')
            return verify(path, [EXPECTED] if expected is None else expected)

    def test_vst3_and_clap_full_pair(self):
        self.assertEqual(decode(GOLDEN), EXPECTED)
        for note in ('100 N 1 1 63', '100 M -1 -1 -1 91 3f 60'):
            self.assertTrue(self.check([note, '100 S -1 -1 -1 ' + GOLDEN.hex(' ')])['pass'])

    def test_ump_fragmented_pair(self):
        chunks = [GOLDEN[1:-1][i:i+6] for i in range(0,47,6)]
        rows = ['100 U -1 -1 -1 40 91 3f 00 99 99 00 00']
        for i, chunk in enumerate(chunks):
            status = 1 if i == 0 else 3 if i == len(chunks)-1 else 2
            packet = bytes([0x30, status*16+len(chunk)]) + chunk.ljust(6, b'\0')
            rows.append('100 U -1 -1 -1 ' + packet.hex(' '))
        self.assertTrue(self.check(rows)['pass'])
        for bad in (rows[:-1], rows[:2] + rows[3:], rows[:1] + rows[2:]):
            with self.assertRaises(AssertionError): self.check(bad)

    def test_missing_corrupt_wrong_pair_and_wrong_note_fail(self):
        note = '100 N 1 1 63'
        data = '100 S -1 -1 -1 ' + GOLDEN.hex(' ')
        with self.assertRaises(AssertionError): self.check([note])
        with self.assertRaises(AssertionError): self.check([note, data], [dict(EXPECTED, nGen=-5)])
        for wrong in ('101 N 1 1 63', '100 N 2 1 63', '100 N 1 2 63', '100 N 1 1 64'):
            with self.assertRaises(AssertionError): self.check([wrong, data])
        for i in range(len(GOLDEN)):
            corrupt = bytearray(GOLDEN); corrupt[i] ^= 1
            with self.assertRaises(AssertionError): self.check([note, '100 S -1 -1 -1 ' + corrupt.hex(' ')])

if __name__ == '__main__':
    unittest.main()
