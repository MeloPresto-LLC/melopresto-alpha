#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""MeloPresto Jammer on a phone: the time from a note event to its first presented sample, for each hosted AAP synthesizer.

AAP is Audio Plugins For Android: a synthesizer is a service a host app calls
across processes. MeloPresto Jammer makes no synthesizer's sound itself; a
note sounds in the chosen AAP synthesizer: MeloPresto Synth, which ships
inside MeloPresto Jammer's package, or a third-party one, each its own
installed app. Each case's path measure is judged against the absolute bound
of `phone_latency.PATH_BOUND`, on the device that bound holds for; on any
other device the times are reported and not judged.

A debug build of MeloPresto Jammer, started with the extras
`org.melopresto.jammer.DEBUG_PARAM_BRIDGE` and
`org.melopresto.jammer.DEBUG_HOSTED_CAPTURE`, is driven through its debug
parameter bridge (a WebSocket on the phone, reached through `adb forward`):
`latency_tap` starts and stops the tap of MeloPresto Jammer's Oboe output
stream, and `play_series` plays timed notes into the engine through the same
calls the button-field's touch handler makes, stamping each as it is made.
The synthesizer is chosen on the menu by a scripted touch, its position read
from the screen. Reading the recordings is `phone_latency.py`.

Nothing here changes a setting of the phone, grants a permission, clears the
app's data or records from the microphone. The phone is named by `--serial`
or the environment variable `ANDROID_SERIAL`.

Usage:

    python run_phone_latency.py measure --out <evidence folder> --case melopresto_synth [--long]
    python run_phone_latency.py analyze --out <evidence folder>
"""
import argparse
import atexit
import base64
import json
import os
import re
import socket
import struct
import subprocess
import time
from pathlib import Path

import numpy as np

import phone_latency as pl
from run_measure import refuse_retired_app

ADB = os.environ.get("ADB", str(Path.home() / "Library/Android/sdk/platform-tools/adb"))
JAMMER = "com.melopresto.jammer"
CAPTURE_EXTRA = "org.melopresto.jammer.DEBUG_HOSTED_CAPTURE"
BRIDGE_EXTRA = "org.melopresto.jammer.DEBUG_PARAM_BRIDGE"
BRIDGE_PORT = 8787
# The Mac's end of the forward, chosen by adb for each start (see `forward_bridge`).
HOST_PORT = None


def _remove_forward(port):
    try:
        adb("forward", "--remove", f"tcp:{port}", check=False)
    except Exception:  # the device may be gone; the forward then went with it
        pass


def forward_bridge():
    """Forwards the debug bridge on a free port of the Mac that adb chooses (tcp:0), and returns it.

    A fixed port is shared by every driver on the Mac: a phone's driver and an
    emulator's, each forwarding it, sent one device's notes to the other's
    MeloPresto Jammer. A port that adb chooses is this device's alone.
    """
    global HOST_PORT
    if HOST_PORT is not None:
        adb("forward", "--remove", f"tcp:{HOST_PORT}", check=False)  # this driver's own earlier forward, never another's
    HOST_PORT = int(adb("forward", "tcp:0", f"tcp:{BRIDGE_PORT}").stdout.decode().strip())
    # The forward ends with the driver.
    atexit.register(_remove_forward, HOST_PORT)
    return HOST_PORT
BRIDGE_PROTOCOL = "melo.jammer.debug.param_bridge.v1"
SERIAL = None

CASES = {
    "surge_xt": "Surge-XT AAP",
    "dexed": "Dexed AAP",
    "odin2": "Odin2 AAP",
    "ob_xf": "OB-Xf AAP",
    # MeloPresto Synth, the AAP plug-in in MeloPresto Jammer's own package: the synthesizer chosen until the jammist chooses another.
    "melopresto_synth": "MeloPresto Synth",
}
# Note-buttons near Re0, named by lattice point (whole periods, whole generators from Re0): Re0, La0, Mi0, So0, Do0.
POINTS = [[0, 0], [0, 1], [-1, 2], [1, -2], [1, -1]]
RUNS = {
    "warmup": {"count": 16, "period_ms": 125, "hold_ms": 60},
    "isolated": {"count": 50, "period_ms": 1000, "hold_ms": 300},
    "fast1": {"count": 200, "period_ms": 125, "hold_ms": 60},
    "fast2": {"count": 200, "period_ms": 125, "hold_ms": 60},
    "fast3": {"count": 200, "period_ms": 125, "hold_ms": 60},
    "long": {"count": 4800, "period_ms": 125, "hold_ms": 60},
    # Real touches, scripted by `adb shell input`: here the stamp is the touch event's own time.
    "touch": {"count": 30, "period_ms": 1500, "hold_ms": 150},
}


def adb(*arguments, check=True, timeout=600):
    return subprocess.run([ADB, "-s", SERIAL, *arguments], capture_output=True, check=check, timeout=timeout)


def shell(command, check=True):
    return adb("shell", command, check=check).stdout.decode(errors="replace")


def screen_name(name):
    """A note-button's name as the screen writes it: the number in subscript digits (Re0 is written Re₀, Do-1 Do₋₁)."""
    return re.sub(r"-?\d+$", lambda found: found.group(0).translate(str.maketrans("-0123456789", "₋₀₁₂₃₄₅₆₇₈₉")), name)


