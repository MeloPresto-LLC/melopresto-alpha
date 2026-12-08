#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Check the AAP (Audio Plugins For Android) claims against the stored measurements.

part1-claims.json states, for each measured AAP build, each fact and the
measurement that shows it: a pitch run ("pitch" for the sound the plug-in loads
by itself, "pitch_preset_N" for a chosen preset), a carrier of the pitch plan,
a note set (plain, offset, pair or held_change) and whether every note of that
set sounded within the tolerance of what was intended. A fact that is not about
pitch may instead cite a readiness case and whether it sounded. A claim also
names its build by the Android package and the plug-in identifier, which must
be those the AAP host library listed in the record. This script compares each
statement with results/part1-summary.json and fails if one does not hold. It
writes nothing: ../probe/probe_to_facts.py makes the receiver profiles from
the same claims and uses `checked` below, so a fact is checked in one place.

Usage: aap_claims.py [claims file] [summary file]
"""
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOLERANCE_CENTS = 1.0


SUMMARY_REFERENCE = "sdk/conformance/realtime-export/android-aap/results/part1-summary.json"


def checked(claims, summary):
    """Every evidence statement of every claim, each with what the record
    holds for it: (profile id, fact, one statement's reading, problem or None).
    A reading names the place in the record, what was observed and whether the
    record bears the statement out. A problem with no fact is about the build."""
    out = []
    for profile in claims["profiles"]:
        app_name, profile_id = profile["measured_app"], profile["profile_id"]
        app = summary["apps"].get(app_name)
        if app is None:
            out.append((profile_id, None, None, f"{profile_id}: no measurement for {app_name}"))
            continue
        if "plugin" in profile:
            listed = app.get("discovery") or {}
            build = (profile["plugin"].get("package"), profile["plugin"].get("plugin_id"))
            if build not in [(listed.get("package"), plugin.get("plugin_id")) for plugin in listed.get("plugins", [])]:
                out.append((profile_id, None, None, f"{profile_id}: the record lists no plug-in {build[1]} in package {build[0]}"))
        for fact in profile["facts"]:
            for evidence in fact["evidence"]:
                if "ready_case" in evidence:
                    case = app.get("ready", {}).get("cases", {}).get(evidence["ready_case"], {})
                    reading = {"reference": f"{SUMMARY_REFERENCE}#apps.{app_name}.ready.cases.{evidence['ready_case']}",
                               "sounds": case.get("sounds"), "shows": evidence["shows"]}
                    problem = None
                    if bool(case.get("sounds")) != evidence["shows"]:
                        problem = (f"{profile_id} {fact['domain']}/{fact['key']} {evidence['ready_case']}: "
                                   f"claims shows={evidence['shows']} but sounds={case.get('sounds')}")
                    out.append((profile_id, fact, reading, problem))
                    continue
                run = evidence.get("run", "pitch")
                where = f"{profile_id} {fact['domain']}/{fact['key']} {run} {evidence['carrier']} {evidence['note_set']}"
                tolerance = evidence.get("tolerance_cents", TOLERANCE_CENTS)
                reading = {"reference": f"{SUMMARY_REFERENCE}#apps.{app_name}.{run}.verdicts.{evidence['carrier']}.{evidence['note_set']}",
                           "tolerance_cents": tolerance, "worst_error_cents": None, "shows": evidence["shows"]}
                verdict = app.get(run, {}).get("verdicts", {}).get(evidence["carrier"])
                if verdict is None or evidence["note_set"] not in verdict:
                    out.append((profile_id, fact, reading, f"{where}: no such measurement"))
                    continue
                worst = reading["worst_error_cents"] = verdict[evidence["note_set"]]
                shows = worst is not None and worst <= tolerance
                problem = None
                if shows != evidence["shows"]:
                    problem = f"{where}: claims shows={evidence['shows']} but the worst error is {worst} cents against {tolerance}"
                out.append((profile_id, fact, reading, problem))
    return out


def failures(claims, summary):
    """Every statement that the measurements do not bear out, as text."""
    return [problem for _, _, _, problem in checked(claims, summary) if problem]


def main():
    claims_file = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "part1-claims.json"
    summary_file = Path(sys.argv[2]) if len(sys.argv) > 2 else HERE / "results" / "part1-summary.json"
    problems = failures(json.loads(claims_file.read_text()), json.loads(summary_file.read_text()))
    for problem in problems:
        print(problem)
    if problems:
        raise SystemExit(1)
    print("every claim holds against", summary_file.name)


if __name__ == "__main__":
    main()
