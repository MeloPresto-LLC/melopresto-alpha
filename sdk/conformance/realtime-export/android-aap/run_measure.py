#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Drive the AAP (Audio Plugins For Android) measuring host on an Android emulator.

Usage:
  run_measure.py install --host-apk <apk> [--plugin-apk <apk> ...]
  run_measure.py ready   --package <plug-in package> --out <folder>   (each run command: [--plugin-id <id>])
  run_measure.py pitch   --package <plug-in package> --out <folder> [--preset-index N]
  run_measure.py presets --package <plug-in package> --out <folder>
  run_measure.py timing  --package <plug-in package> --out <folder> [--long-seconds 600]
  run_measure.py native  --package <plug-in package> --out <folder> [--preset-index N]
  run_measure.py resummarize --folder <a pulled plan folder>
  run_measure.py collect --runs <folder of per-app folders> --out <one compact JSON file> [--merge]

Each run command writes a plan, has the host replay it, pulls the recordings
into <folder>/<plan name>/ and writes <folder>/<plan name>/summary.json.
Only an emulator is ever used: a device whose serial does not start with
"emulator-" is refused. With more than one emulator running, ANDROID_SERIAL
names the one to use. Recordings are local evidence and are not for Git.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).parent))

import aap_analyze as analyze  # noqa: E402
import aap_plan  # noqa: E402

HOST = "org.melopresto.conformance.aapmeasure"
ADB = os.environ.get("ADB", str(Path.home() / "Library/Android/sdk/platform-tools/adb"))


def emulator_serial():
    lines = subprocess.run([ADB, "devices"], capture_output=True, text=True, check=True).stdout.splitlines()[1:]
    serials = [line.split()[0] for line in lines if line.strip().endswith("device")]
    emulators = [serial for serial in serials if serial.startswith("emulator-")]
    named = os.environ.get("ANDROID_SERIAL")
    if named:
        if not named.startswith("emulator-") or named not in emulators:
            raise SystemExit(f"ANDROID_SERIAL names {named}, which is not a running emulator; adb shows {serials}")
        return named
    if len(emulators) != 1:
        raise SystemExit(f"need exactly one running emulator, or ANDROID_SERIAL naming one; adb shows {serials}")
    return emulators[0]


def adb(*arguments, check=True, capture=True, stdin=None, timeout=600):
    command = [ADB, "-s", emulator_serial(), *arguments]
    return subprocess.run(command, capture_output=capture, check=check, stdin=stdin, timeout=timeout)


def shell(command, check=True):
    return adb("shell", command, check=check).stdout.decode(errors="replace")


def install(host_apk, plugin_apks):
    for apk in [*plugin_apks, host_apk]:
        print("install", apk, flush=True)
        adb("install", "-r", "-g", str(apk), timeout=1800)


# MeloPresto Synth's retired separate app. Left installed, it is listed beside the plug-in in MeloPresto
# Jammer's package under the same name and version, and a driver could measure the wrong one.
RETIRED_SYNTH_PACKAGE = "org.melopresto.synth.aap"


def refuse_retired_app(listing):
    """Stops a driver when the device's package listing (`pm list packages`) holds the retired app."""
    if f"package:{RETIRED_SYNTH_PACKAGE}" in listing.split():
        raise SystemExit(f"the device still has {RETIRED_SYNTH_PACKAGE}, MeloPresto Synth's retired separate app; "
                         f"uninstall it first (adb -s <device> uninstall {RETIRED_SYNTH_PACKAGE}): MeloPresto Synth ships "
                         "inside MeloPresto Jammer's package")


def installed_apks(packages):
    """{package: SHA-256 of the APK file the device has installed for it}: the package manager's path
    of the installed base.apk (`pm path`), hashed on the device itself (`sha256sum`), so the hash is
    that of the file the device runs, not of a file named on this computer. None for a package that
    is not installed."""
    found = {}
    for package in sorted(packages):
        paths = [line.split(":", 1)[1].strip() for line in shell(f"pm path {package}", check=False).splitlines()
                 if line.startswith("package:")]
        base = next((path for path in paths if path.endswith("/base.apk")), None)
        if base is None or len(paths) != 1:
            # Not installed, or installed as split APKs (whose base alone is not the measured file).
            found[package] = None
            continue
        digest = shell(f"sha256sum {base}", check=False).split()
        found[package] = digest[0] if digest and len(digest[0]) == 64 else None
    return found


# The plug-in a driver was told to measure (`--plugin-id`), in a package that holds more than one.
PLUGIN_ID = None


def for_plugin(plan, plugin_id):
    """`plan` with `plugin_id` named in every case that names no plug-in itself: the measuring host
    opens the plug-in of that identifier in the case's package. With no identifier, the plan as it is
    (the host then opens the package's only plug-in, and refuses a package that holds several)."""
    if not plugin_id:
        return plan
    return {**plan, "cases": [{"plugin_id": plugin_id, **case} for case in plan.get("cases", [])]}


