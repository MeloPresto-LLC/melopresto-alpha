#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The residue trail fleet and the literature-anchored cusp calibration.

Owner rulings 17b (modified) and 18b of 2026-08-06. This module:

- enumerates the workable residue chords from the data-chain-audit detail
  file (excluding the owner-excused Schulhoff suite), and builds passages
  as each residue chord's row plus four context chords on each side, merged
  whenever the context windows touch;
- computes the cusp metric (`tools.tims_to_melo.trail_cusp`) for the eight
  literature-attested calibration passages, the two diatonic controls, and
  every residue passage;
- carries the literature panel — each composition's published verdict on
  whether a neo-Riemannian (journey) reading applies — so the cusp ordering
  can be checked against the literature and a cutoff placed between the
  APPLICABLE and INAPPLICABLE anchors;
- runs probe v2 over every residue passage and emits, per passage, the
  fitted trail tokens, type, legs, net displacement, corridor transits,
  seams and pattern breaks, the cusp value, the literature verdict, and the
  NAMING CANDIDATES the trail implies for each residue chord. Candidates
  only: per ruling 17b trails are delivered ungraded, and this module never
  writes adjudication records — the owner rules later.

Trail-type names (plain English for the v0.1 taxonomy): (a) closed circuit
in window, (b) closed circuit with excursion, (c) drift, open. The
taxonomy's (d) hybrid never emerges from the v2 classifier (its open note
records the kinship instead), so it is reported only if a future classifier
emits it.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Optional, Sequence

from tools.tims_to_melo.nrt_applicability import score_passage
from tools.tims_to_melo.trail_cusp import cusp_metric
from tools.tims_to_melo.trail_probe import Observation, passage_observations
from tools.tims_to_melo.trail_probe_v2 import (
    detect_torus_orbits,
    torus_token,
    StateV2,
    TrailV2Params,
    fit_trail_v2,
    result_payload,
)
from tools.tims_to_melo.trail_tokens import (
    TrailTokenError,
    _pointset_name,
    render_trail,
    station_name,
)

SCHULHOFF_SUBCORPUS = "schulhoff_suite_dansante_en_jazz"

#: Plain-English names for the v0.1 trail-type taxonomy.
TRAIL_TYPE_NAMES = {
    "a": "closed circuit in window",
    "b": "closed circuit with excursion",
    "c": "drift",
    "d": "hybrid",
    "open": "open",
}

#: The eight literature-attested calibration passages and two diatonic
#: controls, verbatim from the NRT-applicability calibration study
#: (research/tims_to_melopresto/reports/nrt-applicability-calibration.md and
#: Temp/nrt-calibration/compute_calibration.py).
CALIBRATION_PASSAGES = (
    ("schubert_n07", "schubert_winterreise", "n07", ((1, 54),), "Lewin 1982"),
    (
        "liszt_tarantella",
        "liszt_pelerinage",
        "162.03_Tarantella_da_Guillaume_Louis_Cottrau._Presto_e_canzone_napolitana",
        ((310, 335),),
        "Fankhauser/Baker planing",
    ),
    (
        "liszt_dante",
        "liszt_pelerinage",
        "161.07_Apres_une_lecture_du_Dante",
        ((155, 170), (328, 342)),
        "Yeagley 1994 whole-tone revolving door",
    ),
    (
        "chopin_op56n3",
        "chopin_mazurkas",
        "BI153-3op56-3",
        ((170, 224),),
        "Leichtentritt/Longyear",
    ),
    (
        "grieg_op68n06",
        "grieg_lyric_pieces",
        "op68n06",
        ((55, 70), (128, 142)),
        "the ?@ waltz passage",
    ),
    (
        "medtner_op34n03",
        "medtner_tales",
        "op34n03",
        ((49, 62),),
        "Markson fifths-chain",
    ),
    (
        "ravel_jeux_deau",
        "ravel_piano",
        "Ravel_-_Jeux_dEau",
        ((62, 72),),
        "Baur planing streams",
    ),
    (
        "grieg_op54n05",
        "grieg_lyric_pieces",
        "op54n05",
        ((25, 35), (160, 167)),
        "adopted So:m3-cubed viio7/#VII passages",
    ),
)

