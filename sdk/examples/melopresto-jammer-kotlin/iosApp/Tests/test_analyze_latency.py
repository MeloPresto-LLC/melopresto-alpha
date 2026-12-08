# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

import tempfile
import unittest
from pathlib import Path

import numpy as np

from analyze_latency import analyze


class TraceTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.trace = Path(folder.name) / "sample.tsv"
        self.trace.write_text(
            "route\t0\tSinger\nbuffer\t0\t0\t1000\t1000\n"
            + "uikit_on\t40000000\ndelivered\t44000000\non\t44100000\t62\n"
            "note_entry\t44200000\nenqueued\t44300000\nschedule\t44400000\n"
            "render\t45000000\t44400000\t47000000\t32\noff\t100000000\t62\n"
        )
        self.pcm = np.zeros((1000, 2), dtype="<f4")
        self.pcm[45, 0] = 1  # Prior sound before this note's render must be ignored.
        self.pcm[48, 1] = 0.1
        self.pcm.tofile(self.trace.with_suffix(".f32"))

    def test_separates_delivery_from_render_and_uses_both_channels(self):
        result = analyze(self.trace, 1, 0)
        self.assertEqual(result["quiet_count"], 1)
        self.assertEqual(result["milliseconds"]["delivery_to_signal"]["median"], 4)
        self.assertEqual(result["milliseconds"]["touch_to_signal"]["median"], 8)

    def test_rejects_missing_touches_render_gaps_and_unmatched_releases(self):
        with self.assertRaises(ValueError):
            analyze(self.trace, 2, 0)
        original = self.trace.read_text()
        for bad in (original + "render_gap\t1\n", original.replace("000\t62\n", "000\t61\n", 1),
                    original.replace("44400000\t47000000", "44400000\t0")):
            self.trace.write_text(bad)
            with self.assertRaises(ValueError):
                analyze(self.trace, 1, 0)

    def test_rejects_silence_and_residual_signal_below_relative_floor(self):
        for peak in (0, 0.05):
            self.pcm[:] = peak
            self.pcm.tofile(self.trace.with_suffix(".f32"))
            with self.assertRaises(ValueError):
                analyze(self.trace, 1, 0)