def screen_nodes():
    """Each text or description on the screen with the centre of its bounds, read without writing a file on the phone."""
    for _ in range(6):
        xml = adb("exec-out", "uiautomator dump /dev/tty", check=False).stdout.decode(errors="replace")
        found = re.findall(r'<node[^>]*?text="([^"]*)"[^>]*?content-desc="([^"]*)"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', xml)
        if found:
            return [((text or desc).replace("&amp;", "&").replace("&apos;", "'"), (int(a) + int(c)) // 2, (int(b) + int(d)) // 2)
                    for text, desc, a, b, c, d in found if text or desc]
        time.sleep(0.5)
    return []


def wait_text(part, timeout=40.0):
    deadline = time.time() + timeout
    while time.time() < deadline:
        for node in screen_nodes():
            if part in node[0]:
                return node
        time.sleep(0.4)
    raise SystemExit(f"the screen never showed {part!r}")


def phone_unlocked():
    window = shell("dumpsys window", check=False)
    return "isKeyguardShowing=false" in window or "mShowingLockscreen=false" in window


def foreground():
    """The window that has the focus: the app the owner, or this driver, has in front."""
    found = re.findall(r"mCurrentFocus=Window\{\S+ \S+ ([^}]*)\}", shell("dumpsys window", check=False))
    return found[-1] if found else ""


def start_jammer(capture):
    refuse_retired_app(shell("pm list packages", check=False))
    if not phone_unlocked():
        raise SystemExit("the phone shows its lock screen; the phone work stops here")
    front = foreground()
    # No window has the focus for a moment while an app starts or is installed; that is no other app in front.
    if front and JAMMER not in front and "launcher" not in front.lower():
        raise SystemExit(f"another app is in front ({front.split('/')[0]}); the owner may be using the phone, so nothing is started")
    shell(f"am force-stop {JAMMER}")
    adb("logcat", "-c", check=False)
    forward_bridge()
    shell(f"am start -n {JAMMER}/org.melopresto.jammer.MainActivity --es {CAPTURE_EXTRA} {capture} --ez {BRIDGE_EXTRA} true")
    wait_text("Synthesizer")


def choose(label):
    """Chooses a synthesizer by its row on the menu (its name and its package's version) and waits until it plays."""
    _, x, y = wait_text("Synthesizer")
    shell(f"input tap {x} {y}")
    _, x, y = wait_text(label + ", version")
    shell(f"input tap {x} {y}")
    return wait_text(label + " plays.")[0]


def ensure_no_midi_destination():
    """Leave the phone on the menu with no external destination selected."""
    if any(text == "No MIDI destination is chosen." for text, _, _ in screen_nodes()):
        return
    _, x, y = wait_text("MIDI destination")
    shell(f"input tap {x} {y}")
    _, x, y = wait_text("None")
    shell(f"input tap {x} {y}")
    wait_text("No MIDI destination is chosen.")


def bridge(message, timeout=15):
    """One request to the debug parameter bridge; returns its reply."""
    with socket.create_connection(("127.0.0.1", HOST_PORT), timeout=timeout) as link:
        key = base64.b64encode(os.urandom(16)).decode()
        link.sendall((f"GET / HTTP/1.1\r\nHost: 127.0.0.1:{HOST_PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                      f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
        pending = b""
        while b"\r\n\r\n" not in pending:
            pending += link.recv(4096)
        pending = pending.split(b"\r\n\r\n", 1)[1]

        def need(count):
            nonlocal pending
            while len(pending) < count:
                more = link.recv(65536)
                if not more:
                    raise SystemExit("the bridge closed the connection")
                pending += more
            taken, pending = pending[:count], pending[count:]
            return taken

        def read_frame():
            head = need(2)
            length = head[1] & 0x7F
            if length == 126:
                length = struct.unpack(">H", need(2))[0]
            elif length == 127:
                length = struct.unpack(">Q", need(8))[0]
            return need(length).decode()

        read_frame()  # the bridge's statement of its parameters
        payload = json.dumps({"protocol": BRIDGE_PROTOCOL, "seq": 1, **message}).encode()
        mask = os.urandom(4)
        head = bytes([0x81, 0x80 | len(payload)]) if len(payload) < 126 else bytes([0x81, 0x80 | 126]) + struct.pack(">H", len(payload))
        link.sendall(head + mask + bytes(byte ^ mask[index % 4] for index, byte in enumerate(payload)))
        return json.loads(read_frame())


def series(name, spec):
    reply = bridge({"type": "play_series", "value": {"name": name, "points": POINTS, "velocity": 0.9, **spec}})
    if not reply.get("ok"):
        raise SystemExit(f"the series was refused: {reply}")
    time.sleep(0.2 + spec["count"] * spec["period_ms"] / 1000 + spec["hold_ms"] / 1000)


def touches(spec):
    """Holds the note-buttons Re0 and La0 in turn on the button-field, reading where they are from the screen."""
    _, x, y = wait_text("Free Play")
    shell(f"input tap {x} {y}")
    time.sleep(3.0)
    nodes = screen_nodes()
    spots = [next(((x, y) for text, x, y in nodes if text.startswith(screen_name(name) + " note center")), None) for name in ("Re0", "La0")]
    if None in spots:
        raise SystemExit("the button-field shows no Re0 or La0")
    for index in range(spec["count"]):
        x, y = spots[index % 2]
        began = time.time()
        shell(f"input swipe {x} {y} {x} {y} {spec['hold_ms']}")
        time.sleep(max(0.0, spec["period_ms"] / 1000 - (time.time() - began)))
    shell("input keyevent BACK")
    wait_text("MeloPresto button field")


def keep_awake_poke(blank):
    """A touch on a part of the menu that does nothing, so that the screen's own timeout does not end a long run."""
    shell(f"input tap {blank[0]} {blank[1]}", check=False)


def blank_spot():
    """A spot on the menu that holds no control: below the title, at the right edge."""
    title = wait_text("MeloPresto")
    return (title[1] + 900, title[2])


def pull(folder, remote, local):
    """Copies a folder of the app's private files to the Mac (through run-as, which a debug build allows)."""
    local.mkdir(parents=True, exist_ok=True)
    tar = subprocess.Popen([ADB, "-s", SERIAL, "exec-out", f"run-as {JAMMER} tar -c -C {folder} {remote}"], stdout=subprocess.PIPE)
    subprocess.run(["tar", "-x", "-C", str(local)], stdin=tar.stdout, check=False)
    tar.wait()


def audio_flinger(path):
    text = shell("dumpsys media.audio_flinger", check=False)
    path.write_text(text)
    return text


def measure(out, case, long_run, only=None):
    label = CASES[case]
    folder = out / case
    folder.mkdir(parents=True, exist_ok=True)
    capture = f"lat_{case}_{int(time.time())}"
    start_jammer(capture)
    # Measured with no MIDI destination, so that nothing else is sent the notes.
    ensure_no_midi_destination()
    status = choose(label)
    time.sleep(4.0)  # a new plug-in instance settles before the first note
    blank = blank_spot()
    # The model the device states, by which the latency rule knows whether its bound holds here; never a serial number.
    log = {"case": case, "device_model": shell("getprop ro.product.model", check=False).strip() or None,
           "status_on_screen": status, "capture": capture, "runs": {}}
    route = None
    names = ["warmup", "isolated", "fast1", "fast2", "fast3"] + (["long"] if long_run else [])
    if only:
        names = ["warmup"] + [name for name in only if name != "warmup"]
    for run in names:
        name = f"{case}_{run}"
        spec = RUNS[run]
        front = foreground()
        if JAMMER not in front:
            log["disturbed"] = {"before_run": run, "foreground": front.split("/")[0]}
            print(case, "disturbed before", run, front, flush=True)
            break
        keep_awake_poke(blank)
        reply = bridge({"type": "latency_tap", "command": "start", "name": name})
        if not reply.get("ok"):
            raise SystemExit(f"the tap did not start: {reply}")
        began = time.time()
        if run == "touch":
            touches(spec)
        elif run == "long":
            # The run is played in ten one-minute series, with a touch on a blank spot between them.
            part = dict(spec, count=spec["count"] // 10)
            for index in range(10):
                series(f"{name}_{index}", part)
                keep_awake_poke(blank)
        else:
            series(name, spec)
        if run in ("fast1", "long"):
            audio_flinger(folder / f"audio_flinger_{run}.txt")
        time.sleep(2.5)  # the last note's release is recorded
        stopped = bridge({"type": "latency_tap", "command": "stop", "name": ""})
        after = foreground()
        log["runs"][run] = {"seconds": round(time.time() - began, 1), "stop": stopped.get("value"), **spec,
                            "jammer_in_front_at_the_end": JAMMER in after}
        print(case, run, json.dumps(log["runs"][run]), flush=True)
        if route is None:
            route = shell("dumpsys audio", check=False)
        pull("cache", "latency-tap", folder / "tap")
        if not phone_unlocked():
            raise SystemExit("the phone locked during the run")
    (folder / f"dumpsys_audio_{capture}.txt").write_text(route or "")
    pull("files/hosted-capture", capture, folder / "capture")
    (folder / f"logcat_{capture}.txt").write_bytes(adb("logcat", "-d", check=False).stdout)
    log["jammer_alive"] = bool(shell(f"pidof {JAMMER}", check=False).strip())
    (folder / f"measure_{capture}.json").write_text(json.dumps(log, indent=1) + "\n")
    # The phone keeps only what the next run needs.
    shell(f"run-as {JAMMER} rm -rf cache/latency-tap files/hosted-capture/{capture}", check=False)
    return log


def fast_track(text):
    """The lines of `dumpsys media.audio_flinger` about MeloPresto Jammer's output tracks, and whether each is on the fast path."""
    uid = None
    lines = []
    for line in text.splitlines():
        if "Output thread" in line or "Fast track" in line or ("F " in line[:6] and "Name" not in line):
            lines.append(line.rstrip())
    return uid, lines


def analyze_case(folder):
    case = folder.name
    rows_by_run, counts_by_run = {}, {}
    instances = []
    capture_root = folder / "capture"
    if capture_root.exists():
        for facts in sorted(capture_root.glob("*/*.json")):
            instances.append(pl.read_hosted(facts.with_suffix("")))
    for run in RUNS:
        if run == "warmup":
            continue
        stem = folder / "tap" / "latency-tap" / f"{case}_{run}"
        if not Path(f"{stem}.events").exists():
            continue
        tap = pl.read_tap(stem)
        span = 900.0 if run in ("isolated", "touch") else 120.0
        instance = max(instances, key=lambda item: len(pl.hosted_stream_onsets(item, tap, span)), default=None)
        rows = pl.hosted_stream_onsets(instance, tap, span_ms=span) if instance else []
        counts = pl.lost_and_stuck_hosted(instance, tap) if instance else {"lost": len(tap["ons"]), "unreleased": 0}
        counts["onsets_found"] = sum(1 for row in rows if row.get("latency_ms") is not None)
        counts["onsets_not_found"] = len(rows) - counts["onsets_found"]
        # Notes the stream took while no hosted synthesizer was open sounded nowhere: the chosen one had stopped.
        counts["note_ons_taken_with_no_synthesizer"] = len(pl.notes_taken(tap, hosted=False))
        # A note played while the stream was exactly silent (the audio focus taken, so the output muted) has no onset to find.
        counts["onsets_in_silent_stream"] = sum(1 for row in rows if row.get("stream_silent"))
        series_lines = []
        for path in sorted((folder / "tap" / "latency-tap").glob(f"{case}_{run}*.series")):
            series_lines += path.read_text().split("\n")
        counts["note_ons_played"] = sum(1 for line in series_lines if line.startswith("on "))
        # A touch run plays no series file: its notes are the touches, which only the engine's records count.
        counts["note_ons_not_taken"] = max(0, counts["note_ons_played"] - len(tap["ons"])) if series_lines else None
        if counts["note_ons_not_taken"]:
            counts["lost"] = counts.get("lost", 0) + counts["note_ons_not_taken"]
        counts["skipped_callbacks"] = tap["skipped_callbacks"]
        counts["hosted_frames_short"] = pl.hosted_starved(tap)
        callbacks = tap["callbacks"]
        counts["stream_underruns_in_run"] = int(callbacks[-1, 7] - callbacks[0, 7]) if len(callbacks) else None
        counts["callback_frames"] = sorted({int(abs(value)) for value in callbacks[:, 2]}) if len(callbacks) else []
        counts["stream"] = tap["stream"]
        rows_by_run[run] = rows
        counts_by_run[run] = counts
    return rows_by_run, counts_by_run, instances


def summarize_rows(rows):
    latency = pl.stats([row.get("latency_ms") for row in rows])
    block_start = pl.stats([row.get("block_start_latency_ms") for row in rows])
    parts = {}
    for key in ("queue_ms", "take_to_presented_ms", "take_to_render_end_ms", "render_ms", "take_to_block_presented_ms",
                "ring_frames_ahead", "onset_after_block_frames", "frames_ahead_of_presentation"):
        values = [row.get(key) for row in rows if row.get(key) is not None]
        if values:
            parts[key] = {"median": float(np.median(values)), "p95": float(np.percentile(values, 95)), "worst": float(np.max(values))}
    return {"latency_ms": latency, "block_start_latency_ms": block_start, "parts": parts}


def device_model(folder):
    """The model the measured device stated, from the case's latest measurement log; None when no log states one."""
    logs = sorted(folder.glob("measure_*.json"), key=lambda path: int(re.findall(r"(\d+)\.json$", path.name)[0]) if re.findall(r"(\d+)\.json$", path.name) else 0)
    for path in reversed(logs):
        model = json.loads(path.read_text()).get("device_model")
        if model:
            return model
    return None


def judge(entry, model):
    """The verdicts on one case: its path measure at the 95th percentile against `phone_latency.PATH_BOUND`, for the
    three runs of 200 pooled and for each run. The onset measure includes each sound's own attack and is not judged.
    On another device than the bound's the time is reported and not judged.

    A lost or stuck note is no-go on any device, whether or not any note was timed. A note the stream took while
    no synthesizer was open sounded nowhere and is a lost note. Notes played of which none was timed are no-go
    too: nothing shows that the synthesizer sounded one. Only a run in which no note was played has no verdict."""
    def verdict(measures, all_counts):
        p95 = measures["block_start_latency_ms"].get("p95")
        lost = sum(counts.get("lost", 0) + (counts.get("note_ons_taken_with_no_synthesizer") or 0) for counts in all_counts)
        stuck = sum(counts.get("unreleased", 0) for counts in all_counts)
        if p95 is None:
            played = sum(max(counts.get("note_ons_played") or 0, counts.get("note_ons_taken") or 0) for counts in all_counts)
            if not (lost or stuck or played):
                return None
            return {"path_p95_ms": None, "over_the_reference_ms": None, "verdict": "no-go"}
        return {"path_p95_ms": p95, "over_the_reference_ms": p95 - pl.PATH_BOUND["reference_p95_ms"], "verdict": pl.gate(p95, lost, stuck, model)}

    runs = entry["runs"]
    return {
        "rule": pl.PATH_BOUND, "device_model": model,
        "three_fast_runs_pooled": verdict(entry["three_fast_runs_pooled"], [runs[run]["counts"] for run in ("fast1", "fast2", "fast3") if run in runs]),
        "runs": {run: verdict(runs[run], [runs[run]["counts"]]) for run in ("fast1", "fast2", "fast3", "long", "isolated", "touch") if run in runs},
    }


def verdict_line(pooled):
    """What the analysis prints for a case's pooled verdict; a case with no verdict is one in which no note was played."""
    return pooled["verdict"] if pooled else "no note played"


def analyze(out):
    summary = {}
    for folder in sorted(path for path in out.iterdir() if path.is_dir() and path.name in CASES):
        rows_by_run, counts_by_run, instances = analyze_case(folder)
        fast_rows = [row for run in ("fast1", "fast2", "fast3") for row in rows_by_run.get(run, [])]
        entry = {"runs": {run: {"counts": counts_by_run[run], **summarize_rows(rows)} for run, rows in rows_by_run.items()},
                 "three_fast_runs_pooled": summarize_rows(fast_rows)}
        flinger = folder / "audio_flinger_fast1.txt"
        if flinger.exists():
            entry["audio_flinger_lines"] = fast_track(flinger.read_text())[1][:40]
        entry["gate"] = judge(entry, device_model(folder))
        summary[folder.name] = entry
        pooled = entry["gate"]["three_fast_runs_pooled"]
        print(folder.name, json.dumps({run: value["block_start_latency_ms"] for run, value in entry["runs"].items()}),
              "verdict:", verdict_line(pooled), flush=True)
    (out / "summary.json").write_text(json.dumps(summary, indent=1, default=float) + "\n")
    return summary


def record(out, path, experiment=None, also=()):
    """The small record kept in the repository: the figures of `summary.json`, without device-specific text."""
    summary = json.loads((out / "summary.json").read_text())

    def rounded(value):
        if isinstance(value, float):
            return round(value, 3)
        if isinstance(value, dict):
            return {key: rounded(item) for key, item in value.items() if key != "audio_flinger_lines"}
        if isinstance(value, list):
            return [rounded(item) for item in value]
        return value

    document = {
        "what": "MeloPresto Jammer on a phone: time from a note event to the presentation of its first sample, for each hosted AAP "
                "(Audio Plugins For Android) synthesizer; each case names the device's model and the rule it was judged by",
        "recorded_by": "sdk/conformance/realtime-export/android-aap/run_phone_latency.py; read by phone_latency.py",
        "stamp": "the clock as MeloPresto Jammer's JammerAudioEngine.noteOn2032 is called (a scripted series through the debug bridge); "
                 "in the run named touch, the touch event's own time",
        "presentation": "the output stream's own timestamp (Oboe getTimestamp, CLOCK_MONOTONIC); a hosted synthesizer plays through the same stream",
        "measures": {"block_start_latency_ms": "to the presentation of the first frame of the block that carried the note "
                                               "(the plug-in's render block, found in the stream through the ring)",
                     "latency_ms": "to the presentation of the first sample of the output stream above -80 dBFS and above twice the largest "
                                   "magnitude of the 10 ms before the first frame of the block that sounds the note (the same block as the path measure); "
                                   "it includes the sound's own attack and is not judged"},
        "rule": pl.PATH_BOUND,
        "cases": rounded(summary),
    }
    for name, folder in also:
        document.setdefault("also", {})[name] = rounded(json.loads((Path(folder) / "summary.json").read_text()))
    if experiment is not None:
        document["buffer_experiment"] = {
            "change": "a build changed for an experiment, not committed",
            "cases": rounded(json.loads((experiment / "summary.json").read_text())),
        }
    Path(path).write_text(json.dumps(document, indent=1) + "\n")


def main():
    global SERIAL
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=["measure", "analyze", "record"])
    parser.add_argument("--record", type=Path, help="with record: the file to write")
    parser.add_argument("--experiment", type=Path, help="with record: an analyzed folder of a build changed for an experiment")
    parser.add_argument("--also", nargs="*", default=[], help="with record: name=folder pairs of further analyzed folders to keep")
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--case", choices=list(CASES))
    parser.add_argument("--long", action="store_true", help="also the ten-minute run")
    parser.add_argument("--serial", default=os.environ.get("ANDROID_SERIAL"))
    parser.add_argument("--only", nargs="*", choices=list(RUNS), help="these runs alone, after the warm-up")
    arguments = parser.parse_args()
    arguments.out.mkdir(parents=True, exist_ok=True)
    if arguments.command == "analyze":
        analyze(arguments.out)
        return
    if arguments.command == "record":
        record(arguments.out, arguments.record, arguments.experiment, [pair.split("=", 1) for pair in arguments.also])
        return
    if not arguments.serial:
        raise SystemExit("name the phone with --serial or ANDROID_SERIAL")
    SERIAL = arguments.serial
    measure(arguments.out, arguments.case, arguments.long, arguments.only)


if __name__ == "__main__":
    main()