DIATONIC_CONTROLS = (
    ("bach_bwv1001_adagio", "bach_solo", "BWV1001_01_Adagio", None,
     "plain diatonic control: opening 16 chord rows"),
    ("corelli_op01n01a", "corelli", "op01n01a", None,
     "plain diatonic control: opening 16 chord rows"),
)

#: The literature panel: composition -> (verdict, evidence source). The
#: memberships of APPLICABLE, SPLIT, BOTH_AND, and INAPPLICABLE are the
#: owner's (ruling of 2026-08-06); everything else is SILENT. Where a saved
#: sweep carries testimony the owner did not classify, the note records it
#: honestly without promoting the composition into an anchor class.
LITERATURE_PANEL = {
    "liszt_pelerinage/161.07_Apres_une_lecture_du_Dante": (
        "APPLICABLE",
        "Yeagley 1994: the exact measures as a nonfunctional whole-tone "
        "revolving door (oob-examination.md)",
    ),
    "liszt_pelerinage/162.03_Tarantella_da_Guillaume_Louis_Cottrau."
    "_Presto_e_canzone_napolitana": (
        "APPLICABLE",
        "Fankhauser 2024 / Baker 2005 planing; rule-17 ?@ names adopted",
    ),
    "ravel_piano/Ravel_-_Jeux_dEau": (
        "APPLICABLE",
        "Baur 1999 and Fodor 2022: superimposed planing streams "
        "(phase2-literature-sweep.md)",
    ),
    "bartok_bagatelles/op06n01": (
        "APPLICABLE",
        "Bartok 1945 (composer's own testimony) and Antokoletz's "
        "modal-linear reading (oob-examination.md)",
    ),
    "bartok_bagatelles/op06n02": (
        "APPLICABLE",
        "Antokoletz 1984: tonal functions obscured; no source reads a "
        "tonicization at any locus (phase2-literature-sweep.md)",
    ),
    "bartok_bagatelles/op06n09": (
        "APPLICABLE",
        "Woodward 1981 reads No. 9 as atonal set construction "
        "(phase2-literature-sweep.md)",
    ),
    "bartok_bagatelles/op06n11": (
        "APPLICABLE",
        "Antokoletz 1984; the opening chords are unanimously fourth-chords "
        "(phase2-literature-sweep.md)",
    ),
    "bartok_bagatelles/op06n12": (
        "APPLICABLE",
        "Antokoletz 1984: collections divorced from traditional tonal "
        "functions (phase2-literature-sweep.md)",
    ),
    "bartok_bagatelles/op06n14": (
        "APPLICABLE",
        "Antokoletz 1984; Bartok's key-signature 'jest' testimony "
        "(phase2-literature-sweep.md)",
    ),
    "medtner_tales/op34n03": (
        "APPLICABLE",
        "Markson 2017 pp. 65-76: one linear fifths-chain, the seam as "
        "deliberate notational misdirection (oob-examination.md)",
    ),
    "medtner_tales/op35n04": (
        "APPLICABLE",
        "Markson 2017 pp. 91-93: tritone axis in an octatonic-tinged "
        "linear span (oob-examination.md)",
    ),
    "chopin_mazurkas/BI153-3op56-3": (
        "SPLIT",
        "Leichtentritt 1921 hears a functional tonicized Neapolitan; "
        "Longyear 1969 prints the piece as his textbook example of "
        "non-functional harmony (oob-examination.md)",
    ),
    "schubert_winterreise/n07": (
        "BOTH_AND",
        "Lewin 1982 and Newcomb 1986: a functional frame with real "
        "applied-dominant excursions (phase2-literature-sweep.md)",
    ),
    "bach_solo/BWV1001_01_Adagio": ("INAPPLICABLE", "plain diatonic control"),
    "corelli/op01n01a": ("INAPPLICABLE", "plain diatonic control"),
}

