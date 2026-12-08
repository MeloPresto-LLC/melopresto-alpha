#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""End-to-end pitch verifier for synthesizer plug-ins hosted by MeloPresto Score.

Each unmodified plug-in is driven by the production application and nothing
else: this script writes a MeloPresto score (lattice notes on a MeloPresto
staff whose generator is not 700 cents), has the built `mscore` register the
plug-in and export the score to audio through it, and measures the pitch that
sounds. It forms no note events and no MIDI of its own.

The expected pitches are written from the definition, not taken from the
application: a note with lattice identity (nPer, nGen) sounds the Reference
Pitch at Re0 raised by nPer periods and nGen generators.

Usage:
  run_score_e2e.py --mscore <installed mscore binary> --template <a MeloPresto .mscx>
                   --plugins <plugins.json> --work <folder> --out <results.json> [--runs 3]

--mscore must be an installed build (`ninja_build.sh -t install`): only that
carries the receiver profiles. --template is a one-staff MeloPresto score from
the fork, for example src/engraving/tests/melostaff_data/collision.mscx; its
staff, part and reference are kept and its measures are replaced.
plugins.json is a list of {"profile_id", "path", "resource_id", "tolerance_cents"}:
the CLAP bundle, the id MeloPresto Score gives the plug-in (its CLAP descriptor
id), the profile the shared selection must choose, and the tolerance.

Every `mscore` run gets a home folder under --work, so the application's
plug-in register and logs stay apart from the user's own. Its settings are
still read from the user's own (the export sample rate, for one) and none is
written. A path that does not exist is reported as absent, by
name, and is not a pass. Local-only evidence: the plug-ins are third-party
builds that are not in the repository, so no hosted check runs this.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import zipfile
from pathlib import Path

import numpy as np

from run_e2e import peaks_near

# Quarter-comma meantone: four generators less two periods make a pure 5/4.
GENERATOR_CENTS = 1200.0 * np.log2(5.0) / 4.0
PERIOD_CENTS = 1200.0
RE0_KEY = 62  # the template's reference: Re0 sounds D4 of A = 440 Hz 12-TET
SECONDS_PER_MEASURE = 2.0  # 4/4 at the default 120 quarter notes a minute
WINDOW = (0.35, 1.55)  # seconds into the measure

# The plug-in register's word for a resource type, and the score file's.
SCORE_RESOURCE_TYPE = {"ClapPlugin": "clap_plugin", "VstPlugin": "vst_plugin"}

# name, the notes sounding together as (nPer, nGen). A rest measure follows each.
CASES = [
    ("first_note_four_generators", [(-2, 4)]),
    ("reference_re0", [(0, 0)]),
    ("three_generators_down", [(2, -3)]),
    ("two_notes_one_key", [(-4, 7), (3, -5)]),
    ("nine_generators", [(-5, 9)]),
]


def lattice_cents(n_per, n_gen, generator=GENERATOR_CENTS):
    """Cents above Re0."""
    return n_per * PERIOD_CENTS + n_gen * generator


def key_and_offset(n_per, n_gen):
    """The nearest 12-TET key number and the note's offset from it in cents."""
    cents = lattice_cents(n_per, n_gen)
    key = RE0_KEY + int(round(cents / 100.0))
    return key, cents - 100.0 * (key - RE0_KEY)


def key_hz(key):
    return 440.0 * 2 ** ((key - 69) / 12)


def note_xml(n_per, n_gen):
    # The conventional pitch and tonal pitch class a 700-cent generator gives;
    # the lattice identity is what sounds.
    pitch = RE0_KEY + int(round(lattice_cents(n_per, n_gen, 700.0) / 100.0))
    return (
        f"<Note><meloNPer>{n_per}</meloNPer><meloNGen>{n_gen}</meloNGen>"
        f"<pitch>{pitch}</pitch><tpc>{16 + n_gen}</tpc></Note>"
    )


