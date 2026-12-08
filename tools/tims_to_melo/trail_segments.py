#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Tonal-bookend segmentation: functional bookends, trail interior, seams.

Owner refinement of 2026-08-06. Pieces highly explained by the
neo-Riemannian journey reading usually START — and sometimes END — with
fully tonal sections. When that bookend pattern is observed, the piece must
NOT be notated entirely in trail notation: the tonal bookends get ordinary
functional notation measured from one home center, trail notation is
confined to the interior, and explicit seam markers record each switch.
This matches the literature's double-syntax finding (Cohn's observation
that a diatonic and a chromatic syntax coexist in one piece; the derived
heuristic: narrate the frame functionally and the interior
transformationally, switching at reported seams).

Mechanism, in plain English:

- The passage is profiled by the CUSP METRIC (static-frame description
  length minus free-trail description length, per chord; positive favors
  the journey reading) over sliding windows of ten chords with fifty
  percent overlap.
- A window at or above the seam threshold (default +0.0083 per chord, the
  literature-anchored cutoff of research/tims_to_melopresto/reports/
  nrt-cusp-calibration.md, overridable) is JOURNEY-SIDE; below it,
  FRAME-SIDE.
- The maximal prefix of rows covered only by frame-side windows is the
  OPENING TONAL BOOKEND; the maximal suffix likewise is the CLOSING
  bookend; everything between is the TRAIL INTERIOR. If no window is
  journey-side the whole passage is ONE functional segment and no trail is
  emitted; if every window is journey-side the whole passage is one trail
  segment and no bookends exist.
- A tonal-bookend segment is notated as ordinary MeloPresto chord names measured
  from the segment's single best home center (the cheapest static frame for
  that segment alone): NO flip operators, NO journey claims. An interior
  segment is notated as a trail per the canonical v0.1 grammar (section 9).
- An explicit SEAM MARKER between segments records the crossing location
  (row, measure number, and onset when known) and the frame handoff — the
  home center left behind at the departure, the home center returned to at
  the return.
- CHORD-EXACT SEAM REFINEMENT (ruling 21a with the owner's rider of
  2026-08-06: seams are about to be published measure-exact by naming all
  chords near them, so they must be exact to the chord): the window rule
  above resolves a seam only to the window stride, so a second per-chord
  pass walks the bracket between the last frame-side window and the first
  journey-side window (and its mirror at the return) chord by chord. For
  each candidate split point, the cost of [bookend up to the split] plus
  [trail from the split] is computed with the same description-length
  machinery, and the seam goes at the split minimizing total cost; ties
  resolve toward the bookend so no chord is claimed for the journey
  without positive evidence. The refined seam records its exact row,
  measure, and onset, plus the stride-resolved position it moved from and
  the per-candidate costs as evidence.
- ANCHOR GLOSSES (ruling 20a of 2026-08-06): wherever a bookend's home
  center is reported or emitted, a gloss of the notated global/local key
  from the corpus labels appears beside it (for example
  `[home Mi:La5 — notated key: E minor]`); the data-driven anchor itself
  is unchanged.

Per the standing ruling 18b this segmentation is report-and-tooling level
only: no canon text is touched, and the segmented serialization (the
`[home ...]`, `[trail]`, and `[seam ...]` markers) is a report-level
wrapper around canonical station names and trail tokens, not an extension
of the canonical grammar.
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path
from typing import Optional, Sequence

from tools.tims_to_melo.source_frame import (
    interpret_global_key,
    interpret_local_key,
)
from tools.tims_to_melo.trail_cusp import (
    best_static_frame,
    candidate_centers,
    center_state,
    cusp_metric,
    static_frame_fit,
)
from tools.tims_to_melo.trail_probe import passage_observations
from tools.tims_to_melo.trail_probe_v2 import (
    TrailV2Params,
    enumerate_states_v2,
    fit_trail_v2,
    transition_cost_v2,
)
from tools.tims_to_melo.trail_tokens import (
    SEPARATOR,
    TrailTokenError,
    render_trail,
    station_name,
)

