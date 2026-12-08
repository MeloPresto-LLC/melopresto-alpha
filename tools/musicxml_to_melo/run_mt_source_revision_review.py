# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build a frontier re-review queue for works whose score source changed."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from .mt_challenger import load_batches, validate_decisions


def _read(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old_audit", type=Path)
    parser.add_argument("new_audit", type=Path)
    parser.add_argument("production_set", type=Path)
    parser.add_argument("prior_decisions", type=Path)
    parser.add_argument("replacements", type=Path)
    args = parser.parse_args()
    production = _read(args.production_set)
    affected_works = {item["work_id"] for item in _read(args.replacements)["replacements"]}
    prior = validate_decisions(production, load_batches(args.prior_decisions))
    prior_by_id = {item["candidate_id"]: item for item in prior}
    candidate_by_id = {item["candidate_id"]: item for item in production["candidates"]}
    old_results = _read(args.old_audit / "FRONTIER_REVIEW_RESULTS.json")
    old_by_id = {item["candidate_id"]: item for item in old_results["frontier_decisions"]}
    new_key = _read(args.new_audit / "AUDIT_KEY.json")
    new_packet = _read(args.new_audit / "BLIND_REVIEW_PACKET.json")
    new_methods = _read(args.new_audit / "METHOD_COMPARISON.json")
    blind_by_case = {item["case_id"]: item for item in new_packet["cases"]}
    method_by_id = {item["candidate_id"]: item for item in new_methods["candidates"]}
    queue = []
    seen = set()
    for key in new_key["cases"]:
        candidate_id = key["candidate_id"]
        candidate = candidate_by_id[candidate_id]
        if candidate["work_id"] not in affected_works or candidate_id in seen:
            continue
        seen.add(candidate_id)
        queue.append(
            {
                "candidate_id": candidate_id,
                "case_id": key["case_id"],
                "candidate_metadata": candidate,
                "corrected_score_packet": blind_by_case[key["case_id"]],
                "prior_ai_decision": prior_by_id[candidate_id],
                "superseded_frontier_decision": old_by_id.get(candidate_id),
                "corrected_score_surface": method_by_id[candidate_id]["score_surface"],
                "required_result": {
                    "outcome": "modulation | tonicization | ambiguous | insufficient-evidence",
                    "modulation_reading": ["specific evidence, or [] if no plausible modulation reading exists"],
                    "tonicization_reading": ["specific evidence, or [] if no plausible tonicization reading exists"],
                    "critic_evidence": ["why the selected reading wins, or why neither wins"],
                    "reason_codes": ["one or more concise codes"],
                    "confidence": "0.0–1.0",
                    "disposition": "retain-prior | accept-correction | default-tonicization",
                },
            }
        )
    output = args.new_audit / "SOURCE_REVISION_FRONTIER_QUEUE.json"
    output.write_text(
        json.dumps(
            {
                "schema": "melo.mt-source-revision-frontier-queue.v1",
                "affected_work_count": len(affected_works),
                "case_count": len(queue),
                "cases": queue,
            },
            indent=2,
            sort_keys=True,
        )
        + "\n",
        encoding="utf-8",
    )
    print(json.dumps({"affected_work_count": len(affected_works), "case_count": len(queue)}))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
