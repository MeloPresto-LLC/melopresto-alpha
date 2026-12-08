#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Turn pitch measurements into the facts of the hosted-plug-in receiver profiles.

Each claims file beside this script (stage1-claims.json for VST3 builds,
stage2-claims.json for CLAP builds, stage4-claims.json for what the VST3
builds do with MTS-ESP, ODDSound's shared tuning table) states, for each
profile, each fact and the measurement that shows it: a run of
vst3_pitch_probe or clap_pitch_probe measured by measure_f0.py, one test in
it, the cents that test would show if the plug-in followed what was sent, and
whether it does. This script checks
every such statement against the stored measurement and refuses to write
anything if one does not hold. For a claims file stage<N>-claims.json it writes

  results/stage<N>-facts.json               the facts with what was observed
  ../../realtime-export/profiles/<id>.json  one receiver profile per plug-in

and reads the measurements in results/stage<N>-probe/. A fact may instead cite
a check of the end-to-end verifier (run_e2e.py) in results/stage<N>-e2e.json.
While profiles are first being made that file does not exist yet, so writing
goes ahead without it; --check refuses a citation whose result is missing or
did not pass.

The AAP (Audio Plugins For Android) builds have their claims beside their
measuring tool, in ../android-aap/part1-claims.json, whose statements cite the
compact record ../android-aap/results/part1-summary.json and are checked by
that folder's aap_claims.py. From them this script writes

  ../android-aap/results/part1-facts.json   the facts with what was observed
  ../../realtime-export/profiles/<id>.json  one receiver profile per build

An AAP profile matches the route "aap", the build's Android package and
plug-in identifier joined by "/", and the package's version name and version
code written "name (code)": the text the session crate's aap_plugin_endpoint
forms for an installed plug-in. Each AAP profile cites its end-to-end result
in ../android-aap/results/part2-e2e.json (run_part2_e2e.py); --check refuses a
profile whose result is missing or did not pass.

A claim marked "adds_to_existing_profile" adds its facts to the profile that
an earlier claims file made for the same plug-in; it must name the same
plug-in and may not state a fact that profile already has. Without the mark,
two claims for one profile id are refused.

MeloPresto Synth inside MeloPresto Jammer is matched to the build that was
measured. The command that records the build is the command that builds it,
and the claim is stated only from measurements made on that APK:

  probe_to_facts.py record-synth-build
      takes the source digest (tools/rust_source_closure.py), builds the
      plug-in's parts from the working tree into an empty target directory
      (both native libraries, the MeloPresto Sound library asset, the
      metadata in its source form), builds MeloPresto Jammer's debug APK with
      Gradle from the same tree, refuses unless the APK holds exactly those
      libraries and that asset and Gradle wrote that metadata, takes the
      digest again (it must not move), and writes the build record
      ../android-aap/results/synth-build-record.json: the APK (kept under
      sdk/examples/melopresto-jammer-kotlin/build/synth-claim/) and its
      SHA-256, the digest, each part's SHA-256 and the toolchain.
  probe_to_facts.py state-synth-claim
      after measuring that APK (run_measure.py install, ready, pitch, native,
      collect; run_part2_e2e.py): states the build record in the claim and
      regenerates, only when the Part 1 summary and the end-to-end result name
      the record's APK as the one the device had installed (run_measure.py
      hashes the installed base.apk on the device itself).
  probe_to_facts.py restate-synth-digest
      when the sources changed but not what was measured: rebuilds every part
      from the working tree into an empty target directory and restates the
      digest, in the record and the claim, only when each part's SHA-256 and
      the toolchain are the record's; otherwise "measure again".

  probe_to_facts.py check-synth-package --package <APK or bundle> --metadata-source <file>
      MeloPresto Jammer's package checks run it on every APK and bundle they
      make: refuses unless the package holds exactly the recorded parts (and
      the metadata source Gradle compiled in is the recorded one), naming each
      part that differs with the recorded toolchain and the one in use.

Every run, plain or --check, refuses (and writes nothing) when the claim is
not its build record or its measurements name another APK: MeloPresto
Jammer's release check runs --check, and tools/tests/test_melopresto_synth_tie.py
runs it in CHECK-002.

The builds clear RUSTFLAGS, RUSTDOCFLAGS, the RUSTC overrides and every
CARGO_* variable but CARGO_HOME, and refuse a Cargo configuration file in the
workspace or any folder above it; the configuration file in Cargo's home is
hashed into the toolchain record, so a change to it is a change of toolchain.
The claims file and the files generated from it are written together, after
all of them were made, or none is. --check refuses a claim that is not the
build record, or whose measurements name another APK.

