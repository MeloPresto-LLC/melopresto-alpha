# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build the complete-work SATB M/T population and locked challenge set."""

from __future__ import annotations

from collections import Counter
from fractions import Fraction
from hashlib import sha256
import json
from pathlib import Path

import random
from typing import Any, Iterable

from .option3_experiment import inventory
from .preanalyzed_satb import _analysis_events, _fraction, _pitch_key


CHALLENGE_SEED = "JiMS-MT-Challenge-2026-08-25-v1"


def _state(event: dict[str, Any]) -> tuple[tuple[str, int, int], int]:
    return _pitch_key(event["tonic"]), int(event["mode_rotation"])


def _state_label(event: dict[str, Any]) -> str:
    return f"{event['conventional_tonic']} {event['mode']}"


def _is_tonic(figure: str) -> bool:
    base = figure.split("/", 1)[0].lstrip("#b")
    return base.startswith(("I", "i"))


def _has_cadential_close(figures: list[str]) -> bool:
    if len(figures) < 2:
        return False
    penultimate = figures[-2].split("/", 1)[0].lstrip("#b")
    final = figures[-1].split("/", 1)[0].lstrip("#b")
    return penultimate.startswith(("V", "vii")) and final.startswith(("I", "i"))


def _json_fraction(value: Fraction) -> str:
    return f"{value.numerator}/{value.denominator}"


def transitions_for_work(row: dict[str, Any]) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    """Return every inherited tonal-state change in one RomanText analysis."""
    from music21 import converter, roman

    analysis = converter.parse(Path(row["analysis_path"]), format="romanText")
    events = _analysis_events(analysis)
    numerals = list(analysis.recurse().getElementsByClass(roman.RomanNumeral))
    numerals.sort(key=lambda item: _fraction(item.getOffsetInHierarchy(analysis)))
    if len(numerals) != len(events):
        raise ValueError(f"RomanText event mismatch for {row['work_id']}")
    boundaries = [index for index in range(1, len(events)) if _state(events[index]) != _state(events[index - 1])]
    transitions: list[dict[str, Any]] = []
    for ordinal, start in enumerate(boundaries, start=1):
        end = next((index for index in boundaries if index > start), len(events))
        region = events[start:end]
        next_state = events[end] if end < len(events) else None
        figures = [event["figure"] for event in region]
        prior_figures = [event["figure"] for event in events[max(0, start - 6):start]]
        numeral = numerals[start]
        offset = events[start]["offset"]
        duration = sum((event["duration"] for event in region), start=Fraction(0))
        transitions.append(
            {
                "candidate_id": f"{row['work_id']}:transition:{ordinal:03d}",
                "work_id": row["work_id"],
                "composer": row["composer"],
                "title": row["title"],
                "cohort": row.get("cohort", "outside-option3-400"),
                "treatment": row.get("treatment", "not-applicable"),
                "analysis_path": row["analysis_path"],
                "score_path": row["score_path"],
                "offset_quarter_notes": _json_fraction(offset),
                "measure_number": int(numeral.measureNumber),
                "beat": str(numeral.beat),
                "mid_measure": Fraction(str(numeral.beat)) != 1,
                "prior_state": _state_label(events[start - 1]),
                "candidate_state": _state_label(events[start]),
                "following_state": None if next_state is None else _state_label(next_state),
                "returns_to_prior": next_state is not None and _state(next_state) == _state(events[start - 1]),
                "region_duration_quarter_notes": _json_fraction(duration),
                "region_onset_count": len(region),
                "boundary_figure": figures[0],
                "boundary_on_tonic": _is_tonic(figures[0]),
                "cadential_close_in_candidate_state": _has_cadential_close(figures),
                "applied_figure_count": sum("/" in figure for figure in figures),
                "prior_context_figures": prior_figures,
                "candidate_context_figures": figures[:12],
            }
        )
    return transitions, {
        "work_id": row["work_id"],
        "roman_event_count": len(events),
        "source_state_change_count": len(boundaries),
        "parse_status": "parsed",
    }


