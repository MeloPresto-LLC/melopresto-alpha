#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""End-to-end check of what the shared code sends an AAP (Audio Plugins For Android) synthesizer.

For each measured build in part1-claims.json this script

  1. reads the build's identity where a host would: the package's version name
     and version code from Android's package manager on the emulator, and the
     plug-in identifier and its `midi2` port from the AAP host library's listing;
  2. asks the session crate (its example program `aap_ump_words`) what it
     selects for that identity and which UMP (Universal MIDI Packet) words its
     `UmpOutput` produces for a note set: a plain key, a key with an offset of
     31 cents, two notes on one key at -31 and +50 cents, and a held note
     moved by 40 cents after one second, each at three octaves;
  3. hands exactly those words to the real plug-in through the measuring
     host (`host/`), records the plug-in's output and reads the sounding pitch
     from the recording, which knows nothing of what was sent.

This script forms no MIDI message: every word comes from the Rust program.
A route that carries each note's pitch passes when every note of every set
sounds within 1 cent of what was asked. Key numbers alone pass when nothing
but Note On and Note Off words were sent and the plain key sounds as that key.
When the selection is MeloPresto Support, which sends each note's lattice
position, the stated tuning state and the motion values, the words and the
pitch each note is meant to sound come from the example program
`melo_support_words` (the performance of `aap_plan.native_script`: notes at
lattice positions in three octaves, a held Blue Note the Blue Axis moves, a
held note that is not a Blue Note under the same move, and a held note
through a key change), and the route passes when every note sounds within 1
cent of the pitch the Kernel's sound-production component sounds for it.
Each build is measured three times, each time in a new plug-in instance.

Usage:
  run_part2_e2e.py --out <evidence folder> [--runs 3] [--result results/part2-e2e.json]
  run_part2_e2e.py --out <evidence folder> --only <profile id> --merge   (one build measured again, the others kept)