Usage: probe_to_facts.py [--check]     (--check writes nothing and compares)
"""
import json
import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
KIT = HERE.parent
AAP = KIT / "android-aap"
sys.path.insert(0, str(AAP))

import aap_claims  # noqa: E402
PROFILES = KIT.parent.parent / "realtime-export" / "profiles"
WINDOWS = {"early": "early_0.3_0.9s", "late": "late_1.2_1.8s"}


def observed(stage, run, test, window):
    measured = json.loads((KIT / "results" / f"{stage}-probe" / f"{run}.measured.json").read_text())
    for row in measured["measured"]:
        if row["name"] == test:
            return sorted(peak["cents_from_key"] for peak in row[WINDOWS[window]])
    raise SystemExit(f"{run} has no test {test}")


def matches(seen, would_show, tolerance):
    return len(seen) == len(would_show) and all(abs(a - b) <= tolerance for a, b in zip(seen, sorted(would_show)))


def check_fact(stage, profile_id, fact, tolerance, problems, strict):
    cited = []
    e2e = KIT / "results" / f"{stage}-e2e.json"
    for evidence in fact["evidence"]:
        if "e2e_check" in evidence:
            reference = f"sdk/conformance/realtime-export/results/{stage}-e2e.json#{profile_id}/{evidence['e2e_check']}"
            if e2e.exists():
                results = {r["profile_id"]: r for r in json.loads(e2e.read_text())["results"]}
                checks = {c["name"]: c for c in results.get(profile_id, {}).get("checks", [])}
                if not checks.get(evidence["e2e_check"], {}).get("pass"):
                    problems.append(f"{profile_id} {fact['key']}: end-to-end check {evidence['e2e_check']} did not pass")
                cited.append({"reference": reference, "observed_cents": checks.get(evidence["e2e_check"], {}).get("observed_cents")})
            else:
                if strict:
                    problems.append(f"{profile_id} {fact['key']}: cites {e2e.name}, which does not exist")
                cited.append({"reference": reference, "observed_cents": None})
            continue
        seen = observed(stage, evidence["run"], evidence["test"], evidence["window"])
        if matches(seen, evidence["would_show"], tolerance) != evidence["shows"]:
            problems.append(f"{profile_id} {fact['key']}: {evidence['run']} {evidence['test']} shows {seen}, claim says would_show {evidence['would_show']} is {evidence['shows']}")
        cited.append({
            "reference": f"sdk/conformance/realtime-export/results/{stage}-probe/{evidence['run']}.measured.json#{evidence['test']}",
            "window": evidence["window"], "would_show_cents": evidence["would_show"], "observed_cents": seen, "shows": evidence["shows"],
        })
    return cited


def stated_voice_count(claim):
    """{"voice_count": n} when the claim states how many notes the plug-in sounds at once (a whole
    number, 1 to 64: the voices MeloPresto Support numbers), and {} when it states none."""
    if "voice_count" not in claim:
        return {}
    count = claim["voice_count"]
    if type(count) is not int or not 1 <= count <= 64:
        raise SystemExit(f"{claim['profile_id']}: voice_count {count!r} is not a whole number from 1 to 64")
    return {"voice_count": count}


def build(claims_file, strict):
    stage = claims_file.name.removesuffix("-claims.json")
    claims = json.loads(claims_file.read_text())
    problems, facts_out, profiles = [], {}, {}
    for claim in claims["profiles"]:
        profile_id, tolerance = claim["profile_id"], claim.get("tolerance_cents", 1.0)
        facts, rows = [], []
        for fact in claim["facts"]:
            cited = check_fact(stage, profile_id, fact, tolerance, problems, strict)
            facts.append({"domain": fact["domain"], "key": fact["key"], "value": fact["value"], "evidence": "; ".join(c["reference"] for c in cited)})
            rows.append({"domain": fact["domain"], "key": fact["key"], "value": fact["value"], "provenance": "probe_observed", "evidence_class": "local-only", "evidence": cited})
        facts_out[profile_id] = {"plugin": claim["plugin"], "measured_on": claim["measured_on"], "tolerance_cents": tolerance, "facts": rows}
        profiles[profile_id] = {
            "schema_version": "melo-receiver-profile/v2", "profile_id": profile_id, "display_name": claim["display_name"],
            "profile_kind": "built_in", "category": claim.get("category", "legacy"),
            "voice_allocation_policy": "omit_new_note", **stated_voice_count(claim), "basic_midi_policy": "polyphonic_quantized",
            "endpoint_match": {"stable_id_prefix": claim["plugin"]["name"], "firmware_prefix": claim["plugin"]["version_prefix"], "route_prefix": claim.get("route", "vst3")},
            "facts": facts,
            "source_evidence": [f"sdk/conformance/realtime-export/results/{stage}-facts.json#" + profile_id],
        }
        # A measured capability is not a claim that an end-to-end run exists. Only cite
        # a recorded result: Actuate has probe facts but no stored end-to-end result.
        e2e_file = KIT / "results" / f"{stage}-e2e.json"
        if e2e_file.exists() and any(row["profile_id"] == profile_id
                                   for row in json.loads(e2e_file.read_text())["results"]):
            profiles[profile_id]["source_evidence"].append(
                f"sdk/conformance/realtime-export/results/{stage}-e2e.json#" + profile_id)
    if problems:
        raise SystemExit(f"{claims_file.name}: claims contradicted by the measurements:\n  " + "\n  ".join(problems))
    return stage, facts_out, profiles


def build_aap(claims=None, strict=False, e2e_file=AAP / "results" / "part2-e2e.json"):
    """The AAP claims as facts with what was observed, and as receiver profiles.
    Each profile cites the end-to-end result of run_part2_e2e.py; `strict`
    refuses a profile whose result is missing or did not pass."""
    claims = claims or json.loads((AAP / "part1-claims.json").read_text())
    summary = json.loads((AAP / "results" / "part1-summary.json").read_text())
    readings = aap_claims.checked(claims, summary)
    problems = [problem for _, _, _, problem in readings if problem]
    if strict:
        if not e2e_file.exists():
            problems.append(f"{e2e_file.name}, which every AAP profile cites, does not exist")
        else:
            passed = {result["profile_id"] for result in json.loads(e2e_file.read_text())["results"] if result.get("pass")}
            problems += [f"{claim['profile_id']}: no passing end-to-end result in {e2e_file.name}"
                         for claim in claims["profiles"] if claim["profile_id"] not in passed]
    if problems:
        raise SystemExit("part1-claims.json: claims the stored results do not bear out:\n  " + "\n  ".join(problems))
    facts_out, profiles = {}, {}
    for claim in claims["profiles"]:
        profile_id, plugin = claim["profile_id"], claim["plugin"]
        facts, rows = [], []
        for fact in claim["facts"]:
            cited = [reading for of_profile, of_fact, reading, _ in readings if of_profile == profile_id and of_fact is fact]
            facts.append({"domain": fact["domain"], "key": fact["key"], "value": fact["value"], "evidence": "; ".join(c["reference"] for c in cited)})
            row = {"domain": fact["domain"], "key": fact["key"], "value": fact["value"], "provenance": "probe_observed", "evidence_class": "local-only", "evidence": cited}
            if "note" in fact:
                row["note"] = fact["note"]
            rows.append(row)
        facts_out[profile_id] = {"plugin": plugin, "sound": claim["sound"], "measured_on": claim["measured_on"],
                                 "measured_with": claims["measured_with"], "facts": rows}
        profiles[profile_id] = {
            "schema_version": "melo-receiver-profile/v2", "profile_id": profile_id, "display_name": claim["display_name"],
            "profile_kind": "built_in", "category": claim.get("category", "legacy"),
            "voice_allocation_policy": "omit_new_note", **stated_voice_count(claim), "basic_midi_policy": "polyphonic_quantized",
            "endpoint_match": {"stable_id_prefix": f"{plugin['package']}/{plugin['plugin_id']}",
                               "firmware_prefix": f"{plugin['version_name']} ({plugin['version_code']})", "route_prefix": claim["route"]},
            "facts": facts,
            "source_evidence": ["sdk/conformance/realtime-export/android-aap/results/part1-facts.json#" + profile_id,
                                "sdk/conformance/realtime-export/android-aap/results/part2-e2e.json#" + profile_id],
        }
    return facts_out, profiles


def profile_text(profile):
    head = {k: v for k, v in profile.items() if k not in ("facts", "source_evidence", "endpoint_match")}
    lines = ["{"] + [f"  {json.dumps(k)}: {json.dumps(v)}," for k, v in head.items()]
    lines.append(f'  "endpoint_match": {json.dumps(profile["endpoint_match"])},')
    lines.append('  "facts": [')
    lines += ["    " + json.dumps(fact) + ("," if index + 1 < len(profile["facts"]) else "") for index, fact in enumerate(profile["facts"])]
    lines.append("  ],")
    lines.append(f'  "source_evidence": {json.dumps(profile["source_evidence"])}')
    return "\n".join(lines + ["}"]) + "\n"


def merge(all_profiles, claims_file, stage, profiles):
    """Add one claims file's profiles to those of the files before it."""
    adds = {claim["profile_id"] for claim in json.loads(claims_file.read_text())["profiles"] if claim.get("adds_to_existing_profile")}
    for profile_id, profile in profiles.items():
        existing = all_profiles.get(profile_id)
        if profile_id not in adds:
            if existing:
                raise SystemExit(f"{claims_file.name}: profile {profile_id} is already made by an earlier claims file")
            all_profiles[profile_id] = profile
            continue
        if not existing:
            raise SystemExit(f"{claims_file.name}: {profile_id} adds to a profile that no earlier claims file makes")
        if any(existing.get(key) != profile.get(key) for key in ("display_name", "category", "endpoint_match", "voice_count")):
            raise SystemExit(f"{claims_file.name}: {profile_id} does not name the plug-in its profile names")
        repeated = {(fact["domain"], fact["key"]) for fact in existing["facts"]} & {(fact["domain"], fact["key"]) for fact in profile["facts"]}
        if repeated:
            raise SystemExit(f"{claims_file.name}: {profile_id} states again {sorted(repeated)}")
        existing["facts"] += profile["facts"]
        existing["source_evidence"].append(f"sdk/conformance/realtime-export/results/{stage}-facts.json#" + profile_id)


