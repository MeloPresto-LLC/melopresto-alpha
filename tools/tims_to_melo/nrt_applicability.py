#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Per-window NRT-applicability scoring (owner rulings 14a/15a, 2026-08-06).

NRT (neo-Riemannian theory) treats the P/L/R edge-flips between triads as
first-class analytical objects. This module wires the derived heuristic of
the literature study (Temp/literature/nrt/applicability-heuristic.md,
section 5) to the corpus data: per 10-chord window (50 percent overlap; the
window size is the calibration study's max observed pattern unit 8 plus 2
context chords), it emits (score, firing indicators, seam locations).

The triadic-surface gate sits at the empirical minima of the amenable set
(strict 0.143, lenient 0.333, from
research/tims_to_melopresto/reports/nrt-applicability-calibration.md) and acts as
a NON-TRIADIC-SURFACE SCREEN ONLY: the calibration study showed diatonic
controls pass it easily, so a passing gate asserts nothing about
amenability — that is the indicators' job, and rejection of "NRT adds
nothing here" passages belongs to the trail probe's abstain machinery.

Documented approximations (the heuristic asks for features our data only
partly carries):

- The "prevailing diatonic set" is the best-covering diatonic pitch-class
  collection of the window, not a key-annotation-derived set; the DCML
  localkey annotation is used only to measure tonicization churn.
- Voice-leading distances and equal-octave-division runs are computed in
  12-TET pitch classes (the literature defines them there); everything else
  stays on the spelled stack of fifths.
- Indicator 7's "no authentic cadence" clause is folded into the dominant
  syntax detector of indicator 8 rather than measured separately.
- Indicator 6's "different hexatonic systems" condition is approximated as
  "the stack's nearest flanking triads have different pitch-class roots".
