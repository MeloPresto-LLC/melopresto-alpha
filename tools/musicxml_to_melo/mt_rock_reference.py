# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build and score an answer-hidden M/T experiment from RockCorpus analyses."""

from __future__ import annotations

from collections import Counter, defaultdict
from dataclasses import dataclass
from fractions import Fraction
from hashlib import sha256
import json
from pathlib import Path
import random
import re
from typing import Any, Iterable, Sequence

from tools.musicxml_to_melo.mt_challenger import validate_decisions
from tools.tims_to_melo.rock import parse_expanded
from tools.tims_to_melo.source_frame import (
    interpret_global_key,
    interpret_local_key,
    pitch_spelling_ngen,
)


SEED = "JiMS-MT-RockCorpus-2026-08-25-v1"
_ROMAN = re.compile(r"^([#b]*)([ivIV]+)([^/]*?)(?:/(.+))?$")
_ANSWER_KEYS = frozenset(
    {
        "label",
        "analyst",
        "outcome",
        "operational_state_change",
        "reference",
        "source_key_claim",
        "source_label",
        "slash",
        "work_id",
    }
)


@dataclass(frozen=True)
class TimedRockEvent:
    """One timed RockCorpus chord surface without its functional target."""

    seconds: Fraction
    beat: Fraction
    label: str
    root_pitch_class: int
    key_pitch_class: int
    quality: str
    surface_suffix: str


def _surface(label: str) -> tuple[str, str]:
    match = _ROMAN.fullmatch(label)
    if match is None:
        return "other", ""
    numeral = match.group(2)
    suffix = match.group(3)
    if "h" in suffix:
        quality = "half-diminished"
    elif "o" in suffix or "x" in suffix:
        quality = "diminished"
    elif "a" in suffix:
        quality = "augmented"
    elif "s" in suffix:
        quality = "suspended"
    else:
        quality = "major" if numeral.isupper() else "minor"
    return quality, suffix


def parse_timed_surface(text: str) -> tuple[list[TimedRockEvent], Fraction]:
    """Parse exact timed chord surfaces and the analysis end beat."""
    events: list[TimedRockEvent] = []
    end: Fraction | None = None
    for line in text.splitlines():
        fields = line.split()
        if len(fields) < 3:
            continue
        beat = Fraction(fields[1])
        if fields[2] == "End":
            end = beat
            continue
        if len(fields) < 7:
            raise ValueError("timed RockCorpus chord row lacks its published numeric fields")
        quality, suffix = _surface(fields[2])
        events.append(
            TimedRockEvent(
                seconds=Fraction(fields[0]),
                beat=beat,
                label=fields[2],
                root_pitch_class=int(fields[6]) % 12,
                key_pitch_class=int(fields[5]) % 12,
                quality=quality,
                surface_suffix=suffix,
            )
        )
    if not events or end is None:
        raise ValueError("timed RockCorpus analysis lacks events or an End marker")
    if any(first.beat >= second.beat for first, second in zip(events, events[1:])):
        raise ValueError("timed RockCorpus chord beats are not strictly increasing")
    if events[-1].beat >= end:
        raise ValueError("timed RockCorpus End must follow its final chord")
    return events, end


def _pitch_class(spelling: str) -> int:
    return (7 * pitch_spelling_ngen(spelling)) % 12


def _duration(events: Sequence[TimedRockEvent], index: int, end: Fraction) -> Fraction:
    finish = events[index + 1].beat if index + 1 < len(events) else end
    return finish - events[index].beat


def _context(
    surfaces: Sequence[dict[str, Any]], index: int, *, radius: int = 8
) -> list[dict[str, Any]]:
    lower = max(0, index - radius)
    upper = min(len(surfaces), index + radius + 1)
    result = []
    for token_index, surface in enumerate(surfaces[lower:upper], start=lower):
        result.append(
            {
                "offset_from_candidate_onsets": token_index - index,
                "root_pitch_class": surface["root_pitch_class"],
                "quality": surface["quality"],
                "surface_suffix": surface["surface_suffix"],
            }
        )
    return result


def _digest_files(paths: Iterable[Path]) -> str:
    digest = sha256()
    for path in sorted(paths):
        digest.update(path.name.encode("utf-8"))
        digest.update(b"\0")
        digest.update(path.read_bytes())
        digest.update(b"\0")
    return digest.hexdigest()