#: Sweep testimony the owner did NOT classify into the panel (kept as
#: annotations on SILENT rows; findings, not anchors).
SILENT_ANNOTATIONS = {
    "medtner_tales/op26n03": (
        "Markson 2017: one functional dominant ninth whose fifth "
        "oscillates (a FUNCTIONAL reading, unclassified by the owner)"
    ),
    "liszt_pelerinage/161.02_Il_Pensieroso": (
        "Davidson 2008: a functional flat-IV by secondary mixture "
        "(a FUNCTIONAL smoking gun, unclassified by the owner)"
    ),
    "liszt_pelerinage/161.04_Sonetto_47_del_Petrarca": (
        "Pesce/van der Merwe/Chen structural-linear readings versus "
        "Fowler's functional frame (published disagreement, unclassified)"
    ),
    "cpe_bach_keyboard/wq117n13": (
        "Bernardy 2020 and Richards 2001: linear thoroughbass events, "
        "resolution melodic not harmonic (nonfunctional-leaning testimony, "
        "unclassified by the owner)"
    ),
    "beethoven_piano_sonatas/17-1": (
        "Tovey 1931: pause-chords of unresolved dominant preparation, "
        "notation-of-convenience (functional-frame testimony)"
    ),
    "beethoven_piano_sonatas/18-4": (
        "Tovey 1931: sequence step in C-flat minor written as B minor for "
        "convenience (functional-frame testimony)"
    ),
    "mendelssohn_quartets/06op80c": (
        "Taylor 2023: crisis eruption in the distant key of B major "
        "(tonicization testimony)"
    ),
    "schubert_winterreise/n04": (
        "Youens 1991: cadence-evading deceptive diminished sevenths inside "
        "prolonged A-flat (functional-frame testimony)"
    ),
    "grieg_lyric_pieces/op68n03": (
        "Taylor 2017 reads the D-flat episode as semitonal displacement "
        "(suggestive linear; measure-level silence)"
    ),
    "grieg_lyric_pieces/op71n03": (
        "Schjelderup-Ebbe 1953: bi-tonal layering; Loesti 2008 parallel "
        "chromatic-scale writing (suggestive linear; measure-level silence)"
    ),
    "tchaikovsky_seasons/op37a12": (
        "corpus annotation (DOI-registered) reads passing diminished "
        "sevenths in an enharmonically notated flat-side trio; otherwise "
        "measure-level silence"
    ),
    "grieg_lyric_pieces/op54n05": (
        "amenable via owner-adopted m3-stack corridor readings, not via a "
        "published smoking gun"
    ),
    "grieg_lyric_pieces/op68n06": (
        "rule-17 literature_silence records: recorded expert silence after "
        "a diligent search"
    ),
    "medtner_tales/op34n01": "Bitzan 2018 documents the V7-flat-5 genus (suggestive)",
    "medtner_tales/op34n02": "Bitzan 2018 / Chernaya-Oh 2008 (suggestive)",
    "rachmaninoff_piano/op42_07": "Ruttle 1989: enharmonic change as stereotype (suggestive)",
    "rachmaninoff_piano/op42_08": "Ruttle 1989: parallel augmented triads and dominant substitutes (suggestive)",
    "rachmaninoff_piano/op42_19": "Bernard 2013: linear-chromatic atmosphere (suggestive)",
}


def literature_verdict(composition: str) -> dict:
    """The panel verdict for one composition (subcorpus/piece)."""
    if composition in LITERATURE_PANEL:
        verdict, source = LITERATURE_PANEL[composition]
        return {"verdict": verdict, "source": source, "owner_listed": True}
    return {
        "verdict": "SILENT",
        "source": SILENT_ANNOTATIONS.get(composition, "no literature verdict"),
        "owner_listed": False,
    }


# --------------------------------------------------------------------------
# Residue enumeration and passage building
# --------------------------------------------------------------------------


def residue_locations(detail: dict) -> dict:
    """Workable residue chords grouped by (subcorpus, piece), Schulhoff
    excluded per the owner excusal of 2026-08-05."""
    grouped: dict = {}
    for row in detail["rows"]:
        parts = row["token_id"].split(":")
        subcorpus, piece = parts[1], parts[2]
        if subcorpus == SCHULHOFF_SUBCORPUS:
            continue
        grouped.setdefault((subcorpus, piece), []).append(row["source_location"])
    return {key: sorted(set(value)) for key, value in grouped.items()}


def merge_context_intervals(
    indices: Sequence[int], context: int, count: int
) -> list:
    """Row intervals of residue chords plus `context` rows each side,
    merged whenever two windows touch (overlap or sit end-to-start)."""
    intervals = [
        (max(0, index - context), min(count - 1, index + context))
        for index in sorted(indices)
    ]
    merged: list = []
    for start, end in intervals:
        if merged and start <= merged[-1][1] + 1:
            merged[-1] = (merged[-1][0], max(merged[-1][1], end))
        else:
            merged.append((start, end))
    return merged


