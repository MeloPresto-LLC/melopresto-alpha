#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Trail probe v2: pattern-aware description-length scoring.

v2 redefines trail cost as description length (MDL, the minimum-description-
length principle: the best reading of a passage is the one that compresses it
most), per gate 2 of `research/tims_to_melopresto/trail-preregistration.md`:

- **Repeated units compress.** Every move between stations is a move token;
  a token's price is its base cost (a per-move description charge plus the v1
  transition and momentum costs) scaled by an adaptive novelty factor that
  shrinks as the token recurs, fastest when it recurs in the same context
  (the same preceding token). A sequence-repeat therefore costs its first
  statement plus cheap repeat references; a pattern-breaking move costs its
  full surprise.
- **Ties dissolve decisively.** The decoder collects a pool of candidate
  trails (a generalized k-best second-order Viterbi) and rescores every
  candidate by full description length, so a reading consistent with the
  passage's established repeating unit beats a locally-close pattern-breaking
  rival by the whole compression difference, not by a hair.
- **Ambiguity is a trail-level judgment.** The result reports one best trail,
  one genuinely different alternative trail with its margin, and (when an
  abstain threshold is set) a single trail-level ambiguity verdict. There is
  no per-station dithering.
- **The engraved-surprise guard (gate 4).** Owner wording: "never overwrite
  an engraved surprise." The pattern prior only redistributes move costs; it
  never touches emission evidence, and states whose emission cost exceeds the
  observation's best by more than `guard_gap` are structurally inadmissible —
  so an arbitrarily strong pattern prior cannot resurrect a smoothing reading
  the staff contradicts. A surviving pattern break is flagged as a finding.
- **Point-set stations (gate 5).** A sonority that is neither a cell, an
  edge-pair, an m3/M3 stack, nor (under the 4-27 variant) a seventh station
  becomes a located point-set station scored against its OWN member set:
  zero mismatch against its own tones, a flat structural description charge,
  distance-free entry and exit, and operator-silent tokens. It is never
  force-fitted to a triangle.
- **The 4-27 variant (owner ruling 16a).** Dominant and half-diminished
  sevenths (Forte set-class 4-27) gain first-class handling in BOTH published
  extension styles behind `seventh_style`: "analogy" fits them as seventh
  stations moved by the Childs transformation family (Adrian Childs, "Moving
  beyond Neo-Riemannian Triads," Journal of Music Theory 42/2, 1998: single
  moves hold two common tones and are edge-priced); "deletion" fits them as
  their embedded triad cell with the deleted tone licensed (the dominant
  seventh deletes its seventh to a major cell; the half-diminished seventh
  deletes its root to a minor cell). The corpus adjudicates the default.