def _align_timed_surfaces(
    tokens: Sequence[Any],
    surfaces: Sequence[dict[str, Any]],
    events: Sequence[TimedRockEvent],
) -> list[int]:
    positions = []
    cursor = 0
    for event_index, event in enumerate(events):
        while cursor < len(tokens):
            token = tokens[cursor]
            if (
                token.label == event.label
                and _pitch_class(token.source_key_claim)
                == event.key_pitch_class
            ):
                break
            cursor += 1
        if cursor == len(tokens):
            raise ValueError(
                "timed RockCorpus surface is not an ordered label/key subsequence: "
                f"event={event_index} label={event.label!r} root={event.root_pitch_class} key={event.key_pitch_class}"
            )
        positions.append(cursor)
        cursor += 1
    return positions


def _analysis_rows(expanded_path: Path, timed_path: Path) -> tuple[list[dict[str, Any]], dict[str, int]]:
    stem = expanded_path.stem
    if not stem.endswith(("_dt", "_tdc")):
        raise ValueError(f"unexpected RockCorpus analyst filename {expanded_path.name!r}")
    work_id, analyst = stem.rsplit("_", 1)
    tokens = parse_expanded(expanded_path.read_text(encoding="utf-8"))
    events, end = parse_timed_surface(timed_path.read_text(encoding="utf-8"))
    surfaces = []
    for token in tokens:
        match = _ROMAN.fullmatch(token.label)
        if match is None:
            raise ValueError(f"unsupported RockCorpus surface {token.label!r}")
        tonic_ngen, _ = interpret_global_key(token.source_key_claim)
        harmonic_tonic = tonic_ngen
        harmonic_mode = "Do-mode"
        if match.group(4) is not None:
            harmonic_tonic, harmonic_mode = interpret_local_key(
                tonic_ngen, "Do-mode", match.group(4)
            )
        root_ngen, _ = interpret_local_key(
            harmonic_tonic, harmonic_mode, match.group(1) + match.group(2)
        )
        if (
            harmonic_mode == "La-mode"
            and match.group(2).lower() == "vii"
            and any(marker in match.group(3) for marker in ("o", "x", "h"))
        ):
            root_ngen += 7
        quality, suffix = _surface(token.label)
        root_pitch_class = (7 * root_ngen) % 12
        surfaces.append(
            {
                "root_pitch_class": root_pitch_class,
                "quality": quality,
                "surface_suffix": suffix,
            }
        )
    positions = _align_timed_surfaces(tokens, surfaces, events)
    event_by_token = {
        token_ordinal: event_index
        for event_index, token_ordinal in enumerate(positions)
    }
    surfaces = [
        {
            **surface,
            "beat": (
                None
                if (event_index := event_by_token.get(token_index)) is None
                else events[event_index].beat
            ),
            "duration_beats": (
                None
                if event_index is None
                else _duration(events, event_index, end)
            ),
            "root_pitch_class": (
                surface["root_pitch_class"]
                if event_index is None
                else events[event_index].root_pitch_class
            ),
        }
        for token_index, surface in enumerate(surfaces)
    ]
    rows: list[dict[str, Any]] = []
    counts: Counter[str] = Counter()

    for ordinal in range(1, len(tokens)):
        token = tokens[ordinal]
        previous = tokens[ordinal - 1]
        if token.source_key_claim == previous.source_key_claim:
            continue
        event_index = event_by_token.get(ordinal)
        next_boundary_index = next(
            (
                event_by_token[next_ordinal]
                for next_ordinal in range(ordinal + 1, len(tokens))
                if tokens[next_ordinal].source_key_claim != token.source_key_claim
                and next_ordinal in event_by_token
            ),
            None,
        )
        beat = None if event_index is None else events[event_index].beat
        span_end = (
            None
            if event_index is None
            else end if next_boundary_index is None else events[next_boundary_index].beat
        )
        next_boundary_ordinal = next(
            (
                next_ordinal
                for next_ordinal in range(ordinal + 1, len(tokens))
                if tokens[next_ordinal].source_key_claim != token.source_key_claim
            ),
            len(tokens),
        )
        rows.append(
            {
                "work_id": work_id,
                "analyst": analyst,
                "beat": beat,
                "token_ordinal": ordinal,
                "prior_tonic_pitch_class": _pitch_class(previous.source_key_claim),
                "candidate_tonic_pitch_class": _pitch_class(token.source_key_claim),
                "candidate_duration_beats": (
                    None if span_end is None or beat is None else span_end - beat
                ),
                "candidate_duration_onsets": next_boundary_ordinal - ordinal,
                "human_label": "modulation",
                "human_evidence_kind": "bracketed-current-key-change",
                "source_label": token.label,
                "source_key_claim": token.source_key_claim,
                "surfaces": surfaces,
            }
        )
        counts["modulation"] += 1
        counts["untimed_modulation"] += event_index is None

    for token in tokens:
        match = _ROMAN.fullmatch(token.label)
        relative_target = None if match is None else match.group(4)
        if relative_target is None:
            continue
        event_index = event_by_token.get(token.ordinal)
        tonic_ngen, _ = interpret_global_key(token.source_key_claim)
        candidate_ngen, _ = interpret_local_key(
            tonic_ngen, "Do-mode", relative_target
        )
        rows.append(
            {
                "work_id": work_id,
                "analyst": analyst,
                "beat": None if event_index is None else events[event_index].beat,
                "token_ordinal": token.ordinal,
                "prior_tonic_pitch_class": _pitch_class(token.source_key_claim),
                "candidate_tonic_pitch_class": (7 * candidate_ngen) % 12,
                "candidate_duration_beats": (
                    None if event_index is None else _duration(events, event_index, end)
                ),
                "candidate_duration_onsets": 1,
                "human_label": "tonicization",
                "human_evidence_kind": "applied-chord-under-continuing-current-key",
                "source_label": token.label,
                "source_key_claim": token.source_key_claim,
                "surfaces": surfaces,
            }
        )
        counts["tonicization"] += 1
        counts["untimed_tonicization"] += event_index is None
    rows.sort(
        key=lambda row: (
            row["token_ordinal"],
            row["human_label"],
            row["candidate_tonic_pitch_class"],
        )
    )
    natural_ids = [
        (
            row["token_ordinal"],
            row["candidate_tonic_pitch_class"],
            row["human_label"],
        )
        for row in rows
    ]
    if len(natural_ids) != len(set(natural_ids)):
        raise ValueError(f"duplicate RockCorpus reference candidate in {stem}")
    return rows, dict(counts)


