# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Validate and aggregate answer-hidden SATB M/T reviews."""

from __future__ import annotations

from collections import Counter
from typing import Any, Iterable


OUTCOMES = frozenset({"modulation", "tonicization", "ambiguous", "insufficient-evidence"})
UNRESOLVED = frozenset({"ambiguous", "insufficient-evidence"})


def _strings(value: Any, field: str, *, allow_empty: bool = False) -> None:
    if not isinstance(value, list) or (not value and not allow_empty) or any(
        not isinstance(item, str) or not item.strip() for item in value
    ):
        requirement = "a string array" if allow_empty else "a nonempty string array"
        raise ValueError(f"{field} must be {requirement}")


def validate_reviews(
    packet: dict[str, Any], review_documents: Iterable[dict[str, Any]]
) -> list[dict[str, Any]]:
    expected = {item["case_id"] for item in packet["cases"]}
    decisions = []
    for document in review_documents:
        reviewer = document.get("reviewer")
        if not isinstance(reviewer, str) or not reviewer.strip():
            raise ValueError("a review document requires a reviewer")
        batch = document.get("decisions")
        if not isinstance(batch, list):
            raise ValueError(f"review {reviewer} lacks a decisions array")
        decisions.extend({**item, "reviewer": reviewer} for item in batch)
    identifiers = [item.get("case_id") for item in decisions]
    if len(identifiers) != len(set(identifiers)):
        raise ValueError("review decisions contain duplicate case identifiers")
    if set(identifiers) != expected:
        raise ValueError(
            f"review coverage mismatch; missing={sorted(expected - set(identifiers))}, "
            f"extra={sorted(set(identifiers) - expected)}"
        )
    for item in decisions:
        if item.get("outcome") not in OUTCOMES:
            raise ValueError(f"invalid review outcome for {item.get('case_id')}")
        outcome = item["outcome"]
        unresolved = outcome in UNRESOLVED
        _strings(item.get("modulation_reading"), "modulation_reading", allow_empty=outcome == "tonicization" and not unresolved)
        _strings(item.get("tonicization_reading"), "tonicization_reading", allow_empty=outcome == "modulation" and not unresolved)
        _strings(item.get("critic_evidence"), "critic_evidence")
        _strings(item.get("reason_codes"), "reason_codes")
        confidence = item.get("confidence")
        if not isinstance(confidence, (int, float)) or not 0 <= confidence <= 1:
            raise ValueError(f"invalid confidence for {item.get('case_id')}")
    return sorted(decisions, key=lambda item: item["case_id"])


def _operational(outcome: str) -> str:
    return "modulation" if outcome == "modulation" else "tonicization"


def aggregate_reviews(
    audit_key: dict[str, Any], decisions: list[dict[str, Any]]
) -> dict[str, Any]:
    key_by_case = {item["case_id"]: item for item in audit_key["cases"]}
    decision_by_case = {item["case_id"]: item for item in decisions}
    if set(key_by_case) != set(decision_by_case):
        raise ValueError("audit-key and review identifiers do not match")
    by_candidate: dict[str, list[tuple[dict[str, Any], dict[str, Any]]]] = {}
    for case_id, key in key_by_case.items():
        by_candidate.setdefault(key["candidate_id"], []).append((key, decision_by_case[case_id]))

    candidate_rows = []
    duplicate_pairs = 0
    duplicate_matches = 0
    for candidate_id, paired in sorted(by_candidate.items()):
        primary_items = [item for item in paired if item[0]["selection_stratum"] != "reviewer-consistency-duplicate"]
        duplicate_items = [item for item in paired if item[0]["selection_stratum"] == "reviewer-consistency-duplicate"]
        if len(primary_items) != 1 or len(duplicate_items) > 1:
            raise ValueError(f"invalid primary/duplicate topology for {candidate_id}")
        key, decision = primary_items[0]
        duplicate_decision = duplicate_items[0][1] if duplicate_items else None
        duplicate_match = None
        if duplicate_decision is not None:
            duplicate_pairs += 1
            duplicate_match = decision["outcome"] == duplicate_decision["outcome"]
            duplicate_matches += duplicate_match
        operational = _operational(decision["outcome"])
        control_alert = (
            key["selection_stratum"] == "agreement-control"
            and operational != key["prior_ai_outcome"]
        )
        challenger_supported_correction = (
            key["selection_stratum"] == "ai-score-surface-disagreement"
            and operational == key["score_surface_outcome"]
            and operational != key["prior_ai_outcome"]
        )
        requires_frontier = (
            duplicate_match is False
            or decision["outcome"] in UNRESOLVED
            or control_alert
            or challenger_supported_correction
        )
        candidate_rows.append(
            {
                "candidate_id": candidate_id,
                "selection_stratum": key["selection_stratum"],
                "prior_ai_outcome": key["prior_ai_outcome"],
                "score_surface_outcome": key["score_surface_outcome"],
                "review_outcome": decision["outcome"],
                "review_operational_outcome": operational,
                "reviewer": decision.get("reviewer", "unknown"),
                "review_decision": decision,
                "duplicate_outcome": None if duplicate_decision is None else duplicate_decision["outcome"],
                "duplicate_outcome_match": duplicate_match,
                "control_alert": control_alert,
                "challenger_supported_correction": challenger_supported_correction,
                "requires_frontier_review": requires_frontier,
            }
        )
    outcomes = Counter(item["review_outcome"] for item in candidate_rows)
    consistency_gate_passed = duplicate_pairs > 0 and duplicate_matches == duplicate_pairs
    if not consistency_gate_passed:
        for item in candidate_rows:
            item["requires_frontier_review"] = True
            item["frontier_review_reason"] = "blind_reviewer_consistency_gate_failed"
    return {
        "schema": "melo.mt-satb-blind-review-results.v2",
        "reviewed_unique_candidate_count": len(candidate_rows),
        "review_outcome_counts": dict(sorted(outcomes.items())),
        "duplicate_pair_count": duplicate_pairs,
        "duplicate_outcome_match_count": duplicate_matches,
        "duplicate_drift_count": duplicate_pairs - duplicate_matches,
        "reviewer_consistency_gate_passed": consistency_gate_passed,
        "control_alert_count": sum(item["control_alert"] for item in candidate_rows),
        "challenger_supported_correction_count": sum(
            item["challenger_supported_correction"] for item in candidate_rows
        ),
        "frontier_review_count": sum(item["requires_frontier_review"] for item in candidate_rows),
        "candidates": candidate_rows,
    }
