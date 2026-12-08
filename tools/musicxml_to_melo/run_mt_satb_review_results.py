# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Validate blind SATB M/T reviews and build the frontier correction queue."""

from __future__ import annotations

import argparse
from hashlib import sha256
import json
from pathlib import Path
from typing import Any

from .mt_challenger import load_batches, validate_decisions
from .mt_satb_review_results import aggregate_reviews, validate_reviews


def _read(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def _write(path: Path, value: Any) -> None:
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def _sha256(path: Path) -> str:
    digest = sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def run(
    audit_root: Path,
    production_set_path: Path,
    prior_decision_root: Path,
) -> dict[str, Any]:
    packet_path = audit_root / "BLIND_REVIEW_PACKET.json"
    key_path = audit_root / "AUDIT_KEY.json"
    comparison_path = audit_root / "METHOD_COMPARISON.json"
    packet = _read(packet_path)
    key = _read(key_path)
    comparison = _read(comparison_path)
    review_paths = sorted((audit_root / "reviews").glob("blind-review-clean-*.json"))
    if not review_paths:
        raise FileNotFoundError("no clean blind review files found")
    decisions = validate_reviews(packet, [_read(path) for path in review_paths])
    result = aggregate_reviews(key, decisions)

    production = _read(production_set_path)
    prior_decisions = validate_decisions(production, load_batches(prior_decision_root))
    prior_by_id = {item["candidate_id"]: item for item in prior_decisions}
    candidate_by_id = {item["candidate_id"]: item for item in production["candidates"]}
    method_by_id = {item["candidate_id"]: item for item in comparison["candidates"]}
    blind_by_case = {item["case_id"]: item for item in packet["cases"]}
    primary_case_by_candidate = {
        item["candidate_id"]: item["case_id"]
        for item in key["cases"]
        if item["selection_stratum"] != "reviewer-consistency-duplicate"
    }

    queue = []
    for item in result["candidates"]:
        if not item["requires_frontier_review"]:
            continue
        candidate_id = item["candidate_id"]
        case_id = primary_case_by_candidate[candidate_id]
        queue.append(
            {
                "candidate_id": candidate_id,
                "case_id": case_id,
                "trigger": {
                    "duplicate_drift": item["duplicate_outcome_match"] is False,
                    "control_alert": item["control_alert"],
                    "challenger_supported_correction": item["challenger_supported_correction"],
                    "review_unresolved": item["review_outcome"]
                    in {"ambiguous", "insufficient-evidence"},
                },
                "candidate_metadata": candidate_by_id[candidate_id],
                "answer_hidden_score_packet": blind_by_case[case_id],
                "blind_review": item["review_decision"],
                "duplicate_outcome": item["duplicate_outcome"],
                "prior_ai_decision": prior_by_id[candidate_id],
                "independent_method_comparison": method_by_id[candidate_id],
                "required_frontier_result": {
                    "outcome": "modulation | tonicization | ambiguous | insufficient-evidence",
                    "modulation_reading": ["specific evidence, or [] if no plausible modulation reading exists"],
                    "tonicization_reading": ["specific evidence, or [] if no plausible tonicization reading exists"],
                    "critic_evidence": ["why the selected reading wins, or why neither wins"],
                    "reason_codes": ["one or more concise codes"],
                    "confidence": "0.0–1.0",
                    "disposition": "retain-prior | accept-correction | default-tonicization",
                    "rival_reading_rule": (
                        "Test the strongest plausible rival; do not invent one. Both readings are required "
                        "only for ambiguous or insufficient-evidence outcomes."
                    ),
                },
            }
        )

    result["input_sha256"] = {
        packet_path.name: _sha256(packet_path),
        key_path.name: _sha256(key_path),
        comparison_path.name: _sha256(comparison_path),
        **{f"reviews/{path.name}": _sha256(path) for path in review_paths},
    }
    result["frontier_review_count"] = len(queue)
    _write(audit_root / "BLIND_REVIEW_RESULTS.json", result)
    _write(
        audit_root / "FRONTIER_REVIEW_QUEUE.json",
        {
            "schema": "melo.mt-satb-frontier-review-queue.v2",
            "interpretation": (
                "These cases are not corrections by vote. They are cases where independent score evidence "
                "and the blind critic jointly challenge the frozen baseline, or where controls/duplicates exposed drift."
            ),
            "case_count": len(queue),
            "cases": queue,
        },
    )
    batch_root = audit_root / "frontier_batches"
    batch_root.mkdir(parents=True, exist_ok=True)
    batch_size = 34
    for batch_number, start in enumerate(range(0, len(queue), batch_size), start=1):
        batch = queue[start : start + batch_size]
        _write(
            batch_root / f"batch-{batch_number}.json",
            {
                "schema": "melo.mt-satb-frontier-review-batch.v2",
                "batch_number": batch_number,
                "case_count": len(batch),
                "cases": batch,
            },
        )
    print(
        json.dumps(
            {
                key: result[key]
                for key in (
                    "reviewed_unique_candidate_count",
                    "duplicate_drift_count",
                    "control_alert_count",
                    "challenger_supported_correction_count",
                    "frontier_review_count",
                )
            },
            sort_keys=True,
        )
    )
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("audit_root", type=Path)
    parser.add_argument("production_set", type=Path)
    parser.add_argument("prior_decision_root", type=Path)
    args = parser.parse_args()
    run(args.audit_root, args.production_set, args.prior_decision_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
