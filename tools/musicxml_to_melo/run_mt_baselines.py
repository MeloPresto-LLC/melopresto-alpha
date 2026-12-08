# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Run transparent M/T baselines over the released textbook events."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import time

from .mt_baselines import build_transition_examples, evaluate_leave_one_family_out
from .mt_benchmark import parse_key_modulation_dataset


def _report(results: dict, elapsed: float) -> str:
    lines = [
        "# Transparent M/T Baseline Results",
        "",
        f"The executable event set contains {results['example_count']} examples: {results['label_counts']['modulation']} persistent-key changes and {results['label_counts']['tonicization']} contiguous applied-key spans.",
        "",
        "Evaluation holds out one textbook family at a time. The source-annotation oracle is deliberately tautological: colon/key declarations define the modulation examples and slash-applied figures define the tonicization examples. Its perfect score measures parser fidelity, not adjudication ability.",
        "",
        "| Model | Accuracy | Balanced accuracy | Modulation F1 | Tonicization F1 |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for name, metrics in results["aggregate"].items():
        lines.append(
            f"| {name} | {metrics['accuracy']:.3f} | {metrics['balanced_accuracy']:.3f} | {metrics['per_class']['modulation']['f1']:.3f} | {metrics['per_class']['tonicization']['f1']:.3f} |"
        )
    lines.extend(
        [
            "",
            "## Interpretation",
            "",
            "The literal source convention cannot be beaten on this dataset because it constructs the reference labels. The transparent challengers test whether duration, event density, return shape, tonic arrival, cadence shape, and key distance generalize across textbook families; their errors measure the inadequacy of those cues alone.",
            "",
            "This benchmark validates parsing, event construction, metrics, source-family isolation, and the applicability of Common-Practice evidence. It cannot by itself prove that an inherited colon declaration in a complete work was over-analysis, because the dataset contains no colon declarations labeled as tonicizations. That negative evidence must come from competing complete-work analyses and the locked MeloPresto challenge set.",
            "",
            f"Wall time: {elapsed:.3f} seconds.",
            "",
        ]
    )
    return "\n".join(lines)


def run(benchmark_root: Path, output_root: Path) -> dict:
    started = time.perf_counter()
    records = parse_key_modulation_dataset(benchmark_root)
    examples = build_transition_examples(records)
    results = evaluate_leave_one_family_out(examples)
    elapsed = time.perf_counter() - started
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "BASELINE_RESULTS.json").write_text(
        json.dumps(results, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    (output_root / "BASELINE_RESULTS.md").write_text(
        _report(results, elapsed), encoding="utf-8"
    )
    print(json.dumps(results["aggregate"], sort_keys=True))
    return results


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("benchmark_root", type=Path)
    parser.add_argument("output_root", type=Path)
    args = parser.parse_args()
    run(args.benchmark_root, args.output_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
