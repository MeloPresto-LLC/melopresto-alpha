# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Freeze frontier SATB M/T results and build production-v3 decisions."""

from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path
from typing import Any

from .mt_challenger import load_batches, validate_decisions
from .mt_satb_frontier_results import (
    build_final_decisions,
    revise_frontier_decisions,
    validate_frontier_reviews,
)
from .mt_satb_rock_audit import replay_state_timeline


def _read(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def _write(path: Path, value: Any) -> None:
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def _operational(item: dict[str, Any]) -> str:
    return "modulation" if item["outcome"] == "modulation" else "tonicization"


def run(
    audit_root: Path,
    production_set_path: Path,
    prior_decision_root: Path,
    *,
    base_frontier_results_path: Path | None = None,
    source_revision_queue_path: Path | None = None,
    source_revision_review_path: Path | None = None,
) -> dict[str, Any]:
    revision_arguments = (
        base_frontier_results_path,
        source_revision_queue_path,
        source_revision_review_path,
    )
    if any(revision_arguments) and not all(revision_arguments):
        raise ValueError("all source-revision arguments must be supplied together")
    if all(revision_arguments):
        base = _read(base_frontier_results_path)
        original_frontier = base["frontier_decisions"]
        revised_frontier = validate_frontier_reviews(
            _read(source_revision_queue_path), [_read(source_revision_review_path)]
        )
        frontier = revise_frontier_decisions(original_frontier, revised_frontier)
    else:
        queue = _read(audit_root / "FRONTIER_REVIEW_QUEUE.json")
        review_paths = sorted((audit_root / "frontier_reviews").glob("frontier-review-*.json"))
        if not review_paths:
            raise FileNotFoundError("no frontier review files found")
        frontier = validate_frontier_reviews(queue, [_read(path) for path in review_paths])
    production = _read(production_set_path)
    prior = validate_decisions(production, load_batches(prior_decision_root))
    final = build_final_decisions(prior, frontier)
    validate_decisions(production, [{"decisions": final}])

    prior_by_id = {item["candidate_id"]: item for item in prior}
    final_by_id = {item["candidate_id"]: item for item in final}
    prior_outcomes = {candidate_id: _operational(item) for candidate_id, item in prior_by_id.items()}
    final_outcomes = {candidate_id: _operational(item) for candidate_id, item in final_by_id.items()}
    prior_replay = replay_state_timeline(production["candidates"], prior_outcomes)
    final_replay = replay_state_timeline(production["candidates"], final_outcomes)
    prior_replay_by_id = {item["candidate_id"]: item for item in prior_replay["candidates"]}
    final_replay_by_id = {item["candidate_id"]: item for item in final_replay["candidates"]}
    timeline_differences = []
    for candidate_id in sorted(prior_replay_by_id):
        old = prior_replay_by_id[candidate_id]
        new = final_replay_by_id[candidate_id]
        if (
            old["emitted_state_change"] != new["emitted_state_change"]
            or old["governing_state_after"] != new["governing_state_after"]
        ):
            timeline_differences.append(
                {
                    "candidate_id": candidate_id,
                    "prior": old,
                    "final": new,
                }
            )

    result = {
        "schema": "melo.mt-satb-frontier-results.v2",
        "frontier_review_count": len(frontier),
        "frontier_outcome_counts": dict(sorted(Counter(item["outcome"] for item in frontier).items())),
        "frontier_disposition_counts": dict(
            sorted(Counter(item["disposition"] for item in frontier).items())
        ),
        "final_outcome_counts": dict(sorted(Counter(item["outcome"] for item in final).items())),
        "research_outcome_change_count": sum(
            prior_by_id[item["candidate_id"]]["outcome"] != item["outcome"] for item in final
        ),
        "operational_decision_change_count": sum(
            _operational(prior_by_id[item["candidate_id"]]) != _operational(item) for item in final
        ),
        "prior_emitted_state_change_count": prior_replay["emitted_state_change_count"],
        "final_emitted_state_change_count": final_replay["emitted_state_change_count"],
        "timeline_difference_count": len(timeline_differences),
        "timeline_differences": timeline_differences,
        "frontier_decisions": frontier,
    }
    _write(audit_root / "FRONTIER_REVIEW_RESULTS.json", result)
    final_root = audit_root / "final_decisions"
    final_root.mkdir(parents=True, exist_ok=True)
    batch_size = 60
    for batch_number, start in enumerate(range(0, len(final), batch_size), start=1):
        _write(
            final_root / f"batch-{batch_number}.json",
            {"schema": "melo.mt-production-decisions.v3", "decisions": final[start : start + batch_size]},
        )
    print(
        json.dumps(
            {
                key: result[key]
                for key in (
                    "frontier_review_count",
                    "research_outcome_change_count",
                    "operational_decision_change_count",
                    "prior_emitted_state_change_count",
                    "final_emitted_state_change_count",
                    "timeline_difference_count",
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
    parser.add_argument("--base-frontier-results", type=Path)
    parser.add_argument("--source-revision-queue", type=Path)
    parser.add_argument("--source-revision-review", type=Path)
    args = parser.parse_args()
    run(
        args.audit_root,
        args.production_set,
        args.prior_decision_root,
        base_frontier_results_path=args.base_frontier_results,
        source_revision_queue_path=args.source_revision_queue,
        source_revision_review_path=args.source_revision_review,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