def _assert_answer_hidden(candidate: dict[str, Any]) -> None:
    def walk(value: Any) -> None:
        if isinstance(value, dict):
            bad = _ANSWER_KEYS.intersection(value)
            if bad:
                raise ValueError(
                    "answer-bearing fields leaked into the challenge packet: "
                    + ", ".join(sorted(bad))
                )
            for child in value.values():
                walk(child)
        elif isinstance(value, list):
            for child in value:
                walk(child)

    walk(candidate)


def build_experiment(
    expanded_root: Path, timed_root: Path
) -> tuple[dict[str, Any], dict[str, Any], dict[str, Any]]:
    """Build physically separable challenge and human-reference artifacts."""
    expanded_paths = sorted(expanded_root.glob("*.txt"))
    timed_paths = {path.stem: path for path in timed_root.glob("*.clt")}
    if not expanded_paths:
        raise FileNotFoundError(f"no RockCorpus expanded analyses in {expanded_root}")
    if {path.stem for path in expanded_paths} != set(timed_paths):
        raise ValueError("RockCorpus expanded and timed analyst streams do not match")
    candidates: list[dict[str, Any]] = []
    references: list[dict[str, Any]] = []
    totals: Counter[str] = Counter()
    natural: set[tuple[str, str, int, int, str]] = set()
    for expanded_path in expanded_paths:
        rows, counts = _analysis_rows(expanded_path, timed_paths[expanded_path.stem])
        totals.update(counts)
        for row in rows:
            candidate_id = f"rock-hidden:{len(candidates) + 1:04d}"
            candidate = {
                "candidate_id": candidate_id,
                "candidate_onset_ordinal": row["token_ordinal"],
                "prior_tonic_pitch_class": row["prior_tonic_pitch_class"],
                "candidate_tonic_pitch_class": row["candidate_tonic_pitch_class"],
                "available_evidence": {
                    "absolute_chord_roots": True,
                    "chord_quality_and_extensions": True,
                    "onset_order": True,
                    "bar_beat_timing": False,
                    "melody_and_bass_lines": False,
                    "score_pitches": False,
                },
                "harmonic_context": _context(
                    row["surfaces"], row["token_ordinal"]
                ),
            }
            _assert_answer_hidden(candidate)
            identity = (
                row["work_id"],
                row["analyst"],
                row["token_ordinal"],
                row["candidate_tonic_pitch_class"],
                row["human_label"],
            )
            if identity in natural:
                raise ValueError(f"duplicate reference identity for {candidate_id}")
            natural.add(identity)
            candidates.append(candidate)
            references.append(
                {
                    "candidate_id": candidate_id,
                    "work_id": row["work_id"],
                    "analyst": row["analyst"],
                    "beat": None if row["beat"] is None else str(row["beat"]),
                    "onset_ordinal": row["token_ordinal"],
                    "candidate_tonic_pitch_class": row[
                        "candidate_tonic_pitch_class"
                    ],
                    "label": row["human_label"],
                    "human_evidence_kind": row["human_evidence_kind"],
                    "source_location": (
                        f"{expanded_path.name}:token={row['token_ordinal']}"
                    ),
                    "source_label": row["source_label"],
                    "source_key_claim": row["source_key_claim"],
                }
            )
    challenge = {
        "schema": "melo.mt-rock-challenge.v1",
        "seed": SEED,
        "instruction": (
            "For each candidate, decide whether its candidate tonic becomes the governing tonal state. "
            "Return modulation, tonicization, ambiguous, or insufficient-evidence; compare the strongest "
            "modulation and continuing-tonic readings before deciding. Only modulation changes state."
        ),
        "candidate_count": len(candidates),
        "candidates": candidates,
    }
    reference = {
        "schema": "melo.mt-rock-reference.v1",
        "seed": SEED,
        "reference_count": len(references),
        "references": references,
    }
    manifest = {
        "schema": "melo.mt-rock-manifest.v1",
        "seed": SEED,
        "analysis_count": len(expanded_paths),
        "work_count": len({path.stem.rsplit("_", 1)[0] for path in expanded_paths}),
        "candidate_count": len(candidates),
        "reference_counts": dict(
            sorted(Counter(row["label"] for row in references).items())
        ),
        "untimed_key_change_count": totals["untimed_modulation"],
        "untimed_applied_chord_count": totals["untimed_tonicization"],
        "expanded_files_sha256": _digest_files(expanded_paths),
        "timed_files_sha256": _digest_files(timed_paths.values()),
        "challenge_sha256": sha256(
            (json.dumps(challenge, sort_keys=True, separators=(",", ":")) + "\n").encode(
                "utf-8"
            )
        ).hexdigest(),
        "reference_sha256": sha256(
            (json.dumps(reference, sort_keys=True, separators=(",", ":")) + "\n").encode(
                "utf-8"
            )
        ).hexdigest(),
        "answer_separation": "challenge candidates contain no source Roman labels, source key declarations, or human outcomes",
        "class_derived_candidate_duration_excluded": True,
        "class_correlated_timing_availability_excluded": True,
    }
    return challenge, reference, manifest


