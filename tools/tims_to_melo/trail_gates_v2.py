#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Corpus-side falsification gates for trail probe v2 (pre-registration steps 3-4).

Deterministic runner for the gates of
`research/tims_to_melopresto/trail-preregistration.md` that need the corpus:

- **Ruling 16a adjudication:** both 4-27 extension styles (analogy, deletion)
  run on the two 4-27-heavy calibration passages, Chopin Op. 56 No. 3
  (34.9 percent 4-27) and Ravel Jeux d'eau mm. 62-72 (46.4 percent 4-27).
  Pre-declared winner rule: lower mean description length per chord across
  the two passages; mean per-chord margin breaks a tie. The winner becomes
  the default style; the loser stays available behind the flag.
- **Gate 1 (scramble rejection):** shuffled orders, member substitutions,
  and frame-shifted copies of the three validated passages, eight seeds
  each, fitted without anchors; their per-chord margins form the scramble
  distribution.
- **Gate 3 (threshold freeze):** the abstain threshold is frozen BEFORE any
  fleet run from the separation between the known-correct per-chord margins
  (Schubert D 911 No. 7 and Chopin Op. 56 No. 3 under v2 scoring, per the
  pre-registration) and the scramble distribution: the midpoint of the gap
  when they separate, an honest STOP when they do not.
- **Gate 6 (perturbation robustness):** context-chord dropout (every eighth
  chord), one-observation boundary shifts at both passage edges, and
  single-member jitter (every sixteenth chord) on the three validated
  pieces; stations away from the perturbation site and the trail-type
  classification must be stable.
- **Gate 7 (token round-trip):** every fitted trail serializes to v0.1
  trail tokens and parses back byte-exactly with its classification inputs.
- **Re-validation:** v2 must still recover the Schubert/Chopin/Liszt trails
  with margins at or above the recorded v1 baselines (0.0 / 0.01 / 0.01).

Run (repo root, venv active):
    python3 -m tools.tims_to_melo.trail_gates_v2 \
        --source-root /path/to/distant_listening_corpus \
        --adjudications research/tims_to_melopresto/adjudications.json \
        --out Temp/trail-probe-v2/gates_results.json