def run_plan(name, plan, out, kill_package=None, timeout=1800):
    """Send the plan, start the host on it, wait for it and pull the results. The notes record the
    SHA-256 of the installed APK of every package the plan's cases name, read on the device before and
    after the run (`installed`; `installed_changed` when they differ)."""
    out = Path(out) / name
    out.mkdir(parents=True, exist_ok=True)
    plan = for_plugin(plan, PLUGIN_ID)
    measured = {case["package"] for case in plan.get("cases", []) if case.get("package")}
    installed_before = installed_apks(measured)
    plan_file = out / "plan.json"
    plan_file.write_text(json.dumps(plan))
    refuse_retired_app(shell("pm list packages", check=False))
    shell(f"am force-stop {HOST}")
    shell(f"run-as {HOST} sh -c 'mkdir -p files/plans files/out && rm -rf files/out/{name}'")
    with plan_file.open("rb") as handle:
        adb("shell", f"run-as {HOST} sh -c 'cat > files/plans/{name}.json'", stdin=handle)
    adb("logcat", "-c", check=False)
    shell(f"am start -n {HOST}/.MeasureActivity --es plan {name}")
    notes = {"host_died": False, "killed_at": None}
    deadline = time.time() + timeout
    seen_alive = False
    while time.time() < deadline:
        listing = shell(f"run-as {HOST} ls files/out/{name} 2>/dev/null", check=False).split()
        if "done" in listing:
            break
        if kill_package and notes["killed_at"] is None and any(entry.endswith(".marker") for entry in listing):
            shell(f"am force-stop {kill_package}")
            notes["killed_at"] = time.time()
            print("stopped", kill_package, flush=True)
        alive = bool(shell(f"pidof {HOST}", check=False).strip())
        seen_alive = seen_alive or alive
        if seen_alive and not alive:
            time.sleep(1.0)
            if "done" not in shell(f"run-as {HOST} ls files/out/{name} 2>/dev/null", check=False).split():
                notes["host_died"] = True
                break
        time.sleep(0.5)
    else:
        notes["timed_out"] = True
    (out / "logcat.txt").write_bytes(adb("logcat", "-d", check=False).stdout)
    tar = subprocess.Popen([ADB, "-s", emulator_serial(), "exec-out", f"run-as {HOST} tar -c -C files/out {name}"],
                           stdout=subprocess.PIPE)
    subprocess.run(["tar", "-x", "-C", str(out.parent)], stdin=tar.stdout, check=False)
    tar.wait()
    shell(f"run-as {HOST} sh -c 'rm -rf files/out/{name} files/plans/{name}.json'", check=False)
    notes["installed"] = installed_apks(measured)
    notes["installed_changed"] = notes["installed"] != installed_before
    (out / "run-notes.json").write_text(json.dumps(notes, indent=1))
    return out, notes


def load_case(folder, case):
    name = case["name"]
    result_file = folder / f"{name}.json"
    result = json.loads(result_file.read_text()) if result_file.exists() else {"completed": False, "error": "no result file"}
    audio_file = folder / f"{name}.f32"
    audio = np.fromfile(audio_file, dtype="<f4").astype(np.float64) if audio_file.exists() else np.zeros(0)
    stamps_file = folder / f"{name}.blocks.bin"
    stamps = np.fromfile(stamps_file, dtype="<i8").reshape(-1, 2) if stamps_file.exists() else np.zeros((0, 2), dtype=np.int64)
    submits_file = folder / f"{name}.submits.bin"
    submits = np.fromfile(submits_file, dtype="<i8") if submits_file.exists() else np.zeros(0, dtype=np.int64)
    return result, audio, stamps, submits