def _divide(numerator: int, denominator: int) -> float | None:
    return None if denominator == 0 else numerator / denominator


def _metrics(rows: Sequence[dict[str, Any]]) -> dict[str, Any]:
    counts = Counter(
        (row["human_label"], row["prediction"])
        for row in rows
    )
    tp = counts[("modulation", "modulation")]
    fn = counts[("modulation", "tonicization")]
    fp = counts[("tonicization", "modulation")]
    tn = counts[("tonicization", "tonicization")]
    modulation_recall = _divide(tp, tp + fn)
    tonicization_recall = _divide(tn, tn + fp)
    modulation_precision = _divide(tp, tp + fp)
    tonicization_precision = _divide(tn, tn + fn)

    def f1(precision: float | None, recall: float | None) -> float | None:
        if precision is None or recall is None or precision + recall == 0:
            return None
        return 2 * precision * recall / (precision + recall)

    balanced = (
        None
        if modulation_recall is None or tonicization_recall is None
        else (modulation_recall + tonicization_recall) / 2
    )
    return {
        "count": len(rows),
        "confusion": {"true_modulation": tp, "false_tonicization": fn, "false_modulation": fp, "true_tonicization": tn},
        "accuracy": _divide(tp + tn, len(rows)),
        "balanced_accuracy": balanced,
        "modulation_precision": modulation_precision,
        "modulation_recall": modulation_recall,
        "modulation_f1": f1(modulation_precision, modulation_recall),
        "tonicization_precision": tonicization_precision,
        "tonicization_recall": tonicization_recall,
        "tonicization_f1": f1(tonicization_precision, tonicization_recall),
        "false_modulation_rate": _divide(fp, fp + tn),
        "false_modulation_share_of_emitted_changes": _divide(fp, tp + fp),
    }