"""

from __future__ import annotations

import argparse
import json
from dataclasses import dataclass, field
from itertools import permutations
from pathlib import Path
from typing import Optional, Sequence

from tools.tims_to_melo.symmetric_evidence import (
    contiguous_stack_base,
    symmetric_family,
)
from tools.tims_to_melo.trail_probe import Observation, passage_observations

#: Section-5 weights, verbatim from the derived heuristic.
INDICATOR_WEIGHTS = {
    "chromatic_parsimony": 3,
    "chromatic_third": 3,
    "equal_division_run": 3,
    "equal_division_cycle": 6,
    "pole_or_slide": 2,
    "enharmonic_seam": 2,
    "symmetric_pivot": 1,
    "centricity_suspension": 2,
    "dominant_absence": 2,
}

#: Each firing contra-indicator subtracts this much; two together veto.
CONTRA_WEIGHT = 2

#: Maximum attainable weighted sum: indicators 1-8 with the equal-division
#: pair collapsed to its cycle maximum (6) and the pole/slide cap (4).
MAX_SCORE = 3 + 3 + 6 + 4 + 2 + 1 + 2 + 2


@dataclass(frozen=True)
class ApplicabilityParams:
    window_size: int = 10
    overlap: float = 0.5
    # The frozen empirical minima of the amenable set (screen only).
    gate_strict_min: float = 0.143
    gate_lenient_min: float = 0.333
    parsimony_fire_rate: float = 0.2
    chromatic_third_fire_rate: float = 0.2
    pole_cap: int = 4
    coverage_min: float = 0.70
    churn_max_per_chord: float = 0.25
    dominant_share_max: float = 0.10
    c1_fifth_share_min: float = 0.20
    c2_non_triadic_share: float = 0.50
    c3_coverage_min: float = 0.95


@dataclass
class WindowScore:
    span: tuple
    gate_strict: float
    gate_lenient: float
    screened_out: bool
    score: Optional[float]
    indicators: dict = field(default_factory=dict)
    contras: dict = field(default_factory=dict)
    vetoed: bool = False
    pan_triadic_flag: bool = False
    seam_events: list = field(default_factory=list)
    notes: str = ""


@dataclass
class PassageReport:
    windows: list
    seams: list


def window_spans(count: int, size: int = 10, overlap: float = 0.5) -> list:
    """Sliding spans of `size` chords at `overlap`, tail-aligned to the end."""
    if count <= size:
        return [(0, count)]
    step = max(1, int(round(size * (1 - overlap))))
    spans = [(start, start + size) for start in range(0, count - size + 1, step)]
    if spans[-1][1] < count:
        spans.append((count - size, count))
    return spans


# --------------------------------------------------------------------------
# Surface features
# --------------------------------------------------------------------------


def _pc(ngen: int) -> int:
    """The 12-TET pitch class of a stack-of-fifths position (literature metric)."""
    return (7 * ngen) % 12


def _triad_of(members: frozenset) -> Optional[tuple]:
    """(root, quality) when the member set IS a complete triad, else None."""
    if len(members) != 3:
        return None
    low = min(members)
    shape = tuple(sorted(m - low for m in members))
    if shape == (0, 1, 4):
        return (low, "maj")
    if shape == (0, 3, 4):
        return (low + 3, "min")
    return None


def _contains_complete_triad(members: set) -> bool:
    return any(
        {r, r + 1, r + 4} <= members or {r, r - 3, r + 1} <= members
        for r in members
    )


def is_hexatonic_pole(cell_a: tuple, cell_b: tuple) -> bool:
    """H: maj r against min r-4 (zero common tones, all voices by one step)."""
    for major, minor in ((cell_a, cell_b), (cell_b, cell_a)):
        if major[1] == "maj" and minor[1] == "min" and minor[0] == major[0] - 4:
            return True
    return False


def is_slide(cell_a: tuple, cell_b: tuple) -> bool:
    """SLIDE: maj r against min r+7 (the shared third, both frames shifted)."""
    for major, minor in ((cell_a, cell_b), (cell_b, cell_a)):
        if major[1] == "maj" and minor[1] == "min" and minor[0] == major[0] + 7:
            return True
    return False


def voice_leading_distance_12tet(tones_a, tones_b) -> int:
    """Minimal total 12-TET steps over a bijective voice matching."""
    pcs_a = [_pc(t) for t in sorted(tones_a)]
    pcs_b = [_pc(t) for t in sorted(tones_b)]
    if len(pcs_a) != len(pcs_b):
        raise ValueError("voice-leading distance needs equal-size sets")

    def step(a: int, b: int) -> int:
        diff = abs(a - b) % 12
        return min(diff, 12 - diff)

    return min(
        sum(step(a, b) for a, b in zip(pcs_a, order))
        for order in permutations(pcs_b)
    )


def _diatonic_sets() -> list:
    """The twelve diatonic pitch-class collections (7 consecutive fifths)."""
    return [frozenset(_pc(base + i) for i in range(7)) for base in range(12)]


_DIATONIC_SETS = _diatonic_sets()


def _prevailing_coverage(observations: Sequence[Observation]) -> tuple:
    """(best diatonic collection, covered fraction of all sounded pcs)."""
    pcs = [_pc(t) for obs in observations for t in obs.members]
    if not pcs:
        return _DIATONIC_SETS[0], 0.0
    best_set = max(
        _DIATONIC_SETS, key=lambda ds: sum(1 for p in pcs if p in ds)
    )
    coverage = sum(1 for p in pcs if p in best_set) / len(pcs)
    return best_set, coverage


def _row_root(obs: Observation) -> Optional[int]:
    if obs.root is not None:
        return obs.root
    triad = _triad_of(frozenset(obs.members))
    return triad[0] if triad else None


# --------------------------------------------------------------------------
# Window scoring
# --------------------------------------------------------------------------


def score_window(
    observations: Sequence[Observation],
    params: ApplicabilityParams,
    span: Optional[tuple] = None,
) -> WindowScore:
    span = span or (0, len(observations))
    members = [frozenset(obs.members) for obs in observations]
    n = len(observations)
    strict_hits = sum(1 for m in members if _triad_of(m) is not None)
    lenient_hits = sum(
        1 for m in members if len(m) <= 4 and _contains_complete_triad(set(m))
    )
    gate_strict = strict_hits / n if n else 0.0
    gate_lenient = lenient_hits / n if n else 0.0
    # Inclusive at the frozen 3-decimal minima, so the empirical minimum
    # passages themselves (Ravel 4/28, Grieg 2/6) are admitted.
    screened_out = (
        round(gate_strict, 3) < params.gate_strict_min
        or round(gate_lenient, 3) < params.gate_lenient_min
    )
    window = WindowScore(
        span=span,
        gate_strict=gate_strict,
        gate_lenient=gate_lenient,
        screened_out=screened_out,
        score=None,
    )
    if screened_out:
        window.notes = (
            "non_triadic_surface: below the frozen amenable-set minima "
            f"(strict {params.gate_strict_min}, lenient {params.gate_lenient_min}); "
            "screen only - no NRT verdict is asserted"
        )
        return window

    prevailing, coverage = _prevailing_coverage(observations)
    triads = [_triad_of(m) for m in members]

    def diatonic(index: int) -> bool:
        return all(_pc(t) in prevailing for t in members[index])

    adjacent_triads = [
        (i, triads[i], triads[i + 1])
        for i in range(n - 1)
        if triads[i] is not None and triads[i + 1] is not None
    ]
    pairs_total = max(1, n - 1)

    indicators: dict = {}

    # 1. Chromatic-parsimony rate.
    parsimony_hits = [
        i
        for i, a, b in adjacent_triads
        if a != b
        and {_pc(t) for t in members[i]} != {_pc(t) for t in members[i + 1]}
        and voice_leading_distance_12tet(members[i], members[i + 1]) <= 2
        and not (diatonic(i) and diatonic(i + 1))
    ]
    rate1 = len(parsimony_hits) / pairs_total
    indicators["chromatic_parsimony"] = {
        "fired": rate1 >= params.parsimony_fire_rate,
        "value": round(rate1, 4),
        "weight": INDICATOR_WEIGHTS["chromatic_parsimony"],
    }

    # 2. Chromatic-third root-motion share.
    third_hits = [
        i
        for i, a, b in adjacent_triads
        if abs(b[0] - a[0]) in (3, 4, 8, 9) and not diatonic(i + 1)
    ]
    rate2 = len(third_hits) / pairs_total
    indicators["chromatic_third"] = {
        "fired": rate2 >= params.chromatic_third_fire_rate,
        "value": round(rate2, 4),
        "weight": INDICATOR_WEIGHTS["chromatic_third"],
    }

    # 3. Equal division of the octave: constant-third pc-root runs and cycles.
    pc_roots: list = []
    for triad in triads:
        if triad is None:
            continue
        pc_root = _pc(triad[0])
        if not pc_roots or pc_roots[-1] != pc_root:
            pc_roots.append(pc_root)
    best_run = 0
    cycle_found = False
    index = 0
    while index < len(pc_roots) - 1:
        step0 = (pc_roots[index + 1] - pc_roots[index]) % 12
        if step0 not in (3, 4, 8, 9):
            index += 1
            continue
        stop = index + 1
        while (
            stop < len(pc_roots) - 1
            and (pc_roots[stop + 1] - pc_roots[stop]) % 12 == step0
        ):
            stop += 1
        run_len = stop - index + 1
        best_run = max(best_run, run_len)
        if run_len >= 4 and pc_roots[index] in pc_roots[index + 3 : stop + 1]:
            cycle_found = True
        index = stop
    run_fired = best_run >= 3
    indicators["equal_division_run"] = {
        "fired": run_fired,
        "value": best_run,
        "weight": INDICATOR_WEIGHTS["equal_division_run"],
    }
    indicators["equal_division_cycle"] = {
        "fired": cycle_found,
        "value": cycle_found,
        "weight": INDICATOR_WEIGHTS["equal_division_cycle"],
    }

    # 4. Hexatonic poles and SLIDEs.
    pole_events = [
        i
        for i, a, b in adjacent_triads
        if is_hexatonic_pole((a[0], a[1]), (b[0], b[1]))
        or is_slide((a[0], a[1]), (b[0], b[1]))
    ]
    pole_value = min(2 * len(pole_events), params.pole_cap)
    indicators["pole_or_slide"] = {
        "fired": bool(pole_events),
        "value": pole_value,
        "weight": INDICATOR_WEIGHTS["pole_or_slide"],
    }

    # 5. Enharmonic seam: the "same" triad at a different lattice address.
    seam_events = []
    triad_list = [(i, t) for i, t in enumerate(triads) if t is not None]
    for a_pos in range(len(triad_list)):
        for b_pos in range(a_pos + 1, len(triad_list)):
            i, a = triad_list[a_pos]
            j, b = triad_list[b_pos]
            if members[i] != members[j] and {_pc(t) for t in members[i]} == {
                _pc(t) for t in members[j]
            }:
                seam_events.append({"indices": [i, j], "shift_fifths": b[0] - a[0]})
    # Owner ruling 4a of 2026-08-11: the crossing machinery's exact test joins
    # the indicator — adjacent sonorities holding pitch classes whose spelled
    # tones are respelled by a uniform twelve fifths.
    for i in range(len(members) - 1):
        pcs_a = {_pc(t): t for t in members[i]}
        pcs_b = {_pc(t): t for t in members[i + 1]}
        held = set(pcs_a) & set(pcs_b)
        if len(held) < 2:
            continue
        shifts = {pcs_b[pc] - pcs_a[pc] for pc in held}
        if len(shifts) == 1:
            shift = shifts.pop()
            if shift and shift % 12 == 0:
                seam_events.append(
                    {"indices": [i, i + 1], "kind": "adjacent_fold",
                     "shift_fifths": shift}
                )
    indicators["enharmonic_seam"] = {
        "fired": bool(seam_events),
        "value": len(seam_events),
        "weight": INDICATOR_WEIGHTS["enharmonic_seam"],
    }

    # 6. Symmetric pivots between remote triads.
    pivot_hits = []
    for i, m in enumerate(members):
        family = symmetric_family(sorted(m))
        if family is None or contiguous_stack_base(sorted(m), family) is None:
            continue
        before = next(
            (triads[j] for j in range(i - 1, -1, -1) if triads[j] is not None), None
        )
        after = next(
            (triads[j] for j in range(i + 1, n) if triads[j] is not None), None
        )
        if before and after and _pc(before[0]) != _pc(after[0]):
            pivot_hits.append(i)
    indicators["symmetric_pivot"] = {
        "fired": bool(pivot_hits),
        "value": len(pivot_hits),
        "weight": INDICATOR_WEIGHTS["symmetric_pivot"],
    }

    # 7. Centricity suspension / tonicization churn.
    localkeys = [obs.localkey for obs in observations if obs.localkey]
    churn = 0.0
    if len(localkeys) == n and n > 1:
        changes = sum(1 for a, b in zip(localkeys, localkeys[1:]) if a != b)
        churn = changes / (n - 1)
    centricity_fired = coverage < params.coverage_min or churn > params.churn_max_per_chord
    indicators["centricity_suspension"] = {
        "fired": centricity_fired,
        "value": {"coverage": round(coverage, 4), "churn": round(churn, 4)},
        "weight": INDICATOR_WEIGHTS["centricity_suspension"],
    }

    # 8. Dominant absence (Capuzzo's criterion).
    dominant_pairs = []
    for i in range(n - 1):
        root_a = _row_root(observations[i])
        root_b = _row_root(observations[i + 1])
        if root_a is None or root_b is None or triads[i + 1] is None:
            continue
        if root_b - root_a == -1 and (root_b + 5) in members[i]:
            dominant_pairs.append(i)
    dominant_share = len(dominant_pairs) / pairs_total
    indicators["dominant_absence"] = {
        "fired": dominant_share < params.dominant_share_max,
        "value": round(dominant_share, 4),
        "weight": INDICATOR_WEIGHTS["dominant_absence"],
    }

    # Contra-indicators.
    contras: dict = {}
    fifth_pairs = [
        i
        for i in range(n - 1)
        if _row_root(observations[i]) is not None
        and _row_root(observations[i + 1]) is not None
        and _row_root(observations[i + 1]) - _row_root(observations[i]) == -1
    ]
    fifth_share = len(fifth_pairs) / pairs_total
    contras["functional_cadence"] = {
        "fired": fifth_share >= params.c1_fifth_share_min and bool(dominant_pairs),
        "value": round(fifth_share, 4),
    }
    non_triadic_share = 1.0 - gate_lenient
    contras["non_triadic_surface"] = {
        "fired": non_triadic_share > params.c2_non_triadic_share,
        "value": round(non_triadic_share, 4),
    }
    all_pairs_diatonic = all(
        diatonic(i) and diatonic(i + 1) for i, _, _ in adjacent_triads
    ) if adjacent_triads else False
    contras["monotonal_diatonic"] = {
        "fired": coverage >= params.c3_coverage_min and all_pairs_diatonic,
        "value": round(coverage, 4),
    }

    # Weighted sum, contra subtraction, veto, normalized score.
    contributions = 0
    for name, indicator in indicators.items():
        if not indicator["fired"]:
            continue
        if name == "equal_division_run" and cycle_found:
            continue  # the cycle's 6 subsumes the run's 3
        if name == "pole_or_slide":
            contributions += indicators["pole_or_slide"]["value"]
            continue
        contributions += indicator["weight"]
    fired_contras = sum(1 for contra in contras.values() if contra["fired"])
    raw = contributions - CONTRA_WEIGHT * fired_contras
    window.indicators = indicators
    window.contras = contras
    window.vetoed = fired_contras >= 2
    window.score = max(0.0, raw) / MAX_SCORE
    window.seam_events = seam_events
    window.pan_triadic_flag = bool(
        (rate1 + rate2) >= 0.30
        or run_fired
        or (indicators["pole_or_slide"]["fired"] and centricity_fired)
    ) and not window.vetoed
    return window


def score_passage(
    observations: Sequence[Observation], params: Optional[ApplicabilityParams] = None
) -> PassageReport:
    """Score every window and report the seams where the flag flips."""
    params = params or ApplicabilityParams()
    spans = window_spans(len(observations), params.window_size, params.overlap)
    windows = [
        score_window(observations[a:b], params, span=(a, b)) for a, b in spans
    ]
    seams = []
    for earlier, later in zip(windows, windows[1:]):
        if earlier.screened_out or later.screened_out:
            continue
        if earlier.pan_triadic_flag != later.pan_triadic_flag:
            seams.append((later.span[0] + earlier.span[1]) // 2)
    return PassageReport(windows=windows, seams=sorted(set(seams)))


# --------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------


def _window_payload(window: WindowScore) -> dict:
    return {
        "span": list(window.span),
        "gate_strict": round(window.gate_strict, 4),
        "gate_lenient": round(window.gate_lenient, 4),
        "screened_out": window.screened_out,
        "score": None if window.score is None else round(window.score, 4),
        "vetoed": window.vetoed,
        "pan_triadic_flag": window.pan_triadic_flag,
        "firing_indicators": [
            name for name, ind in window.indicators.items() if ind["fired"]
        ],
        "indicators": window.indicators,
        "contras": window.contras,
        "seam_events": window.seam_events,
        "notes": window.notes,
    }


def main(argv: Optional[list] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--subcorpus", required=True)
    parser.add_argument("--piece", required=True)
    parser.add_argument("--mm", nargs=2, type=int, default=None, metavar=("LO", "HI"))
    parser.add_argument("--context-rows", type=int, default=0)
    parser.add_argument("--adjudications", type=Path, default=None)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args(argv)
    observations, meta = passage_observations(
        args.source_root,
        args.subcorpus,
        args.piece,
        tuple(args.mm) if args.mm else None,
        args.context_rows,
        args.adjudications,
    )
    report = score_passage(observations)
    payload = {
        "schema_version": "melo-nrt-applicability/v1",
        "frame": meta,
        "windows": [_window_payload(w) for w in report.windows],
        "seams": report.seams,
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(
        json.dumps(payload, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    print(f"wrote {args.out}")
    scored = [w for w in report.windows if w.score is not None]
    if scored:
        print(
            f"windows={len(report.windows)} scored={len(scored)} "
            f"max_score={max(w.score for w in scored):.3f} seams={report.seams}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