Only an emulator is ever used (run_measure.py refuses any other device). The
recordings stay in the evidence folder and are not for Git; the result file is
the compact record.
"""
import argparse
import json
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import aap_plan  # noqa: E402

REPO = HERE.parents[3]
WORKSPACE = REPO / "Libraries" / "melo"
PROFILES = REPO / "sdk" / "realtime-export" / "profiles"
TOLERANCE_CENTS = 1.0
# Key numbers alone carry no offset: the plain key passes when it sounds as that key and not as a neighbouring one.
KEY_TOLERANCE_CENTS = 50.0
STRENGTH = aap_plan.VELOCITY7 / 127
GROUP = 0
MIDI2_CONTENT, INPUT_DIRECTION = 3, 0  # the AAP host library's numbers for a `midi2` port and for an input


def note_set(keys=aap_plan.KEYS):
    """The note set as requests to the shared code, each with the audio block
    it belongs to, and the segments the analysis reads. Nothing here is a
    MIDI message: a request names a voice, a key number and an offset in cents."""
    script, segments, voice = [(0, {"op": "setup"})], [], 0
    at = aap_plan.blocks(0.5)
    for kind in ("plain", "offset", "pair", "held_change"):
        for key in keys:
            cents = {"plain": [0.0], "offset": [aap_plan.OFFSET_CENTS], "pair": list(aap_plan.PAIR_CENTS), "held_change": [0.0]}[kind]
            off_at = at + aap_plan.blocks(aap_plan.NOTE_SECONDS)
            segment = {"kind": kind, "key": key, "on_block": at, "off_block": off_at, "intended_cents": cents}
            voices = []
            for value in cents:
                voice += 1
                voices.append(voice)
                script.append((at, {"op": "note_start", "voice": voice, "key_number": key, "cents": value, "strength": STRENGTH}))
            if kind == "held_change":
                change_at = at + aap_plan.blocks(aap_plan.HELD_CHANGE_AT_SECONDS)
                script.append((change_at, {"op": "pitch_change", "voice": voices[0], "cents": aap_plan.HELD_CHANGE_CENTS}))
                segment.update({"change_block": change_at, "intended_cents_late": [aap_plan.HELD_CHANGE_CENTS]})
            for ended in voices:
                script.append((off_at, {"op": "note_end", "voice": ended}))
            segments.append(segment)
            at = off_at + aap_plan.blocks(aap_plan.GAP_SECONDS)
    script.sort(key=lambda entry: entry[0])
    return script, segments


def shared_code_words(request):
    """What the session crate selects and sends, from its own example program."""
    done = subprocess.run(["cargo", "run", "--offline", "--quiet", "-p", "melo-realtime-session", "--example", "aap_ump_words"],
                          cwd=WORKSPACE, input=json.dumps(request), capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"aap_ump_words refused the request: {done.stderr.strip()}")
    return json.loads(done.stdout)


def is_note_on(word):
    return word >> 28 == 0x2 and (word >> 20) & 0xF == 0x9


def only_key_numbers(words):
    """True when every word is a MIDI 1.0 Note On or Note Off in UMP message type 2."""
    return all(word >> 28 == 0x2 and (word >> 20) & 0xF in (0x8, 0x9) for word in words)


def plan_events(script, printed):
    """The printed packets as plan events, one per block, in the order printed,
    and the requests the selected route refused. A packet marked
    `after_note_on` goes in the same buffer after its Note On, which is the
    order the Part 1 measurements used for a bend after the Note On."""
    if [op["op"] for _, op in script] != [event["op"] for event in printed["events"]]:
        raise SystemExit("the shared code answered other requests than were asked")
    by_block, refused = {}, []
    for (block, _), event in zip(script, printed["events"]):
        if event["refused"]:
            refused.append({"block": block, "op": event["op"], "reason": event["refused"]})
            continue
        seen_note_on = False
        for packet in event["packets"]:
            if packet["after_note_on"] and not seen_note_on:
                raise SystemExit(f"a packet marked after_note_on at block {block} does not follow a Note On")
            seen_note_on = seen_note_on or any(is_note_on(word) for word in packet["words"])
            by_block.setdefault(block, []).extend(packet["words"])
    return [{"block": block, "words": by_block[block]} for block in sorted(by_block) if by_block[block]], refused


NATIVE_KINDS = ("lattice", "blue_axis", "blue_axis_other", "key_change")


def run_passes(route_kind, worst, sent_key_numbers_alone):
    """`worst` is the worst error in cents per note set, or None where the
    number of sounding pitches was not the number asked for."""
    if route_kind == "melopresto_support":
        return all(worst.get(kind) is not None and worst[kind] <= TOLERANCE_CENTS for kind in NATIVE_KINDS)
    if route_kind == "key_number_only":
        return bool(sent_key_numbers_alone and worst.get("plain") is not None and worst["plain"] <= KEY_TOLERANCE_CENTS)
    return all(worst.get(kind) is not None and worst[kind] <= TOLERANCE_CENTS for kind in ("plain", "offset", "pair", "held_change"))


def package_version(listing):
    """The version name and version code in `dumpsys package <package>`."""
    name, code = re.search(r"versionName=(\S+)", listing), re.search(r"versionCode=(\d+)", listing)
    if not name or not code:
        raise SystemExit("the package listing states no version")
    return name.group(1), int(code.group(1))


def listed_plugin(discovery, package, plugin_id):
    """The plug-in's entry in the host library's listing, or None."""
    services = discovery.get("services", [discovery])
    return next((plugin for service in services if service and service.get("package") == package
                 for plugin in service.get("plugins", []) if plugin.get("plugin_id") == plugin_id), None)


def has_midi2_port(plugin):
    return any(port.get("content") == MIDI2_CONTENT and port.get("direction") == INPUT_DIRECTION for port in plugin.get("declared_ports", []))


def preset_of(claim):
    """The preset a build's facts were shown on, if its claims name one (run "pitch_preset_N")."""
    runs = {evidence.get("run", "") for fact in claim["facts"] for evidence in fact["evidence"]}
    presets = {int(run.removeprefix("pitch_preset_")) for run in runs if run.startswith("pitch_preset_")}
    if len(presets) > 1:
        raise SystemExit(f"{claim['profile_id']} names more than one preset")
    return presets.pop() if presets else None


SYNTH_IN_JAMMER = "melopresto-synth-in-jammer-0-1"