def score_xml(template):
    text = Path(template).read_text(encoding="utf-8")
    text, replaced = re.subn(r'"generator_cents":[0-9.]+', f'"generator_cents":{GENERATOR_CENTS:.9f}', text)
    if replaced != 1:
        raise SystemExit("the template is not a one-staff MeloPresto score: no single generator_cents")
    first, last = text.find("<Measure>"), text.rfind("</Measure>")
    if first < 0 or last < 0:
        raise SystemExit("the template has no measures to replace")
    measures = []
    for index, (_, notes) in enumerate(CASES):
        time_signature = "<TimeSig><sigN>4</sigN><sigD>4</sigD></TimeSig>" if index == 0 else ""
        chord = "<Chord><durationType>whole</durationType>" + "".join(note_xml(*note) for note in notes) + "</Chord>"
        measures.append(f"<Measure><voice>{time_signature}{chord}</voice></Measure>")
        measures.append("<Measure><voice><Rest><durationType>measure</durationType><duration>4/4</duration></Rest></voice></Measure>")
    return text[:first] + "\n".join(measures) + text[last + len("</Measure>"):]


def run(mscore, home, arguments, log):
    environment = dict(os.environ, HOME=str(home), CFFIXED_USER_HOME=str(home))
    try:
        done = subprocess.run([str(mscore), *arguments], env=environment, capture_output=True, timeout=300)
    except subprocess.TimeoutExpired as expired:
        Path(log).write_bytes((expired.stdout or b"") + (expired.stderr or b""))
        return None
    Path(log).write_bytes(done.stdout + done.stderr)
    return done.returncode


def registered_meta(home, resource_id):
    """The plug-in's entry as the application's own register wrote it."""
    for path in Path(home).rglob("*.json"):
        try:
            document = json.loads(path.read_text(encoding="utf-8"))
        except (ValueError, OSError, UnicodeDecodeError):
            continue
        stack = [document]
        while stack:
            node = stack.pop()
            if isinstance(node, dict):
                meta = node.get("meta") if isinstance(node.get("meta"), dict) else node
                if meta.get("id") == resource_id and meta.get("type") in SCORE_RESOURCE_TYPE:
                    # The register and the score file spell the type differently.
                    return dict(meta, type=SCORE_RESOURCE_TYPE[meta["type"]])
                stack.extend(node.values())
            elif isinstance(node, list):
                stack.extend(node)
    return None


def one_part(template):
    """The id of the template's one part and of that part's instrument."""
    text = Path(template).read_text(encoding="utf-8")
    parts, instruments = re.findall(r'<Part id="([^"]+)">', text), re.findall(r'<Instrument id="([^"]+)">', text)
    if len(parts) != 1 or len(instruments) != 1:
        raise SystemExit("the template must have exactly one part with one instrument")
    return parts[0], instruments[0]


def assign(score_mscz, out_mscz, part, meta):
    """Copy the score file with its one part's sound set to the plug-in."""
    part_id, instrument_id = part
    with zipfile.ZipFile(score_mscz) as source, zipfile.ZipFile(out_mscz, "w", zipfile.ZIP_DEFLATED) as target:
        for item in source.infolist():
            data = source.read(item.filename)
            if item.filename == "audiosettings.json":
                settings = json.loads(data)
                settings["tracks"] = [{"partId": part_id, "instrumentId": instrument_id,
                                       "in": {"resourceMeta": meta, "unitConfiguration": {}}}]
                data = json.dumps(settings, indent=2).encode()
            target.writestr(item, data)