#: The calibrated seam threshold: the literature-anchored cutoff of
#: nrt-cusp-calibration.md, in cusp per chord. Windows at or above it are
#: journey-side; below it, frame-side. Overridable everywhere it is used.
SEAM_THRESHOLD_DEFAULT = 0.0083

#: Sliding-window geometry: ten chords, fifty percent overlap.
WINDOW_DEFAULT = 10
STRIDE_DEFAULT = 5


# --------------------------------------------------------------------------
# Anchor glosses (ruling 20a): spell the notated corpus key labels
# --------------------------------------------------------------------------

#: Stack-of-fifths positions of the plain letter names (C = 0).
_LETTER_NGEN = {"C": 0, "G": 1, "D": 2, "A": 3, "E": 4, "B": 5, "F": -1}
_ACCIDENTAL_WORDS = {"#": "-sharp", "b": "-flat"}
_KEY_CLAIM_RE = re.compile(r"^([A-Ga-g])([#b]*)$")


def spell_key_claim(claim: Optional[str]) -> Optional[str]:
    """Spell a corpus global-key label in plain English: `e` is E minor,
    `Eb` is E-flat major. Returns None for empty or unrecognized labels —
    the gloss reports the corpus's claim or nothing, never an invention."""
    if not claim:
        return None
    match = _KEY_CLAIM_RE.fullmatch(claim.strip())
    if match is None:
        return None
    letter, accidentals = match.groups()
    name = letter.upper() + "".join(
        _ACCIDENTAL_WORDS[mark] for mark in accidentals
    )
    mode = "major" if letter.isupper() else "minor"
    return f"{name} {mode}"


def _spell_ngen(ngen: int) -> str:
    """The letter-plus-accidentals spelling of a stack-of-fifths position
    (the inverse of the corpus key-label reading)."""
    for letter, base in _LETTER_NGEN.items():
        delta = ngen - base
        if delta % 7 == 0:
            count = delta // 7
            mark = "-sharp" if count > 0 else "-flat"
            return letter + mark * abs(count)
    raise ValueError(f"unspellable stack-of-fifths position {ngen}")


def spell_local_key(globalkey: str, local_claim: str) -> Optional[str]:
    """Spell a corpus local-key label (a Roman numeral measured from the
    global key, possibly applied) in plain English, e.g. `v` of `e` is
    B minor. Returns None when either label cannot be read."""
    try:
        tonic, mode = interpret_global_key(globalkey)
        local_tonic, local_mode = interpret_local_key(tonic, mode, local_claim)
    except (ValueError, KeyError):
        return None
    quality = "major" if local_mode == "Do-mode" else "minor"
    return f"{_spell_ngen(local_tonic)} {quality}"


def _prevailing_localkey(observations: Sequence) -> Optional[str]:
    """The most common corpus local-key label over a span (first seen wins
    ties); None when the span carries no local-key labels."""
    counts: dict = {}
    for obs in observations:
        label = getattr(obs, "localkey", "") or ""
        if label:
            counts[label] = counts.get(label, 0) + 1
    if not counts:
        return None
    return max(counts, key=lambda label: (counts[label], -list(counts).index(label)))


def _notated_key_fields(
    globalkey: Optional[str], span: Sequence
) -> dict:
    """The gloss fields for one bookend span: the spelled notated global
    key, and the span's prevailing notated local key when it differs."""
    spelled_global = spell_key_claim(globalkey)
    if spelled_global is None:
        return {"notated_key": None, "notated_local_key": None}
    local_label = _prevailing_localkey(span)
    local_field = None
    if local_label is not None:
        spelled_local = spell_local_key(globalkey, local_label)
        if spelled_local is not None and spelled_local != spelled_global:
            local_field = {"label": local_label, "spelled": spelled_local}
    return {"notated_key": spelled_global, "notated_local_key": local_field}


def _gloss_text(fields: dict) -> str:
    """The inline gloss appended beside a home center, or empty."""
    if fields.get("notated_key") is None:
        return ""
    text = f" — notated key: {fields['notated_key']}"
    local = fields.get("notated_local_key")
    if local is not None:
        text += f", local key {local['label']} ({local['spelled']})"
    return text


# --------------------------------------------------------------------------
# The windowed cusp profile
# --------------------------------------------------------------------------


