#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""A held Re0 through a change of the Reference Pitch by one generator, on a phone, through
MeloPresto Jammer's menu with MeloPresto Synth (MeloPresto Support).

The phone check of `run_part3_jammer.py held` without what a phone does not allow: it writes no
setting and no app data (the button-field keeps the owner's fingertip width, so only Re0 is
used), and it moves no sensor. The tuning is the engine's, set through the debug bridge, and put
back afterwards. Every touch stays between y 200 and y 2050. A debug build of MeloPresto Jammer,
which carries MeloPresto Synth's AAP plug-in, must be installed.

Usage: run_phone_key_change.py <device serial> <evidence folder> <runs>
"""
import json
import sys
import time
from pathlib import Path

import run_part3_jammer as r


def main():
    r.DEVICE = sys.argv[1]
    out, runs = Path(sys.argv[2]), int(sys.argv[3])
    results = []
    for run in range(1, runs + 1):
        folder = out / f"run{run}"
        capture = f"phone_key_change_run{run}"
        r.start_jammer(capture, fresh=False)
        status, _ = r.choose_synth("melopresto_synth", folder)
        r.held_tuning(r.REFERENCE_HZ)
        r.tap_text("Free Play")
        time.sleep(4.0)
        found = next(((x, y) for text, x, y in r.screen_texts() if text.startswith(r.screen_name("Re0") + " note center")), None)
        if found is None or not 200 <= found[1] <= 2050:
            raise SystemExit(f"Re0 is not on the button-field between y 200 and y 2050: {found}")
        note = {"name": "Re0", "n_per": 0, "n_gen": 0, "x": found[0], "y": found[1]}
        touch = r.hold_in_background(note, r.HELD_NOTE_MS)
        time.sleep(r.KEY_CHANGE_AFTER_SECONDS)
        r.held_tuning(r.REFERENCE_HZ * 2 ** (r.GENERATOR_CENTS / 1200))
        touch.wait()
        time.sleep(r.GAP_SECONDS)
        r.held_tuning(r.REFERENCE_HZ)
        r.shell("input keyevent BACK")
        r.wait_text("Synthesizer")
        crashes, log = r.crash_lines()
        (folder / "logcat.txt").write_text(log)
        instances = r.read_instances(r.pull_capture(capture, folder))
        reads = [r.native_read(i) for i in instances]
        playing = [(i, rd) for i, rd in zip(instances, reads) if any((n["n_per"], n["n_gen"]) == (0, 0) for n in r.native_notes(rd))]
        instance, read = playing[-1]
        case = r.held_case(instance, read, note, instance["facts"]["block_frames"], instance["facts"]["sample_rate"])
        result = {"run": run, "status_on_screen": status, "crash_lines": crashes, "refused_states": r.run_measure.refused_states(log), "key_change": case}
        (folder / "result.json").write_text(json.dumps(result, indent=1, default=float) + "\n")
        print(f"run {run}: moved {case.get('expected_move_cents')} cents, early {case.get('error_early_cents')}, late {case.get('error_late_cents')}, pass {case['pass']}", flush=True)
        results.append(result)
    (out / "results.json").write_text(json.dumps(results, indent=1, default=float) + "\n")


if __name__ == "__main__":
    main()