def passages_from_artifacts(
    source_root, adjudications, refit_dir, observations_fn=None
):
    """Passages rebuilt from a prior fleet run's own artifacts.

    The registered refit protocol of 2026-08-11 needs the ORIGINAL population,
    and the fleet's normal population source — the data-chain audit detail,
    which names residue chords — is empty now that the residue is zero. Each
    prior artifact's filename records its composition and fitted row interval,
    which is exactly the passage to fit again.
    """
    import re as _re

    observations_fn = observations_fn or passage_observations
    passages = []
    for artifact in sorted(Path(refit_dir).glob("*__rows*.json")):
        match = _re.match(r"(.+?)__(.+?)__rows(\d+)-(\d+)\.json$", artifact.name)
        if not match:
            continue
        subcorpus, piece = match.group(1), match.group(2)
        start, end = int(match.group(3)), int(match.group(4))
        observations, meta = observations_fn(
            source_root, subcorpus, piece, None, 0, adjudications
        )
        span_obs = observations[start : end + 1]
        if not span_obs:
            continue
        passages.append(
            {
                "composition": f"{subcorpus}/{piece}",
                "subcorpus": subcorpus,
                "piece": piece,
                "row_interval": (start, end),
                "mn_range": (span_obs[0].mn, span_obs[-1].mn),
                "observations": span_obs,
                "residue_locations": [],
                "residue_indices": [],
                "missing_residue_locations": [],
                "meta": meta,
            }
        )
    return passages


def build_passages(
    source_root: Path,
    adjudications: Optional[Path],
    detail: dict,
    context: int = 4,
) -> list:
    """One passage record per merged residue interval, per composition."""
    passages = []
    for (subcorpus, piece), locations in sorted(residue_locations(detail).items()):
        observations, meta = passage_observations(
            source_root, subcorpus, piece, None, 0, adjudications
        )
        by_location = {obs.location: i for i, obs in enumerate(observations)}
        found = {loc: by_location[loc] for loc in locations if loc in by_location}
        missing = [loc for loc in locations if loc not in by_location]
        intervals = merge_context_intervals(
            sorted(found.values()), context, len(observations)
        )
        for start, end in intervals:
            inside = [loc for loc, i in sorted(found.items(), key=lambda kv: kv[1])
                      if start <= i <= end]
            if not inside:
                continue
            span_obs = observations[start : end + 1]
            passages.append(
                {
                    "composition": f"{subcorpus}/{piece}",
                    "subcorpus": subcorpus,
                    "piece": piece,
                    "row_interval": (start, end),
                    "mn_range": (span_obs[0].mn, span_obs[-1].mn),
                    "observations": span_obs,
                    "residue_locations": inside,
                    "residue_indices": [found[loc] - start for loc in inside],
                    "missing_residue_locations": missing if (start, end) == intervals[0] else [],
                    "meta": meta,
                }
            )
    return passages


# --------------------------------------------------------------------------
# Naming candidates
# --------------------------------------------------------------------------


def naming_candidate(state: StateV2, obs: Observation) -> dict:
    """The naming candidate one fitted trail station implies for its chord.

    Station-frame name where the trail assigns a cell, pair, or seventh
    station; the rule-17 documented-unknown ?@notelist form (built from the
    chord's own members, bass first) where it assigns a corridor segment or
    a point-set; an honest refusal where the spelling cannot be written.
    Candidates only — no adjudication records; the owner rules later.
    """
    try:
        if state.kind in ("cell", "pair", "seventh"):
            return {
                "form": "station_frame",
                "name": station_name(state, obs.bass),
                "fitted_station": state.label,
            }
        return {
            "form": "documented_unknown",
            "name": _pointset_name(tuple(sorted(obs.members)), obs.bass),
            "fitted_station": state.label,
        }
    except TrailTokenError as error:
        return {
            "form": "refusal",
            "reason": f"outside the 35-class note field: {error}",
            "fitted_station": state.label,
        }


def trail_type_name(cls_type: str) -> str:
    """Plain-English name for a v0.1 trail-type letter."""
    return TRAIL_TYPE_NAMES[cls_type]