SYNTH_IN_JAMMER = "melopresto-synth-in-jammer-0-1"
SYNTH_APP = "melopresto_synth_in_jammer"
# Every plug-in MeloPresto Jammer's package holds, by its profile, with the name its measurements are
# collected under in part1-summary.json. All of them live in the one native library, so there is one
# build record, and each one's claim is tied to it by the same commands and the same checks.
SINGER_IN_JAMMER = "melopresto-singer-in-jammer-0-1"
SINGER_APP = "melopresto_singer_in_jammer"
TIED = {SYNTH_IN_JAMMER: SYNTH_APP, SINGER_IN_JAMMER: SINGER_APP}
JAMMER_PACKAGE = "com.melopresto.jammer"
# The plug-in's native library for each ABI, and the library text it plays, as the APK holds them.
SYNTH_LIBRARIES = ("lib/arm64-v8a/libmelopresto_synth_aap.so", "lib/armeabi-v7a/libmelopresto_synth_aap.so")
SYNTH_ASSET = "assets/melo_sound_library.json"
# The metadata in its source form: the generator's output, before aapt2 compiles it into the APK.
SYNTH_METADATA = "aap_metadata.xml"
REPO = KIT.parent.parent.parent
JAMMER = REPO / "sdk/examples/melopresto-jammer-kotlin"
SYNTH_PLUGIN_BUILD = JAMMER / "synth-plugin/build.gradle.kts"
WORKSPACE = REPO / "Libraries/melo"
# The build record: what record-synth-build built, from which sources, with which tools.
BUILD_RECORD = AAP / "results" / "synth-build-record.json"
# The target directory of record-synth-build and restate-synth-digest: emptied before each build, so
# that no output older than the command can stand in for one built from the sources hashed. A fixed
# path, so that the same sources build the same bytes in both commands.
CLAIM_TARGET = WORKSPACE / "target" / "melopresto-synth-claim"
# Where record-synth-build keeps the APK it built, named by its SHA-256 (ignored by Git, as build/ is).
KEPT_APKS = JAMMER / "build" / "synth-claim"
# The one program that builds the plug-in library: the synth-plugin module's task
# buildMeloPrestoSynthAap runs it, and so do these commands (tools/build_melopresto_synth_aap.py:
# cargo-ndk through a fixed path, so that the bytes do not depend on where the checkout is).
BUILD_PROGRAM = REPO / "tools/build_melopresto_synth_aap.py"


