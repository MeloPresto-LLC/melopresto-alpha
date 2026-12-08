# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Score label-hidden frontier-AI decisions against the KMD reference."""

from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path

from .mt_baselines import binary_metrics
from .mt_challenger import load_batches, validate_decisions


def _report(results: dict) -> str:
    metrics = results["operational_binary_metrics"]
    return "\n".join(
        [
            "# Label-hidden Frontier-AI Benchmark",
            "",
            f"The frontier-AI challenger judged all {results['candidate_count']} annotation-hidden musical packets. Research outcomes were {results['outcome_counts']}; {results['unresolved_count']} cases were unresolved and therefore mapped operationally to tonicization/no state change.",
            "",
            f"Against the balanced textbook reference, operational accuracy is {metrics['accuracy']:.3f}, balanced accuracy is {metrics['balanced_accuracy']:.3f}, modulation F1 is {metrics['per_class']['modulation']['f1']:.3f}, and tonicization F1 is {metrics['per_class']['tonicization']['f1']:.3f}.",
            "",
            f"Coverage-conditioned accuracy over resolved research outcomes is {results['resolved_only_accuracy']:.3f} at {results['resolved_coverage']:.3f} coverage. The score measures judgment from pitch context and candidate keys; source annotation text and the reference file were withheld from the judging agents.",
            "",
        ]
    )


def run(challenge_path: Path, reference_path: Path, batch_root: Path, output_root: Path) -> dict:
    challenge = json.loads(challenge_path.read_text(encoding="utf-8"))
    reference = json.loads(reference_path.read_text(encoding="utf-8"))
    decisions = validate_decisions(challenge, load_batches(batch_root))
    truth = {item["candidate_id"]: item["label"] for item in reference["references"]}
    labels = [truth[item["candidate_id"]] for item in decisions]
    predictions = ["modulation" if item["outcome"] == "modulation" else "tonicization" for item in decisions]
    resolved = [item for item in decisions if item["outcome"] in {"modulation", "tonicization"}]
    resolved_correct = sum(item["outcome"] == truth[item["candidate_id"]] for item in resolved)
    outcomes = Counter(item["outcome"] for item in decisions)
    results = {
        "schema": "melo.mt-ai-benchmark-results.v1",
        "candidate_count": len(decisions),
        "outcome_counts": dict(sorted(outcomes.items())),
        "unresolved_count": len(decisions) - len(resolved),
        "unresolved_rate": (len(decisions) - len(resolved)) / len(decisions),
        "resolved_coverage": len(resolved) / len(decisions),
        "resolved_only_accuracy": resolved_correct / len(resolved) if resolved else 0.0,
        "operational_binary_metrics": binary_metrics(labels, predictions),
        "decisions": decisions,
    }
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "AI_BENCHMARK_RESULTS.json").write_text(json.dumps(results, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    (output_root / "AI_BENCHMARK_RESULTS.md").write_text(_report(results), encoding="utf-8")
    print(json.dumps({key: results[key] for key in ("candidate_count", "outcome_counts", "unresolved_rate", "resolved_only_accuracy")}, sort_keys=True))
    return results


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("challenge", type=Path)
    parser.add_argument("reference", type=Path)
    parser.add_argument("batch_root", type=Path)
    parser.add_argument("output_root", type=Path)
    args = parser.parse_args()
    run(args.challenge, args.reference, args.batch_root, args.output_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