def _seed_number(label: str) -> int:
    return int.from_bytes(sha256(f"{CHALLENGE_SEED}:{label}".encode()).digest()[:8], "big")


def _disagreement_score(item: dict[str, Any]) -> int:
    duration = Fraction(item["region_duration_quarter_notes"])
    return (
        int(item["returns_to_prior"]) * 8
        + int(duration <= 4) * 5
        + int(item["region_onset_count"] <= 2) * 4
        + int(item["mid_measure"]) * 3
        + int(not item["boundary_on_tonic"]) * 2
        + int(not item["cadential_close_in_candidate_state"]) * 2
    )


def select_challenge(
    transitions: Iterable[dict[str, Any]],
    probability_count: int = 60,
    enriched_count: int = 60,
) -> dict[str, Any]:
    """Lock a probability sample plus a simple-rule disagreement sample."""
    population = sorted(transitions, key=lambda item: item["candidate_id"])
    if not population:
        raise ValueError("the challenge population is empty")
    rng = random.Random(_seed_number("probability"))
    probability = rng.sample(population, min(probability_count, len(population)))
    probability_ids = {item["candidate_id"] for item in probability}
    enriched_pool = sorted(
        (item for item in population if item["candidate_id"] not in probability_ids),
        key=lambda item: (-_disagreement_score(item), _seed_number(item["candidate_id"])),
    )
    enriched = enriched_pool[: min(enriched_count, len(enriched_pool))]
    selected = []
    for item in probability:
        selected.append({**item, "selection_stratum": "probability"})
    for item in enriched:
        selected.append(
            {
                **item,
                "selection_stratum": "disagreement-enriched",
                "disagreement_score": _disagreement_score(item),
            }
        )
    selected.sort(key=lambda item: item["candidate_id"])
    return {
        "schema": "melo.mt-satb-challenge.v1",
        "seed": CHALLENGE_SEED,
        "sampling_frame": "source-declared tonal-state changes in the frozen 40-work Option 3 calibration cohort",
        "probability_count": len(probability),
        "disagreement_enriched_count": len(enriched),
        "selected_count": len(selected),
        "candidates": selected,
    }


def build_corpus(
    manifest_path: Path,
    when_root: Path,
    goudimel_score_root: Path,
) -> tuple[dict[str, Any], list[dict[str, Any]], dict[str, Any]]:
    frozen = json.loads(manifest_path.read_text(encoding="utf-8"))
    selected_by_id = {row["work_id"]: row for row in frozen["works"]}
    all_rows = inventory(when_root, goudimel_score_root)
    for row in all_rows:
        prior = selected_by_id.get(row["work_id"])
        if prior is not None:
            row.update({key: prior[key] for key in ("cohort", "treatment", "calibration_batch")})
        else:
            row.update({"cohort": "outside-option3-400", "treatment": "not-applicable", "calibration_batch": None})
    work_receipts = []
    transitions = []
    for row in sorted(all_rows, key=lambda item: item["work_id"]):
        try:
            items, receipt = transitions_for_work(row)
            transitions.extend(items)
            work_receipts.append(receipt)
        except Exception as error:
            work_receipts.append(
                {
                    "work_id": row["work_id"],
                    "roman_event_count": 0,
                    "source_state_change_count": 0,
                    "parse_status": "failed",
                    "diagnostic": f"{type(error).__name__}: {error}",
                }
            )
    manifest = {
        "schema": "melo.mt-satb-corpus.v1",
        "source_population_count": len(all_rows),
        "option3_experiment_count": len(selected_by_id),
        "composer_counts": dict(sorted(Counter(row["composer"] for row in all_rows).items())),
        "parse_status_counts": dict(sorted(Counter(item["parse_status"] for item in work_receipts).items())),
        "source_state_change_count": len(transitions),
        "works": all_rows,
        "work_receipts": work_receipts,
    }
    calibration_ids = {row["work_id"] for row in frozen["works"] if row["cohort"] == "calibration"}
    challenge = select_challenge(item for item in transitions if item["work_id"] in calibration_ids)
    return manifest, transitions, challenge
