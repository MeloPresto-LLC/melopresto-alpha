# SPDX-License-Identifier: Apache-2.0
"""Exercise the public TiMS command line without third-party corpus data."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class TimsCliSmokeTest(unittest.TestCase):
    def test_original_c_major_progression(self):
        root = Path(__file__).resolve().parents[2]
        with tempfile.TemporaryDirectory() as temporary:
            scratch = Path(temporary)
            sources = scratch / "input"
            sources.mkdir()
            # This is a synthetic sequence, using the adapter's filename syntax.
            (sources / "synthetic_dt.txt").write_text("[C] I IV V I\n", encoding="utf-8")
            target = scratch / "output"
            summary = scratch / "summary.json"
            run = subprocess.run(
                [
                    sys.executable, "-m", "tools.tims_to_melo", "convert",
                    "--format", "rock", "--source-root", str(sources),
                    "--authority-root", str(target), "--summary-output", str(summary),
                ],
                cwd=root,
                text=True,
                capture_output=True,
                timeout=60,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            counts = json.loads(summary.read_text(encoding="utf-8"))["counts"]
            self.assertEqual(counts["result:Named"], 4)
            records = json.loads(
                (target / "data" / "chord-tokens.json").read_text(encoding="utf-8")
            )["rows"]
            self.assertEqual(
                [record["canonical_melo_name"] for record in records],
                ["Do5", "Fa5", "So5", "Do5"],
            )