# What to do when MeloPresto Synth's claim is not tied to a measured build: the only routes.
ROUTE = ("To state a build that was measured: run sdk/conformance/realtime-export/probe/probe_to_facts.py record-synth-build "
         "(it builds the debug APK from this tree), install that APK and measure it on the emulator "
         "(sdk/conformance/realtime-export/android-aap: run_measure.py install, ready, pitch --preset-index 12 and native "
         "--preset-index 12 with --package com.melopresto.jammer --plugin-id urn:org.melopresto/synth, and for MeloPresto Singer, the "
         "same library's second plug-in, ready and native with --plugin-id urn:org.melopresto/singer; collect --merge into "
         "part1-summary.json as melopresto_synth_in_jammer and melopresto_singer_in_jammer; "
         "run_part2_e2e.py --only melopresto-synth-in-jammer-0-1 --only melopresto-singer-in-jammer-0-1 --merge), then run "
         "probe_to_facts.py state-synth-claim, which states the one build record in both claims. When only "
         "sources that do not change the built parts moved, run probe_to_facts.py restate-synth-digest instead. The claim and the "
         "build record are written only by these commands. To abandon a build recorded but not stated (or a measurement given up), "
         "restore the committed record: git checkout -- sdk/conformance/realtime-export/android-aap/results/synth-build-record.json")
# The exit value of a run that refuses because MeloPresto Synth's claim is not tied to its measured build
# (any other refusal exits 1), and the line it prints first; MeloPresto Jammer's release check reads them.
NOT_TIED_EXIT = 3
NOT_TIED_MARKER = "MeloPresto Synth in MeloPresto Jammer is not tied to its measured build; nothing was written:"


def _sha256(data):
    import hashlib
    return hashlib.sha256(data).hexdigest()


def _synth_claim(claims):
    return next(claim for claim in claims["profiles"] if claim["profile_id"] == SYNTH_IN_JAMMER)


def _tied_claims(claims):
    """(profile id, measured app, claim or None) for every plug-in of MeloPresto Jammer's package."""
    by_id = {claim["profile_id"]: claim for claim in claims["profiles"]}
    return [(profile_id, app, by_id.get(profile_id)) for profile_id, app in TIED.items()]


def _synth_digest():
    sys.path.insert(0, str(REPO / "tools"))
    import rust_source_closure
    return rust_source_closure.synth_digest()


def _json(data):
    return json.dumps(data, indent=1, ensure_ascii=False) + "\n"


def _build_program():
    sys.path.insert(0, str(REPO / "tools"))
    import build_melopresto_synth_aap
    return build_melopresto_synth_aap


def _gradle_build_command():
    """The words of the synth-plugin module's command that builds the library."""
    import re
    gradle = SYNTH_PLUGIN_BUILD.read_text()
    block = re.search(r"val buildMeloPrestoSynthAap by tasks\.registering\(Exec::class\) \{(.*?)\n\}", gradle, re.S).group(1)
    line = re.search(r"commandLine\((.*?)\)\n", block, re.S).group(1)
    return [word.strip().strip('"') for word in re.findall(r'"[^"]*"|[^,\s][^,]*', line)]