def window_starts(n_rows: int, window: int, stride: int) -> list:
    """Window start rows: every `stride`, clamped so the tail is covered."""
    if n_rows <= window:
        return [0]
    starts = list(range(0, n_rows - window + 1, stride))
    if starts[-1] != n_rows - window:
        starts.append(n_rows - window)
    return starts


def windowed_cusp_profile(
    observations: Sequence,
    params: Optional[TrailV2Params] = None,
    window: int = WINDOW_DEFAULT,
    stride: int = STRIDE_DEFAULT,
) -> list:
    """The cusp metric over sliding windows, one record per window."""
    params = params or TrailV2Params()
    n = len(observations)
    profile = []
    for index, start in enumerate(window_starts(n, window, stride)):
        end = min(start + window, n) - 1
        span = observations[start : end + 1]
        metric = cusp_metric(span, params=params)
        profile.append(
            {
                "window_index": index,
                "row_interval": [start, end],
                "mn_range": [span[0].mn, span[-1].mn],
                "n_chords": metric["n_chords"],
                "cusp_per_chord": metric["cusp_per_chord"],
                "free_description_length": metric["free_description_length"],
                "static_description_length": metric["static_description_length"],
                "static_center_label": metric["static_center_label"],
            }
        )
    return profile


# --------------------------------------------------------------------------
# Bookend detection
# --------------------------------------------------------------------------


def detect_bookends(
    profile: Sequence[dict], n_rows: int, threshold: float
) -> dict:
    """Row spans of the opening bookend, interior, and closing bookend.

    A row belongs to the opening bookend when every window containing it is
    frame-side (below the threshold); the bookend is therefore the rows
    strictly before the first journey-side window's start. Symmetrically
    the closing bookend is the rows strictly after the last journey-side
    window's end. Either bookend may be empty; when no window is
    journey-side the whole passage is functional, and when every window is
    journey-side the whole passage is trail.
    """
    journey = [
        record for record in profile if record["cusp_per_chord"] >= threshold
    ]
    if not journey:
        return {
            "pattern": "all_functional",
            "opening": [0, n_rows - 1],
            "interior": None,
            "closing": None,
            "departure_window": None,
            "return_window": None,
        }
    first = journey[0]
    last = journey[-1]
    opening_end = first["row_interval"][0] - 1
    closing_start = last["row_interval"][1] + 1
    if opening_end < 0 and closing_start > n_rows - 1:
        return {
            "pattern": "all_trail",
            "opening": None,
            "interior": [0, n_rows - 1],
            "closing": None,
            "departure_window": None,
            "return_window": None,
        }
    return {
        "pattern": "bookends",
        "opening": [0, opening_end] if opening_end >= 0 else None,
        "interior": [max(0, opening_end + 1), min(n_rows - 1, closing_start - 1)],
        "closing": [closing_start, n_rows - 1]
        if closing_start <= n_rows - 1
        else None,
        "departure_window": first,
        "return_window": last,
    }


# --------------------------------------------------------------------------
# Chord-exact seam refinement (ruling 21a with the owner's rider)
# --------------------------------------------------------------------------


def choose_split(candidates: Sequence[dict], direction: str) -> int:
    """The chosen split among per-candidate costs; ties toward the bookend.

    A split at row s means the bookend side ends just before s at a
    departure (so a LARGER s keeps more chords in the bookend) and begins
    exactly at s at a return (so a SMALLER s claims more chords for the
    bookend). On a total-cost tie the bookend wins the chord either way —
    no chord is claimed for the journey without positive evidence.
    """
    if direction not in ("departure", "return"):
        raise ValueError(f"unknown seam direction {direction!r}")
    best = None
    for candidate in candidates:
        cost = round(candidate["total_cost"], 6)
        toward_bookend = (
            -candidate["row_index"]
            if direction == "departure"
            else candidate["row_index"]
        )
        key = (cost, toward_bookend)
        if best is None or key < best[0]:
            best = (key, candidate["row_index"])
    if best is None:
        raise ValueError("no split candidates")
    return best[1]