def expected_version(claim):
    """The version the measured package must state. For a plug-in inside MeloPresto Jammer's package
    (the generator's TIED), the version of the APK the build record names (record-synth-build built it
    from the tree, so a version raised in the tree is expected here before any claim states it); for
    any other build, its claim's."""
    sys.path.insert(0, str(HERE.parent / "probe"))
    import probe_to_facts
    if claim["profile_id"] not in probe_to_facts.TIED:
        return claim["plugin"]["version_name"], claim["plugin"]["version_code"]
    return probe_to_facts.recorded_version()


def profiles_expecting(claim, version, into, package):
    """The receiver profiles the shared code selects from, with this build's profile matching `version`:
    a copy of PROFILES in which only that profile's firmware prefix is the expected version's."""
    import shutil
    into = Path(into)
    if into.exists():
        shutil.rmtree(into)
    shutil.copytree(PROFILES, into)
    path = into / f"{claim['profile_id']}.json"
    if path.exists():
        profile = json.loads(path.read_text())
    else:
        # A build measured for the first time has no profile file yet: its profile as the claims and
        # the Part 1 measurements make it (the generator writes the file once the claim is stated).
        # Its claim states no version before state-synth-claim: the expected one stands in.
        sys.path.insert(0, str(HERE.parent / "probe"))
        import probe_to_facts
        claims = json.loads((HERE / "part1-claims.json").read_text())
        for other in claims["profiles"]:
            if other["profile_id"] == claim["profile_id"]:
                other["plugin"].update({"version_name": version[0], "version_code": version[1]})
        profile = probe_to_facts.build_aap(claims)[1][claim["profile_id"]]
    profile["endpoint_match"]["firmware_prefix"] = f"{version[0]} ({version[1]})"
    profile["endpoint_match"]["stable_id_prefix"] = f"{package}/{claim['plugin']['plugin_id']}"
    path.write_text(json.dumps(profile, indent=1) + "\n")
    return into