def _interval(values: Sequence[float]) -> list[float] | None:
    if not values:
        return None
    ordered = sorted(values)
    return [
        ordered[int(0.025 * (len(ordered) - 1))],
        ordered[int(0.975 * (len(ordered) - 1))],
    ]


def _bootstrap(
    rows: Sequence[dict[str, Any]], *, iterations: int, seed: str
) -> dict[str, Any]:
    by_work: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for row in rows:
        by_work[row["work_id"]].append(row)
    works = sorted(by_work)
    rng = random.Random(int.from_bytes(sha256(seed.encode()).digest()[:8], "big"))
    balanced: list[float] = []
    false_modulation: list[float] = []
    for _ in range(iterations):
        sampled = [rng.choice(works) for _ in works]
        replicate = [row for work in sampled for row in by_work[work]]
        result = _metrics(replicate)
        if result["balanced_accuracy"] is not None:
            balanced.append(result["balanced_accuracy"])
        if result["false_modulation_rate"] is not None:
            false_modulation.append(result["false_modulation_rate"])
    return {
        "unit": "work",
        "iterations": iterations,
        "balanced_accuracy_95": _interval(balanced),
        "false_modulation_rate_95": _interval(false_modulation),
    }


def evaluate_experiment(
    challenge: dict[str, Any],
    reference: dict[str, Any],
    decisions: Iterable[dict[str, Any]],
    *,
    bootstrap_iterations: int = 10_000,
) -> dict[str, Any]:
    """Score frozen adjudications against each human analysis and their overlap."""
    for candidate in challenge.get("candidates", []):
        _assert_answer_hidden(candidate)
    decisions = validate_decisions(challenge, [{"decisions": list(decisions)}])
    references = reference.get("references")
    if not isinstance(references, list):
        raise ValueError("RockCorpus reference lacks a references array")
    by_id = {row["candidate_id"]: row for row in references}
    challenge_by_id = {
        row["candidate_id"]: row for row in challenge.get("candidates", [])
    }
    if len(by_id) != len(references):
        raise ValueError("RockCorpus reference contains duplicate candidate IDs")
    if set(by_id) != {row["candidate_id"] for row in decisions}:
        raise ValueError("RockCorpus decision/reference coverage mismatch")
    rows = []
    outcomes = Counter()
    for decision in decisions:
        human = by_id[decision["candidate_id"]]
        prediction = (
            "modulation" if decision["outcome"] == "modulation" else "tonicization"
        )
        outcomes[decision["outcome"]] += 1
        rows.append(
            {
                "candidate_id": decision["candidate_id"],
                "work_id": human["work_id"],
                "analyst": human["analyst"],
                "beat": human["beat"],
                "onset_ordinal": human["onset_ordinal"],
                "candidate_tonic_pitch_class": human[
                    "candidate_tonic_pitch_class"
                ],
                "human_label": human["label"],
                "prediction": prediction,
                "batch_ordinal": decision.get("batch_ordinal"),
            }
        )
    by_natural: dict[tuple[str, str, int], dict[str, list[dict[str, Any]]]] = defaultdict(
        lambda: defaultdict(list)
    )
    for row in rows:
        location = (
            f"beat:{row['beat']}"
            if row["beat"] is not None
            else f"ordinal:{row['onset_ordinal']}"
        )
        natural = (
            row["work_id"],
            location,
            row["candidate_tonic_pitch_class"],
        )
        by_natural[natural][row["analyst"]].append(row)
    consensus: list[dict[str, Any]] = []
    disagreement: list[dict[str, Any]] = []
    analyst_only = 0
    consensus_pairs = disagreement_pairs = 0
    for analysts in by_natural.values():
        left = analysts.get("dt", [])
        right = analysts.get("tdc", [])
        paired = min(len(left), len(right))
        for index in range(paired):
            if left[index]["human_label"] == right[index]["human_label"]:
                consensus.extend((left[index], right[index]))
                consensus_pairs += 1
            else:
                disagreement.extend((left[index], right[index]))
                disagreement_pairs += 1
        analyst_only += len(left) + len(right) - 2 * paired
    false_modulations = sum(
        row["human_label"] == "tonicization" and row["prediction"] == "modulation"
        for row in rows
    )
    false_tonicizations = sum(
        row["human_label"] == "modulation" and row["prediction"] == "tonicization"
        for row in rows
    )
    anchor_baseline_rows = []
    all_tonicization_rows = []
    for row in rows:
        candidate = challenge_by_id[row["candidate_id"]]
        anchor = next(
            event
            for event in candidate["harmonic_context"]
            if event["offset_from_candidate_onsets"] == 0
        )
        anchor_prediction = (
            "modulation"
            if anchor["root_pitch_class"]
            == candidate["candidate_tonic_pitch_class"]
            else "tonicization"
        )
        anchor_baseline_rows.append({**row, "prediction": anchor_prediction})
        all_tonicization_rows.append({**row, "prediction": "tonicization"})
    adjudicator_metrics = _metrics(rows)
    anchor_metrics = _metrics(anchor_baseline_rows)
    adjudicator_confusion = adjudicator_metrics["confusion"]
    anchor_confusion = anchor_metrics["confusion"]
    return {
        "schema": "melo.mt-rock-results.v1",
        "seed": SEED,
        "reference_counts": dict(
            sorted(Counter(row["human_label"] for row in rows).items())
        ),
        "adjudicator_outcome_counts": dict(sorted(outcomes.items())),
        "overall": adjudicator_metrics,
        "by_analyst": {
            analyst: _metrics([row for row in rows if row["analyst"] == analyst])
            for analyst in ("dt", "tdc")
        },
        "by_batch": {
            str(batch): {
                **_metrics(
                    [row for row in rows if row["batch_ordinal"] == batch]
                ),
                "outcome_counts": dict(
                    sorted(
                        Counter(
                            decision["outcome"]
                            for decision in decisions
                            if decision.get("batch_ordinal") == batch
                        ).items()
                    )
                ),
            }
            for batch in sorted(
                {
                    row["batch_ordinal"]
                    for row in rows
                    if row["batch_ordinal"] is not None
                }
            )
        },
        "transparent_baselines": {
            "all_tonicization": _metrics(all_tonicization_rows),
            "anchor_root_equals_candidate_tonic": anchor_metrics,
        },
        "comparison_to_anchor_baseline": {
            "balanced_accuracy_delta": (
                adjudicator_metrics["balanced_accuracy"]
                - anchor_metrics["balanced_accuracy"]
            ),
            "true_modulation_delta": (
                adjudicator_confusion["true_modulation"]
                - anchor_confusion["true_modulation"]
            ),
            "false_modulation_delta": (
                adjudicator_confusion["false_modulation"]
                - anchor_confusion["false_modulation"]
            ),
            "anchor_strictly_dominates_binary_confusion": (
                anchor_confusion["true_modulation"]
                >= adjudicator_confusion["true_modulation"]
                and anchor_confusion["false_modulation"]
                <= adjudicator_confusion["false_modulation"]
                and (
                    anchor_confusion["true_modulation"]
                    > adjudicator_confusion["true_modulation"]
                    or anchor_confusion["false_modulation"]
                    < adjudicator_confusion["false_modulation"]
                )
            ),
        },
        "consensus_subset": _metrics(consensus),
        "disagreement_subset": _metrics(disagreement),
        "human_comparison_strata": {
            "exact_consensus_reference_instances": len(consensus),
            "exact_consensus_pairs": consensus_pairs,
            "exact_disagreement_reference_instances": len(disagreement),
            "exact_disagreement_pairs": disagreement_pairs,
            "analyst_only_reference_instances": analyst_only,
        },
        "asymmetric_costs": {
            f"false_modulation_cost_{weight}": weight * false_modulations
            + false_tonicizations
            for weight in (3, 5, 10)
        },
        "bootstrap": _bootstrap(
            rows, iterations=bootstrap_iterations, seed=SEED
        ),
        "evaluation_scope": "Classification of human-identified candidate tonal events; key-boundary discovery and score-note evidence are outside this link.",
    }