def _best_static_dl(
    observations: Sequence,
    params: TrailV2Params,
    layers: Sequence,
    start: int,
    end: int,
    charge_opening: bool = False,
) -> tuple:
    """The cheapest single-center static description length of a row span,
    reusing pre-enumerated per-chord state layers.

    With `charge_opening` the span's FIRST chord also pays its address
    token from the center, instead of riding free. The free-opening
    convention exists for standalone-span fairness (both models get one
    free opening); a closing bookend entered through a return seam has its
    home frame PRE-DECLARED by the seam marker (`returns to home B`), so
    its first chord is an ordinary address like every other bookend chord.
    Without the charge, one arbitrary chord — however far from the home
    center — slides into the closing bookend free at every candidate
    split, and seam refinement can be off by exactly one chord.
    """
    span = observations[start : end + 1]
    span_layers = layers[start : end + 1]
    best = None
    for center in candidate_centers(span):
        fit = static_frame_fit(span, params, center, layers=span_layers)
        cost = fit["description_length"]
        opening_charge = 0.0
        if charge_opening:
            opening_charge = params.bit_cost + transition_cost_v2(
                center_state(center), fit["states"][0], params
            )
            cost = round(cost + opening_charge, 6)
        key = (cost, center[0], center[1])
        if best is None or key < best[0]:
            best = (key, cost, round(opening_charge, 6))
    return best[1], best[2]


def _trail_dl(
    observations: Sequence, params: TrailV2Params, start: int, end: int
) -> float:
    """The free-trail description length of a row span."""
    return round(
        fit_trail_v2(observations[start : end + 1], params=params).total_cost, 6
    )


def refine_seam(
    observations: Sequence,
    params: TrailV2Params,
    layers: Sequence,
    direction: str,
    bracket: Sequence[int],
    bookend_far: int,
    interior_far: int,
    stride_resolved: int,
) -> dict:
    """Walk one seam bracket chord by chord and pick the exact split.

    For a departure, a split at row s prices the opening bookend
    [bookend_far .. s-1] as one static frame plus the trail [s ..
    interior_far]; for a return, the trail [interior_far .. s-1] plus the
    closing bookend [s .. bookend_far], whose first chord pays its address
    from the home center the seam returns to (see `_best_static_dl`). The
    seam goes at the split minimizing total cost, ties toward the bookend.
    When the bracket is empty the stride-resolved split stands, recorded
    as such.
    """
    lo, hi = bracket
    if lo > hi:
        return {
            "row_index": stride_resolved,
            "bracket": [lo, hi],
            "candidates": [],
            "stride_resolved_row_index": stride_resolved,
            "moved": False,
        }
    candidates = []
    for split in range(lo, hi + 1):
        if direction == "departure":
            bookend_cost, opening_charge = _best_static_dl(
                observations, params, layers, bookend_far, split - 1
            )
            trail_cost = _trail_dl(observations, params, split, interior_far)
        else:
            trail_cost = _trail_dl(observations, params, interior_far, split - 1)
            bookend_cost, opening_charge = _best_static_dl(
                observations,
                params,
                layers,
                split,
                bookend_far,
                charge_opening=True,
            )
        candidates.append(
            {
                "row_index": split,
                "bookend_cost": round(bookend_cost, 6),
                "bookend_opening_charge": opening_charge,
                "trail_cost": round(trail_cost, 6),
                "total_cost": round(bookend_cost + trail_cost, 6),
            }
        )
    chosen = choose_split(candidates, direction)
    return {
        "row_index": chosen,
        "bracket": [lo, hi],
        "candidates": candidates,
        "stride_resolved_row_index": stride_resolved,
        "moved": chosen != stride_resolved,
    }


