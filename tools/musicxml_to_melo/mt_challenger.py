# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Validate and summarize cached frontier-AI M/T decisions."""

from __future__ import annotations

from collections import Counter, defaultdict
import json
from pathlib import Path
from statistics import mean
from typing import Any, Iterable

from .mt_adjudication import RivalReading, TransitionDecision


OUTCOMES = frozenset({"modulation", "tonicization", "ambiguous", "insufficient-evidence"})


def _strings(value: Any, field: str, *, allow_empty: bool = False) -> tuple[str, ...]:
    if isinstance(value, dict):
        value = value.get("evidence")
    if not isinstance(value, list) or (not value and not allow_empty) or any(not isinstance(item, str) or not item.strip() for item in value):
        requirement = "a string array" if allow_empty else "a nonempty string array"
        raise ValueError(f"{field} must be {requirement}")
    return tuple(value)


def validate_decisions(challenge: dict[str, Any], batches: Iterable[dict[str, Any]]) -> list[dict[str, Any]]:
    expected = {item["candidate_id"] for item in challenge["candidates"]}
    decisions = []
    for batch in batches:
        items = batch.get("decisions")
        if not isinstance(items, list):
            raise ValueError("AI batch lacks a decisions array")
        decisions.extend(items)
    ids = [item.get("candidate_id") for item in decisions]
    if len(ids) != len(set(ids)):
        raise ValueError("AI batches contain duplicate candidate decisions")
    if set(ids) != expected:
        missing = sorted(expected - set(ids))
        extra = sorted(set(ids) - expected)
        raise ValueError(f"AI decision coverage mismatch; missing={missing}, extra={extra}")
    for item in decisions:
        outcome = item.get("outcome")
        if outcome not in OUTCOMES:
            raise ValueError(f"invalid AI outcome for {item.get('candidate_id')}: {outcome!r}")
        unresolved = outcome in {"ambiguous", "insufficient-evidence"}
        _strings(
            item.get("modulation_reading"),
            "modulation_reading",
            allow_empty=outcome == "tonicization" and not unresolved,
        )
        _strings(
            item.get("tonicization_reading"),
            "tonicization_reading",
            allow_empty=outcome == "modulation" and not unresolved,
        )
        _strings(item.get("critic_evidence"), "critic_evidence")
        confidence = item.get("confidence")
        if not isinstance(confidence, (int, float)) or not 0 <= confidence <= 1:
            raise ValueError(f"invalid confidence for {item.get('candidate_id')}")
        reasons = item.get("reason_codes")
        if not isinstance(reasons, list) or any(not isinstance(code, str) or not code.strip() for code in reasons):
            raise ValueError(f"invalid reason codes for {item.get('candidate_id')}")
        expected_state = outcome == "modulation"
        if item.get("operational_state_change") is not expected_state:
            raise ValueError(f"operational mapping mismatch for {item.get('candidate_id')}")
        if outcome in {"ambiguous", "insufficient-evidence"} and not reasons:
            raise ValueError(f"unresolved AI decision lacks reasons for {item.get('candidate_id')}")
    return sorted(decisions, key=lambda item: item["candidate_id"])


def transition_decisions_for_work(decisions: Iterable[dict[str, Any]], work_id: str) -> tuple[TransitionDecision, ...]:
    selected = [item for item in decisions if item["candidate_id"].startswith(f"{work_id}:transition:")]
    selected.sort(key=lambda item: item["candidate_id"])
    result = []
    for item in selected:
        modulation_evidence = _strings(
            item["modulation_reading"],
            "modulation_reading",
            allow_empty=item["outcome"] == "tonicization",
        )
        tonicization_evidence = _strings(
            item["tonicization_reading"],
            "tonicization_reading",
            allow_empty=item["outcome"] == "modulation",
        )
        result.append(
            TransitionDecision(
                candidate_id=item["candidate_id"],
                outcome=item["outcome"],
                reason_codes=tuple(item.get("reason_codes", ())),
                modulation_reading=(
                    RivalReading("modulation", modulation_evidence) if modulation_evidence else None
                ),
                tonicization_reading=(
                    RivalReading("tonicization", tonicization_evidence)
                    if tonicization_evidence
                    else None
                ),
                confidence=float(item["confidence"]),
            )
        )
    return tuple(result)


def summarize(challenge: dict[str, Any], decisions: list[dict[str, Any]]) -> dict[str, Any]:
    metadata = {item["candidate_id"]: item for item in challenge["candidates"]}
    by_stratum: dict[str, Counter[str]] = defaultdict(Counter)
    by_composer: dict[str, Counter[str]] = defaultdict(Counter)
    for item in decisions:
        source = metadata[item["candidate_id"]]
        by_stratum[source["selection_stratum"]][item["outcome"]] += 1
        by_composer[source["composer"]][item["outcome"]] += 1
    outcomes = Counter(item["outcome"] for item in decisions)
    unresolved = outcomes["ambiguous"] + outcomes["insufficient-evidence"]
    state_changes = outcomes["modulation"]
    return {
        "schema": "melo.mt-challenger-results.v1",
        "challenge_count": len(decisions),
        "outcome_counts": dict(sorted(outcomes.items())),
        "accepted_state_change_count": state_changes,
        "avoided_source_state_change_count": len(decisions) - state_changes,
        "unresolved_count": unresolved,
        "unresolved_rate": unresolved / len(decisions),
        "mean_confidence": mean(float(item["confidence"]) for item in decisions),
        "by_selection_stratum": {key: dict(sorted(value.items())) for key, value in sorted(by_stratum.items())},
        "by_composer": {key: dict(sorted(value.items())) for key, value in sorted(by_composer.items())},
        "evaluation_limit": "The complete-work challenge has no musician-created reference labels; source disagreement and adversarial completeness are measurable here, while correctness requires the separate labeled benchmark and independent review.",
        "decisions": decisions,
    }


def load_batches(folder: Path) -> list[dict[str, Any]]:
    files = sorted(folder.glob("batch-*.json"))
    if not files:
        raise FileNotFoundError(f"no AI batches found in {folder}")
    return [json.loads(path.read_text(encoding="utf-8")) for path in files]