# --------------------------------------------------------------------------
# Fleet orchestration
# --------------------------------------------------------------------------


def _load_calibration_entry(
    source_root: Path, adjudications: Optional[Path], entry: tuple
) -> list:
    passage_id, subcorpus, piece, spans, citation = entry
    loaded = []
    if spans is None:
        observations, meta = passage_observations(
            source_root, subcorpus, piece, None, 0, adjudications
        )
        loaded.append((f"{passage_id}/opening16", observations[:16], meta))
    else:
        for lo, hi in spans:
            observations, meta = passage_observations(
                source_root, subcorpus, piece, (lo, hi), 0, adjudications
            )
            loaded.append((f"{passage_id}/mm{lo}-{hi}", observations, meta))
    return loaded


def calibration_cusp_table(
    source_root: Path,
    adjudications: Optional[Path],
    params: Optional[TrailV2Params] = None,
) -> list:
    """Cusp metric per calibration passage and control, pooled per
    composition (multi-span passages sum both description lengths over
    their spans and divide by the pooled chord count)."""
    params = params or TrailV2Params()
    table = []
    for entry in CALIBRATION_PASSAGES + DIATONIC_CONTROLS:
        passage_id, subcorpus, piece, _, citation = entry
        spans = _load_calibration_entry(source_root, adjudications, entry)
        span_rows = []
        free_sum = static_sum = chords = 0.0
        for tag, observations, _ in spans:
            metric = cusp_metric(observations, params=params)
            span_rows.append({"span": tag, **metric})
            free_sum += metric["free_description_length"]
            static_sum += metric["static_description_length"]
            chords += metric["n_chords"]
        table.append(
            {
                "passage_id": passage_id,
                "composition": f"{subcorpus}/{piece}",
                "citation": citation,
                "spans": span_rows,
                "n_chords": int(chords),
                "free_description_length": round(free_sum, 6),
                "static_description_length": round(static_sum, 6),
                "cusp_per_chord": round((static_sum - free_sum) / chords, 6),
                "basis": "calibration_span",
                **literature_verdict(f"{subcorpus}/{piece}"),
            }
        )
    return table


def separation_cutoff(rows: Sequence[dict]) -> dict:
    """The cutoff best separating APPLICABLE (at or above the cutoff) from
    INAPPLICABLE (below it) compositions by cusp value.

    With perfect separation the cutoff is the midpoint of the gap. Without
    it, the criterion is BALANCED ACCURACY — the mean of the two per-class
    accuracies (the fraction of APPLICABLE anchors at or above the cutoff
    and the fraction of INAPPLICABLE anchors below it). A raw error count
    would be dominated by whichever class has more anchors and collapse to
    the degenerate everything-is-applicable cutoff; balanced accuracy
    weighs the two classes equally. Candidate cutoffs are the midpoints
    between adjacent distinct anchor values; ties break toward the widest
    gap, then toward the lower cutoff."""
    applicable = sorted(
        row["cusp_per_chord"] for row in rows if row["verdict"] == "APPLICABLE"
    )
    inapplicable = sorted(
        row["cusp_per_chord"] for row in rows if row["verdict"] == "INAPPLICABLE"
    )
    if not applicable or not inapplicable:
        raise ValueError("both anchor classes are required to place a cutoff")
    if min(applicable) > max(inapplicable):
        cutoff = (min(applicable) + max(inapplicable)) / 2
        return {
            "separated": True,
            "cutoff": round(cutoff, 6),
            "balanced_accuracy": 1.0,
            "applicable_min": min(applicable),
            "inapplicable_max": max(inapplicable),
            "misclassified_applicable": [],
            "misclassified_inapplicable": [],
        }
    values = sorted(set(applicable + inapplicable))
    candidates = [
        ((low + high) / 2, high - low)
        for low, high in zip(values, values[1:])
    ]
    best = None
    for cutoff, gap in candidates:
        true_applicable = sum(1 for v in applicable if v >= cutoff)
        true_inapplicable = sum(1 for v in inapplicable if v < cutoff)
        balanced = (
            true_applicable / len(applicable)
            + true_inapplicable / len(inapplicable)
        ) / 2
        key = (-balanced, -gap, cutoff)
        if best is None or key < best[0]:
            best = (key, cutoff, balanced)
    _, cutoff, balanced = best
    return {
        "separated": False,
        "cutoff": round(cutoff, 6),
        "balanced_accuracy": round(balanced, 6),
        "applicable_min": min(applicable),
        "inapplicable_max": max(inapplicable),
        "misclassified_applicable": [v for v in applicable if v < cutoff],
        "misclassified_inapplicable": [v for v in inapplicable if v >= cutoff],
    }