"""

from __future__ import annotations

import argparse
import json
import statistics
from pathlib import Path
from typing import Optional, Sequence

from tools.tims_to_melo.trail_probe import fit_trail, passage_observations
from tools.tims_to_melo.trail_probe_v2 import (
    TrailV2Params,
    TrailV2Result,
    fit_trail_v2,
    scramble_frame_shift,
    scramble_members,
    scramble_shuffle,
)
from tools.tims_to_melo.trail_tokens import (
    TrailTokenError,
    classify_parsed,
    parse_trail,
    render_trail,
)

#: The three validated passages with their recorded v1 baselines
#: (pre-registration, "Baseline evidence already in hand").
VALIDATED = (
    {
        "id": "schubert_n07",
        "title": "Schubert, Winterreise D 911 No. 7 'Auf dem Flusse' (whole song)",
        "subcorpus": "schubert_winterreise",
        "piece": "n07",
        "mm": None,
        "context_rows": 0,
        "anchor_start": (1, "min"),
        "anchor_end": (1, "min"),
        "v1_margin": 0.0,
        "v1_type": "b",
        "v1_net": 0,
    },
    {
        "id": "chopin_op56n3",
        "title": "Chopin, Mazurka Op. 56 No. 3, mm. 170-224",
        "subcorpus": "chopin_mazurkas",
        "piece": "BI153-3op56-3",
        "mm": (170, 224),
        "context_rows": 4,
        "anchor_start": (1, "min"),
        "anchor_end": (1, "maj"),
        "v1_margin": 0.01,
        "v1_type": "b",
        "v1_net": 0,
    },
    {
        "id": "liszt_tarantella",
        "title": "Liszt, Tarantella (Venezia e Napoli), mm. 310-335",
        "subcorpus": "liszt_pelerinage",
        "piece": (
            "162.03_Tarantella_da_Guillaume_Louis_Cottrau."
            "_Presto_e_canzone_napolitana"
        ),
        "mm": (310, 335),
        "context_rows": 4,
        "anchor_start": (-1, "min"),
        "anchor_end": (4, "maj"),
        "v1_margin": 0.01,
        "v1_type": "open",
        "v1_net": 6,
    },
)

#: The second ruling-16a adjudication passage (Chopin is already above).
RAVEL = {
    "id": "ravel_jeux_deau",
    "title": "Ravel, Jeux d'eau, mm. 62-72 (Baur planing streams)",
    "subcorpus": "ravel_piano",
    "piece": "Ravel_-_Jeux_dEau",
    "mm": (62, 72),
    "context_rows": 0,
    "anchor_start": None,
    "anchor_end": None,
}

#: Gate-3 known-correct passages, per the pre-registration.
KNOWN_CORRECT_IDS = ("schubert_n07", "chopin_op56n3")

SCRAMBLE_SEEDS = tuple(range(1, 9))
SCRAMBLERS = (
    ("shuffle", scramble_shuffle),
    ("members", scramble_members),
    ("frame_shift", scramble_frame_shift),
)


def freeze_threshold(known_correct: Sequence[float], scrambles: Sequence[float]) -> dict:
    """Freeze the gate-3 abstain threshold from the two margin distributions.

    Separation means every known-correct margin exceeds every scramble
    margin; the threshold is then the midpoint of the gap. Non-separation is
    the pre-registered honest STOP: no threshold is emitted.
    """
    known_min = min(known_correct)
    scramble_max = max(scrambles)
    separated = known_min > scramble_max
    return {
        "separated": separated,
        "threshold": (known_min + scramble_max) / 2 if separated else None,
        "known_min": known_min,
        "scramble_max": scramble_max,
        "known_values": sorted(known_correct),
        "scramble_count": len(scrambles),
        "scramble_mean": statistics.mean(scrambles),
        "scramble_values": sorted(scrambles),
    }


def _load(entry: dict, source_root: Path, adjudications: Optional[Path]):
    return passage_observations(
        source_root,
        entry["subcorpus"],
        entry["piece"],
        entry["mm"],
        entry["context_rows"],
        adjudications,
    )


def _fit_summary(result: TrailV2Result) -> dict:
    n = len(result.observations)
    return {
        "n": n,
        "description_length": round(result.total_cost, 4),
        "dl_per_chord": round(result.total_cost / n, 5),
        "margin": None if result.margin is None else round(result.margin, 5),
        "margin_per_chord": (
            None if result.margin is None else round(result.margin / n, 6)
        ),
        "type": result.classification["type"],
        "net": result.classification["net_displacement"],
        "pattern_breaks": len(result.pattern_findings),
        "pool": result.pool_count,
        "kinds": {
            kind: sum(1 for s in result.states if s.kind == kind)
            for kind in ("cell", "pair", "segment", "seventh", "pointset")
        },
    }


def _station_delta(v1_states: list, v2_states: list) -> dict:
    """Account for every station-identity change against the v1 fit."""
    same = pointset = seventh = other = 0
    for s1, s2 in zip(v1_states, v2_states):
        if (
            s1.kind == s2.kind
            and tuple(s1.cells) == tuple(s2.cells)
            and tuple(s1.tones) == tuple(s2.tones)
        ):
            same += 1
        elif s2.kind == "pointset":
            pointset += 1  # sanctioned by gate 5 (non-tertian sonority)
        elif s2.kind == "seventh":
            seventh += 1  # sanctioned by ruling 16a (4-27 station)
        else:
            other += 1
    return {
        "same": same,
        "pointset_sanctioned": pointset,
        "seventh_sanctioned": seventh,
        "other_changes": other,
    }


def _jitter(observations: list, index: int) -> list:
    obs = observations[index]
    members = list(obs.members)
    slot = len(members) // 2
    members[slot] += 1
    if len(set(members)) < len(members):
        members[slot] += 1
    jittered = list(observations)
    jittered[index] = type(obs)(
        members=tuple(sorted(set(members))),
        bass=obs.bass,
        root=obs.root,
        label=obs.label,
        localkey=obs.localkey,
    )
    return jittered


def _stability(
    base: TrailV2Result,
    perturbed: TrailV2Result,
    site: int,
    dropped: bool,
) -> dict:
    """Compare stations away from the perturbation site (aligned by row)."""
    stable = total = 0
    for j, state in enumerate(base.states):
        if abs(j - site) <= 2:
            continue
        j_pert = j - 1 if (dropped and j > site) else j
        if j_pert >= len(perturbed.states):
            continue
        total += 1
        other = perturbed.states[j_pert]
        if (
            state.kind == other.kind
            and tuple(state.cells) == tuple(other.cells)
            and tuple(state.tones) == tuple(other.tones)
        ):
            stable += 1
    return {
        "site": site,
        "stations_compared": total,
        "stations_stable": stable,
        "stability": round(stable / total, 4) if total else None,
        "type_stable": base.classification["type"]
        == perturbed.classification["type"],
        "net_stable": base.classification["net_displacement"]
        == perturbed.classification["net_displacement"],
    }


def run_gates(
    source_root: Path, adjudications: Optional[Path], out_path: Path
) -> dict:
    results: dict = {"schema_version": "melo-trail-gates/v2"}

    # ------------------------------------------------------------------
    # Ruling 16a: adjudicate the 4-27 style on the two 4-27-heavy passages.
    # ------------------------------------------------------------------
    chopin = next(e for e in VALIDATED if e["id"] == "chopin_op56n3")
    adjudication: dict = {"passages": {}, "winner_rule": (
        "lower mean description length per chord across the two passages; "
        "higher mean per-chord margin breaks a tie"
    )}
    style_dl: dict = {"analogy": [], "deletion": []}
    style_margin: dict = {"analogy": [], "deletion": []}
    for entry in (chopin, RAVEL):
        observations, _ = _load(entry, source_root, adjudications)
        per_style = {}
        for style in ("analogy", "deletion"):
            result = fit_trail_v2(
                observations,
                anchor_start=entry["anchor_start"],
                anchor_end=entry["anchor_end"],
                params=TrailV2Params(seventh_style=style),
            )
            summary = _fit_summary(result)
            per_style[style] = summary
            style_dl[style].append(summary["dl_per_chord"])
            style_margin[style].append(summary["margin_per_chord"] or 0.0)
        adjudication["passages"][entry["id"]] = per_style
    mean_dl = {s: statistics.mean(v) for s, v in style_dl.items()}
    mean_margin = {s: statistics.mean(v) for s, v in style_margin.items()}
    if mean_dl["analogy"] != mean_dl["deletion"]:
        winner = min(mean_dl, key=mean_dl.get)
    else:
        winner = max(mean_margin, key=mean_margin.get)
    adjudication["mean_dl_per_chord"] = mean_dl
    adjudication["mean_margin_per_chord"] = mean_margin
    adjudication["winner"] = winner
    results["ruling_16a_adjudication"] = adjudication
    params = TrailV2Params(seventh_style=winner)

    # ------------------------------------------------------------------
    # Re-validation of the three pieces under the adjudicated style.
    # ------------------------------------------------------------------
    revalidation: dict = {}
    fits: dict = {}
    for entry in VALIDATED:
        observations, _ = _load(entry, source_root, adjudications)
        v1_result = fit_trail(
            observations,
            anchor_start=entry["anchor_start"],
            anchor_end=entry["anchor_end"],
        )
        result = fit_trail_v2(
            observations,
            anchor_start=entry["anchor_start"],
            anchor_end=entry["anchor_end"],
            params=params,
        )
        fits[entry["id"]] = (observations, result, entry)
        summary = _fit_summary(result)
        summary["v1_margin_baseline"] = entry["v1_margin"]
        summary["margin_beats_v1_baseline"] = (
            summary["margin"] is not None and summary["margin"] >= entry["v1_margin"]
        )
        summary["type_matches_v1"] = summary["type"] == entry["v1_type"]
        summary["net_matches_v1"] = summary["net"] == entry["v1_net"]
        summary["station_delta_vs_v1"] = _station_delta(
            v1_result.states, result.states
        )
        revalidation[entry["id"]] = summary
    results["revalidation"] = revalidation

    # ------------------------------------------------------------------
    # Gate 1: scramble margins (fitted without anchors, same style).
    # ------------------------------------------------------------------
    scramble_rows = []
    for entry in VALIDATED:
        observations = fits[entry["id"]][0]
        for kind, scrambler in SCRAMBLERS:
            for seed in SCRAMBLE_SEEDS:
                scrambled = scrambler(observations, seed=seed)
                result = fit_trail_v2(scrambled, params=params)
                summary = _fit_summary(result)
                scramble_rows.append(
                    {
                        "passage": entry["id"],
                        "kind": kind,
                        "seed": seed,
                        "margin": summary["margin"],
                        "margin_per_chord": summary["margin_per_chord"],
                        "dl_per_chord": summary["dl_per_chord"],
                    }
                )
    results["gate1_scrambles"] = scramble_rows

    # ------------------------------------------------------------------
    # Gate 3: freeze the abstain threshold (per-chord margins).
    # ------------------------------------------------------------------
    known = [
        revalidation[pid]["margin_per_chord"] for pid in KNOWN_CORRECT_IDS
    ]
    scramble_margins = [
        row["margin_per_chord"]
        for row in scramble_rows
        if row["margin_per_chord"] is not None
    ]
    frozen = freeze_threshold(known, scramble_margins)
    frozen["unit"] = "margin per chord (runner-up description length minus best, divided by chord count)"
    frozen["known_correct_passages"] = list(KNOWN_CORRECT_IDS)
    results["gate3_threshold"] = frozen

    # ------------------------------------------------------------------
    # Gate 1 verdict against the frozen threshold.
    # ------------------------------------------------------------------
    if frozen["separated"]:
        below = [
            row
            for row in scramble_rows
            if row["margin_per_chord"] is not None
            and row["margin_per_chord"] < frozen["threshold"]
        ]
        results["gate1_verdict"] = {
            "scrambles_total": len(scramble_rows),
            "scrambles_below_threshold": len(below),
            "pass": len(below) == len(scramble_rows),
        }
    else:
        results["gate1_verdict"] = {
            "scrambles_total": len(scramble_rows),
            "pass": False,
            "note": "no threshold frozen: distributions did not separate",
        }

    # ------------------------------------------------------------------
    # Gate 6: perturbation robustness.
    # ------------------------------------------------------------------
    perturbation: dict = {}
    for entry in VALIDATED:
        observations, base, _ = fits[entry["id"]]
        runs = []
        count = len(observations)
        for site in range(0, count, 8):
            dropped = observations[:site] + observations[site + 1 :]
            perturbed = fit_trail_v2(
                dropped,
                anchor_start=entry["anchor_start"],
                anchor_end=entry["anchor_end"],
                params=params,
            )
            runs.append({"kind": "dropout", **_stability(base, perturbed, site, True)})
        for kind, edge_obs, site in (
            ("boundary_start", observations[1:], 0),
            ("boundary_end", observations[:-1], count - 1),
        ):
            perturbed = fit_trail_v2(
                edge_obs,
                anchor_start=entry["anchor_start"],
                anchor_end=entry["anchor_end"],
                params=params,
            )
            runs.append(
                {"kind": kind, **_stability(base, perturbed, site, kind == "boundary_start" and site == 0)}
            )
        for site in range(4, count, 16):
            perturbed = fit_trail_v2(
                _jitter(observations, site),
                anchor_start=entry["anchor_start"],
                anchor_end=entry["anchor_end"],
                params=params,
            )
            runs.append({"kind": "jitter", **_stability(base, perturbed, site, False)})
        stabilities = [r["stability"] for r in runs if r["stability"] is not None]
        perturbation[entry["id"]] = {
            "runs": runs,
            "mean_stability": round(statistics.mean(stabilities), 4),
            "min_stability": min(stabilities),
            "type_stable_all": all(r["type_stable"] for r in runs),
            "pass": all(r["type_stable"] for r in runs)
            and statistics.mean(stabilities) >= 0.9,
        }
    results["gate6_perturbation"] = perturbation

    # ------------------------------------------------------------------
    # Gate 7: token round-trip on the three fitted trails.
    # ------------------------------------------------------------------
    roundtrip: dict = {}
    for entry in VALIDATED:
        observations, result, _ = fits[entry["id"]]
        try:
            text = render_trail(result)
            parsed = parse_trail(text)
            rendered_again = render_trail(parsed)
            reparsed = parse_trail(rendered_again)
            summary = classify_parsed(
                parsed,
                anchor_start=entry["anchor_start"],
                anchor_end=entry["anchor_end"],
            )
            roundtrip[entry["id"]] = {
                "byte_exact": rendered_again == text,
                "stations": len(parsed.stations),
                "reparse_identical": [
                    (s.kind, s.tones, s.flip) for s in parsed.stations
                ]
                == [(s.kind, s.tones, s.flip) for s in reparsed.stations],
                "net_preserved": summary["net_displacement"]
                == result.classification["net_displacement"],
                "type_preserved": summary["type"] == result.classification["type"],
                "checksum": summary["checksum"],
                "pass": rendered_again == text
                and summary["net_displacement"]
                == result.classification["net_displacement"]
                and summary["type"] == result.classification["type"],
                "trail_tokens": text,
            }
        except TrailTokenError as error:
            roundtrip[entry["id"]] = {"pass": False, "error": str(error)}
    results["gate7_roundtrip"] = roundtrip

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(
        json.dumps(results, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    return results


def main(argv: Optional[list] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--adjudications", type=Path, default=None)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args(argv)
    results = run_gates(args.source_root, args.adjudications, args.out)
    frozen = results["gate3_threshold"]
    print(f"wrote {args.out}")
    print(
        f"16a winner={results['ruling_16a_adjudication']['winner']} "
        f"gate3 separated={frozen['separated']} threshold={frozen['threshold']} "
        f"gate1 pass={results['gate1_verdict']['pass']}"
    )
    for pid, summary in results["revalidation"].items():
        print(
            f"  {pid}: margin={summary['margin']} (v1 {summary['v1_margin_baseline']}) "
            f"type={summary['type']} net={summary['net']:+d} "
            f"beats_v1={summary['margin_beats_v1_baseline']}"
        )
    for pid, gate in results["gate6_perturbation"].items():
        print(
            f"  gate6 {pid}: mean_stability={gate['mean_stability']} "
            f"type_stable={gate['type_stable_all']} pass={gate['pass']}"
        )
    for pid, gate in results["gate7_roundtrip"].items():
        print(f"  gate7 {pid}: pass={gate['pass']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
