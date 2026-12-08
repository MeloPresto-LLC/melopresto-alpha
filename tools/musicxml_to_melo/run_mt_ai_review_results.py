# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Compare independent complete-work AI reviews with primary decisions."""

from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path

from .mt_challenger import validate_decisions


def _kappa(first: list[bool], second: list[bool]) -> float:
    observed = sum(a == b for a, b in zip(first, second, strict=True)) / len(first)
    first_true = sum(first) / len(first)
    second_true = sum(second) / len(second)
    expected = first_true * second_true + (1 - first_true) * (1 - second_true)
    return (observed - expected) / (1 - expected) if expected != 1 else 1.0


def run(challenge_path: Path, primary_path: Path, review_root: Path, output_root: Path) -> dict:
    challenge = json.loads(challenge_path.read_text(encoding="utf-8"))
    primary = {item["candidate_id"]: item for item in json.loads(primary_path.read_text(encoding="utf-8"))["decisions"]}
    review_batches = [json.loads(path.read_text(encoding="utf-8")) for path in sorted(review_root.glob("review-*.json"))]
    review_ids = [item["candidate_id"] for batch in review_batches for item in batch["decisions"]]
    metadata = {item["candidate_id"]: item for item in challenge["candidates"]}
    subset = {"candidates": [metadata[candidate_id] for candidate_id in review_ids]}
    reviews = validate_decisions(subset, review_batches)
    research_exact = sum(item["outcome"] == primary[item["candidate_id"]]["outcome"] for item in reviews)
    primary_binary = [primary[item["candidate_id"]]["outcome"] == "modulation" for item in reviews]
    review_binary = [item["outcome"] == "modulation" for item in reviews]
    binary_exact = sum(a == b for a, b in zip(primary_binary, review_binary, strict=True))
    result = {
        "schema": "melo.mt-ai-independent-review.v1",
        "review_count": len(reviews),
        "research_outcome_exact_agreement": research_exact / len(reviews),
        "operational_state_change_agreement": binary_exact / len(reviews),
        "operational_cohen_kappa": _kappa(primary_binary, review_binary),
        "primary_outcome_counts": dict(sorted(Counter(primary[item["candidate_id"]]["outcome"] for item in reviews).items())),
        "review_outcome_counts": dict(sorted(Counter(item["outcome"] for item in reviews).items())),
        "reviews": reviews,
    }
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "AI_REVIEW_RESULTS.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    (output_root / "AI_REVIEW_RESULTS.md").write_text(
        "\n".join(
            [
                "# Independent AI Review",
                "",
                f"Independent reviewers re-adjudicated {result['review_count']} complete-work challenge cases without reading the primary decisions. Exact four-outcome agreement is {result['research_outcome_exact_agreement']:.3f}; operational state-change agreement is {result['operational_state_change_agreement']:.3f}; binary Cohen's kappa, a chance-corrected agreement statistic, is {result['operational_cohen_kappa']:.3f}.",
                "",
            ]
        ),
        encoding="utf-8",
    )
    print(json.dumps({key: result[key] for key in ("review_count", "research_outcome_exact_agreement", "operational_state_change_agreement", "operational_cohen_kappa")}, sort_keys=True))
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("challenge", type=Path)
    parser.add_argument("primary", type=Path)
    parser.add_argument("review_root", type=Path)
    parser.add_argument("output_root", type=Path)
    args = parser.parse_args()
    run(args.challenge, args.primary, args.review_root, args.output_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