def refine_bookend_plan(
    observations: Sequence,
    plan: dict,
    params: TrailV2Params,
    window: int,
    stride: int,
) -> dict:
    """Refine a stride-resolved bookend plan to chord-exact seams.

    The bracket walked is the genuine ambiguity zone between the last
    frame-side window and the first journey-side window: the rows covered
    by BOTH. At a departure, those are the first journey-side window's
    first `window - stride` rows, so the split walks from the
    stride-resolved seam (all ambiguous rows to the journey) to one past
    the overlap (all ambiguous rows to the bookend); the return bracket is
    the mirror. Rows outside the zone are covered only by frame-side (or
    only journey-side) windows and already carry unambiguous window
    evidence. The departure is refined first against the stride-resolved
    interior end; the return then uses the refined interior start. Both
    bookends keep at least one chord, as does the interior.
    """
    if plan["pattern"] != "bookends":
        return plan
    layers = [enumerate_states_v2(obs, params) for obs in observations]
    interior_start, interior_end = plan["interior"]
    refined = dict(plan)
    refinements: dict = {"departure": None, "return": None}
    if plan["opening"] is not None:
        window_start = plan["departure_window"]["row_interval"][0]
        bracket = [
            max(plan["opening"][0] + 1, window_start),
            min(interior_end, window_start + window - stride),
        ]
        refinement = refine_seam(
            observations,
            params,
            layers,
            "departure",
            bracket,
            bookend_far=plan["opening"][0],
            interior_far=interior_end,
            stride_resolved=interior_start,
        )
        refinements["departure"] = refinement
        interior_start = refinement["row_index"]
        refined["opening"] = [plan["opening"][0], interior_start - 1]
    if plan["closing"] is not None:
        window_end = plan["return_window"]["row_interval"][1]
        bracket = [
            max(interior_start + 1, window_end + 1 - (window - stride)),
            min(plan["closing"][1], window_end + 1),
        ]
        refinement = refine_seam(
            observations,
            params,
            layers,
            "return",
            bracket,
            bookend_far=plan["closing"][1],
            interior_far=interior_start,
            stride_resolved=plan["closing"][0],
        )
        refinements["return"] = refinement
        interior_end = refinement["row_index"] - 1
        refined["closing"] = [refinement["row_index"], plan["closing"][1]]
    refined["interior"] = [interior_start, interior_end]
    refined["refinements"] = refinements
    return refined


# --------------------------------------------------------------------------
# Segment emission
# --------------------------------------------------------------------------


def _mn_range(observations: Sequence, interval: Sequence[int]) -> list:
    return [observations[interval[0]].mn, observations[interval[1]].mn]


def _bookend_segment(
    observations: Sequence,
    interval: Sequence[int],
    role: str,
    params: TrailV2Params,
    globalkey: Optional[str] = None,
) -> dict:
    """One tonal bookend: ordinary MeloPresto chord names measured from the
    segment's single best home center. No flip operators, no journey
    claims, no move tokens — the frame stands still by construction. Per
    ruling 20a the notated corpus key is glossed beside the home center;
    the data-driven anchor itself is unchanged."""
    span = observations[interval[0] : interval[1] + 1]
    frame = best_static_frame(span, params)
    center = frame["center"]
    names = []
    refusals = []
    for offset, (state, obs) in enumerate(zip(frame["states"], span)):
        try:
            names.append(station_name(state, obs.bass))
        except TrailTokenError as error:
            names.append("(refused)")
            refusals.append(
                {"row_index": interval[0] + offset, "reason": str(error)}
            )
    return {
        "kind": "tonal_bookend",
        "role": role,
        "row_interval": list(interval),
        "mn_range": _mn_range(observations, interval),
        "n_chords": len(span),
        "home_center": list(center),
        "home_center_label": station_name(center_state(center)),
        **_notated_key_fields(globalkey, span),
        "chord_names": names,
        "name_refusals": refusals,
        "trail_tokens": None,
        "token_string": SEPARATOR.join(names),
    }


def _interior_segment(
    observations: Sequence,
    interval: Sequence[int],
    role: str,
    params: TrailV2Params,
) -> dict:
    """One trail interior, notated per the canonical v0.1 grammar."""
    span = observations[interval[0] : interval[1] + 1]
    result = fit_trail_v2(span, params=params)
    try:
        tokens = render_trail(result)
        refusal = None
    except TrailTokenError as error:
        tokens = None
        refusal = str(error)
    classification = result.classification
    return {
        "kind": "trail_interior",
        "role": role,
        "row_interval": list(interval),
        "mn_range": _mn_range(observations, interval),
        "n_chords": len(span),
        "trail_tokens": tokens,
        "trail_token_refusal": refusal,
        "trail_type": classification["type"],
        "net_displacement_fifths": classification["net_displacement"],
        "token_string": tokens if tokens is not None else "(token refusal)",
        "states": [state.label for state in result.states],
    }