def measure(claim, recorded, out, runs):
    import run_measure  # needs numpy and a running emulator; the pure parts above do not

    plugin, app = claim["plugin"], claim["measured_app"]
    plugin_id = plugin["plugin_id"]
    sys.path.insert(0, str(HERE.parent / "probe"))
    import probe_to_facts
    package = recorded["discovery"]["package"] if claim["profile_id"] in probe_to_facts.TIED else plugin["package"]
    version_name, version_code = package_version(run_measure.shell(f"dumpsys package {package}"))
    entry = listed_plugin(recorded["discovery"], package, plugin_id)
    if entry is None:
        raise SystemExit(f"{claim['profile_id']}: the Part 1 record lists no plug-in {plugin_id} in {package}")
    identity = {"package": package, "plugin_id": plugin_id, "version_name": version_name, "version_code": version_code,
                "has_midi2_port": has_midi2_port(entry)}
    script, segments = note_set()
    expected = expected_version(claim)
    profiles = profiles_expecting(claim, expected, Path(out) / app / "profiles-expected", package)
    printed = shared_code_words({"profiles": str(profiles), "group": GROUP, "plugin": identity, "events": [op for _, op in script]})
    route_kind = printed["route"]["kind"]
    preset = preset_of(claim)
    if route_kind == "melopresto_support":
        # MeloPresto Support: the words of the native performance, from the shared code.
        script, segments = aap_plan.native_script()
        answer = run_measure.melo_support_words(aap_plan.native_request(run_measure.LIBRARY, script, group=GROUP))
        template = aap_plan.native_plan(package, script, segments, answer)["cases"][0]
        events, refused = template["events"], []
        cases = [{**template, "name": f"e2e_native_run{run}", "carrier": f"run{run}", "plugin_id": plugin_id,
                  **({"preset_index": preset} if preset is not None else {})}
                 for run in range(1, runs + 1)]
        kinds = NATIVE_KINDS
    else:
        events, refused = plan_events(script, printed)
        duration = segments[-1]["off_block"] + aap_plan.blocks(aap_plan.GAP_SECONDS + 1.0)
        cases = []
        for run in range(1, runs + 1):
            case = {"name": f"e2e_run{run}", "carrier": f"run{run}", "package": package, "plugin_id": plugin_id, "mode": "offline",
                    "settle_blocks": aap_plan.blocks(aap_plan.SETTLE_SECONDS), "duration_blocks": duration, "events": events, "segments": segments}
            if preset is not None:
                case["preset_index"] = preset
            cases.append(case)
        kinds = ("plain", "offset", "pair", "held_change")
    words = [word for event in events for word in event["words"]]
    plan = {"sample_rate": aap_plan.SAMPLE_RATE, "block_frames": aap_plan.BLOCK_FRAMES, "cases": cases}
    folder, notes = run_measure.run_plan("part2_e2e", plan, Path(out) / app, timeout=1800)
    if route_kind == "melopresto_support":
        pitch = run_measure.summarize_native(folder, plan, notes)
        verdicts = pitch.pop("verdicts")
    else:
        pitch = run_measure.summarize_pitch(folder, plan, notes)
        verdicts = run_measure.carrier_verdicts(pitch, tolerance=TOLERANCE_CENTS)
    (folder / "summary.json").write_text(json.dumps({**pitch, "verdicts": verdicts, "selection": printed}, indent=1))
    fresh = json.loads((folder / "discovery.json").read_text()) if (folder / "discovery.json").exists() else {}
    listed_now = listed_plugin(fresh, package, plugin_id)
    keys_alone = only_key_numbers(words)
    run_rows = []
    for case in cases:
        carrier = pitch["carriers"][case["carrier"]]
        result_file = folder / f"{case['name']}.json"
        result = json.loads(result_file.read_text()) if result_file.exists() else {}
        worst = {kind: verdicts[case["carrier"]].get(kind) for kind in kinds}
        if route_kind == "melopresto_support":
            observed = [{"kind": row["kind"], "n_per": row["n_per"], "n_gen": row["n_gen"], "expected_hz_early": row.get("expected_hz_early"),
                         "expected_hz_late": row.get("expected_hz_late"), "error_early": row.get("error_early"), "error_late": row.get("error_late")}
                        for row in carrier["segments"]]
        else:
            observed = [{"kind": row["kind"], "key": row["key"], "observed_early": row.get("observed_early"), "observed_late": row.get("observed_late")}
                        for row in carrier["segments"]]
        run_rows.append({"run": case["carrier"], "completed": bool(carrier["completed"]), "preset_name": result.get("preset_name"),
                         "worst_error_cents": worst,
                         ("error_cents_from_the_in_app_pitch" if route_kind == "melopresto_support" else "observed_cents_from_key"): observed,
                         "silent_blocks_inside_notes": carrier["silent_blocks_inside_notes"],
                         "final_half_second_rms": carrier["final_half_second_rms"],
                         "pass": bool(carrier["completed"]) and run_passes(route_kind, worst, keys_alone)})
    identity_holds = (listed_now is not None and has_midi2_port(listed_now) == identity["has_midi2_port"]
                      and (version_name, version_code) == tuple(expected))
    expected_profile = printed["profile"] == claim["profile_id"]
    return {
        "profile_id": claim["profile_id"], "app": app,
        "identity": {**identity, "version_read_from": "the emulator's package manager (dumpsys package)",
                     "version_expected": f"{expected[0]} ({expected[1]})",
                     "plugin_read_from": "the AAP host library's listing in the Part 1 record, found again in this run's listing",
                     "matches_the_claims": identity_holds},
        "selection": {key: printed[key] for key in ("endpoint", "profile", "mode", "reason", "confidence", "route", "note_identity", "note_transport", "group")},
        "selected_the_builds_own_profile": expected_profile,
        "sent": {"words_in_all": len(words), "setup_words": [f"0x{word:08X}" for event in events if event["block"] == 0 for word in event["words"]],
                 "events": [{"block": event["block"], "words": [f"0x{word:08X}" for word in event["words"]]} for event in events],
                 "key_numbers_alone": keys_alone, "requests_the_route_refused": refused},
        "preset_index": preset, "host_died": notes.get("host_died"), "runs": run_rows,
        # The SHA-256 of the installed APK of the measured package, read on the device (run_measure.installed_apks).
        "installed": None if notes.get("installed_changed") else notes.get("installed"),
        "pass": identity_holds and expected_profile and len(run_rows) == runs and all(row["pass"] for row in run_rows),
    }