def read_wav(path):
    """Mono samples and the sample rate of a RIFF WAVE file: 16-, 24- or
    32-bit integer samples, or 32- or 64-bit floating-point samples."""
    data = Path(path).read_bytes()
    if data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise SystemExit(f"{path} is not a WAVE file")
    position, form, samples = 12, None, None
    while position + 8 <= len(data):
        name, size = data[position:position + 4], struct.unpack("<I", data[position + 4:position + 8])[0]
        body = data[position + 8:position + 8 + size]
        if name == b"fmt ":
            tag, channels, rate, _, _, bits = struct.unpack("<HHIIHH", body[:16])
            if tag == 0xFFFE:  # the extensible form names the sample kind further on
                tag = struct.unpack("<H", body[24:26])[0]
            form = (tag, channels, rate, bits)
        elif name == b"data":
            samples = body
        position += 8 + size + (size & 1)
    if form is None or samples is None:
        raise SystemExit(f"{path} has no format or no samples")
    tag, channels, rate, bits = form
    if tag == 3 and bits in (32, 64):
        values = np.frombuffer(samples, dtype="<f4" if bits == 32 else "<f8").astype(np.float64)
    elif tag == 1 and bits == 16:
        values = np.frombuffer(samples, dtype="<i2").astype(np.float64) / 32768.0
    elif tag == 1 and bits == 24:
        bytes3 = np.frombuffer(samples[:len(samples) // 3 * 3], dtype=np.uint8).reshape(-1, 3).astype(np.int32)
        values = ((bytes3[:, 0] | (bytes3[:, 1] << 8) | (bytes3[:, 2] << 16)) << 8 >> 8).astype(np.float64) / 8388608.0
    elif tag == 1 and bits == 32:
        values = np.frombuffer(samples, dtype="<i4").astype(np.float64) / 2147483648.0
    else:
        raise SystemExit(f"{path}: sample kind {tag} with {bits} bits is not read")
    return rate, values[:len(values) // channels * channels].reshape(-1, channels).mean(axis=1)


def measure(wav, tolerance):
    rate, audio = read_wav(wav)
    checks = []
    for index, (name, notes) in enumerate(CASES):
        start = 2 * index * SECONDS_PER_MEASURE
        segment = audio[int((start + WINDOW[0]) * rate):int((start + WINDOW[1]) * rate)]
        targets = sorted(key_and_offset(*note) for note in notes)
        key = targets[0][0]
        if any(target[0] != key for target in targets):
            raise SystemExit(f"case {name}: its notes do not share one key number")
        expected = [round(float(offset), 2) for _, offset in targets]
        check = {"name": name, "key_number": key, "expected_cents": expected, "observed_cents": [], "ok": False}
        if len(segment) < rate // 2 or float(np.max(np.abs(segment))) < 1e-5:
            check["problem"] = "silent"
            checks.append(check)
            continue
        # A sound whose strongest partial is not its fundamental is read at
        # the partial that is strongest; cents are the same at every partial.
        best = None
        for partial in (1, 2, 3, 4):
            observed = peaks_near(segment, key_hz(key) * partial, span_cents=90, n=len(expected), sr=rate)
            if len(observed) != len(expected):
                continue
            error = max(abs(o - e) for o, e in zip(observed, expected))
            if best is None or error < best[0]:
                best = (error, partial, observed)
        if best is None:
            check["problem"] = f"{len(expected)} pitch(es) expected near key {key}; not found at any of the first four partials"
        else:
            check.update(observed_cents=best[2], partial=best[1], ok=bool(best[0] <= tolerance))
        checks.append(check)
    return rate, checks


def application_logs(home):
    """Each of the application's log files with its present length. A log
    file's name states its second, so two runs in one second share a file."""
    return {path: path.stat().st_size for path in Path(home).rglob("logs/*.log")}


def selection_line(home, before):
    """What the application logged, since `before`, about the shared selection for this plug-in."""
    found = []
    for log in sorted(application_logs(home)):
        with open(log, "rb") as handle:
            handle.seek(before.get(log, 0))
            text = handle.read().decode(errors="replace")
        found += re.findall(r'mode (\d+), transport (\d+), profile "([^"]*)"', text)
    return found[-1] if found else None


def digest(path):
    path = Path(path)
    files = sorted(p for p in path.rglob("*") if p.is_file()) if path.is_dir() else [path]
    sha = hashlib.sha256()
    for item in files:
        sha.update(item.read_bytes())
    return sha.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("mscore", "template", "plugins", "work", "out"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--runs", type=int, default=3)
    arguments = parser.parse_args()
    mscore, work = Path(arguments.mscore), Path(arguments.work)
    if work.exists():
        shutil.rmtree(work)
    home = work / "home"
    home.mkdir(parents=True)

    (work / "score.mscx").write_text(score_xml(arguments.template), encoding="utf-8")
    if run(mscore, home, ["-o", str(work / "score.mscz"), str(work / "score.mscx")], work / "convert.log") != 0:
        raise SystemExit(f"mscore could not read the generated score; see {work / 'convert.log'}")

    part = one_part(arguments.template)
    results, passed, failed, absent = [], 0, 0, 0
    for plugin in json.loads(Path(arguments.plugins).read_text()):
        entry = {"profile_id": plugin["profile_id"], "resource_id": plugin["resource_id"],
                 "plugin_file": Path(plugin["path"]).name, "tolerance_cents": plugin["tolerance_cents"], "runs": []}
        results.append(entry)
        if not Path(plugin["path"]).exists():
            entry["status"] = "absent"
            absent += 1
            print(f"ABSENT {plugin['profile_id']}: {plugin['path']}")
            continue
        entry["plugin_sha256"] = digest(plugin["path"])
        slug = re.sub(r"[^A-Za-z0-9]+", "-", plugin["profile_id"])
        code = run(mscore, home, ["--register-audio-plugin", plugin["path"]], work / f"{slug}.register.log")
        meta = registered_meta(home, plugin["resource_id"])
        if code != 0 or meta is None:
            entry.update(status="failed", problem=f"the plug-in scan did not register {plugin['resource_id']} (exit {code})")
            failed += 1
            print(f"FAIL   {plugin['profile_id']}: {entry['problem']}")
            continue
        entry["resource_meta"] = meta
        assign(work / "score.mscz", work / f"{slug}.mscz", part, meta)
        good = True
        for attempt in range(1, arguments.runs + 1):
            wav, log = work / f"{slug}.run{attempt}.wav", work / f"{slug}.run{attempt}.log"
            before = application_logs(home)
            code = run(mscore, home, ["-o", str(wav), str(work / f"{slug}.mscz")], log)
            record = {"run": attempt, "export_exit": code}
            entry["runs"].append(record)
            if code != 0 or not wav.exists():
                record["problem"] = "the export failed"
                good = False
                continue
            selected = selection_line(home, before)
            record["selection"] = {"mode": selected[0], "transport": selected[1], "profile": selected[2]} if selected else None
            record["sample_rate"], record["checks"] = measure(wav, plugin["tolerance_cents"])
            profile_ok = bool(selected) and selected[2] == plugin["profile_id"]
            record["profile_ok"] = profile_ok
            good = bool(good and profile_ok and all(check["ok"] for check in record["checks"]))
        entry["status"] = "passed" if good else "failed"
        passed, failed = passed + good, failed + (not good)
        last = entry["runs"][-1]
        print(f"{'PASS' if good else 'FAIL':6} {plugin['profile_id']:24} {last.get('selection')}")
        for check in last.get("checks", []):
            print(f"       {'ok' if check['ok'] else 'NO':3} {check['name']:28} expected {check['expected_cents']}  observed {check['observed_cents']}"
                  f"{'  ' + check['problem'] if 'problem' in check else ''}")

    summary = {"verifier": "sdk/conformance/realtime-export/probe/run_score_e2e.py",
               "generator_cents": float(GENERATOR_CENTS), "mscore_sha256": digest(mscore), "runs": arguments.runs,
               "passed": passed, "failed": failed, "absent": absent, "plugins": results}
    Path(arguments.out).write_text(json.dumps(summary, indent=2) + "\n")
    print(f"passed {passed}, failed {failed}, absent {absent}")
    return 0 if failed == 0 and absent == 0 and passed > 0 else 1


if __name__ == "__main__":
    sys.exit(main())
