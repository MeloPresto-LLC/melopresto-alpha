# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Validate frontier M/T reviews and merge them into the frozen decision set."""

from __future__ import annotations

from typing import Any, Iterable


OUTCOMES = frozenset({"modulation", "tonicization", "ambiguous", "insufficient-evidence"})
DISPOSITIONS = frozenset({"retain-prior", "accept-correction", "default-tonicization"})


def _strings(value: Any, field: str, *, allow_empty: bool = False) -> None:
    if not isinstance(value, list) or (not value and not allow_empty) or any(
        not isinstance(item, str) or not item.strip() for item in value
    ):
        requirement = "a string array" if allow_empty else "a nonempty string array"
        raise ValueError(f"{field} must be {requirement}")


def _operational(outcome: str) -> bool:
    return outcome == "modulation"


def validate_frontier_reviews(
    queue: dict[str, Any], review_documents: Iterable[dict[str, Any]]
) -> list[dict[str, Any]]:
    queue_by_id = {item["candidate_id"]: item for item in queue["cases"]}
    decisions = []
    for document in review_documents:
        reviewer = document.get("reviewer")
        if not isinstance(reviewer, str) or not reviewer.strip():
            raise ValueError("a frontier review document requires a reviewer")
        batch = document.get("decisions")
        if not isinstance(batch, list):
            raise ValueError(f"frontier review {reviewer} lacks a decisions array")
        decisions.extend({**item, "reviewer": reviewer} for item in batch)
    identifiers = [item.get("candidate_id") for item in decisions]
    if len(identifiers) != len(set(identifiers)):
        raise ValueError("frontier decisions contain duplicate candidate identifiers")
    if set(identifiers) != set(queue_by_id):
        raise ValueError(
            f"frontier coverage mismatch; missing={sorted(set(queue_by_id) - set(identifiers))}, "
            f"extra={sorted(set(identifiers) - set(queue_by_id))}"
        )
    for item in decisions:
        candidate_id = item["candidate_id"]
        outcome = item.get("outcome")
        if outcome not in OUTCOMES:
            raise ValueError(f"invalid frontier outcome for {candidate_id}")
        unresolved = outcome in {"ambiguous", "insufficient-evidence"}
        _strings(item.get("modulation_reading"), "modulation_reading", allow_empty=outcome == "tonicization" and not unresolved)
        _strings(item.get("tonicization_reading"), "tonicization_reading", allow_empty=outcome == "modulation" and not unresolved)
        _strings(item.get("critic_evidence"), "critic_evidence")
        _strings(item.get("reason_codes"), "reason_codes")
        confidence = item.get("confidence")
        if not isinstance(confidence, (int, float)) or not 0 <= confidence <= 1:
            raise ValueError(f"invalid confidence for {candidate_id}")
        disposition = item.get("disposition")
        if disposition not in DISPOSITIONS:
            raise ValueError(f"invalid disposition for {candidate_id}")
        prior = queue_by_id[candidate_id]["prior_ai_decision"]["outcome"]
        expected = (
            "default-tonicization"
            if outcome in {"ambiguous", "insufficient-evidence"}
            else "retain-prior"
            if _operational(outcome) == _operational(prior)
            else "accept-correction"
        )
        if disposition != expected:
            raise ValueError(
                f"frontier disposition mismatch for {candidate_id}: {disposition!r} != {expected!r}"
            )
    return sorted(decisions, key=lambda item: item["candidate_id"])


def build_final_decisions(
    prior_decisions: list[dict[str, Any]], frontier_decisions: list[dict[str, Any]]
) -> list[dict[str, Any]]:
    frontier_by_id = {item["candidate_id"]: item for item in frontier_decisions}
    result = []
    for prior in sorted(prior_decisions, key=lambda item: item["candidate_id"]):
        frontier = frontier_by_id.get(prior["candidate_id"])
        if frontier is None:
            result.append({**prior, "decision_source": "frozen-prior-ai"})
            continue
        outcome = frontier["outcome"]
        result.append(
            {
                "candidate_id": frontier["candidate_id"],
                "modulation_reading": frontier["modulation_reading"],
                "tonicization_reading": frontier["tonicization_reading"],
                "critic_evidence": frontier["critic_evidence"],
                "outcome": outcome,
                "confidence": frontier["confidence"],
                "reason_codes": frontier["reason_codes"],
                "operational_state_change": _operational(outcome),
                "decision_source": "frontier-review",
                "frontier_disposition": frontier["disposition"],
                "frontier_reviewer": frontier.get("reviewer"),
            }
        )
    if set(frontier_by_id) - {item["candidate_id"] for item in prior_decisions}:
        raise ValueError("frontier decisions contain identifiers outside the frozen decision set")
    return result


def revise_frontier_decisions(
    original_decisions: list[dict[str, Any]], revised_decisions: list[dict[str, Any]]
) -> list[dict[str, Any]]:
    """Replace only frontier decisions whose score evidence was revised."""
    original_by_id = {item["candidate_id"]: item for item in original_decisions}
    revised_by_id = {item["candidate_id"]: item for item in revised_decisions}
    unknown = set(revised_by_id) - set(original_by_id)
    if unknown:
        raise ValueError(
            f"source revisions contain cases outside the original frontier: {sorted(unknown)}"
        )
    return [
        revised_by_id.get(candidate_id, original_by_id[candidate_id])
        for candidate_id in sorted(original_by_id)
    ]