def _seam(
    observations: Sequence,
    row_index: int,
    direction: str,
    bookend: dict,
    trigger_window: Optional[dict],
    refinement: Optional[dict] = None,
) -> dict:
    """An explicit seam marker: the exact crossing location (row, measure,
    onset), the frame handoff glossed with the notated key (ruling 20a),
    and the chord-exact refinement evidence (ruling 21a rider)."""
    in_range = 0 <= row_index < len(observations)
    mn = observations[row_index].mn if in_range else None
    onset = (getattr(observations[row_index], "onset", "") or None) if in_range else None
    marker = {
        "row_index": row_index,
        "mn": mn,
        "onset": onset,
        "direction": direction,
        "home_center_label": bookend["home_center_label"],
        "notated_key": bookend.get("notated_key"),
        "notated_local_key": bookend.get("notated_local_key"),
        "window_index": trigger_window["window_index"] if trigger_window else None,
        "window_cusp_per_chord": (
            trigger_window["cusp_per_chord"] if trigger_window else None
        ),
    }
    if refinement is not None:
        marker["stride_resolved_row_index"] = refinement[
            "stride_resolved_row_index"
        ]
        marker["moved"] = refinement["moved"]
        marker["refinement"] = {
            "bracket": refinement["bracket"],
            "candidates": refinement["candidates"],
        }
    return marker


def _seam_text(seam: dict) -> str:
    place = f"row {seam['row_index']}"
    where = []
    if seam["mn"] is not None:
        where.append(f"m. {seam['mn']}")
    if seam.get("onset"):
        where.append(f"onset {seam['onset']}")
    if where:
        place += f" ({', '.join(where)})"
    gloss = _gloss_text(seam)
    if seam["direction"] == "departure":
        return f"[seam {place}: leaves home {seam['home_center_label']}{gloss}]"
    return f"[seam {place}: returns to home {seam['home_center_label']}{gloss}]"


def _segment_text(segment: dict) -> str:
    if segment["kind"] == "tonal_bookend":
        gloss = _gloss_text(segment)
        return (
            f"[home {segment['home_center_label']}{gloss}] "
            f"{segment['token_string']}"
        )
    return f"[trail] {segment['token_string']}"


def render_segmented(segments: Sequence[dict], seams: Sequence[dict]) -> str:
    """The full segmented token string: segments interleaved with seams."""
    parts = []
    remaining = list(seams)
    for index, segment in enumerate(segments):
        parts.append(_segment_text(segment))
        if index < len(segments) - 1 and remaining:
            parts.append(_seam_text(remaining.pop(0)))
    return " ".join(parts)


