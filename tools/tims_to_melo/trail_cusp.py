#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The cusp metric: free-trail versus static-frame description length.

Owner ruling of 2026-08-06 (replacing pre-registration gate 3, which failed
as pre-registered): trail confidence is not graded by decode-margin any
more. Instead, each passage is scored by the CUSP METRIC — the difference
between two description lengths computed with the same v2 machinery:

- The FREE TRAIL reading: probe v2 exactly as it stands (journeys allowed,
  pattern-compressed move tokens, the engraved-surprise guard).
- The STATIC-FRAME baseline: the same passage decoded under the constraint
  of ONE fixed tonal center for the whole passage. No move tokens exist in
  this model, because the frame never moves; every chord after the first is
  described by an ADDRESS token — its position measured from the fixed
  center — priced with the same transition table and compressed by the same
  novelty law as the free trail's move tokens. The opening station is free
  (emission only) in BOTH models, so the comparison is token-for-token fair.

The cusp metric per passage is (static-frame description length minus
free-trail description length) divided by the chord count: positive means
the journey model genuinely explains the music better (favoring the
neo-Riemannian reading); zero is the exact cusp; negative means a single
key frame suffices.

Candidate centers are evaluated exhaustively over the observed tone range
in both qualities and the cheapest wins. Note on the frame_override
machinery (`interpret_harmony_row(..., frame_override=...)`): re-measuring a
passage in a different tonal frame is a pure translation of every
stack-of-fifths coordinate, and every cost in the v2 machinery is
translation-invariant, so evaluating candidate anchor cells directly on the
already-loaded observations is mathematically identical to re-loading the
passage once per frame_override candidate, and is what this module does.
"""

from __future__ import annotations

from typing import Optional, Sequence

from tools.tims_to_melo.trail_probe import Cell, cell_tones, cell_label
from tools.tims_to_melo.trail_probe_v2 import (
    StateV2,
    TrailV2Params,
    TrailV2Result,
    compressed_move_costs,
    enumerate_states_v2,
    fit_trail_v2,
    transition_cost_v2,
)


def center_state(center: Cell) -> StateV2:
    """The fixed tonal center as a v2 cell station (the tonic triad)."""
    return StateV2(
        kind="cell",
        cells=(center,),
        tones=tuple(sorted(cell_tones(center))),
        rep=center[0],
        label=cell_label(center),
    )


def candidate_centers(observations: Sequence) -> list:
    """Every plausible fixed center: both triad qualities over the observed
    tone range plus a margin (address costs grow with distance, so centers
    beyond the margin can never win)."""
    tones = [t for obs in observations for t in obs.members]
    lo, hi = min(tones) - 4, max(tones) + 4
    return [
        (root, quality)
        for root in range(lo, hi + 1)
        for quality in ("maj", "min")
    ]


def _state_shape(state: StateV2) -> tuple:
    """The station's shape identity, WITHOUT its member content.

    Member content is priced on the emission side identically in both
    models (a point-set's set description is its flat structural charge, a
    cell's is its triad-overlap score), so the address token must not carry
    the tones again — the free trail's move tokens are exactly this coarse
    (a bare flip letter, or a kind pair plus a fifths delta), and a finer
    static token would systematically compress less and bias the cusp."""
    if state.kind == "cell":
        return (state.cells[0][1],)
    if state.kind == "seventh":
        return (state.seventh,)
    if state.kind == "pair":
        return tuple(sorted((root - state.rep, quality) for root, quality in state.cells))
    return ()


def _address_token(state: StateV2, center: Cell) -> tuple:
    """The description token for one chord addressed from the fixed center.

    The token carries the station's identity RELATIVE to the center — kind,
    fifths offset, and shape — so a recurring station at the same address
    compresses under the same novelty law that compresses recurring moves
    in the free trail."""
    return (
        "addr",
        state.kind,
        state.rep - center[0],
        _state_shape(state),
    )


def static_frame_fit(
    observations: Sequence,
    params: TrailV2Params,
    center: Cell,
    layers: Optional[list] = None,
) -> dict:
    """Decode the passage against ONE fixed tonal center.

    Each chord independently takes the admissible state (same admission
    ladder and engraved-surprise guard as the free trail) minimizing
    emission plus address cost, where the address cost prices the station's
    distance from the center with the same transition table the free trail
    uses between consecutive stations. There are no move tokens and no
    momentum: the frame never moves, so nothing implies a center change.
    """
    if not observations:
        raise ValueError("no observations to fit")
    if layers is None:
        layers = [enumerate_states_v2(obs, params) for obs in observations]
    anchor = center_state(center)
    states = []
    emissions = []
    addresses = []
    for candidates in layers:
        best = None
        for state, emission in candidates:
            address = transition_cost_v2(anchor, state, params)
            key = (
                emission + address,
                state.kind,
                state.cells,
                state.tones,
            )
            if best is None or key < best[0]:
                best = (key, state, emission, address)
        _, state, emission, address = best
        states.append(state)
        emissions.append(emission)
        addresses.append(address)
    # The opening station is free (emission only) in both models; every
    # later chord pays one address token, novelty-compressed like moves.
    tokens = [_address_token(state, center) for state in states[1:]]
    base_costs = [
        params.bit_cost + address for address in addresses[1:]
    ]
    token_costs = compressed_move_costs(tokens, base_costs, params)
    total = sum(emissions) + sum(token_costs)
    return {
        "center": center,
        "center_label": cell_label(center),
        "description_length": round(total, 6),
        "states": states,
        "emissions": emissions,
        "tokens": tokens,
        "token_costs": token_costs,
    }


def best_static_frame(observations: Sequence, params: TrailV2Params) -> dict:
    """The cheapest single fixed center, deterministically tie-broken."""
    layers = [enumerate_states_v2(obs, params) for obs in observations]
    best = None
    for center in candidate_centers(observations):
        fit = static_frame_fit(observations, params, center, layers=layers)
        key = (fit["description_length"], center[0], center[1])
        if best is None or key < best[0]:
            best = (key, fit)
    return best[1]


def cusp_metric(
    observations: Sequence,
    params: Optional[TrailV2Params] = None,
    free_result: Optional[TrailV2Result] = None,
) -> dict:
    """The cusp metric for one passage.

    (static-frame description length minus free-trail description length)
    per chord: positive favors the journey (neo-Riemannian) reading, zero is
    the exact cusp, negative means a single key frame suffices.
    """
    params = params or TrailV2Params()
    if free_result is None:
        free_result = fit_trail_v2(observations, params=params)
    static = best_static_frame(observations, params)
    n = len(observations)
    free_dl = round(free_result.total_cost, 6)
    static_dl = static["description_length"]
    return {
        "n_chords": n,
        "free_description_length": free_dl,
        "static_description_length": static_dl,
        "static_center": static["center"],
        "static_center_label": static["center_label"],
        "cusp_total": round(static_dl - free_dl, 6),
        "cusp_per_chord": round((static_dl - free_dl) / n, 6),
    }
