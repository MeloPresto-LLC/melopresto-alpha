#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Fit a passage's chord sequence as a trail across the MeloPresto button-field map.

The map's cells are triads at (root nGen, quality): a major cell on root r
holds {r, r+1, r+4}, a minor cell {r, r+1, r-3}. Two cells are edge-adjacent
when their triads share two tones (the neo-Riemannian P/L/R neighborhood).
A seventh chord that is the union of two edge-adjacent cells fits as an
edge-pair; an exact symmetric stack (diminished seventh = m3 steps,
augmented triad = M3 steps) fits as a located edge-segment whose exit
affordances are every cell sharing two tones with the stack, entered and
left at discounted cost (the map-geometric multi-way pivot).

Stage 1 reduces each source row to its staff-verified member set in a single
passage frame (the piece's global key), applying adopted score-surface
adjudications exactly as `convert_dcml` does. Stage 2 decodes the best state
sequence with a second-order Viterbi (emission = 1 - match score; transition
= 0 to stay, small across a shared edge, proportional to P/L/R lattice
distance otherwise, discounted through edge-segments; plus a momentum term
penalizing changes of step vector). Stage 3 anchors at the flanking
established-tonic cells and classifies the trail per the owner's taxonomy;
stage 4 writes a JSON detail file and a readable report.
"""

from __future__ import annotations

import argparse
import csv
import json
from collections import deque
from dataclasses import dataclass, field
from fractions import Fraction
from functools import lru_cache
from pathlib import Path
from typing import Any, Mapping, Optional, Sequence

from tools.chord_normalizer import tables
from tools.tims_to_melo.convert_dcml import adjudicated_surface_row
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.source_frame import interpret_global_key
from tools.tims_to_melo.source_structure import recover_missing_chord_structures
from tools.tims_to_melo.symmetric_evidence import (
    contiguous_stack_base,
    fraction,
    symmetric_family,
)

Cell = tuple[int, str]

WINDOW_LO = tables.NGEN_MIN
WINDOW_HI = tables.NGEN_MAX


# --------------------------------------------------------------------------
# Map geometry: cells, adjacency, distance
# --------------------------------------------------------------------------


def major_triad(root: int) -> frozenset:
    """The major cell's tones: root, perfect fifth, major third."""
    return frozenset((root, root + 1, root + 4))


def minor_triad(root: int) -> frozenset:
    """The minor cell's tones: root, perfect fifth, minor third."""
    return frozenset((root, root + 1, root - 3))


def cell_tones(cell: Cell) -> frozenset:
    root, quality = cell
    return major_triad(root) if quality == "maj" else minor_triad(root)


def cell_label(cell: Cell) -> str:
    """Syllable of the cell root: capitalized major, lowercase minor.

    Out-of-window roots stay as raw nGen coordinates pending a naming ruling.
    """
    root, quality = cell
    if tables.in_scope(root):
        syllable = tables.class_name(root)
        return syllable if quality == "maj" else syllable.lower()
    return f"{quality}({root:+d})"


def _cell_neighbors(cell: Cell) -> tuple[Cell, ...]:
    root, quality = cell
    if quality == "maj":
        return ((root, "min"), (root + 3, "min"), (root + 4, "min"))
    return ((root, "maj"), (root - 3, "maj"), (root - 4, "maj"))


@lru_cache(maxsize=None)
def _cell_distance_normalized(delta: int, q1: str, q2: str) -> int:
    """Breadth-first P/L/R distance from (0, q1) to (delta, q2)."""
    start: Cell = (0, q1)
    goal: Cell = (delta, q2)
    if start == goal:
        return 0
    lo = min(0, delta) - 9
    hi = max(0, delta) + 9
    seen = {start}
    queue = deque([(start, 0)])
    while queue:
        node, depth = queue.popleft()
        for neighbor in _cell_neighbors(node):
            if neighbor == goal:
                return depth + 1
            if neighbor in seen or not lo <= neighbor[0] <= hi:
                continue
            seen.add(neighbor)
            queue.append((neighbor, depth + 1))
    raise ValueError(f"no P/L/R path from {start} to {goal} inside bounds")


def cell_distance(cell_a: Cell, cell_b: Cell) -> int:
    """Shared-edge (P/L/R) graph distance between two cells."""
    return _cell_distance_normalized(cell_b[0] - cell_a[0], cell_a[1], cell_b[1])


def cells_adjacent(cell_a: Cell, cell_b: Cell) -> bool:
    """True when the two cells' triads share two tones."""
    return cell_b in _cell_neighbors(cell_a)


# --------------------------------------------------------------------------
# States and observations
# --------------------------------------------------------------------------


@dataclass(frozen=True)
class State:
    """One trail station: a cell, an edge-pair, or an edge-segment."""

    kind: str  # "cell" | "pair" | "segment"
    cells: tuple[Cell, ...]  # cell: the cell; pair: both; segment: the flanks
    tones: tuple[int, ...]
    rep: int  # representative root nGen for steps and displacement
    label: str


def stack_state_tones(state: State) -> tuple[int, ...]:
    """The tones a fitted state stands on (segment: the stack itself)."""
    return state.tones


@dataclass(frozen=True)
class Observation:
    """One time-ordered chord: its staff-verified member set in passage frame."""

    members: tuple[int, ...]
    bass: Optional[int] = None
    root: Optional[int] = None
    label: str = ""
    location: str = ""
    mn: Optional[str] = None
    onset: str = ""
    flags: tuple[str, ...] = ()
    localkey: str = ""


@dataclass(frozen=True)
class TrailParams:
    """Decode weights. Emission spans [0, 1]; transitions stay well below it."""

    edge_eps: float = 0.05
    tau: float = 0.06
    seg_eps: float = 0.05
    momentum: float = 0.005
    momentum_cap: int = 12
    anchor_weight: float = 0.06
    max_states: int = 12


@dataclass
class TrailResult:
    states: list
    total_cost: float
    runner_up_cost: Optional[float]
    margin: Optional[float]
    classification: dict
    observations: list = field(default_factory=list)
    emission_costs: list = field(default_factory=list)
    runner_up_differs_at: Optional[list] = None


def _segment_flanks(stack: Sequence[int]) -> tuple[Cell, ...]:
    tones = set(stack)
    flanks = []
    for root in range(min(tones) - 5, max(tones) + 6):
        for quality in ("maj", "min"):
            if len(cell_tones((root, quality)) & tones) >= 2:
                flanks.append((root, quality))
    return tuple(flanks)


def _segment_state(members: set, bass: Optional[int]) -> Optional[tuple[State, float]]:
    family = symmetric_family(sorted(members))
    if family is None:
        return None
    base = contiguous_stack_base(sorted(members), family)
    if base is None:
        return None
    tones = tuple(sorted(members))
    names = "-".join(
        tables.class_name(t) if tables.in_scope(t) else f"({t:+d})" for t in tones
    )
    label = f"SEG[{'m3' if family == 'm3³' else 'M3'}:{names}]"
    state = State(
        kind="segment", cells=_segment_flanks(tones), tones=tones, rep=base, label=label
    )
    score = 0.9 + (0.1 if bass in members else 0.0)
    return state, 1.0 - score


def _pair_states(
    members: set, bass: Optional[int], root: Optional[int]
) -> list:
    if len(members) != 4:
        return []
    results = []
    lo, hi = min(members), max(members)
    for cell_root in range(lo - 5, hi + 6):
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
                    state = State(
                        kind="pair",
                        cells=(first, second),
                        tones=tuple(sorted(members)),
                        rep=rep,
                        label=f"{cell_label(first)}+{cell_label(second)}",
                    )
                    score = 0.9 + (0.1 if bass in members else 0.0)
                    results.append((state, 1.0 - score))
    return results


def _cell_states(members: set, bass: Optional[int]) -> list:
    results = []
    lo, hi = min(members), max(members)
    for cell_root in range(lo - 5, hi + 6):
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
            state = State(
                kind="cell",
                cells=(cell,),
                tones=tuple(sorted(tones)),
                rep=cell_root,
                label=cell_label(cell),
            )
            results.append((state, 1.0 - score))
    return results


def enumerate_states(obs: Observation, params: TrailParams) -> list:
    """Candidate states for one chord, with emission costs, best first."""
    members = set(obs.members)
    if not members:
        raise ValueError(f"observation {obs.label!r} has no members")
    candidates = []
    segment = _segment_state(members, obs.bass)
    if segment is not None:
        candidates.append(segment)
    candidates.extend(_pair_states(members, obs.bass, obs.root))
    candidates.extend(_cell_states(members, obs.bass))
    if not candidates:
        # Degenerate sets (dyads off any cell): admit single-tone cells.
        for tone in members:
            for quality in ("maj", "min"):
                for cell_root in (tone, tone - 1, tone - 4, tone + 3):
                    cell: Cell = (cell_root, quality)
                    if tone in cell_tones(cell):
                        state = State(
                            kind="cell",
                            cells=(cell,),
                            tones=tuple(sorted(cell_tones(cell))),
                            rep=cell_root,
                            label=cell_label(cell),
                        )
                        candidates.append((state, 0.8))
    candidates.sort(key=lambda pair: (pair[1], pair[0].kind, pair[0].cells))
    kept = candidates[: params.max_states]
    seen = {id(state) for state, _ in kept}
    for state, cost in candidates[params.max_states :]:
        if state.kind in ("segment", "pair") and id(state) not in seen:
            kept.append((state, cost))
    return kept


# --------------------------------------------------------------------------
# Transition and momentum costs
# --------------------------------------------------------------------------


def _state_gap(state_a: State, state_b: State) -> int:
    return min(
        cell_distance(cell_a, cell_b)
        for cell_a in state_a.cells
        for cell_b in state_b.cells
    )


def state_cell_distance(state: State, cell: Cell) -> int:
    return min(cell_distance(member, cell) for member in state.cells)


def transition_cost(state_a: State, state_b: State, params: TrailParams) -> float:
    """0 to stay; small across a shared edge; else proportional to distance.

    Segment entry/exit from any flanking cell costs only the segment discount;
    a non-flanking cell pays the discounted distance to the nearest flank.
    """
    if state_a == state_b:
        return 0.0
    gap = _state_gap(state_a, state_b)
    if state_a.kind == "segment" or state_b.kind == "segment":
        return params.seg_eps + (params.tau * gap if gap > 0 else 0.0)
    if gap == 0:
        return 0.0
    if gap == 1:
        return params.edge_eps
    return params.tau * gap


def momentum_cost(
    state_a: State, state_b: State, state_c: State, params: TrailParams
) -> float:
    """Penalize changes of step vector so sequences fit as straight trails."""
    step_prev = state_b.rep - state_a.rep
    step_now = state_c.rep - state_b.rep
    return params.momentum * min(abs(step_now - step_prev), params.momentum_cap)


# --------------------------------------------------------------------------
# Classification
# --------------------------------------------------------------------------


def classify_trail(
    states: list,
    anchor_start: Optional[Cell],
    anchor_end: Optional[Cell],
    observations: Optional[Sequence[Observation]] = None,
) -> dict:
    """Anchor, measure displacement and excursions, split legs, and type."""
    anchor = anchor_start or states[0].cells[0]
    reps = [state.rep for state in states]
    start_index = 0
    anchor_start_found = False
    if anchor_start is not None:
        for index, state in enumerate(states):
            if state.kind != "segment" and anchor_start in state.cells:
                start_index = index
                anchor_start_found = True
                break
    end_index = len(states) - 1
    anchor_end_found = False
    if anchor_end is not None:
        for index in range(len(states) - 1, -1, -1):
            if states[index].kind != "segment" and anchor_end in states[index].cells:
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
    distances = [state_cell_distance(state, anchor) for state in states]
    extremal_index = max(range(len(states)), key=lambda i: (distances[i], -i))
    labels = [state.label for state in states]
    out_leg = labels[: extremal_index + 1]
    home_leg = labels[extremal_index:]
    segment_transits = [
        {"index": index, "label": state.label, "tones": list(state.tones)}
        for index, state in enumerate(states)
        if state.kind == "segment"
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
        "out_leg": out_leg,
        "home_leg": home_leg,
        "segment_transits": segment_transits,
    }


# --------------------------------------------------------------------------
# Fitting
# --------------------------------------------------------------------------


def fit_trail(
    observations: Sequence[Observation],
    anchor_start: Optional[Cell] = None,
    anchor_end: Optional[Cell] = None,
    params: Optional[TrailParams] = None,
) -> TrailResult:
    """Decode the best trail for a chord sequence and classify it."""
    params = params or TrailParams()
    if not observations:
        raise ValueError("no observations to fit")
    layers = []
    for position, obs in enumerate(observations):
        candidates = enumerate_states(obs, params)
        adjusted = []
        for state, cost in candidates:
            extra = 0.0
            if position == 0 and anchor_start is not None:
                extra += params.anchor_weight * state_cell_distance(state, anchor_start)
            if position == len(observations) - 1 and anchor_end is not None:
                extra += params.anchor_weight * state_cell_distance(state, anchor_end)
            adjusted.append((state, cost + extra))
        layers.append(adjusted)
    if len(layers) == 1:
        order = sorted(range(len(layers[0])), key=lambda i: layers[0][i][1])
        best_index = order[0]
        best_cost = layers[0][best_index][1]
        runner_up = layers[0][order[1]][1] if len(order) > 1 else None
        path = [best_index]
        runner_up_path = [order[1]] if len(order) > 1 else None
    else:
        path, best_cost, runner_up, runner_up_path = _decode_with_backpointers(
            layers, params
        )
    states = [layers[t][idx][0] for t, idx in enumerate(path)]
    emissions = [layers[t][idx][1] for t, idx in enumerate(path)]
    margin = None if runner_up is None else runner_up - best_cost
    runner_up_differs_at = None
    if runner_up_path is not None:
        runner_up_differs_at = [
            {
                "index": t,
                "best": states[t].label,
                "runner_up": layers[t][idx][0].label,
            }
            for t, idx in enumerate(runner_up_path)
            if layers[t][idx][0] != states[t]
        ]
    classification = classify_trail(states, anchor_start, anchor_end, observations)
    return TrailResult(
        states=states,
        total_cost=best_cost,
        runner_up_cost=runner_up,
        margin=margin,
        classification=classification,
        observations=list(observations),
        emission_costs=emissions,
        runner_up_differs_at=runner_up_differs_at,
    )


def _decode_with_backpointers(
    layers: list, params: TrailParams
) -> tuple[list, float, Optional[float]]:
    """Second-order 2-best Viterbi with retained backpointers."""
    count = len(layers)
    tables_by_t: list[dict] = []
    entries: dict = {}
    for i, (state_i, cost_i) in enumerate(layers[0]):
        for j, (state_j, cost_j) in enumerate(layers[1]):
            trans = transition_cost(state_i, state_j, params)
            entries[(i, j)] = [(cost_i + trans + cost_j, None)]
    tables_by_t.append(entries)
    for t in range(2, count):
        previous = tables_by_t[-1]
        new_entries: dict = {}
        for (i, j), entry_list in previous.items():
            state_j = layers[t - 1][j][0]
            state_i = layers[t - 2][i][0]
            for k, (state_k, cost_k) in enumerate(layers[t]):
                trans = transition_cost(state_j, state_k, params)
                bend = momentum_cost(state_i, state_j, state_k, params)
                bucket = new_entries.setdefault((j, k), [])
                for index, (cost, _) in enumerate(entry_list):
                    bucket.append((cost + trans + bend + cost_k, ((i, j), index)))
        for key in new_entries:
            new_entries[key] = sorted(new_entries[key], key=lambda pair: pair[0])[:2]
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

    best_cost, best_key, best_index = finals[0]
    path = walk(best_key, best_index)
    runner_up = finals[1][0] if len(finals) > 1 else None
    runner_up_path = walk(finals[1][1], finals[1][2]) if len(finals) > 1 else None
    return path, best_cost, runner_up, runner_up_path


# --------------------------------------------------------------------------
# Stage 1: corpus rows to observations
# --------------------------------------------------------------------------


def _read_tsv(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _load_adopted_surfaces(adjudications_path: Path) -> dict[str, Mapping[str, Any]]:
    payload = json.loads(adjudications_path.read_text(encoding="utf-8"))
    adopted: dict[str, Mapping[str, Any]] = {}
    for entry in payload.get("entries", []):
        adopts = entry.get("adopts")
        location = (entry.get("attach") or {}).get("source_location")
        if adopts and location and adopts.get("kind") == "score_surface":
            adopted[str(location)] = adopts
    return adopted


def _sounding_set(
    notes: list, start: Fraction, end: Fraction, frame_offset: int
) -> tuple[set, Optional[int]]:
    """Fallback: the note table's sounding set for a span (overlap predicate)."""
    sounding: set = set()
    lowest: Optional[tuple] = None
    for note in notes:
        if not str(note.get("tpc", "")):
            continue
        n_start = fraction(note.get("quarterbeats"))
        n_end = n_start + fraction(note.get("duration_qb"))
        if min(end, n_end) > max(start, n_start):
            native = int(str(note["tpc"])) - frame_offset
            sounding.add(native)
            midi = note.get("midi")
            if midi:
                key = (int(midi), native)
                if lowest is None or key < lowest:
                    lowest = key
    return sounding, (lowest[1] if lowest else None)


def passage_observations(
    source_root: Path,
    subcorpus: str,
    piece: str,
    mm_range: Optional[tuple[int, int]],
    context_rows: int,
    adjudications_path: Optional[Path],
) -> tuple[list, dict]:
    """Stage-1 vertical reduction for one passage, in the global-key frame."""
    harmony_path = source_root / subcorpus / "harmonies" / f"{piece}.harmonies.tsv"
    rows = recover_missing_chord_structures(
        source_root, harmony_path, _read_tsv(harmony_path)
    )
    notes_path = source_root / subcorpus / "notes" / f"{piece}.notes.tsv"
    notes = _read_tsv(notes_path) if notes_path.is_file() else []
    adopted = (
        _load_adopted_surfaces(adjudications_path) if adjudications_path else {}
    )
    first_keyed = next(row for row in rows if row.get("globalkey"))
    global_tonic, global_mode = interpret_global_key(first_keyed["globalkey"])
    frame_offset = global_tonic - tables.class_ngen(tables.mode_tonic(global_mode))
    relative = f"{subcorpus}/harmonies/{piece}.harmonies.tsv"

    def row_mn(row: Mapping[str, str]) -> Optional[int]:
        try:
            return int(str(row.get("mn", "")))
        except ValueError:
            return None

    if mm_range is None:
        selected = list(range(len(rows)))
    else:
        lo, hi = mm_range
        in_range = [
            index
            for index, row in enumerate(rows)
            if row_mn(row) is not None and lo <= row_mn(row) <= hi
        ]
        if not in_range:
            raise ValueError(f"no rows with mn in [{lo}, {hi}]")
        first, last = in_range[0], in_range[-1]
        selected = list(
            range(max(0, first - context_rows), min(len(rows), last + context_rows + 1))
        )
    observations = []
    skipped = []
    surface_applied = 0
    for index in selected:
        row = dict(rows[index])
        location = (
            f"{relative}:mc={row.get('mc', '')};mn={row.get('mn', '')};"
            f"onset={row.get('mc_onset', '')}"
        )
        flags: list[str] = []
        adopts = adopted.get(location)
        if adopts is not None and row.get("chord_tones"):
            row = adjudicated_surface_row(row, adopts)
            flags.append("adjudicated_score_surface")
            surface_applied += 1
        if not row.get("globalkey") or not row.get("localkey"):
            skipped.append({"location": location, "reason": "no_key_claim"})
            continue
        members: tuple[int, ...] = ()
        bass = root = None
        if row.get("chord_tones"):
            interpretation = interpret_harmony_row(
                row, frame_override=(global_tonic, global_mode)
            )
            native = interpretation.native_input
            members = tuple(sorted(set(native.get("notes_ngen") or ())))
            bass = native.get("bass_ngen")
            root = native.get("analytical_root_ngen")
        if not members:
            label = str(row.get("label", "") or row.get("chord", ""))
            if not label or label.startswith("@"):
                skipped.append({"location": location, "reason": "non_chord_row"})
                continue
            start = fraction(row.get("quarterbeats"))
            end = start + fraction(row.get("duration_qb"))
            sounding, lowest = _sounding_set(notes, start, end, frame_offset)
            if not sounding:
                skipped.append({"location": location, "reason": "score_silent"})
                continue
            members = tuple(sorted(sounding))
            bass = lowest
            flags.append("note_table_fallback_empty_chord_tones")
        observations.append(
            Observation(
                members=members,
                bass=bass,
                root=root,
                label=str(row.get("label", "")),
                location=location,
                mn=str(row.get("mn", "")),
                onset=str(row.get("mc_onset", "")),
                flags=tuple(flags),
                localkey=str(row.get("localkey", "")),
            )
        )
    meta = {
        "piece": f"{subcorpus}/{piece}",
        "globalkey": first_keyed["globalkey"],
        "global_mode": global_mode,
        "frame_offset": frame_offset,
        "frame_note": (
            "native nGen = source stack-of-fifths position minus frame offset; "
            "the passage frame is the piece's global key"
        ),
        "row_count": len(observations),
        "skipped_rows": skipped,
        "adjudicated_surfaces_applied": surface_applied,
    }
    return observations, meta


# --------------------------------------------------------------------------
# Stage 4: outputs
# --------------------------------------------------------------------------


def _state_payload(state: State) -> dict:
    return {
        "kind": state.kind,
        "label": state.label,
        "cells": [[root, quality] for root, quality in state.cells]
        if state.kind != "segment"
        else [[root, quality] for root, quality in state.cells[:0]],
        "flanks": [[root, quality] for root, quality in state.cells]
        if state.kind == "segment"
        else None,
        "tones": list(state.tones),
        "rep": state.rep,
    }


def run_report(
    result: TrailResult, meta: dict, run_id: str, title: str
) -> tuple[dict, str]:
    """Build the JSON payload and the readable report for one passage."""
    classification = result.classification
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
                "fitted": _state_payload(state),
                "emission_cost": round(result.emission_costs[index], 4),
                "step_from_previous": (
                    state.rep - result.states[index - 1].rep if index else None
                ),
            }
        )
    n = len(result.observations)
    payload = {
        "schema_version": "melo-trail-probe/v1",
        "run_id": run_id,
        "title": title,
        "frame": meta,
        "trail_cost": round(result.total_cost, 4),
        "runner_up_cost": (
            round(result.runner_up_cost, 4) if result.runner_up_cost is not None else None
        ),
        "margin": round(result.margin, 4) if result.margin is not None else None,
        "margin_per_chord": (
            round(result.margin / n, 5) if result.margin is not None else None
        ),
        "runner_up_differs_at": result.runner_up_differs_at,
        "classification": classification,
        "rows": rows_payload,
    }
    lines = []
    lines.append(f"# Trail probe: {title}")
    lines.append("")
    lines.append(
        f"Passage frame: global key `{meta['globalkey']}` ({meta['global_mode']}), frame offset {meta['frame_offset']} (native nGen = source fifths-from-C position minus offset). Anchors: start {classification['anchor_start']}, end {classification['anchor_end']}."
    )
    lines.append("")
    trail_text = " -> ".join(
        f"{state.label}" for state in _dedupe_consecutive(result.states)
    )
    lines.append(f"Fitted trail (consecutive repeats collapsed): {trail_text}")
    lines.append("")
    lines.append(
        f"Type: ({classification['type']}) {classification['type_note']}. Net displacement {classification['net_displacement']:+d} fifths. Extremal cell {classification['extremal_label']} at P/L/R distance {classification['extremal_distance']} from the anchor."
    )
    lines.append("")
    lines.append(
        "Out-leg: " + " -> ".join(_dedupe_labels(classification["out_leg"]))
    )
    lines.append("")
    lines.append(
        "Home-leg: " + " -> ".join(_dedupe_labels(classification["home_leg"]))
    )
    lines.append("")
    if classification["window_excursions"]:
        for excursion in classification["window_excursions"]:
            lines.append(
                f"- Inner-field excursion at station {excursion['index']} ({excursion['label']}): tones outside the preferred chord-naming pass [-10, +10]: {excursion['out_tones']}"
            )
    else:
        lines.append("- No inner-field excursions: every visited tone lies inside the preferred chord-naming pass [-10, +10].")
    if classification["segment_transits"]:
        for transit in classification["segment_transits"]:
            lines.append(
                f"- Edge-segment transit at station {transit['index']}: {transit['label']}"
            )
    else:
        lines.append("- No edge-segment transits.")
    lines.append(
        f"- Goodness of fit: trail cost {payload['trail_cost']}, runner-up {payload['runner_up_cost']}, margin {payload['margin']} ({payload['margin_per_chord']} per chord). A thin margin means a weak fit."
    )
    if result.runner_up_differs_at:
        differences = ", ".join(
            f"station {d['index']} ({d['best']} vs {d['runner_up']})"
            for d in result.runner_up_differs_at[:6]
        )
        more = (
            f" and {len(result.runner_up_differs_at) - 6} more"
            if len(result.runner_up_differs_at) > 6
            else ""
        )
        lines.append(f"- Runner-up trail differs at: {differences}{more}.")
    if meta.get("skipped_rows"):
        lines.append(f"- Skipped rows: {len(meta['skipped_rows'])} (see JSON detail).")
    lines.append("")
    lines.append("| # | mn | onset | source label | members (native nGen) | fitted | emission cost | step |")
    lines.append("|---|----|-------|--------------|------------------------|--------|---------------|------|")
    for row in rows_payload:
        step = row["step_from_previous"]
        lines.append(
            f"| {row['index']} | {row['mn']} | {row['onset']} | `{row['source_label']}` | {row['members_native']} | {row['fitted']['label']} | {row['emission_cost']} | {'' if step is None else f'{step:+d}'} |"
        )
    lines.append("")
    return payload, "\n".join(lines)


def _dedupe_consecutive(states: list) -> list:
    kept = []
    for state in states:
        if not kept or kept[-1] != state:
            kept.append(state)
    return kept


def _dedupe_labels(labels: list) -> list:
    kept: list = []
    for label in labels:
        if not kept or kept[-1] != label:
            kept.append(label)
    return kept


def _parse_cell(text: str) -> Cell:
    root_text, quality = text.split(":")
    if quality not in ("maj", "min"):
        raise ValueError(f"cell quality must be maj or min, got {quality!r}")
    return int(root_text), quality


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
    result = fit_trail(
        observations, anchor_start=args.anchor_start, anchor_end=args.anchor_end
    )
    payload, report = run_report(result, meta, args.run_id, args.title)
    args.out_dir.mkdir(parents=True, exist_ok=True)
    json_path = args.out_dir / f"{args.run_id}.json"
    report_path = args.out_dir / f"{args.run_id}_report.md"
    json_path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    report_path.write_text(report + "\n", encoding="utf-8")
    print(f"wrote {json_path} and {report_path}")
    print(
        f"type=({result.classification['type']}) net={result.classification['net_displacement']:+d} margin={result.margin}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