def segment_passage(
    observations: Sequence,
    params: Optional[TrailV2Params] = None,
    threshold: float = SEAM_THRESHOLD_DEFAULT,
    window: int = WINDOW_DEFAULT,
    stride: int = STRIDE_DEFAULT,
    globalkey: Optional[str] = None,
) -> dict:
    """Segment one passage into tonal bookends and a trail interior.

    Returns the windowed profile, the segments in passage order, the
    chord-exact seam markers between them (ruling 21a rider: the
    stride-resolved seams are refined chord by chord before any segment is
    emitted), and the full segmented token string with notated-key glosses
    beside every home center when `globalkey` carries the corpus label
    (ruling 20a).
    """
    if not observations:
        raise ValueError("no observations to segment")
    params = params or TrailV2Params()
    profile = windowed_cusp_profile(observations, params, window, stride)
    plan = detect_bookends(profile, len(observations), threshold)
    plan = refine_bookend_plan(observations, plan, params, window, stride)
    segments = []
    seams = []
    if plan["pattern"] == "all_functional":
        segments.append(
            _bookend_segment(
                observations, plan["opening"], "whole", params, globalkey
            )
        )
    elif plan["pattern"] == "all_trail":
        segments.append(
            _interior_segment(observations, plan["interior"], "whole", params)
        )
    else:
        opening = closing = None
        refinements = plan.get("refinements", {})
        if plan["opening"] is not None:
            opening = _bookend_segment(
                observations, plan["opening"], "opening", params, globalkey
            )
            segments.append(opening)
        interior_role = "interior" if (plan["opening"] or plan["closing"]) else "whole"
        segments.append(
            _interior_segment(observations, plan["interior"], interior_role, params)
        )
        if plan["closing"] is not None:
            closing = _bookend_segment(
                observations, plan["closing"], "closing", params, globalkey
            )
            segments.append(closing)
        if opening is not None:
            seams.append(
                _seam(
                    observations,
                    plan["interior"][0],
                    "departure",
                    opening,
                    plan["departure_window"],
                    refinements.get("departure"),
                )
            )
        if closing is not None:
            seams.append(
                _seam(
                    observations,
                    plan["closing"][0],
                    "return",
                    closing,
                    plan["return_window"],
                    refinements.get("return"),
                )
            )
    return {
        "schema_version": "melo-trail-segments/v2",
        "n_chords": len(observations),
        "threshold": threshold,
        "window": window,
        "stride": stride,
        "notated_global_key": globalkey,
        "pattern": plan["pattern"],
        "windows": profile,
        "segments": segments,
        "seams": seams,
        "segmented_token_string": render_segmented(segments, seams),
    }


# --------------------------------------------------------------------------
# Naming candidates under segmentation
# --------------------------------------------------------------------------


def segmented_naming_candidates(
    observations: Sequence,
    segmented: dict,
    residue_indices: Sequence[int],
    residue_locations: Sequence[str],
    params: Optional[TrailV2Params] = None,
) -> list:
    """The naming candidate each residue chord takes under segmentation.

    A residue chord inside a tonal bookend takes a FUNCTIONAL name (no
    journey claim) only when its static-frame station is a cell, pair, or
    seventh; a corridor stack or point-set station keeps the rule-17
    documented-unknown ?@ form and an off-field chord keeps its honest
    refusal, exactly per the fleet's candidate policy — segmentation must
    not promote a station the fleet deliberately refused to claim a map
    role for. A residue chord inside the trail interior keeps a
    trail-derived candidate. Candidates only, exactly as in the fleet — no
    adjudication records; the owner rules later. Imported lazily from the
    fleet module to avoid an import cycle at module load."""
    from tools.tims_to_melo.trail_fleet import naming_candidate

    params = params or TrailV2Params()
    candidates = []
    for local_index, location in zip(residue_indices, residue_locations):
        segment = next(
            seg
            for seg in segmented["segments"]
            if seg["row_interval"][0] <= local_index <= seg["row_interval"][1]
        )
        obs = observations[local_index]
        if segment["kind"] == "tonal_bookend":
            span = observations[
                segment["row_interval"][0] : segment["row_interval"][1] + 1
            ]
            frame = best_static_frame(span, params)
            state = frame["states"][local_index - segment["row_interval"][0]]
            candidate = naming_candidate(state, obs)
            if candidate["form"] == "station_frame":
                candidate["form"] = "functional_frame"
            candidates.append(
                {
                    "source_location": location,
                    "dcml_label": obs.label,
                    "mn": obs.mn,
                    "passage_index": local_index,
                    "segment_kind": "tonal_bookend",
                    "home_center_label": segment["home_center_label"],
                    "notated_key": segment.get("notated_key"),
                    "notated_local_key": segment.get("notated_local_key"),
                    **candidate,
                }
            )
        else:
            span = observations[
                segment["row_interval"][0] : segment["row_interval"][1] + 1
            ]
            result = fit_trail_v2(span, params=params)
            state = result.states[local_index - segment["row_interval"][0]]
            candidates.append(
                {
                    "source_location": location,
                    "dcml_label": obs.label,
                    "mn": obs.mn,
                    "passage_index": local_index,
                    "segment_kind": "trail_interior",
                    **naming_candidate(state, obs),
                }
            )
    return candidates


# --------------------------------------------------------------------------
# CLI: re-emit the fleet segmented, and segment whole pieces
# --------------------------------------------------------------------------