"""

from __future__ import annotations

import argparse
import json
import random
from collections import deque
from dataclasses import dataclass, field
from functools import lru_cache
from pathlib import Path
from typing import Optional, Sequence

from tools.chord_normalizer import tables
from tools.tims_to_melo.symmetric_evidence import (
    contiguous_stack_base,
    symmetric_family,
)
from tools.tims_to_melo.trail_probe import (
    Cell,
    Observation,
    cell_label,
    cell_distance,
    cell_tones,
    _cell_neighbors,
    _segment_flanks,
    passage_observations,
)

WINDOW_LO = tables.NGEN_MIN
WINDOW_HI = tables.NGEN_MAX

#: Fifths-shape of the dominant seventh, normalized from its lowest tone.
DOM7_SHAPE = (0, 2, 3, 6)
#: Fifths-shape of the half-diminished seventh, normalized from its lowest tone.
HALF_DIM7_SHAPE = (0, 3, 4, 6)
#: Fifths-shapes of the three edge-pair unions (R, L, and P related cells).
PAIR_SHAPES = {(0, 1, 3, 4), (0, 1, 4, 5), (0, 3, 4, 7)}

#: Longest repetition period the pattern model predicts from.
PATTERN_PERIOD_MAX = 8


def dom7_members(root: int) -> tuple[int, ...]:
    """The dominant seventh on `root` in stack-of-fifths members."""
    return tuple(sorted((root - 2, root, root + 1, root + 4)))


def half_dim7_members(root: int) -> tuple[int, ...]:
    """The half-diminished seventh on `root` in stack-of-fifths members."""
    return tuple(sorted((root - 6, root - 3, root - 2, root)))


@dataclass(frozen=True)
class TrailV2Params:
    """v2 decode and description-length weights.

    The v1 scales (emission in [0, 1], transitions well below it) carry over;
    the v2 additions price the pattern layer and the new station kinds.
    """

    edge_eps: float = 0.05
    tau: float = 0.06
    seg_eps: float = 0.05
    momentum: float = 0.005
    momentum_cap: int = 12
    anchor_weight: float = 0.06
    max_states: int = 12
    # v2: the engraved-surprise guard — states with emission worse than the
    # observation's best by more than this are structurally inadmissible.
    guard_gap: float = 0.25
    # v2: point-set stations — flat structural description charge and flat
    # distance-free entry/exit price.
    pointset_cost: float = 0.25
    pointset_eps: float = 0.05
    # v2: description length of a move — per-move description charge (paid by
    # every move token, including "stay") and the adaptive novelty floor.
    bit_cost: float = 0.03
    novelty_floor: float = 0.1
    # v2: candidate pool for trail-level rescoring.
    kbest_per_key: int = 3
    pool_size: int = 48
    # v2: the 4-27 seventh-chord extension style ("analogy" or "deletion").
    seventh_style: str = "analogy"
    # v2: trail-level abstain threshold (frozen by pre-registration gate 3;
    # None until the calibration study freezes it).
    abstain_threshold: Optional[float] = None
    # Longest flip word a move token spells before it becomes a plain jump.
    word_max: int = 3


@dataclass(frozen=True)
class StateV2:
    """One trail station: cell, edge-pair, edge-segment, seventh, point-set."""

    kind: str  # "cell" | "pair" | "segment" | "seventh" | "pointset"
    cells: tuple  # located cells; embedded cell(s) for sevenths; () for point-sets
    tones: tuple
    rep: int
    label: str
    operator_silent: bool = False
    seventh: Optional[str] = None  # "dom" | "hdim" for seventh stations


@dataclass
class TrailV2Result:
    states: list
    total_cost: float
    runner_up_cost: Optional[float]
    margin: Optional[float]
    ambiguous: Optional[bool]
    alternative: Optional[dict]
    classification: dict
    pattern_findings: list
    observations: list = field(default_factory=list)
    emission_costs: list = field(default_factory=list)
    move_tokens: list = field(default_factory=list)
    move_costs: list = field(default_factory=list)
    pool_count: int = 0


def _syllable(ngen: int) -> str:
    if tables.in_extended_scope(ngen):
        return tables.extended_class_name(ngen)
    return f"({ngen:+d})"


# --------------------------------------------------------------------------
# State enumeration: the admission ladder plus the guard
# --------------------------------------------------------------------------


def _normalized_shape(members: frozenset) -> tuple[int, ...]:
    low = min(members)
    return tuple(sorted(m - low for m in members))


def _contains_complete_triad(members: set) -> bool:
    return any(
        {r, r + 1, r + 4} <= members or {r, r - 3, r + 1} <= members
        for r in members
    )


def _is_subset_of_a_cell(members: set) -> bool:
    if len(members) > 3:
        return False
    for tone in members:
        for root in (tone, tone - 1, tone - 4, tone + 3):
            if members <= cell_tones((root, "maj")) or members <= cell_tones(
                (root, "min")
            ):
                return True
    return False


def _cell_candidates(members: set, bass) -> list:
    results = []
    for cell_root in range(min(members) - 5, max(members) + 6):
        for quality in ("maj", "min"):
            cell: Cell = (cell_root, quality)
            tones = cell_tones(cell)
            overlap = len(tones & members)
            if overlap < 2:
                continue
            score = (
                0.5 * overlap / 3
                + 0.35 * overlap / len(members)
                + 0.15 * (1 if bass in tones else 0)
            )
            state = StateV2(
                kind="cell",
                cells=(cell,),
                tones=tuple(sorted(tones)),
                rep=cell_root,
                label=cell_label(cell),
            )
            results.append((state, 1.0 - score))
    return results


def _pair_candidates(members: set, bass, root) -> list:
    results = []
    for cell_root in range(min(members) - 5, max(members) + 6):
        for quality in ("maj", "min"):
            first: Cell = (cell_root, quality)
            if not cell_tones(first) <= members:
                continue
            for second in _cell_neighbors(first):
                if second <= first:
                    continue
                if cell_tones(first) | cell_tones(second) == members:
                    rep = (
                        root
                        if root in (first[0], second[0])
                        else min(first[0], second[0])
                    )
                    state = StateV2(
                        kind="pair",
                        cells=(first, second),
                        tones=tuple(sorted(members)),
                        rep=rep,
                        label=f"{cell_label(first)}+{cell_label(second)}",
                    )
                    results.append((state, 1.0 - (0.9 + (0.1 if bass in members else 0.0))))
    return results


def _segment_candidate(members: set, bass) -> Optional[tuple]:
    family = symmetric_family(sorted(members))
    if family is None:
        return None
    base = contiguous_stack_base(sorted(members), family)
    if base is None:
        return None
    tones = tuple(sorted(members))
    names = "-".join(_syllable(t) for t in tones)
    label = f"SEG[{'m3' if family == 'm3³' else 'M3'}:{names}]"
    state = StateV2(
        kind="segment",
        cells=_segment_flanks(tones),
        tones=tones,
        rep=base,
        label=label,
        operator_silent=True,
    )
    return state, 1.0 - (0.9 + (0.1 if bass in members else 0.0))


def _seventh_candidate(members: set, bass) -> Optional[tuple]:
    shape = _normalized_shape(frozenset(members))
    if shape == DOM7_SHAPE:
        root = min(members) + 2
        quality = "dom"
        embedded: tuple = ((root, "maj"),)
        shape_name = "So7"
    elif shape == HALF_DIM7_SHAPE:
        root = max(members)
        quality = "hdim"
        embedded = ((root - 3, "min"),)
        shape_name = "Ti7"
    else:
        return None
    state = StateV2(
        kind="seventh",
        cells=embedded,
        tones=tuple(sorted(members)),
        rep=root,
        label=shape_name if _syllable(root) == shape_name[:2] else f"{_syllable(root)}:{shape_name}",
        seventh=quality,
    )
    return state, 1.0 - (0.9 + (0.1 if bass in members else 0.0))


def _deletion_candidate(members: set, bass) -> Optional[tuple]:
    """The deletion-style 4-27 reading: the embedded cell, deletion licensed."""
    shape = _normalized_shape(frozenset(members))
    if shape == DOM7_SHAPE:
        cell: Cell = (min(members) + 2, "maj")
    elif shape == HALF_DIM7_SHAPE:
        cell = (max(members) - 3, "min")
    else:
        return None
    tones = cell_tones(cell)
    state = StateV2(
        kind="cell",
        cells=(cell,),
        tones=tuple(sorted(tones)),
        rep=cell[0],
        label=cell_label(cell),
    )
    return state, 1.0 - (0.9 + (0.1 if bass in tones else 0.0))


def _pointset_state(members: set, bass, params: TrailV2Params) -> tuple:
    tones = tuple(sorted(members))
    ordered = _pointset_order(tones, bass)
    label = "?@" + "".join(_syllable(t) for t in ordered)
    state = StateV2(
        kind="pointset",
        cells=(),
        tones=tones,
        rep=tones[len(tones) // 2],
        label=label,
        operator_silent=True,
    )
    return state, params.pointset_cost


def _pointset_order(tones: tuple, bass) -> tuple:
    """Rule-17 note order: bass first, then ascending generic degree above it.

    As the Kernel orders a note list: a note with the bass's letter that lies
    flatward of the bass is the octave above the bass and stands after the
    seventh; one that lies sharpward stands first."""
    first = bass if bass in tones else tones[0]
    rest = [t for t in tones if t != first]
    if tables.in_extended_scope(first):
        bass_nominal = tables.class_name(tables.nominal_ngen(first))

        def place(t):
            if not tables.in_extended_scope(t):
                return (9, t)
            degree = tables.generic_degree(bass_nominal, t)
            return (8 if degree == 1 and t < first else degree, t)

        rest.sort(key=place)
    else:
        rest.sort()
    return (first, *rest)


def enumerate_states_v2(obs: Observation, params: TrailV2Params) -> list:
    """Admissible states for one chord under the v2 ladder and the guard.

    Ladder: exact m3/M3 stack -> segment; exact 4-27 -> seventh station
    (analogy) or licensed embedded cell (deletion); exact pair-union -> pair;
    tertian surfaces (contain a complete triad, or fit inside one cell) ->
    cells; anything else -> point-set station ONLY (never force-fitted).
    The guard then drops states whose emission cost exceeds the observation's
    best by more than `guard_gap`, so no pattern prior can select them.
    """
    members = set(obs.members)
    if not members:
        raise ValueError(f"observation {obs.label!r} has no members")
    candidates: list = []
    segment = _segment_candidate(members, obs.bass)
    if segment is not None:
        candidates.append(segment)
        candidates.extend(_cell_candidates(members, obs.bass))
    else:
        shape = _normalized_shape(frozenset(members))
        if shape in (DOM7_SHAPE, HALF_DIM7_SHAPE):
            if params.seventh_style == "analogy":
                candidates.append(_seventh_candidate(members, obs.bass))
            else:
                candidates.append(_deletion_candidate(members, obs.bass))
            candidates.extend(_cell_candidates(members, obs.bass))
        elif shape in PAIR_SHAPES:
            candidates.extend(_pair_candidates(members, obs.bass, obs.root))
            candidates.extend(_cell_candidates(members, obs.bass))
        elif _contains_complete_triad(members) or _is_subset_of_a_cell(members):
            candidates.extend(_cell_candidates(members, obs.bass))
        else:
            return [_pointset_state(members, obs.bass, params)]
    # Deduplicate identical states at their cheapest price.
    best_by_state: dict = {}
    for state, cost in candidates:
        if state not in best_by_state or cost < best_by_state[state]:
            best_by_state[state] = cost
    deduped = sorted(
        best_by_state.items(), key=lambda pair: (pair[1], pair[0].kind, pair[0].cells)
    )
    best_cost = deduped[0][1]
    guarded = [
        (state, cost) for state, cost in deduped if cost - best_cost <= params.guard_gap
    ]
    kept = guarded[: params.max_states]
    kept_states = {state for state, _ in kept}
    for state, cost in guarded[params.max_states :]:
        if state.kind in ("segment", "pair", "seventh") and state not in kept_states:
            kept.append((state, cost))
    return kept


# --------------------------------------------------------------------------
# Transitions, momentum, move tokens
# --------------------------------------------------------------------------


def _state_gap(state_a: StateV2, state_b: StateV2) -> int:
    return min(
        cell_distance(cell_a, cell_b)
        for cell_a in state_a.cells
        for cell_b in state_b.cells
    )


def state_cell_distance_v2(state: StateV2, cell: Cell) -> int:
    if state.cells:
        return min(cell_distance(member, cell) for member in state.cells)
    return abs(state.rep - cell[0])


def transition_cost_v2(
    state_a: StateV2, state_b: StateV2, params: TrailV2Params
) -> float:
    """v1 transition pricing extended to sevenths and point-set stations."""
    if state_a == state_b:
        return 0.0
    if state_a.kind == "pointset" or state_b.kind == "pointset":
        return params.pointset_eps
    if state_a.kind == "seventh" or state_b.kind == "seventh":
        shared = len(set(state_a.tones) & set(state_b.tones))
        if shared >= 2:
            return params.edge_eps  # the Childs single move holds two tones
        return params.tau * max(_state_gap(state_a, state_b), 1)
    gap = _state_gap(state_a, state_b)
    if state_a.kind == "segment" or state_b.kind == "segment":
        return params.seg_eps + (params.tau * gap if gap > 0 else 0.0)
    if gap == 0:
        return 0.0
    if gap == 1:
        return params.edge_eps
    return params.tau * gap


def momentum_cost_v2(
    state_a: StateV2, state_b: StateV2, state_c: StateV2, params: TrailV2Params
) -> float:
    if "pointset" in (state_a.kind, state_b.kind, state_c.kind):
        return 0.0
    step_prev = state_b.rep - state_a.rep
    step_now = state_c.rep - state_b.rep
    return params.momentum * min(abs(step_now - step_prev), params.momentum_cap)


_EDGE_LETTERS_MAJ = {0: "P", 3: "R", 4: "L"}
_EDGE_LETTERS_MIN = {0: "P", -3: "R", -4: "L"}


def _edge_letter(cell_a: Cell, cell_b: Cell) -> Optional[str]:
    root_a, quality_a = cell_a
    root_b, quality_b = cell_b
    if quality_a == quality_b:
        return None
    delta = root_b - root_a
    table = _EDGE_LETTERS_MAJ if quality_a == "maj" else _EDGE_LETTERS_MIN
    return table.get(delta)


@lru_cache(maxsize=None)
def _flip_words_normalized(delta: int, q1: str, q2: str, max_len: int) -> tuple:
    """All shortest P/L/R words from (0, q1) to (delta, q2), up to max_len."""
    start: Cell = (0, q1)
    goal: Cell = (delta, q2)
    if start == goal:
        return ()
    frontier = {start: [""]}
    for _ in range(max_len):
        found: list = []
        next_frontier: dict = {}
        for node, words in frontier.items():
            for neighbor in _cell_neighbors(node):
                letter = _edge_letter(node, neighbor)
                extended = [word + letter for word in words]
                if neighbor == goal:
                    found.extend(extended)
                    continue
                next_frontier.setdefault(neighbor, []).extend(extended)
        if found:
            return tuple(sorted(found, key=_letter_order))
        frontier = next_frontier
    return ()


_LETTER_RANK = {"P": 0, "L": 1, "R": 2}


def _letter_order(word: str) -> tuple:
    return tuple(_LETTER_RANK[letter] for letter in word)


def flip_words(cell_a: Cell, cell_b: Cell, max_len: int = 3) -> tuple:
    """The shortest flip words from cell_a to cell_b (first-applied-left)."""
    return _flip_words_normalized(
        cell_b[0] - cell_a[0], cell_a[1], cell_b[1], max_len
    )


def childs_label_pcs(pcs_a: frozenset, pcs_b: frozenset) -> Optional[str]:
    """The Childs 1998 operation relating two 4-27 pitch-class sets, or None.

    Canon 9.3b. Childs p. 185: an S transform holds two pitches while the
    other two move by half step in SIMILAR motion; a C transform moves them in
    CONTRARY motion; the label's first digit is the interval class of the held
    pair, the second the interval class of the moving pair. The label is
    emitted only when exactly one operation fits.
    """
    if len(pcs_a) != 4 or len(pcs_b) != 4:
        return None
    held = pcs_a & pcs_b
    if len(held) != 2:
        return None
    moving_from = sorted(pcs_a - held)
    moving_to = sorted(pcs_b - held)
    labels = set()
    for order in (moving_to, list(reversed(moving_to))):
        steps = []
        for start, end in zip(moving_from, order):
            delta = (end - start) % 12
            if delta == 1:
                steps.append(+1)
            elif delta == 11:
                steps.append(-1)
            else:
                steps = None
                break
        if steps is None:
            continue
        letter = "S" if steps[0] == steps[1] else "C"
        held_pair = sorted(held)
        ic_held = min((held_pair[1] - held_pair[0]) % 12, (held_pair[0] - held_pair[1]) % 12)
        ic_move = min((moving_from[1] - moving_from[0]) % 12, (moving_from[0] - moving_from[1]) % 12)
        labels.add(f"{letter}{ic_held}{ic_move}")
    if len(labels) == 1:
        return labels.pop()
    return None


def _pcs(tones) -> frozenset:
    """Stack-of-fifths positions to pitch classes (7 semitones per fifth)."""
    return frozenset((7 * int(t)) % 12 for t in tones)


def childs_label(state_a: "StateV2", state_b: "StateV2") -> Optional[str]:
    """The Childs operation between two seventh stations, or None."""
    if state_a.kind != "seventh" or state_b.kind != "seventh":
        return None
    return childs_label_pcs(_pcs(state_a.tones), _pcs(state_b.tones))


def fold_respellings(state_a: "StateV2", state_b: "StateV2") -> list:
    """The held tones an operation respells, as (from_ngen, to_ngen) pairs.

    Canon 9.3c: the crossing renders as the enharmonic equals, showing the
    respelling in note syllables. Empty where nothing folds.
    """
    if spelled_fold_shift(state_a, state_b) == 0:
        return []
    pcs_a = {(7 * t) % 12: t for t in state_a.tones}
    pcs_b = {(7 * t) % 12: t for t in state_b.tones}
    return sorted(
        (pcs_a[pc], pcs_b[pc]) for pc in set(pcs_a) & set(pcs_b)
        if pcs_a[pc] != pcs_b[pc]
    )


def spelled_fold_shift(state_a: "StateV2", state_b: "StateV2") -> int:
    """The uniform twelve-fifths respelling of held tones, in d2 units, or 0.

    Canon 9.3c: a crossing exists where, and only where, a pitch-class-computed
    operation's held tones are respelled by a uniform +-12 fifths. Spelled-
    computed moves (P/L/R words, stand-in flips) can never fold.
    """
    if state_a.kind != "seventh" or state_b.kind != "seventh":
        return 0
    if childs_label(state_a, state_b) is None:
        return 0
    pcs_a = {(7 * t) % 12: t for t in state_a.tones}
    pcs_b = {(7 * t) % 12: t for t in state_b.tones}
    held = set(pcs_a) & set(pcs_b)
    if len(held) != 2:
        return 0
    shifts = {pcs_b[pc] - pcs_a[pc] for pc in held}
    if len(shifts) == 1:
        shift = shifts.pop()
        if shift and shift % 12 == 0:
            return shift // 12
    return 0


def detect_torus_orbits(states: Sequence["StateV2"]) -> list:
    """Runs of one repeated operator whose lap accumulates nonzero d2.

    Canon 9.3c: a cycle of one operator that returns to its starting station
    only by accumulated d2 is a TORUS orbit. Detection is over maximal runs of
    an identical operator label; the period is the pitch-class period of the
    station roots; the lap's net d2 is the sum of the spelled root deltas over
    one period, in twelfths. Net-zero cycles are circuits and are not recorded.
    """
    labels = []
    for a, b in zip(states, states[1:]):
        label = childs_label(a, b) if (a.kind == b.kind == "seventh") else None
        if label is not None:
            from tools.tims_to_melo.trail_tokens import CHILDS_TOKEN_SPELLING

            labels.append(CHILDS_TOKEN_SPELLING[label])
        elif a.kind == "cell" and b.kind == "cell":
            words = flip_words(a.cells[0], b.cells[0], 3)
            labels.append(words[0] if len(words) == 1 else None)
        else:
            labels.append(None)
    orbits = []
    start = 0
    while start < len(labels):
        if labels[start] is None:
            start += 1
            continue
        end = start
        while end + 1 < len(labels) and labels[end + 1] == labels[start]:
            end += 1
        run_states = states[start : end + 2]
        if len(run_states) >= 4:
            reps = [s.rep for s in run_states]
            pcs = [(7 * r) % 12 for r in reps]
            period = None
            for p in range(2, len(reps)):
                if pcs[p] == pcs[0] and all(
                    pcs[i] == pcs[i % p] for i in range(len(pcs))
                ):
                    period = p
                    break
            if period is not None and len(reps) > period:
                deltas = [reps[i + 1] - reps[i] for i in range(period)]
                modal = max(set(deltas), key=deltas.count)
                covering = modal * period
                # The spelled lap sums to zero exactly when the notation folds
                # inside it, so the torus signature is the COVERING
                # displacement: the modal step continued without folding. The
                # net d2 is what the notation must shed per lap to close.
                if covering != 0 and covering % 12 == 0:
                    unfolded = [reps[0] + modal * i for i in range(period)]
                    wrap_from = wrap_to = None
                    for i in range(min(len(reps), period)):
                        if reps[i] != unfolded[i]:
                            wrap_from, wrap_to = unfolded[i], reps[i]
                            break
                    orbits.append(
                        {
                            "operator": labels[start],
                            "period": period,
                            "net_d2": -covering // 12,
                            "roots_unfolded_ngen": unfolded,
                            "wrap_from_ngen": wrap_from,
                            "wrap_to_ngen": wrap_to,
                            "row_span": (start, end + 1),
                        }
                    )
        start = end + 1
    return orbits


def torus_token(orbit: dict) -> str:
    """Canon 9.3c: TORUS[op x period : unfolded roots -> respelled landing].

    The wrap is shown as a respelling in note syllables, per the owner ruling
    that the learner reads only names; the d2 arithmetic stays in the record's
    data fields.
    """
    from tools.chord_normalizer import tables

    roots = "-".join(
        tables.extended_class_name(r) for r in orbit["roots_unfolded_ngen"]
    )
    wrap = ""
    if orbit.get("wrap_to_ngen") is not None:
        wrap = "→" + tables.extended_class_name(orbit["wrap_to_ngen"])
    return f"TORUS[{orbit['operator']}x{orbit['period']}:{roots}{wrap}]"


def move_token(state_a: StateV2, state_b: StateV2, params: TrailV2Params) -> tuple:
    """The canonical move-token describing the step from state_a to state_b."""
    if state_a == state_b:
        return ("stay",)
    if state_a.kind == "cell" and state_b.kind == "cell":
        words = flip_words(state_a.cells[0], state_b.cells[0], params.word_max)
        if words:
            return ("flip", words[0])
        return (
            "jump",
            state_b.rep - state_a.rep,
            state_a.cells[0][1],
            state_b.cells[0][1],
        )
    # Canon 9.3a (registered amendment, 2026-08-11): where exactly one side is
    # a seventh station, the move may be described between the ruling-16a
    # stand-in triads, as an APPROXIMATE flip. Both-seventh steps stay generic
    # pending the Childs amendment; a non-unique or empty route stays generic.
    kinds = (state_a.kind, state_b.kind)
    if sorted(kinds) == ["cell", "seventh"]:
        words = flip_words(state_a.cells[0], state_b.cells[0], params.word_max)
        if len(words) == 1 and words[0]:
            return ("approxflip", words[0])
    # Canon 9.3b: two seventh stations related by exactly one Childs operation.
    if kinds == ("seventh", "seventh"):
        label = childs_label(state_a, state_b)
        if label is not None:
            return ("childs", label)
    return ("move", state_a.kind, state_b.kind, state_b.rep - state_a.rep)


# --------------------------------------------------------------------------
# The pattern layer: adaptive novelty over move tokens
# --------------------------------------------------------------------------


def compressed_move_costs(
    tokens: Sequence, base_costs: Sequence[float], params: TrailV2Params
) -> list:
    """Description-length prices for a move-token sequence.

    Each token pays its base cost scaled by an adaptive novelty factor
    1 / (1 + c0 + c1), floored at `novelty_floor`, where c0 counts earlier
    occurrences of the token and c1 counts earlier occurrences in the same
    context (after the same preceding token). First statements pay full
    price; established repeats approach the floor.
    """
    costs = []
    for t, token in enumerate(tokens):
        c0 = sum(1 for s in range(t) if tokens[s] == token)
        c1 = sum(
            1
            for s in range(1, t)
            if tokens[s] == token and tokens[s - 1] == tokens[t - 1]
        ) if t >= 1 else 0
        novelty = max(1.0 / (1 + c0 + c1), params.novelty_floor)
        costs.append(base_costs[t] * novelty)
    return costs


def _established_predictions(tokens: Sequence, position: int) -> set:
    """Move tokens predicted at `position` by already-established repetition.

    A period p >= 2 is established when the p moves before `position` each
    equal their own p-predecessor (one full extra period already ran).
    Period 1 demands two extra repeats, because a single immediate repeat of
    one move is too weak to call a pattern.
    """
    predictions = set()
    for period in range(1, PATTERN_PERIOD_MAX + 1):
        span = 2 * period if period == 1 else period
        if position < span + period:
            continue
        if all(
            tokens[position - i] == tokens[position - i - period]
            for i in range(1, span + 1)
        ):
            predictions.add(tokens[position - period])
    return predictions


# --------------------------------------------------------------------------
# Decode: k-best pool, then description-length rescoring
# --------------------------------------------------------------------------


def _decode_pool(layers: list, params: TrailV2Params) -> list:
    """Candidate paths (lists of per-layer indices), best-first by base cost."""
    count = len(layers)
    if count == 1:
        order = sorted(range(len(layers[0])), key=lambda i: layers[0][i][1])
        return [[index] for index in order[: params.pool_size]]
    if count == 2:
        scored = []
        for i, (state_i, cost_i) in enumerate(layers[0]):
            for j, (state_j, cost_j) in enumerate(layers[1]):
                trans = transition_cost_v2(state_i, state_j, params)
                scored.append((cost_i + trans + cost_j, [i, j]))
        scored.sort(key=lambda pair: pair[0])
        return [path for _, path in scored[: params.pool_size]]
    tables_by_t: list = []
    entries: dict = {}
    for i, (state_i, cost_i) in enumerate(layers[0]):
        for j, (state_j, cost_j) in enumerate(layers[1]):
            trans = transition_cost_v2(state_i, state_j, params)
            entries[(i, j)] = [(cost_i + trans + cost_j, None)]
    tables_by_t.append(entries)
    for t in range(2, count):
        previous = tables_by_t[-1]
        new_entries: dict = {}
        for (i, j), entry_list in previous.items():
            state_i = layers[t - 2][i][0]
            state_j = layers[t - 1][j][0]
            for k, (state_k, cost_k) in enumerate(layers[t]):
                trans = transition_cost_v2(state_j, state_k, params)
                bend = momentum_cost_v2(state_i, state_j, state_k, params)
                bucket = new_entries.setdefault((j, k), [])
                for index, (cost, _) in enumerate(entry_list):
                    bucket.append(
                        (cost + trans + bend + cost_k, ((i, j), index))
                    )
        for key in new_entries:
            new_entries[key] = sorted(new_entries[key], key=lambda pair: pair[0])[
                : params.kbest_per_key
            ]
        tables_by_t.append(new_entries)
    finals = []
    for key, entry_list in tables_by_t[-1].items():
        for index, (cost, _) in enumerate(entry_list):
            finals.append((cost, key, index))
    finals.sort(key=lambda triple: triple[0])

    def walk(final_key, final_index) -> list:
        key, index = final_key, final_index
        walked = [key[1], key[0]]
        for t in range(count - 1, 1, -1):
            _, back = tables_by_t[t - 1][key][index]
            if back is None:
                break
            key, index = back
            walked.append(key[0])
        walked.reverse()
        return walked

    paths: list = []
    seen: set = set()
    for cost, key, index in finals:
        path = walk(key, index)
        signature = tuple(path)
        if signature in seen:
            continue
        seen.add(signature)
        paths.append(path)
        if len(paths) >= params.pool_size:
            break
    return paths


def _description_length(
    states: list, emissions: list, params: TrailV2Params
) -> tuple:
    tokens = []
    base_costs = []
    for t in range(1, len(states)):
        tokens.append(move_token(states[t - 1], states[t], params))
        base = params.bit_cost + transition_cost_v2(states[t - 1], states[t], params)
        if t >= 2:
            base += momentum_cost_v2(states[t - 2], states[t - 1], states[t], params)
        if tokens[-1][0] == "approxflip":
            # The registered pricing rule: one extra bit as the approximation
            # marker, and nothing else.
            base += params.bit_cost
        base_costs.append(base)
    move_costs = compressed_move_costs(tokens, base_costs, params)
    return sum(emissions) + sum(move_costs), tokens, move_costs


def _engraved_breaks(
    states: list, tokens: list, layers: list, path: list, params: TrailV2Params
) -> list:
    findings = []
    for move_index, token in enumerate(tokens):
        predictions = _established_predictions(tokens, move_index)
        if not predictions or token in predictions:
            continue
        station = move_index + 1
        alternatives = [
            state
            for state, _ in layers[station]
            if state != states[station]
            and move_token(states[station - 1], state, params) in predictions
        ]
        if alternatives:
            continue  # the surface admits a pattern-fitting rival; no break
        findings.append(
            {
                "kind": "engraved_break",
                "index": station,
                "label": states[station].label,
                "actual_move": list(map(str, token)),
                "expected_moves": [list(map(str, p)) for p in sorted(map(tuple, predictions))],
                "note": (
                    "staff-attested break: the engraved surface admits no "
                    "pattern-fitting reading here; the surprise is kept, not "
                    "smoothed (engraved-surprise guard)"
                ),
            }
        )
    return findings


# --------------------------------------------------------------------------
# Classification (v1 taxonomy, point-set safe)
# --------------------------------------------------------------------------


def classify_trail_v2(
    states: list,
    anchor_start: Optional[Cell],
    anchor_end: Optional[Cell],
    observations: Optional[Sequence[Observation]] = None,
) -> dict:
    """The v1 classification taxonomy, tolerant of cell-less stations."""
    anchor = anchor_start
    if anchor is None:
        for state in states:
            if state.cells:
                anchor = state.cells[0]
                break
        else:
            anchor = (states[0].rep, "maj")
    reps = [state.rep for state in states]
    # Point-sets are located but assert no map role (section 9.5), so the
    # journey's measured endpoints default to the outermost non-point-set
    # stations rather than a cluster's median tone.
    located = [i for i, state in enumerate(states) if state.kind != "pointset"]
    start_index = located[0] if located else 0
    anchor_start_found = False
    if anchor_start is not None:
        for index, state in enumerate(states):
            if state.kind not in ("segment", "pointset") and anchor_start in state.cells:
                start_index = index
                anchor_start_found = True
                break
    end_index = located[-1] if located else len(states) - 1
    anchor_end_found = False
    if anchor_end is not None:
        for index in range(len(states) - 1, -1, -1):
            state = states[index]
            if state.kind not in ("segment", "pointset") and anchor_end in state.cells:
                end_index = index
                anchor_end_found = True
                break
    net = reps[end_index] - reps[start_index]
    endpoint_net = reps[-1] - reps[0]
    steps = [b - a for a, b in zip(reps, reps[1:])]
    excursions = []
    for index, state in enumerate(states):
        out = sorted(t for t in state.tones if not WINDOW_LO <= t <= WINDOW_HI)
        if out:
            excursions.append(
                {
                    "index": index,
                    "label": state.label,
                    "out_tones": out,
                    "source": "fitted_cell",
                }
            )
        if observations is not None:
            score_out = sorted(
                t
                for t in observations[index].members
                if not WINDOW_LO <= t <= WINDOW_HI and t not in out
            )
            if score_out:
                excursions.append(
                    {
                        "index": index,
                        "label": state.label,
                        "out_tones": score_out,
                        "source": "score_members",
                    }
                )
    distances = [state_cell_distance_v2(state, anchor) for state in states]
    extremal_index = max(range(len(states)), key=lambda i: (distances[i], -i))
    labels = [state.label for state in states]
    segment_transits = [
        {"index": index, "label": state.label, "tones": list(state.tones)}
        for index, state in enumerate(states)
        if state.kind == "segment"
    ]
    pointset_stations = [
        {"index": index, "label": state.label, "tones": list(state.tones)}
        for index, state in enumerate(states)
        if state.kind == "pointset"
    ]
    if net == 0:
        trail_type = "a" if not excursions else "b"
        note = (
            "closed circuit within the naming window"
            if trail_type == "a"
            else "closed circuit with window excursion (no enharmonic identification involved)"
        )
    elif net % 12 == 0:
        trail_type = "c"
        note = "drift trail: net displacement a multiple of 12 fifths; closed-sounding only under 12-tone equal temperament"
    else:
        trail_type = "open"
        note = "open trail: net displacement is neither zero nor a multiple of 12, so the passage does not close at either the exact or the enharmonic level; nearest taxonomy kin is (d) hybrid"
    return {
        "type": trail_type,
        "type_note": note,
        "net_displacement": net,
        "net_measured_between": [start_index, end_index],
        "anchor_start_found": anchor_start_found,
        "anchor_end_found": anchor_end_found,
        "endpoint_net_displacement": endpoint_net,
        "steps": steps,
        "window_excursions": excursions,
        "extremal_index": extremal_index,
        "extremal_label": labels[extremal_index],
        "extremal_distance": distances[extremal_index],
        "anchor_start": list(anchor),
        "anchor_end": list(anchor_end) if anchor_end else None,
        "out_leg": labels[: extremal_index + 1],
        "home_leg": labels[extremal_index:],
        "segment_transits": segment_transits,
        "pointset_stations": pointset_stations,
    }


# --------------------------------------------------------------------------
# Fitting
# --------------------------------------------------------------------------


def fit_trail_v2(
    observations: Sequence[Observation],
    anchor_start: Optional[Cell] = None,
    anchor_end: Optional[Cell] = None,
    params: Optional[TrailV2Params] = None,
) -> TrailV2Result:
    """Decode the pool, rescore by description length, judge at trail level."""
    params = params or TrailV2Params()
    if not observations:
        raise ValueError("no observations to fit")
    layers = []
    for position, obs in enumerate(observations):
        candidates = enumerate_states_v2(obs, params)
        adjusted = []
        for state, cost in candidates:
            extra = 0.0
            if position == 0 and anchor_start is not None:
                extra += params.anchor_weight * state_cell_distance_v2(
                    state, anchor_start
                )
            if position == len(observations) - 1 and anchor_end is not None:
                extra += params.anchor_weight * state_cell_distance_v2(
                    state, anchor_end
                )
            adjusted.append((state, cost + extra))
        layers.append(adjusted)
    paths = _decode_pool(layers, params)
    rescored = []
    for path in paths:
        states = [layers[t][idx][0] for t, idx in enumerate(path)]
        emissions = [layers[t][idx][1] for t, idx in enumerate(path)]
        total, tokens, move_costs = _description_length(states, emissions, params)
        rescored.append((total, path, states, emissions, tokens, move_costs))
    rescored.sort(key=lambda entry: entry[0])
    best_total, best_path, best_states, best_emissions, best_tokens, best_moves = (
        rescored[0]
    )
    runner_up = None
    alternative = None
    for total, path, states, _, _, _ in rescored[1:]:
        differs = [
            {"index": t, "best": best_states[t].label, "alternative": states[t].label}
            for t in range(len(states))
            if states[t] != best_states[t]
        ]
        if differs:
            runner_up = total
            alternative = {
                "cost": round(total, 4),
                "differs_at": differs,
            }
            break
    margin = None if runner_up is None else runner_up - best_total
    ambiguous = None
    if params.abstain_threshold is not None and margin is not None:
        ambiguous = margin < params.abstain_threshold
    findings = _engraved_breaks(best_states, best_tokens, layers, best_path, params)
    classification = classify_trail_v2(
        best_states, anchor_start, anchor_end, observations
    )
    return TrailV2Result(
        states=best_states,
        total_cost=best_total,
        runner_up_cost=runner_up,
        margin=margin,
        ambiguous=ambiguous,
        alternative=alternative,
        classification=classification,
        pattern_findings=findings,
        observations=list(observations),
        emission_costs=best_emissions,
        move_tokens=best_tokens,
        move_costs=best_moves,
        pool_count=len(rescored),
    )


# --------------------------------------------------------------------------
# Gate-1 scramble generators (deterministic, surface-statistics preserving)
# --------------------------------------------------------------------------


def scramble_shuffle(observations: Sequence[Observation], seed: int) -> list:
    """Shuffle chord order: same verticals, destroyed journey."""
    rng = random.Random(seed)
    scrambled = list(observations)
    while True:
        rng.shuffle(scrambled)
        if [o.members for o in scrambled] != [o.members for o in observations]:
            return scrambled


def scramble_members(observations: Sequence[Observation], seed: int) -> list:
    """Substitute random members: same set sizes, destroyed harmonic sense."""
    rng = random.Random(seed)
    scrambled = []
    for obs in observations:
        members = list(obs.members)
        count = max(1, len(members) // 2)
        for index in rng.sample(range(len(members)), count):
            members[index] += rng.choice((-2, -1, 1, 2))
        members = sorted(set(members))
        while len(members) < len(obs.members):
            members.append(max(members) + rng.choice((1, 2)))
            members = sorted(set(members))
        scrambled.append(
            Observation(
                members=tuple(members),
                bass=members[0],
                root=obs.root,
                label=obs.label,
                localkey=obs.localkey,
            )
        )
    return scrambled


def scramble_frame_shift(observations: Sequence[Observation], seed: int) -> list:
    """Rigidly shift a tail block in fifths: local statistics survive, the
    journey breaks at the seam and the net displacement is falsified."""
    rng = random.Random(seed)
    split = rng.randrange(1, len(observations))
    offset = rng.choice((-7, -6, -5, -4, -3, 3, 4, 5, 6, 7))
    scrambled = list(observations[:split])
    for obs in observations[split:]:
        scrambled.append(
            Observation(
                members=tuple(m + offset for m in obs.members),
                bass=None if obs.bass is None else obs.bass + offset,
                root=None if obs.root is None else obs.root + offset,
                label=obs.label,
                localkey=obs.localkey,
            )
        )
    return scrambled


# --------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------


def _parse_cell(text: str) -> Cell:
    root_text, quality = text.split(":")
    if quality not in ("maj", "min"):
        raise ValueError(f"cell quality must be maj or min, got {quality!r}")
    return int(root_text), quality


#: Sentinel: render_trail() computes the token string inside result_payload.
_RENDER_TOKENS = object()


def result_payload(
    result: TrailV2Result,
    meta: dict,
    run_id: str,
    title: str,
    rendered_tokens=_RENDER_TOKENS,
) -> dict:
    """The probe's JSON payload. `rendered_tokens` lets a caller inject a
    precomputed token string OR an honest None when the strict v0.1 grammar
    refuses a station (an off-field tone has no canonical syllable); the
    default renders as before."""
    from tools.tims_to_melo.trail_tokens import render_trail

    rows_payload = []
    for index, (obs, state) in enumerate(zip(result.observations, result.states)):
        rows_payload.append(
            {
                "index": index,
                "mn": obs.mn,
                "onset": obs.onset,
                "source_label": obs.label,
                "members_native": list(obs.members),
                "bass": obs.bass,
                "analytical_root": obs.root,
                "flags": list(obs.flags),
                "fitted": {
                    "kind": state.kind,
                    "label": state.label,
                    "cells": [list(cell) for cell in state.cells],
                    "tones": list(state.tones),
                    "rep": state.rep,
                    "operator_silent": state.operator_silent,
                },
                "emission_cost": round(result.emission_costs[index], 4),
                "move_cost": (
                    round(result.move_costs[index - 1], 5) if index else None
                ),
            }
        )
    n = len(result.observations)
    return {
        "schema_version": "melo-trail-probe/v2",
        "run_id": run_id,
        "title": title,
        "frame": meta,
        "description_length": round(result.total_cost, 4),
        "runner_up_description_length": (
            round(result.runner_up_cost, 4) if result.runner_up_cost is not None else None
        ),
        "margin": round(result.margin, 4) if result.margin is not None else None,
        "margin_per_chord": (
            round(result.margin / n, 5) if result.margin is not None else None
        ),
        "ambiguous": result.ambiguous,
        "alternative": result.alternative,
        "pattern_findings": result.pattern_findings,
        "pool_count": result.pool_count,
        "classification": result.classification,
        "trail_tokens": (
            render_trail(result)
            if rendered_tokens is _RENDER_TOKENS
            else rendered_tokens
        ),
        "rows": rows_payload,
    }


def main(argv: Optional[list] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--subcorpus", required=True)
    parser.add_argument("--piece", required=True)
    parser.add_argument("--mm", nargs=2, type=int, default=None, metavar=("LO", "HI"))
    parser.add_argument("--context-rows", type=int, default=4)
    parser.add_argument("--adjudications", type=Path, default=None)
    parser.add_argument("--anchor-start", type=_parse_cell, default=None)
    parser.add_argument("--anchor-end", type=_parse_cell, default=None)
    parser.add_argument("--seventh-style", choices=("analogy", "deletion"), default=None)
    parser.add_argument("--abstain-threshold", type=float, default=None)
    parser.add_argument("--out-dir", type=Path, required=True)
    parser.add_argument("--run-id", required=True)
    parser.add_argument("--title", required=True)
    args = parser.parse_args(argv)
    observations, meta = passage_observations(
        args.source_root,
        args.subcorpus,
        args.piece,
        tuple(args.mm) if args.mm else None,
        args.context_rows,
        args.adjudications,
    )
    overrides = {}
    if args.seventh_style is not None:
        overrides["seventh_style"] = args.seventh_style
    if args.abstain_threshold is not None:
        overrides["abstain_threshold"] = args.abstain_threshold
    params = TrailV2Params(**overrides)
    result = fit_trail_v2(
        observations,
        anchor_start=args.anchor_start,
        anchor_end=args.anchor_end,
        params=params,
    )
    payload = result_payload(result, meta, args.run_id, args.title)
    args.out_dir.mkdir(parents=True, exist_ok=True)
    json_path = args.out_dir / f"{args.run_id}.json"
    json_path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    print(f"wrote {json_path}")
    print(
        f"type=({result.classification['type']}) "
        f"net={result.classification['net_displacement']:+d} "
        f"DL={result.total_cost:.4f} margin={result.margin} "
        f"ambiguous={result.ambiguous} pool={result.pool_count}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