def merged_results(kept, measured, known):
    """The results a merged record holds, and whether it passes.

    A kept result of a build that still has a claim is kept as it was. A kept result whose build has
    no claim any more is kept only when the record marks it as a retired build's reading
    (`"retired": {"reason": ..., "date": ...}`): it stays as the history of what was measured then,
    after the claimed builds, and does not count toward the record's pass. Any other result without
    a claim is refused."""
    for result in kept:
        if result["profile_id"] in known:
            continue
        retired = result.get("retired") or {}
        if not (retired.get("reason") and retired.get("date")):
            raise SystemExit(f"{result['profile_id']}: a stored result whose build has no claim, not marked as a retired "
                             "build's reading (\"retired\": {\"reason\": ..., \"date\": ...})")
    results = sorted(kept + measured, key=lambda result: known.index(result["profile_id"])
                     if result["profile_id"] in known else len(known))
    # Every claimed build needs a passing result: a claimed build with none fails the record.
    passing = {result["profile_id"] for result in results if result["profile_id"] in known and result["pass"]}
    return results, bool(known) and all(profile_id in passing for profile_id in known)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", required=True, help="evidence folder for the recordings (not for Git)")
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--result", default=str(HERE / "results" / "part2-e2e.json"))
    parser.add_argument("--only", action="append", default=[], help="a profile id; may be given more than once")
    parser.add_argument("--merge", action="store_true",
                        help="with --only: replace those builds' results in the result file and keep the others as they are")
    arguments = parser.parse_args()
    claims = json.loads((HERE / "part1-claims.json").read_text())
    record = json.loads((HERE / "results" / "part1-summary.json").read_text())["apps"]
    results = []
    for claim in claims["profiles"]:
        if arguments.only and claim["profile_id"] not in arguments.only:
            continue
        print("==", claim["profile_id"], flush=True)
        result = measure(claim, record[claim["measured_app"]], arguments.out, arguments.runs)
        print(json.dumps({"mode": result["selection"]["mode"], "key_numbers_alone": result["sent"]["key_numbers_alone"],
                          "runs": [(row["run"], row["worst_error_cents"], row["pass"]) for row in result["runs"]], "pass": result["pass"]}), flush=True)
        results.append(result)
    document = {
        "generator": "sdk/conformance/realtime-export/android-aap/run_part2_e2e.py",
        "about": ("What the session crate's UmpOutput sends each measured AAP (Audio Plugins For Android) build, handed word for word to the real "
                  "plug-in on an Android emulator, and the sounding pitch read from the plug-in's output. Errors are in cents against the pitch asked for."),
        "measured_on": time.strftime("%Y-%m-%d"), "measured_with": claims["measured_with"],
        "tolerance_cents": TOLERANCE_CENTS, "key_tolerance_cents": KEY_TOLERANCE_CENTS, "runs_per_build": arguments.runs,
        "note_set": {"keys": list(aap_plan.KEYS), "offset_cents": aap_plan.OFFSET_CENTS, "pair_cents": list(aap_plan.PAIR_CENTS),
                     "held_change_cents": aap_plan.HELD_CHANGE_CENTS, "held_change_after_seconds": aap_plan.HELD_CHANGE_AT_SECONDS},
        "results": results, "pass": bool(results) and all(result["pass"] for result in results),
    }
    if arguments.only and arguments.merge:
        earlier = json.loads(Path(arguments.result).read_text()) if Path(arguments.result).exists() else {"results": []}
        kept = [result for result in earlier["results"] if result["profile_id"] not in arguments.only]
        # The document keeps the date of the builds it kept; each build measured now carries its own.
        document["measured_on"] = earlier.get("measured_on", document["measured_on"])
        for result in results:
            result["measured_on"] = time.strftime("%Y-%m-%d")
        known = [claim["profile_id"] for claim in claims["profiles"]]
        document["results"], document["pass"] = merged_results(kept, results, known)
    elif arguments.only:
        print(json.dumps(document["pass"]))
        print("a partial run writes no result file")
        return
    Path(arguments.result).write_text(json.dumps(document, indent=1) + "\n")
    licence = Path(arguments.result + ".license")
    if not licence.exists():
        licence.write_text("SPDX-FileCopyrightText: 2026 Jim Plamondon\nSPDX-License-Identifier: Apache-2.0\n")
    print("wrote", arguments.result, "pass:", document["pass"])
    if not document["pass"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