def _segment_fleet(args, params: TrailV2Params) -> list:
    """Re-emit every fleet passage segmented, one JSON per passage."""
    from tools.tims_to_melo.trail_fleet import build_passages, passages_from_artifacts

    if getattr(args, "refit_dir", None) is not None:
        passages = passages_from_artifacts(
            args.source_root, args.adjudications, args.refit_dir
        )
    else:
        detail = json.loads(args.detail.read_text(encoding="utf-8"))
        passages = build_passages(
            args.source_root, args.adjudications, detail, args.context
        )
    written = []
    for passage in passages:
        observations = passage["observations"]
        segmented = segment_passage(
            observations,
            params=params,
            threshold=args.threshold,
            window=args.window,
            stride=args.stride,
            globalkey=passage["meta"].get("globalkey"),
        )
        segmented["composition"] = passage["composition"]
        segmented["row_interval"] = list(passage["row_interval"])
        segmented["mn_range"] = list(passage["mn_range"])
        segmented["naming_candidates_segmented"] = segmented_naming_candidates(
            observations,
            segmented,
            passage["residue_indices"],
            passage["residue_locations"],
            params,
        )
        name = (
            f"{passage['subcorpus']}__{passage['piece']}"
            f"__rows{passage['row_interval'][0]}-{passage['row_interval'][1]}.json"
        )
        (args.out_dir / name).write_text(
            json.dumps(segmented, ensure_ascii=False, indent=1, default=str)
            + "\n",
            encoding="utf-8",
        )
        written.append(name)
    return written


def _segment_whole_pieces(args, params: TrailV2Params) -> list:
    """Segment whole pieces (or explicit measure spans) named on the CLI."""
    written = []
    for spec in args.piece or []:
        parts = spec.split(":")
        subcorpus, piece = parts[0], parts[1]
        mm_range = None
        if len(parts) > 2 and parts[2]:
            lo, hi = parts[2].split("-")
            mm_range = (int(lo), int(hi))
        observations, meta = passage_observations(
            args.source_root, subcorpus, piece, mm_range, 0, args.adjudications
        )
        segmented = segment_passage(
            observations,
            params=params,
            threshold=args.threshold,
            window=args.window,
            stride=args.stride,
            globalkey=meta.get("globalkey"),
        )
        segmented["composition"] = f"{subcorpus}/{piece}"
        segmented["mm_range_requested"] = list(mm_range) if mm_range else None
        tag = f"mm{mm_range[0]}-{mm_range[1]}" if mm_range else "whole"
        name = f"whole__{subcorpus}__{piece}__{tag}.json"
        (args.out_dir / name).write_text(
            json.dumps(segmented, ensure_ascii=False, indent=1, default=str)
            + "\n",
            encoding="utf-8",
        )
        written.append(name)
    return written


def main(argv: Optional[list] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--adjudications", type=Path, default=None)
    parser.add_argument("--detail", type=Path, default=None,
                        help="data-chain-audit detail.json; segments the "
                        "residue fleet when given")
    parser.add_argument("--refit-dir", type=Path, default=None,
                        help="prior fleet out-dir; segment its recorded "
                        "passages (registered refit protocol of 2026-08-11)")
    parser.add_argument("--piece", action="append", default=None,
                        help="subcorpus:piece[:lo-hi] to segment whole (or "
                        "over the given measure span); repeatable")
    parser.add_argument("--out-dir", type=Path, required=True)
    parser.add_argument("--context", type=int, default=4)
    parser.add_argument("--window", type=int, default=WINDOW_DEFAULT)
    parser.add_argument("--stride", type=int, default=STRIDE_DEFAULT)
    parser.add_argument("--threshold", type=float, default=SEAM_THRESHOLD_DEFAULT)
    args = parser.parse_args(argv)
    params = TrailV2Params()
    args.out_dir.mkdir(parents=True, exist_ok=True)
    written = []
    if args.detail is not None or args.refit_dir is not None:
        written += _segment_fleet(args, params)
    written += _segment_whole_pieces(args, params)
    print(f"wrote {len(written)} segmented reports to {args.out_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