def silent_blocks(audio, frames, first_block, end_block):
    """How many whole blocks between two blocks hold only zeros."""
    grid = audio[first_block * frames:end_block * frames]
    grid = grid[:len(grid) // frames * frames].reshape(-1, frames)
    return int(np.sum(np.all(grid == 0, axis=1)))


def block_time_stats(stamps):
    """How long each process call took, in milliseconds."""
    if len(stamps) == 0:
        return {"count": 0}
    return analyze.timing_stats((stamps[:, 1] - stamps[:, 0]) / 1e6)


# --- readiness ---------------------------------------------------------------

def summarize_ready(folder, plan, notes):
    sr, frames = plan["sample_rate"], plan["block_frames"]
    summary = {"notes": notes, "cases": {}}
    discovery = folder / "discovery.json"
    if discovery.exists():
        summary["discovery"] = json.loads(discovery.read_text())
    for case in plan["cases"]:
        result, audio, stamps, _ = load_case(folder, case)
        entry = {key: result.get(key) for key in ("completed", "failed_phase", "error", "plugin_id", "display_name", "version",
                                                    "ports", "audio_out_port", "connect_ms", "instantiate_ms", "prepare_ms",
                                                    "activate_ms", "state_after_prepare", "state_after_activate",
                                                    "state_after_process", "first_error_block", "disconnect_notice_block",
                                                    "midi_mapping_policy")}
        entry["started"] = (folder / f"{case['name']}.started").exists()
        entry["peak"] = float(np.max(np.abs(audio))) if len(audio) else 0.0
        entry["process_ms"] = block_time_stats(stamps)
        on_block = case["events"][0]["block"]
        if case["name"] in ("ready_note", "ready_after_kill") and len(audio):
            off_block = case["events"][-1]["block"]
            on, off = on_block * frames, off_block * frames
            entry["sounds"] = entry["peak"] > analyze.SILENCE
            entry["cents_from_key_69"] = analyze.peaks_near(audio[on + int(0.3 * sr):on + int(0.9 * sr)], analyze.key_hz(69), sr)
            entry["first_sounding_frames_after_note_on"] = (analyze.first_sounding_sample(audio, on) or -1) - on
            entry["release_db_1.5s_after_note_off"] = round(analyze.release_db(
                audio, (on + int(0.3 * sr), on + int(0.9 * sr)), (off + int(1.5 * sr), off + int(1.9 * sr))), 1)
        if case["name"] == "ready_kill" and len(audio):
            # The last block that still held sound, as seconds into the case.
            sounding = np.flatnonzero(np.abs(audio) > analyze.SILENCE)
            entry["sound_from_s"] = round(float(sounding[0]) / sr, 3) if len(sounding) else None
            entry["sound_until_s"] = round(float(sounding[-1]) / sr, 3) if len(sounding) else None
            entry["case_seconds"] = round(len(audio) / sr, 3)
            # After the plug-in's process ends the host may keep reading the same block.
            grid = audio[:len(audio) // frames * frames].reshape(-1, frames)
            same = np.flatnonzero(np.all(grid[1:] == grid[:-1], axis=1) & (np.max(np.abs(grid[1:]), axis=1) > analyze.SILENCE))
            entry["unchanged_sounding_blocks"] = int(len(same))
            entry["unchanged_from_s"] = round(float(same[0] + 1) * frames / sr, 3) if len(same) else None
            if len(same) and len(stamps) > same[0] + 1:
                entry["process_ms_before_stop"] = block_time_stats(stamps[:same[0] + 1])
                entry["process_ms_after_stop"] = block_time_stats(stamps[same[0] + 1:])
        summary["cases"][case["name"]] = entry
    return summary


# --- pitch -------------------------------------------------------------------

def summarize_pitch(folder, plan, notes):
    sr, frames = plan["sample_rate"], plan["block_frames"]
    summary = {"notes": notes, "carriers": {}}
    for case in plan["cases"]:
        result, audio, _, _ = load_case(folder, case)
        rows = []
        for segment in case["segments"]:
            on, off = segment["on_block"] * frames, segment["off_block"] * frames
            f_ref = analyze.key_hz(segment["key"])
            voices = len(segment["intended_cents"])
            if len(audio) < off:
                rows.append({**segment, "observed": None})
                continue
            if segment["kind"] == "pair":
                early = analyze.peaks_near(audio[on + int(0.3 * sr):on + int(1.9 * sr)], f_ref, sr, n=2)
                late = early
            else:
                early = analyze.peaks_near(audio[on + int(0.3 * sr):on + int(0.9 * sr)], f_ref, sr, n=voices)
                late = analyze.peaks_near(audio[on + int(1.2 * sr):on + int(1.8 * sr)], f_ref, sr, n=voices)
            intended_late = segment.get("intended_cents_late", segment["intended_cents"])

            def errors(observed, intended):
                if len(observed) != len(intended):
                    return None
                return [round(o - i, 3) for o, i in zip(sorted(observed), sorted(intended))]

            rows.append({**segment, "observed_early": early, "observed_late": late,
                         "error_early": errors(early, segment["intended_cents"]), "error_late": errors(late, intended_late),
                         "release_db": round(analyze.release_db(audio, (on + int(0.3 * sr), on + int(0.9 * sr)),
                                                                (off + int(1.0 * sr), off + int(1.4 * sr))), 1),
                         "silent_blocks_inside_note": silent_blocks(audio, frames, segment["on_block"] + 2, segment["off_block"])})
        plain = {row["key"]: row for row in rows if row["kind"] == "plain" and row.get("observed_early")}
        for row in rows:
            # The same reading taken against this case's own plain note on the same key,
            # which removes a pitch offset that belongs to the patch and not to the carrier.
            base = plain.get(row["key"])
            if base is None or row.get("observed_early") is None:
                continue
            intended_late = row.get("intended_cents_late", row["intended_cents"])
            for span, intended in (("early", row["intended_cents"]), ("late", intended_late)):
                observed, zero = row[f"observed_{span}"], base["observed_early" if row["kind"] == "pair" else f"observed_{span}"]
                row[f"error_from_plain_{span}"] = ([round(o - zero[0] - i, 3) for o, i in zip(sorted(observed), sorted(intended))]
                                                   if len(observed) == len(intended) and len(zero) == 1 else None)
        tail = audio[-int(0.5 * sr):] if len(audio) else np.zeros(0)
        summary["carriers"][case["carrier"]] = {
            "completed": result.get("completed"), "error": result.get("error"),
            "peak": float(np.max(np.abs(audio))) if len(audio) else 0.0,
            "final_half_second_rms": analyze.rms(tail), "segments": rows,
            "silent_blocks_inside_notes": int(sum(row.get("silent_blocks_inside_note", 0) for row in rows))}
    return summary


# --- MeloPresto Support ---------------------------------------------------------

WORKSPACE = Path(__file__).resolve().parents[4] / "Libraries" / "melo"
LIBRARY = Path(__file__).resolve().parents[4] / "Sounds" / "library"


def melo_support_words(request):
    """What the shared code writes, or reads, for MeloPresto Support (its example program `melo_support_words`)."""
    done = subprocess.run(["cargo", "run", "--offline", "--quiet", "-p", "melo-realtime-session", "--example", "melo_support_words"],
                          cwd=WORKSPACE, input=json.dumps(request), capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"melo_support_words refused the request: {done.stderr.strip()}")
    return json.loads(done.stdout)


def summarize_native(folder, plan, notes):
    """Each segment's sounding pitch before and after its change, in cents
    from the pitch the Kernel's sound-production component sounds for that note then, read by
    the estimator that knows nothing of what was sent."""
    sr, frames = plan["sample_rate"], plan["block_frames"]
    summary = {"notes": notes, "carriers": {}}
    for case in plan["cases"]:
        result, audio, _, _ = load_case(folder, case)
        rows = []
        for segment in case["segments"]:
            on, off = segment["on_block"] * frames, segment["off_block"] * frames
            if len(audio) < off:
                rows.append({**segment, "observed": None})
                continue
            early = analyze.peaks_near(audio[on + int(0.3 * sr):on + int(0.9 * sr)], segment["expected_hz_early"], sr)
            late = analyze.peaks_near(audio[on + int(1.2 * sr):on + int(1.8 * sr)], segment["expected_hz_late"], sr)
            rows.append({**segment, "error_early": early or None, "error_late": late or None,
                         "silent_blocks_inside_note": silent_blocks(audio, frames, segment["on_block"] + 2, segment["off_block"])})
        tail = audio[-int(0.5 * sr):] if len(audio) else np.zeros(0)
        summary["carriers"][case["carrier"]] = {
            "completed": result.get("completed"), "error": result.get("error"), "preset_name": result.get("preset_name"),
            "peak": float(np.max(np.abs(audio))) if len(audio) else 0.0,
            "final_half_second_rms": analyze.rms(tail), "segments": rows,
            "silent_blocks_inside_notes": int(sum(row.get("silent_blocks_inside_note", 0) for row in rows))}
    summary["verdicts"] = carrier_verdicts(summary)
    return summary


REFUSED_STATE = re.compile(r"MeloPresto Support: stated state (\d+) was refused: (.*)")


def refused_states(log):
    """Each stated state MeloPresto Synth's AAP plug-in refused, with its own words, from the device's log."""
    return [{"generation": int(found.group(1)), "why": found.group(2).strip()} for found in REFUSED_STATE.finditer(log)]


def measure_native(package, out, preset_index=None, name="native"):
    """MeloPresto Support's words, from the shared code, handed to the plug-in; its pitch read from the recording."""
    script, segments = aap_plan.native_script()
    printed = melo_support_words(aap_plan.native_request(LIBRARY, script))
    plan = aap_plan.native_plan(package, script, segments, printed, preset_index=preset_index)
    folder, notes = run_plan(name, plan, out, timeout=1800)
    summary = summarize_native(folder, plan, notes)
    summary["state"] = printed["state"]
    summary["refused_states"] = refused_states((folder / "logcat.txt").read_text(errors="replace") if (folder / "logcat.txt").exists() else "")
    if preset_index is not None:
        summary["preset_index"] = preset_index
        summary["preset_name"] = summary["carriers"]["melo_native"].get("preset_name")
    return folder, summary


def measure_refused_state(package, out, preset_index=None):
    """A stated state the plug-in must refuse, then a note: it must sound
    nothing (never the key's standard pitch) and the refusal must be in the
    device's log; then a whole state and a note, which must sound at the
    pitch the Kernel's sound-production component sounds for it. Every word is the shared
    code's (`melo_support_words`)."""
    b = aap_plan.blocks
    script = [(0, {"op": "unreadable_state"}),
              (b(0.5), {"op": "note_start", "voice": 1, "n_per": 0, "n_gen": 0, "strength": aap_plan.NATIVE_STRENGTH}),
              (b(2.5), {"op": "note_end", "voice": 1}),
              (b(3.5), {"op": "state"}), (b(3.5), {"op": "motion", **aap_plan.NEUTRAL_MOTION}),
              (b(4.0), {"op": "note_start", "voice": 2, "n_per": 0, "n_gen": 0, "strength": aap_plan.NATIVE_STRENGTH}),
              (b(6.0), {"op": "note_end", "voice": 2})]
    printed = melo_support_words(aap_plan.native_request(LIBRARY, script))
    events = aap_plan._merge([(block, [w for packet in answer["packets"] for w in packet["words"]]) for (block, _), answer in zip(script, printed["events"])])
    expected = printed["events"][5]["sounding"][0]["hz"]
    case = {"name": "refused_state", "carrier": "refused", "package": package, "mode": "offline",
            "settle_blocks": b(aap_plan.SETTLE_SECONDS), "duration_blocks": b(7.0), "events": events}
    if preset_index is not None:
        case["preset_index"] = preset_index
    plan = {"sample_rate": aap_plan.SAMPLE_RATE, "block_frames": aap_plan.BLOCK_FRAMES, "cases": [case]}
    folder, notes = run_plan("refused_state", plan, out, timeout=600)
    result, audio, _, _ = load_case(folder, case)
    sr, frames = plan["sample_rate"], plan["block_frames"]
    before = audio[b(0.5) * frames:b(3.0) * frames]
    after = analyze.peaks_near(audio[(b(4.0)) * frames + int(0.3 * sr):(b(4.0)) * frames + int(1.3 * sr)], expected, sr)
    log = (folder / "logcat.txt").read_text(errors="replace") if (folder / "logcat.txt").exists() else ""
    refused = refused_states(log)
    summary = {"notes": notes, "completed": result.get("completed"), "refused_states": refused,
               "rms_of_the_note_after_the_refused_state": analyze.rms(before),
               "error_cents_of_the_note_after_a_whole_state": after[0] if after else None, "expected_hz": expected}
    summary["pass"] = bool(result.get("completed") and len(refused) == 1 and analyze.rms(before) < analyze.SILENCE
                           and after and abs(after[0]) <= 1.0)
    return folder, summary


def measure_word_timing(package, out, preset_index=None):
    """The time from submitting a note to its sound, for the same isolated
    notes sent as MIDI 1.0, as MPE and as MeloPresto Support's words (which
    are longer), each in its own new instance."""
    midi1 = aap_plan.isolated_timing_case("timing_isolated_midi1", package,
                                          lambda i: aap_plan.ump.midi1_note_on(0, 69, aap_plan.VELOCITY7),
                                          lambda i: aap_plan.ump.midi1_note_off(0, 69))
    mpe_carrier = next(c for c in aap_plan.carriers() if c.name == "mpe_mcm_bend_after")
    mpe = aap_plan.isolated_timing_case("timing_isolated_mpe", package,
                                        lambda i: mpe_carrier.on(0, 69, 0.0), lambda i: mpe_carrier.off(0, 69),
                                        setup_words=mpe_carrier.setup())
    script = aap_plan.native_timing_script()
    printed = melo_support_words(aap_plan.native_request(LIBRARY, script))
    answers = [[word for packet in answer["packets"] for word in packet["words"]] for answer in printed["events"]]
    setup = answers[0] + answers[1]
    native = aap_plan.isolated_timing_case("timing_isolated_native", package,
                                           lambda i: answers[2 + 2 * i], lambda i: answers[3 + 2 * i], setup_words=setup)
    cases = [midi1, mpe, native]
    if preset_index is not None:
        for case in cases:
            case["preset_index"] = preset_index
    plan = {"sample_rate": aap_plan.SAMPLE_RATE, "block_frames": aap_plan.BLOCK_FRAMES, "cases": cases}
    folder, notes = run_plan("timing_words", plan, out, timeout=1800)
    summary = summarize_timing(folder, plan, notes)
    summary["words_per_note"] = {"midi1": len(midi1["events"][0]["words"]) + len(midi1["events"][1]["words"]),
                                 "mpe": len(mpe["events"][1]["words"]) + len(mpe["events"][2]["words"]),
                                 "native": len(answers[2]) + len(answers[3])}
    return folder, summary


def carrier_verdicts(summary, tolerance=1.0, prefix="error"):
    """Per carrier: the worst error per note-set kind (None where the number of
    sounding pitches was not the number intended), and whether every note
    sounded within the tolerance. prefix "error" reads against the key's
    standard pitch; "error_from_plain" against the case's own plain note."""
    table = {}
    for carrier, entry in summary["carriers"].items():
        kinds = {}
        for row in entry["segments"]:
            if row["kind"] == "repeat":
                continue
            errors = []
            for key in (f"{prefix}_early", f"{prefix}_late"):
                errors.append(None if row.get(key) is None else max(abs(e) for e in row[key]))
            worst = None if any(e is None for e in errors) else max(errors)
            kinds.setdefault(row["kind"], []).append(worst)
        table[carrier] = {kind: (None if any(v is None for v in values) else round(max(values), 2)) for kind, values in kinds.items()}
        table[carrier]["followed"] = all(v is not None and v <= tolerance for k, v in table[carrier].items() if k != "followed")
    return table


def patch_variation(summary):
    """Spread of the five repeated plain notes and of early against late spans (the patch's own variation)."""
    rows = [row for row in summary["carriers"].get("midi1_notes", {}).get("segments", []) if row["kind"] in ("repeat", "plain")]
    values = [v for row in rows for key in ("observed_early", "observed_late") for v in (row.get(key) or [])]
    return {"count": len(values), "min_cents": min(values), "max_cents": max(values),
            "spread_cents": round(max(values) - min(values), 3)} if values else {"count": 0}


# --- timing ------------------------------------------------------------------

def summarize_timing(folder, plan, notes):
    sr, frames = plan["sample_rate"], plan["block_frames"]
    period_ms = frames / sr * 1e3
    summary = {"notes": notes, "sample_rate": sr, "block_frames": frames, "block_period_ms": period_ms, "cases": {}}
    onset_frames = None
    for case in plan["cases"]:
        result, audio, stamps, submits = load_case(folder, case)
        entry = {"completed": result.get("completed"), "error": result.get("error"),
                 "first_error_block": result.get("first_error_block")}
        if not result.get("completed") or len(stamps) == 0:
            summary["cases"][case["name"]] = entry
            continue
        durations = (stamps[:, 1] - stamps[:, 0]) / 1e6
        entry["process_ms"] = analyze.timing_stats(durations)
        entry["blocks"] = int(len(stamps))
        entry["blocks_longer_than_period"] = int(np.sum(durations > period_ms))
        # How late each call started against an even grid laid through the earliest start:
        # this host's own thread waking late, not the plug-in.
        even = np.min(stamps[:, 0] - np.arange(len(stamps)) * result["period_ns"]) + np.arange(len(stamps)) * result["period_ns"]
        entry["block_start_lateness_ms"] = analyze.timing_stats((stamps[:, 0] - even) / 1e6)
        submit_of_onset = {event["onset"]: submits[index] for index, event in enumerate(case["events"]) if "onset" in event}
        onsets = [onset for onset in case["onsets"] if not onset["warm_up"]]
        # What the plug-in call itself cost the notes: the length of the process call that
        # carried each onset, and the same plus how late that call started against an even grid
        # (the lateness is this host's thread waking late, which an audio callback would not share).
        blocks_of_onsets = np.array([onset["block"] for onset in onsets])
        grid = np.min(stamps[:, 0] - np.arange(len(stamps)) * result["period_ns"])
        entry["process_ms_at_onsets"] = analyze.timing_stats(durations[blocks_of_onsets])
        entry["late_start_plus_process_ms_at_onsets"] = analyze.timing_stats(
            (stamps[blocks_of_onsets, 1] - (grid + blocks_of_onsets * result["period_ns"])) / 1e6)
        if case["name"].startswith("timing_isolated"):
            delays, times = [], []
            for onset in onsets:
                start = onset["block"] * frames
                first = analyze.first_sounding_sample(audio[:start + int(0.9 * sr)], start)
                if first is None:
                    continue
                delays.append(first - start)
                times.append(analyze.submit_to_sound_ms(submit_of_onset[onset["index"]], onset["block"], first - start, frames, stamps[:, 1]))
            entry["onsets_sent"], entry["onsets_heard"] = len(onsets), len(delays)
            entry["silent_blocks_inside_notes"] = int(sum(
                silent_blocks(audio, frames, onset["block"] + 2, onset["off_block"]) for onset in onsets))
            entry["first_sound_frames_after_event_block"] = {"median": float(np.median(delays)) if delays else None,
                                                             "min": int(min(delays)) if delays else None,
                                                             "max": int(max(delays)) if delays else None}
            entry["submit_to_sound_ms"] = analyze.timing_stats(times)
            onset_frames = int(np.median(delays)) if delays else None
        else:
            # At eight onsets a second a note may still ring when the next starts, so the
            # first sounding sample cannot be found by silence. The sample at which a note
            # starts to sound after its event is the plug-in's own, measured on the isolated
            # notes; the wall-clock time comes from the block stamps.
            length = (onsets[0]["off_block"] - onsets[0]["block"]) * frames
            starts = [onset["block"] * frames + (onset_frames or 0) for onset in onsets]
            present = analyze.notes_present(audio, sr, starts, [onset["key"] for onset in onsets], length)
            entry["onsets_sent"], entry["onsets_heard"] = len(onsets), int(sum(present))
            entry["onsets_missing"] = [onset["index"] for onset, ok in zip(onsets, present) if not ok][:50]
            if onset_frames is not None:
                times = [analyze.submit_to_sound_ms(submit_of_onset[onset["index"]], onset["block"], onset_frames, frames, stamps[:, 1])
                         for onset in onsets]
                entry["submit_to_sound_ms"] = analyze.timing_stats(times)
            entry["silent_blocks_inside_notes"] = int(sum(
                silent_blocks(audio, frames, onset["block"] + 2, onset["off_block"]) for onset in onsets))
            tail = audio[-int(0.25 * sr):]
            entry["final_quarter_second_rms"] = analyze.rms(tail)
            entry["stuck_note_at_end"] = bool(analyze.rms(tail) > analyze.SILENCE)
        summary["cases"][case["name"]] = entry
    return summary


# --- one compact file for the report ----------------------------------------

def installed_in(notes_list):
    """The one installed APK per package that every run's notes name, or None when a run names none,
    another, or one that changed during the run."""
    seen = {}
    for notes in notes_list:
        if not notes.get("installed") or notes.get("installed_changed"):
            return None
        for package, sha in notes["installed"].items():
            if sha is None or seen.setdefault(package, sha) != sha:
                return None
    return seen or None


def collect(runs):
    """Gather every app's summaries under `runs` into one compact document (no recordings). Each app
    states `installed`: the SHA-256 of the installed APK of each measured package, when every run of
    the app read the same one (see `installed_apks`)."""
    out = {"apps": {}}
    for folder in sorted(Path(runs).iterdir()):
        app = {}
        notes_list = [json.loads(summary.read_text()).get("notes", {}) for summary in sorted(folder.glob("*/summary.json"))]
        ready = folder / "ready" / "summary.json"
        if ready.exists():
            data = json.loads(ready.read_text())
            package = next(iter(data["cases"].values()))
            app["discovery"] = next((service for service in data.get("discovery", {}).get("services", [])
                                     if package.get("package") in (None, service.get("package"))
                                     and any(plugin["plugin_id"] == package.get("plugin_id") for plugin in service["plugins"])), None)
            app["ready"] = {"notes": data["notes"], "cases": data["cases"]}
        # "pitch" is the sound the plug-in loads by itself; "pitch_preset_N" a chosen preset.
        for pitch in sorted(folder.glob("pitch*/summary.json")):
            data = json.loads(pitch.read_text())
            if "verdicts_from_plain" not in data:
                continue  # an earlier trial kept only as local evidence
            keep = ("kind", "key", "intended_cents", "intended_cents_late", "sent_cents", "sent_cents_late", "expressible",
                    "observed_early", "observed_late", "release_db", "silent_blocks_inside_note")
            app[pitch.parent.name] = {
                "preset_index": data.get("preset_index"), "preset_name": data.get("preset_name"),
                "patch_variation": data["patch_variation"], "verdicts": data["verdicts"],
                "verdicts_from_plain": data["verdicts_from_plain"],
                "carriers": {name: {"completed": entry["completed"], "peak": entry["peak"],
                                    "final_half_second_rms": entry["final_half_second_rms"],
                                    "silent_blocks_inside_notes": entry["silent_blocks_inside_notes"],
                                    "segments": [{key: row[key] for key in keep if key in row} for row in entry["segments"]]}
                             for name, entry in data["carriers"].items()}}
        presets = folder / "presets" / "summary.json"
        if presets.exists():
            app["presets"] = json.loads(presets.read_text()).get("presets")
        native = folder / "native" / "summary.json"
        if native.exists():
            data = json.loads(native.read_text())
            keep = ("kind", "n_per", "n_gen", "expected_hz_early", "expected_hz_late", "error_early", "error_late", "silent_blocks_inside_note")
            app["native"] = {"preset_index": data.get("preset_index"), "preset_name": data.get("preset_name"), "verdicts": data["verdicts"],
                             "carriers": {name: {"completed": entry["completed"], "peak": entry["peak"],
                                                 "final_half_second_rms": entry["final_half_second_rms"],
                                                 "silent_blocks_inside_notes": entry["silent_blocks_inside_notes"],
                                                 "segments": [{key: row[key] for key in keep if key in row} for row in entry["segments"]]}
                                          for name, entry in data["carriers"].items()}}
        timing = folder / "timing" / "summary.json"
        if timing.exists():
            app["timing"] = json.loads(timing.read_text())
        if app:
            app["installed"] = installed_in(notes_list)
            out["apps"][folder.name] = app
    return out


def merged_apps(stored, collected):
    """The stored record with each app of `collected` put in the place of the stored app of that name
    (or added after the stored ones): the apps measured again, the others as they were."""
    if not collected["apps"]:
        raise SystemExit("nothing was collected; the stored record is left as it is")
    return {**stored, "apps": {**stored["apps"], **collected["apps"]}}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    install_parser = commands.add_parser("install")
    install_parser.add_argument("--host-apk", required=True)
    install_parser.add_argument("--plugin-apk", action="append", default=[])
    for name in ("ready", "pitch", "timing", "presets", "native", "timing_words", "refused"):
        sub = commands.add_parser(name)
        sub.add_argument("--package", required=True)
        sub.add_argument("--plugin-id", help="the plug-in to measure, in a package that holds more than one")
        sub.add_argument("--out", required=True)
        if name in ("pitch", "native", "timing_words", "refused"):
            sub.add_argument("--preset-index", type=int)
        if name == "timing":
            sub.add_argument("--long-seconds", type=int, default=600)
    again = commands.add_parser("resummarize")
    again.add_argument("--folder", required=True)
    collect_parser = commands.add_parser("collect")
    collect_parser.add_argument("--runs", required=True)
    collect_parser.add_argument("--out", required=True)
    collect_parser.add_argument("--merge", action="store_true",
                                help="replace only the apps under --runs in the output file and keep its other apps as they are")
    arguments = parser.parse_args()
    if arguments.command == "collect":
        collected = collect(arguments.runs)
        if arguments.merge:
            collected = merged_apps(json.loads(Path(arguments.out).read_text()), collected)
        Path(arguments.out).write_text(json.dumps(collected, separators=(",", ":")) + "\n")
        return
    if arguments.command == "install":
        install(arguments.host_apk, arguments.plugin_apk)
        return
    if arguments.command == "resummarize":
        # Read again what was pulled earlier; nothing is run.
        folder = Path(arguments.folder)
        plan = json.loads((folder / "plan.json").read_text())
        notes = json.loads((folder / "run-notes.json").read_text())
        first = plan["cases"][0]["name"]
        if first.startswith("timing"):
            summary = summarize_timing(folder, plan, notes)
        elif first.startswith("ready"):
            summary = summarize_ready(folder, plan, notes)
        else:
            previous = json.loads((folder / "summary.json").read_text()) if (folder / "summary.json").exists() else {}
            summary = summarize_pitch(folder, plan, notes)
            summary["patch_variation"] = patch_variation(summary)
            summary["verdicts"] = carrier_verdicts(summary)
            summary["verdicts_from_plain"] = carrier_verdicts(summary, prefix="error_from_plain")
            summary.update({key: previous[key] for key in ("preset_index", "preset_name") if key in previous})
        (folder / "summary.json").write_text(json.dumps(summary, indent=1))
        return
    package = arguments.package
    global PLUGIN_ID
    PLUGIN_ID = arguments.plugin_id
    if arguments.command == "ready":
        plan = aap_plan.readiness_plan(package)
        folder, notes = run_plan("ready", plan, arguments.out, kill_package=package, timeout=300)
        summary = summarize_ready(folder, plan, notes)
    elif arguments.command == "presets":
        plan = aap_plan.presets_plan(package)
        folder, notes = run_plan("presets", plan, arguments.out, timeout=300)
        summary = {"notes": notes, "presets": json.loads((folder / "presets.json").read_text()).get("presets")}
    elif arguments.command == "refused":
        folder, summary = measure_refused_state(package, arguments.out, preset_index=arguments.preset_index)
    elif arguments.command == "timing_words":
        folder, summary = measure_word_timing(package, arguments.out, preset_index=arguments.preset_index)
    elif arguments.command == "native":
        folder, summary = measure_native(package, arguments.out, preset_index=arguments.preset_index)
    elif arguments.command == "pitch":
        preset = arguments.preset_index
        plan = aap_plan.pitch_plan(package, preset_index=preset)
        name = "pitch" if preset is None else f"pitch_preset_{preset}"
        folder, notes = run_plan(name, plan, arguments.out, timeout=3600)
        summary = summarize_pitch(folder, plan, notes)
        if preset is not None:
            summary["preset_index"] = preset
            summary["preset_name"] = json.loads((folder / f"{plan['cases'][0]['name']}.json").read_text()).get("preset_name")
        summary["patch_variation"] = patch_variation(summary)
        summary["verdicts"] = carrier_verdicts(summary)
        summary["verdicts_from_plain"] = carrier_verdicts(summary, prefix="error_from_plain")
    else:
        plan = aap_plan.timing_plan(package, long_seconds=arguments.long_seconds)
        folder, notes = run_plan("timing", plan, arguments.out, timeout=arguments.long_seconds + 1800)
        summary = summarize_timing(folder, plan, notes)
    (folder / "summary.json").write_text(json.dumps(summary, indent=1))
    print(json.dumps({key: value for key, value in summary.items() if key not in ("carriers", "discovery")}, indent=1))


if __name__ == "__main__":
    main()
