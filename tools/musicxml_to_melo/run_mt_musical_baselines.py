# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Run pitch-profile, melody, Bass, and persistence M/T baselines."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import time

from .mt_baselines import build_transition_examples
from .mt_benchmark import parse_key_modulation_dataset
from .mt_musical_baselines import evaluate_musical_baselines, extract_musical_evidence


def _report(results: dict, elapsed: float) -> str:
    lines = [
        "# Musical-evidence M/T Baselines",
        "",
        "These label-hidden baselines compare candidate and prior keys through multi-window Krumhansl–Schmuckler pitch-profile correlation, diatonic coverage, melody and Bass tonic anchoring, duration, onset persistence, return shape, and key distance. Entire textbook families are held out during fitting.",
        "",
        "| Model | Accuracy | Balanced accuracy | Modulation F1 | Tonicization F1 |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for name, metrics in results["aggregate"].items():
        lines.append(f"| {name} | {metrics['accuracy']:.3f} | {metrics['balanced_accuracy']:.3f} | {metrics['per_class']['modulation']['f1']:.3f} | {metrics['per_class']['tonicization']['f1']:.3f} |")
    lines.extend(["", f"Wall time: {elapsed:.3f} seconds.", ""])
    return "\n".join(lines)


def run(benchmark_root: Path, output_root: Path) -> dict:
    started = time.perf_counter()
    examples = build_transition_examples(parse_key_modulation_dataset(benchmark_root))
    evidence = extract_musical_evidence(examples, benchmark_root)
    results = evaluate_musical_baselines(evidence)
    elapsed = time.perf_counter() - started
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "MUSICAL_BASELINE_RESULTS.json").write_text(json.dumps(results, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    (output_root / "MUSICAL_BASELINE_RESULTS.md").write_text(_report(results, elapsed), encoding="utf-8")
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