def fleet_passage_report(
    passage: dict, params: Optional[TrailV2Params] = None
) -> dict:
    """Fit one residue passage and assemble its fleet deliverable.

    Per ruling 17b the trail is delivered UNGRADED: no confidence grade, no
    abstain verdict — the fit, its classification, its seams and breaks,
    the cusp context, and the naming candidates only.
    """
    params = params or TrailV2Params()
    observations = passage["observations"]
    result = fit_trail_v2(observations, params=params)
    metric = cusp_metric(observations, params=params, free_result=result)
    applicability = score_passage(observations)
    classification = result.classification
    try:
        tokens_string = render_trail(result)
        token_refusal = None
    except TrailTokenError as error:
        # An off-field station tone has no canonical syllable; the strict
        # v0.1 grammar refuses, and the refusal is delivered, not smoothed.
        tokens_string = None
        token_refusal = str(error)
    candidates = []
    for local_index, location in zip(
        passage["residue_indices"], passage["residue_locations"]
    ):
        obs = observations[local_index]
        state = result.states[local_index]
        candidates.append(
            {
                "source_location": location,
                "dcml_label": obs.label,
                "mn": obs.mn,
                "passage_index": local_index,
                **naming_candidate(state, obs),
            }
        )
    payload = result_payload(
        result,
        passage["meta"],
        run_id=f"fleet_{passage['subcorpus']}_{passage['piece']}"
        f"_rows{passage['row_interval'][0]}-{passage['row_interval'][1]}",
        title=f"{passage['composition']} rows "
        f"{passage['row_interval'][0]}-{passage['row_interval'][1]} "
        f"(mm {passage['mn_range'][0]}-{passage['mn_range'][1]})",
        rendered_tokens=tokens_string,
    )
    return {
        "schema_version": "melo-trail-fleet/v1",
        "composition": passage["composition"],
        "row_interval": list(passage["row_interval"]),
        "mn_range": list(passage["mn_range"]),
        "n_chords": len(observations),
        "trail_tokens": tokens_string,
        "trail_token_refusal": token_refusal,
        "trail_type": classification["type"],
        "trail_type_name": trail_type_name(classification["type"]),
        "type_note": classification["type_note"],
        "net_displacement_fifths": classification["net_displacement"],
        "out_leg": classification["out_leg"],
        "home_leg": classification["home_leg"],
        "corridor_transits": classification["segment_transits"],
        "torus_orbits": [
            {**orbit, "token": torus_token(orbit)}
            for orbit in detect_torus_orbits(result.states)
        ],
        "pointset_stations": classification["pointset_stations"],
        "pattern_breaks": result.pattern_findings,
        "applicability_seams": applicability.seams,
        "cusp": metric,
        "naming_candidates": candidates,
        "probe_payload": payload,
    }


# --------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------