def _check_gradle_builds_what_is_built_here():
    """The synth-plugin module builds the library with the one build program and nothing else, and that
    program's cargo-ndk command names no feature and builds through the fixed path with both remappings."""
    import re
    command = _gradle_build_command()
    if command[:1] != ["python3"] or "buildMeloPrestoSynthAapProgram" not in command[1] or command[2] != "--out" or len(command) != 4:
        raise SystemExit(f"synth-plugin does not build the library with tools/build_melopresto_synth_aap.py alone: {command}")
    if not re.search(r'val buildMeloPrestoSynthAapProgram = layout\.projectDirectory\.file\("\.\./\.\./\.\./\.\./tools/build_melopresto_synth_aap\.py"\)',
                     SYNTH_PLUGIN_BUILD.read_text()):
        raise SystemExit("synth-plugin's build program is not tools/build_melopresto_synth_aap.py")
    program = _build_program()
    cargo = program.command("out")
    if any(word.startswith(("--features", "-F", "--all-features")) for word in cargo):
        raise SystemExit(f"the build program's cargo-ndk command enables a feature: {cargo}")
    flags = program.environment({})["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
    remapped = [flag for flag in flags if flag.startswith("--remap-path-prefix=")]
    if (len(remapped) != 2 or not remapped[0].startswith(f"--remap-path-prefix={program.ALIAS}=")
            or str(program.ALIAS) not in " ".join(cargo) or "--manifest-path" not in cargo):
        raise SystemExit(f"the build program does not build through its fixed path with both remappings: {cargo} {flags}")


def _cargo_configs():
    """Cargo configuration files that apply to a build run in the workspace: one in the workspace or
    any folder above it (to the file system's root), and the one in Cargo's home."""
    found = []
    folder = WORKSPACE
    while True:
        found += [folder / ".cargo" / name for name in ("config", "config.toml") if (folder / ".cargo" / name).is_file()]
        if folder.parent == folder:
            break
        folder = folder.parent
    return found


def _cargo_home():
    return Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")


def _environment():
    """The environment of the builds: this process's, without RUSTFLAGS, RUSTDOCFLAGS, the RUSTC
    overrides and every CARGO_* variable but CARGO_HOME (where the offline registry lives), with the
    target directory set to CLAIM_TARGET and the NDK the synth-plugin module names. A Cargo
    configuration file in the workspace or above it is refused (one could redirect a crate or add
    flags); the one in Cargo's home is part of the toolchain record."""
    import re
    configs = [path for path in _cargo_configs() if not path.is_relative_to(_cargo_home())]
    if configs:
        raise SystemExit("a Cargo configuration file applies to the workspace, which could redirect a crate or add flags: "
                         + ", ".join(map(str, configs)))
    gradle = SYNTH_PLUGIN_BUILD.read_text()
    ndk_version = re.search(r'ndkVersion = "([^"]+)"', gradle).group(1)
    sdk = os.environ.get("ANDROID_HOME") or str(Path.home() / "Library/Android/sdk")
    cleared = ("RUSTFLAGS", "RUSTDOCFLAGS", "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "ANDROID_NDK_HOME")
    env = {key: value for key, value in os.environ.items()
           if key not in cleared and not (key.startswith("CARGO_") and key != "CARGO_HOME")}
    env.update({"CARGO_TARGET_DIR": str(CLAIM_TARGET), "ANDROID_NDK_HOME": f"{sdk}/ndk/{ndk_version}", "ANDROID_HOME": sdk})
    return env


def _toolchain(env):
    """The tools the plug-in was built with: rustc and cargo (with their commits), cargo-ndk, the NDK
    revision, and the SHA-256 of Cargo's home configuration file (None when there is none)."""
    import re
    import subprocess

    def out(*command):
        return subprocess.run(list(command), cwd=WORKSPACE, env=env, capture_output=True, text=True, check=True).stdout.strip()
    properties = (Path(env["ANDROID_NDK_HOME"]) / "source.properties").read_text()
    home = [_cargo_home() / name for name in ("config", "config.toml") if (_cargo_home() / name).is_file()]
    return {"rustc": out("rustc", "-vV").splitlines()[0], "cargo": out("cargo", "-V"), "cargo_ndk": out("cargo", "ndk", "--version"),
            "ndk": re.search(r"Pkg\.Revision\s*=\s*(\S+)", properties).group(1),
            "cargo_home_config_sha256": {str(path.name): _sha256(path.read_bytes()) for path in home} or None,
            # How the library's bytes are kept independent of the checkout's folder (the build program's own statement).
            "path_independence": _build_program().PATH_INDEPENDENCE}


def _fresh_target():
    import shutil
    if CLAIM_TARGET.exists():
        shutil.rmtree(CLAIM_TARGET)
    CLAIM_TARGET.mkdir(parents=True)


def _build_parts(env):
    """What MeloPresto Synth is made of, built from the working tree into the empty CLAIM_TARGET as the
    synth-plugin and app modules build it: {name: bytes} for the two native libraries, the library
    asset and the metadata in its source form."""
    import re
    import subprocess
    import tempfile
    _check_gradle_builds_what_is_built_here()
    plugin_version = re.search(r'^val synthPluginVersion = "([^"]+)"', SYNTH_PLUGIN_BUILD.read_text(), re.M).group(1)
    library = str(REPO / "Sounds/library")
    with tempfile.TemporaryDirectory() as out:
        run = lambda command: subprocess.run(command, cwd=WORKSPACE, env=env, check=True, capture_output=True)
        run([sys.executable, str(BUILD_PROGRAM), "--out", out])
        xml, asset = Path(out) / SYNTH_METADATA, Path(out) / "melo_sound_library.json"
        run(["cargo", "run", "-q", "-p", "melopresto-synth-aap", "--bin", "melopresto_synth_aap_metadata", "--locked", "--offline",
             "--", library, plugin_version, str(xml)])
        run(["cargo", "run", "-q", "-p", "melo-synth-bridge", "--bin", "melo_synth_library", "--locked", "--offline", "--", library, str(asset)])
        parts = {name: (Path(out) / name.split("/")[1] / name.split("/")[2]).read_bytes() for name in SYNTH_LIBRARIES}
        parts[SYNTH_ASSET] = asset.read_bytes()
        parts[SYNTH_METADATA] = xml.read_bytes()
    return parts


def _built_here(env):
    """The source digest and the parts built from those sources into an empty target directory; the
    digest is taken before and after and must not move."""
    before = _synth_digest()
    _fresh_target()
    parts = _build_parts(env)
    if _synth_digest() != before:
        raise SystemExit("the plug-in's sources changed while it was built; run the command again")
    return before, parts


def _apk_parts(apk):
    import zipfile
    with zipfile.ZipFile(apk) as z:
        return {name: z.read(name) for name in (*SYNTH_LIBRARIES, SYNTH_ASSET)}


def record_synth_build(today):
    """Builds MeloPresto Jammer's debug APK from the working tree and records it: the source digest, the
    SHA-256 of each part as built here from those sources (both native libraries, the library asset,
    the metadata in its source form), the toolchain, and the APK's SHA-256, having checked that the
    APK holds exactly those libraries and that asset and that Gradle wrote that metadata. The digest is
    taken before and after the whole build and must not move. Writes only the build record: the claim
    is stated from it by state-synth-claim, after the measurement, on that APK."""
    import subprocess
    import shutil
    env = _environment()
    toolchain = _toolchain(env)
    before = _synth_digest()
    _fresh_target()
    parts = _build_parts(env)
    gradle_env = {**env, "JAVA_HOME": os.environ.get("JAVA_HOME") or "/Applications/Dev/Android Studio.app/Contents/jbr/Contents/Home"}
    subprocess.run(["./gradlew", "--offline", "--no-daemon", "--quiet", "clean", ":app:assembleDebug"], cwd=JAMMER, env=gradle_env, check=True)
    apk = JAMMER / "app/build/outputs/apk/debug/app-debug.apk"
    held = _apk_parts(apk)
    wrong = [name for name, data in held.items() if _sha256(data) != _sha256(parts[name])]
    if wrong:
        raise SystemExit(f"the APK Gradle built does not hold what these sources build: {wrong}")
    written = (JAMMER / "synth-plugin/build/generated/aapRes/xml" / SYNTH_METADATA).read_bytes()
    if _sha256(written) != _sha256(parts[SYNTH_METADATA]):
        raise SystemExit("the aap_metadata.xml Gradle wrote is not the one these sources write")
    if _synth_digest() != before:
        raise SystemExit("the plug-in's sources changed while it was built; run the command again")
    apk_sha = _sha256(apk.read_bytes())
    KEPT_APKS.mkdir(parents=True, exist_ok=True)
    kept = KEPT_APKS / f"jammer-debug-{apk_sha[:12]}.apk"
    shutil.copyfile(apk, kept)
    head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=REPO, capture_output=True, text=True, check=True).stdout.strip()
    dirty = bool(subprocess.run(["git", "status", "--porcelain"], cwd=REPO, capture_output=True, text=True, check=True).stdout.strip())
    record = {"apk": str(kept.relative_to(REPO)), "apk_sha256": apk_sha, "source_digest": before,
              "parts_sha256": {name: _sha256(data) for name, data in parts.items()}, "toolchain": toolchain,
              "target_directory": "emptied before the build: " + str(CLAIM_TARGET.relative_to(REPO)),
              "built_on": today, "built_at_commit": head, "working_tree_had_changes": dirty}
    return {BUILD_RECORD: _json(record)}, record


def _measured_on(record):
    """Problems unless the stored measurements of every plug-in of MeloPresto Jammer's package, and its
    end-to-end result, name the APK of the build record, as read on the device that ran them."""
    summary = json.loads((AAP / "results" / "part1-summary.json").read_text())
    e2e_file = AAP / "results" / "part2-e2e.json"
    results = json.loads(e2e_file.read_text())["results"] if e2e_file.exists() else []
    problems = []
    for profile_id, app in TIED.items():
        installed = (summary["apps"].get(app) or {}).get("installed") or {}
        if installed.get(JAMMER_PACKAGE) != record["apk_sha256"]:
            problems.append(f"part1-summary.json: {app} was measured on the installed APK {installed.get(JAMMER_PACKAGE)}, "
                            f"not the build record's {record['apk_sha256']}")
        result = next((result for result in results if result["profile_id"] == profile_id), None)
        e2e_installed = ((result or {}).get("installed") or {}).get(JAMMER_PACKAGE)
        if e2e_installed != record["apk_sha256"]:
            problems.append(f"part2-e2e.json: {profile_id} was measured on the installed APK {e2e_installed}, "
                            f"not the build record's {record['apk_sha256']}")
    return problems


def _tie_problems(claims, record=None):
    """Problems unless the claim of every plug-in of MeloPresto Jammer's package states exactly the build
    record, and the measurements name its APK."""
    if record is None:
        if not BUILD_RECORD.exists():
            return [f"{BUILD_RECORD.name} does not exist"]
        record = json.loads(BUILD_RECORD.read_text())
    problems = []
    for profile_id, _, claim in _tied_claims(claims):
        if claim is None:
            problems.append(f"part1-claims.json: no claim for {profile_id}, a plug-in of MeloPresto Jammer's package")
            continue
        plugin = claim["plugin"]
        if plugin.get("package") != JAMMER_PACKAGE:
            problems.append(f"part1-claims.json: {profile_id} names the package {plugin.get('package')}, not {JAMMER_PACKAGE}")
        problems += [f"part1-claims.json: {profile_id} states {key} {plugin.get(key)}, the build record {record[key]}"
                     for key in ("apk_sha256", "source_digest", "parts_sha256", "toolchain") if plugin.get(key) != record[key]]
    return problems + _measured_on(record)


def state_synth_claim(today):
    """After the measurement: states the build record in the claim, only when the measurements and the
    end-to-end result name the record's APK as the one the device had installed."""
    record = json.loads(BUILD_RECORD.read_text())
    problems = _measured_on(record)
    if problems:
        raise SystemExit("the measurements were not made on the recorded build; install its APK and measure again:\n  "
                         + "\n  ".join(problems))
    claims = json.loads((AAP / "part1-claims.json").read_text())
    e2e = json.loads((AAP / "results" / "part2-e2e.json").read_text())["results"]
    for profile_id, _, claim in _tied_claims(claims):
        if claim is None:
            raise SystemExit(f"part1-claims.json holds no claim for {profile_id}, a plug-in of MeloPresto Jammer's package")
        plugin = claim["plugin"]
        plugin["package"] = JAMMER_PACKAGE
        for key in ("apk_sha256", "source_digest", "parts_sha256", "toolchain"):
            plugin[key] = record[key]
        # The version is the one the emulator's package manager stated for the measured package, in a
        # passing end-to-end result.
        result = next((result for result in e2e if result["profile_id"] == profile_id), None)
        if result is None or not result.get("pass"):
            raise SystemExit(f"part2-e2e.json holds no passing end-to-end result for {profile_id}: measure the recorded APK "
                             "with run_part2_e2e.py and state the claim when it passes")
        identity = result["identity"]
        plugin["version_name"], plugin["version_code"] = identity["version_name"], identity["version_code"]
        plugin["measured_build"] = (f"MeloPresto Jammer debug APK built by record-synth-build at {record['built_at_commit']}; "
                                    f"SHA-256 {record['apk_sha256']}; measured on the emulator before this claim was stated")
        for key in ("aap_metadata_sha256", "source_digest_restated"):
            plugin.pop(key, None)
        claim["measured_on"] = today
    return claims, {}


def restate_synth_digest(today):
    """When the sources changed but not what was measured: rebuilds every part from the working tree
    into an empty target directory, with the recorded toolchain, and restates the source digest in the
    build record and the claim only when each part's SHA-256 is the record's."""
    record = json.loads(BUILD_RECORD.read_text())
    env = _environment()
    toolchain = _toolchain(env)
    if toolchain != record["toolchain"]:
        raise SystemExit(f"the toolchain is not the recorded one ({toolchain} against {record['toolchain']}): measure again")
    digest, parts = _built_here(env)
    differ = [name for name, data in parts.items() if _sha256(data) != record["parts_sha256"].get(name)]
    if differ or set(parts) != set(record["parts_sha256"]):
        raise SystemExit(f"{', '.join(differ) or 'the parts'} built from these sources differ from the measured build's: measure again")
    restated = {"on": today, "from": record["source_digest"], "to": digest,
                "built_here_from_these_sources_into_an_empty_target_and_identical_to_the_measured_build": record["parts_sha256"]}
    record["source_digest"] = digest
    record.setdefault("source_digest_restated", []).append(restated)
    claims = json.loads((AAP / "part1-claims.json").read_text())
    for profile_id, _, claim in _tied_claims(claims):
        plugin = (claim or {}).get("plugin") or {}
        if plugin.get("apk_sha256") != record["apk_sha256"]:
            raise SystemExit(f"the claim of {profile_id} does not state the build record's APK; state it with state-synth-claim first")
        plugin["source_digest"] = digest
        plugin.setdefault("source_digest_restated", []).append(restated)
    return claims, {BUILD_RECORD: _json(record)}


def recorded_version():
    """(versionName, versionCode) of the APK the build record names, which record-synth-build built from
    the tree: read from that APK (checked against the record's SHA-256) by aapt2."""
    import glob
    import re
    import subprocess
    record = json.loads(BUILD_RECORD.read_text())
    apk = REPO / record["apk"]
    if not apk.is_file() or _sha256(apk.read_bytes()) != record["apk_sha256"]:
        raise SystemExit(f"{apk} is not the APK the build record names ({record['apk_sha256']}); run record-synth-build")
    sdk = os.environ.get("ANDROID_HOME") or str(Path.home() / "Library/Android/sdk")
    tools = sorted(glob.glob(f"{sdk}/build-tools/*/aapt2"), key=lambda path: [int(x) for x in re.findall(r"\d+", Path(path).parent.name)])
    if not tools:
        raise SystemExit(f"no aapt2 under {sdk}/build-tools")
    badging = subprocess.run([tools[-1], "dump", "badging", str(apk)], capture_output=True, text=True, check=True).stdout
    found = re.search(r"versionCode='(\d+)' versionName='([^']*)'", badging)
    return found.group(2), int(found.group(1))


def _package_parts(package):
    """{part: bytes} of MeloPresto Synth as a release or debug APK, or an Android App Bundle (whose base
    module holds them under base/), holds them."""
    import zipfile
    with zipfile.ZipFile(package) as z:
        names = set(z.namelist())
        prefix = "base/" if f"base/{SYNTH_ASSET}" in names else ""
        return {name: z.read(prefix + name) for name in (*SYNTH_LIBRARIES, SYNTH_ASSET) if prefix + name in names}


def _toolchain_in_use():
    """The toolchain a Gradle build in this environment uses, and what in it can change what cargo builds."""
    env = {**os.environ}
    try:
        import re
        ndk_version = re.search(r'ndkVersion = "([^"]+)"', SYNTH_PLUGIN_BUILD.read_text()).group(1)
        sdk = os.environ.get("ANDROID_HOME") or str(Path.home() / "Library/Android/sdk")
        env.setdefault("ANDROID_NDK_HOME", f"{sdk}/ndk/{ndk_version}")
        toolchain = _toolchain(env)
    except Exception as error:  # noqa: BLE001 - a missing tool is itself the answer
        toolchain = {"unreadable": str(error)}
    overrides = {key: value for key, value in os.environ.items()
                 if key in ("RUSTFLAGS", "RUSTDOCFLAGS", "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER")
                 or (key.startswith("CARGO_") and key != "CARGO_HOME")}
    configs = [str(path) for path in _cargo_configs() if not path.is_relative_to(_cargo_home())]
    return toolchain, overrides, configs


def check_synth_package(package, metadata_source):
    """Problems unless the package (APK or bundle) holds exactly the parts of the recorded, measured build:
    both native libraries and the library asset as packaged, and the metadata in its source form, the
    file Gradle generated and compiled into the package. With them, the recorded toolchain and the one in use."""
    record = json.loads(BUILD_RECORD.read_text())
    recorded = record["parts_sha256"]
    held = _package_parts(package)
    held[SYNTH_METADATA] = Path(metadata_source).read_bytes()
    problems = [f"{name}: {_sha256(held[name]) if name in held else 'missing'}, the measured build's {recorded[name]}"
                for name in recorded if name not in held or _sha256(held[name]) != recorded[name]]
    if not problems:
        return []
    toolchain, overrides, configs = _toolchain_in_use()
    return problems + [
        f"so this package is not the build that was measured. When the sources are the measured ones (the profile check "
        f"compares them), what differs is the build environment or the toolchain: build with the recorded toolchain and no "
        f"overrides, or measure again.",
        f"recorded toolchain: {json.dumps(record['toolchain'])}",
        f"toolchain in use: {json.dumps(toolchain)}",
        f"build overrides set: {json.dumps(overrides) if overrides else 'none'}; Cargo configuration files above the workspace: "
        f"{', '.join(configs) if configs else 'none'}",
        ROUTE]


def main():
    import argparse
    import time
    claims, extra = None, {}
    if sys.argv[1:2] == ["check-synth-package"]:
        parser = argparse.ArgumentParser()
        parser.add_argument("command")
        parser.add_argument("--package", required=True)
        parser.add_argument("--metadata-source", required=True)
        arguments = parser.parse_args()
        problems = check_synth_package(arguments.package, arguments.metadata_source)
        if problems:
            raise SystemExit(f"{arguments.package} does not hold MeloPresto Synth as measured:\n  " + "\n  ".join(problems))
        print(f"{arguments.package} holds MeloPresto Synth's parts as measured")
        return
    commands = ("record-synth-build", "state-synth-claim", "restate-synth-digest")
    if sys.argv[1:2] and sys.argv[1] in commands:
        parser = argparse.ArgumentParser()
        parser.add_argument("command", choices=commands)
        arguments = parser.parse_args()
        today = time.strftime("%Y-%m-%d")
        if arguments.command == "record-synth-build":
            written, record = record_synth_build(today)
            write_together(written)
            print(f"recorded {record['apk']} ({record['apk_sha256']}); measure it, then run state-synth-claim")
            return
        claims, extra = (state_synth_claim if arguments.command == "state-synth-claim" else restate_synth_digest)(today)
        sys.argv[1:] = []
    check = "--check" in sys.argv[1:]
    outputs, all_profiles = {}, {}
    for claims_file in sorted(HERE.glob("stage*-claims.json")):
        stage, facts, profiles = build(claims_file, strict=check)
        outputs[KIT / "results" / f"{stage}-facts.json"] = json.dumps({"generator": "sdk/conformance/realtime-export/probe/probe_to_facts.py", "profiles": facts}, indent=1) + "\n"
        merge(all_profiles, claims_file, stage, profiles)
    aap_facts, aap_profiles = build_aap(claims=claims, strict=check)
    # Every run, checking or writing: no profile is written, and no check passes, for a claim that is not
    # the build record whose APK was measured.
    record = json.loads(extra[BUILD_RECORD]) if BUILD_RECORD in extra else None
    problems = _tie_problems(claims or json.loads((AAP / "part1-claims.json").read_text()), record)
    if problems:
        print(NOT_TIED_MARKER + "\n  " + "\n  ".join(problems) + "\n" + ROUTE, file=sys.stderr)
        raise SystemExit(NOT_TIED_EXIT)
    outputs[AAP / "results" / "part1-facts.json"] = json.dumps({"generator": "sdk/conformance/realtime-export/probe/probe_to_facts.py", "profiles": aap_facts}, indent=1) + "\n"
    for profile_id, profile in aap_profiles.items():
        if profile_id in all_profiles:
            raise SystemExit(f"part1-claims.json: profile {profile_id} is already made by an earlier claims file")
        all_profiles[profile_id] = profile
    outputs.update({PROFILES / f"{profile_id}.json": profile_text(profile) for profile_id, profile in all_profiles.items()})
    if claims is not None:
        # A command changed the claims: the claims file and every file generated from it are written
        # together, after all of them were made, or none is.
        outputs[AAP / "part1-claims.json"] = _json(claims)
        outputs.update(extra)
    stale = [str(path) for path, text in outputs.items() if not path.exists() or path.read_text() != text]
    if check:
        if stale:
            raise SystemExit("generated files differ from the claims; run probe_to_facts.py (it writes them from the claims, "
                             "and refuses a claim not tied to its measured build):\n  " + "\n  ".join(stale))
        # Publication checks add structural and cross-record policy validation to the existing
        # measurements/build tie. Normal generation may still produce drafts for subsequent probes.
        sys.path.insert(0, str(REPO / "tools"))
        from receiver_catalog import CatalogError, validate_catalog
        try:
            validate_catalog(REPO)
        except CatalogError as error:
            raise SystemExit(f"receiver catalog refused: {error}") from error
        print(f"{len(outputs)} generated files agree with the claims and the measurements")
        return
    write_together(outputs)
    print(f"wrote {len(outputs)} files; {len(stale)} changed")


def write_together(outputs):
    """Writes every file of `outputs`: each to a temporary file beside it first, then all renamed into
    place, so that a failure before the renames leaves every file as it was."""
    staged = []
    try:
        for path, text in outputs.items():
            temporary = Path(str(path) + ".writing")
            temporary.write_text(text)
            staged.append((temporary, path))
    except BaseException:
        for temporary, _ in staged:
            temporary.unlink(missing_ok=True)
        raise
    for temporary, path in staged:
        os.replace(temporary, path)
        licence = Path(str(path) + ".license")
        if not licence.exists():
            licence.write_text("SPDX-FileCopyrightText: 2026 Jim Plamondon\nSPDX-License-Identifier: Apache-2.0\n")


if __name__ == "__main__":
    main()