def main(argv: Optional[list] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--adjudications", type=Path, default=None)
    parser.add_argument("--detail", type=Path, default=None,
                        help="data-chain-audit detail.json")
    parser.add_argument("--refit-dir", type=Path, default=None,
                        help="prior fleet out-dir; refit its passages instead of reading --detail")
    parser.add_argument("--out-dir", type=Path, required=True)
    parser.add_argument("--context", type=int, default=4)
    args = parser.parse_args(argv)
    params = TrailV2Params()
    args.out_dir.mkdir(parents=True, exist_ok=True)

    calibration = calibration_cusp_table(
        args.source_root, args.adjudications, params
    )
    if args.refit_dir is not None:
        passages = passages_from_artifacts(
            args.source_root, args.adjudications, args.refit_dir
        )
    else:
        if args.detail is None:
            parser.error("--detail is required unless --refit-dir is given")
        detail = json.loads(args.detail.read_text(encoding="utf-8"))
        passages = build_passages(
            args.source_root, args.adjudications, detail, args.context
        )
    reports = []
    report_names = []
    for passage in passages:
        report = fleet_passage_report(passage, params)
        reports.append(report)
        report_names.append(
            f"{passage['subcorpus']}__{passage['piece']}"
            f"__rows{passage['row_interval'][0]}-{passage['row_interval'][1]}.json"
        )

    # Composition-level pooling over residue passages.
    by_composition: dict = {}
    for report in reports:
        entry = by_composition.setdefault(
            report["composition"],
            {"free": 0.0, "static": 0.0, "chords": 0, "passages": 0,
             "residue_chords": 0},
        )
        entry["free"] += report["cusp"]["free_description_length"]
        entry["static"] += report["cusp"]["static_description_length"]
        entry["chords"] += report["cusp"]["n_chords"]
        entry["passages"] += 1
        entry["residue_chords"] += len(report["naming_candidates"])
    composition_rows = []
    calibrated = {row["composition"] for row in calibration}
    for composition, entry in sorted(by_composition.items()):
        row = {
            "composition": composition,
            "basis": "residue_passages",
            "n_chords": entry["chords"],
            "n_passages": entry["passages"],
            "n_residue_chords": entry["residue_chords"],
            "free_description_length": round(entry["free"], 6),
            "static_description_length": round(entry["static"], 6),
            "cusp_per_chord": round(
                (entry["static"] - entry["free"]) / entry["chords"], 6
            ),
            **literature_verdict(composition),
        }
        composition_rows.append(row)

    # One value per composition for the ordering: the calibration span where
    # one exists (that is where the literature verdict attaches), otherwise
    # the pooled residue passages.
    ordering = list(calibration) + [
        row for row in composition_rows if row["composition"] not in calibrated
    ]
    ordering.sort(key=lambda row: row["cusp_per_chord"], reverse=True)
    cutoff = separation_cutoff(ordering)

    # Each passage deliverable carries its COMPOSITION's cusp value (the
    # ordering basis) and literature verdict, then lands on disk.
    ordering_by_composition = {row["composition"]: row for row in ordering}
    for report, name in zip(reports, report_names):
        row = ordering_by_composition[report["composition"]]
        report["composition_cusp_per_chord"] = row["cusp_per_chord"]
        report["composition_cusp_basis"] = row["basis"]
        report["literature"] = literature_verdict(report["composition"])
        (args.out_dir / name).write_text(
            json.dumps(report, ensure_ascii=False, indent=1, default=str) + "\n",
            encoding="utf-8",
        )

    summary = {
        "schema_version": "melo-cusp-calibration/v1",
        "calibration": calibration,
        "residue_compositions": composition_rows,
        "ordering": [
            {
                "composition": row["composition"],
                "basis": row["basis"],
                "cusp_per_chord": row["cusp_per_chord"],
                "verdict": row["verdict"],
                "owner_listed": row["owner_listed"],
            }
            for row in ordering
        ],
        "cutoff": cutoff,
        "missing_residue_locations": sorted(
            {
                loc
                for passage in passages
                for loc in passage["missing_residue_locations"]
            }
        ),
        "fleet_headline": {
            "passages": len(reports),
            "compositions": len(by_composition),
            "residue_chords_with_candidates": sum(
                1
                for report in reports
                for candidate in report["naming_candidates"]
                if candidate["form"] != "refusal"
            ),
            "residue_chord_refusals": sum(
                1
                for report in reports
                for candidate in report["naming_candidates"]
                if candidate["form"] == "refusal"
            ),
            "candidate_forms": {
                form: sum(
                    1
                    for report in reports
                    for candidate in report["naming_candidates"]
                    if candidate["form"] == form
                )
                for form in ("station_frame", "documented_unknown", "refusal")
            },
            "trail_types": {
                name: sum(
                    1 for report in reports if report["trail_type_name"] == name
                )
                for name in sorted(
                    {report["trail_type_name"] for report in reports}
                )
            },
        },
    }
    summary_path = args.out_dir / "fleet_summary.json"
    summary_path.write_text(
        json.dumps(summary, ensure_ascii=False, indent=1, default=str) + "\n",
        encoding="utf-8",
    )
    print(f"wrote {summary_path} plus {len(reports)} passage reports")
    print(
        f"cutoff={cutoff['cutoff']} separated={cutoff['separated']} "
        f"passages={len(reports)} compositions={len(by_composition)}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
