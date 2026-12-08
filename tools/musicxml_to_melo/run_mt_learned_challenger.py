# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Evaluate released Micchi learned-harmony outputs as an M/T challenger."""

from __future__ import annotations

import argparse
import csv
import io
import json
from pathlib import Path
import subprocess

from .mt_baselines import binary_metrics, build_transition_examples
from .mt_benchmark import parse_key_modulation_dataset


def _key_name(token: str) -> str:
    from music21 import key

    token = token.strip()
    mode = "minor" if token[0].islower() else "major"
    pitch = token[0].upper() + token[1:].replace("b", "-")
    return str(key.Key(pitch, mode))


def _released_csv(repo: Path, revision: str, family: str, stem: str) -> list[tuple[float, float, str]]:
    path = f"model_3_outputs/{family}/{stem}.csv"
    completed = subprocess.run(
        ["git", "-C", str(repo), "show", f"{revision}:{path}"],
        check=True,
        capture_output=True,
        text=True,
    )
    return [(float(row[0]), float(row[1]), _key_name(row[2])) for row in csv.reader(io.StringIO(completed.stdout))]


def run(benchmark_root: Path, experiment_repo: Path, revision: str, output_root: Path) -> dict:
    examples = build_transition_examples(parse_key_modulation_dataset(benchmark_root))
    cache = {}
    decisions = []
    labels = []
    predictions = []
    resolved_labels = []
    resolved_predictions = []
    for item in examples:
        family, filename = item.source_file.split("/", 1)
        stem = Path(filename).stem
        key = (family, stem)
        if key not in cache:
            cache[key] = _released_csv(experiment_repo, revision, family, stem)
        predicted_key = next(
            (value for start, end, value in cache[key] if start <= item.offset_quarter_notes < end),
            None,
        )
        if predicted_key == item.destination_key:
            outcome = "modulation"
        elif predicted_key == item.prior_key:
            outcome = "tonicization"
        else:
            outcome = "insufficient-evidence"
        operational = "modulation" if outcome == "modulation" else "tonicization"
        labels.append(item.label)
        predictions.append(operational)
        if outcome != "insufficient-evidence":
            resolved_labels.append(item.label)
            resolved_predictions.append(outcome)
        decisions.append(
            {
                "example_id": item.example_id,
                "reference": item.label,
                "predicted_key": predicted_key,
                "outcome": outcome,
                "operational_outcome": operational,
            }
        )
    resolved_metrics = binary_metrics(resolved_labels, resolved_predictions) if resolved_labels else None
    results = {
        "schema": "melo.mt-learned-challenger.v1",
        "model": "released Micchi harmonic-analysis model outputs",
        "experiment_revision": revision,
        "example_count": len(examples),
        "resolved_count": len(resolved_labels),
        "unresolved_count": len(examples) - len(resolved_labels),
        "resolved_coverage": len(resolved_labels) / len(examples),
        "operational_metrics": binary_metrics(labels, predictions),
        "resolved_metrics": resolved_metrics,
        "decisions": decisions,
    }
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "LEARNED_CHALLENGER_RESULTS.json").write_text(json.dumps(results, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    metrics = results["operational_metrics"]
    (output_root / "LEARNED_CHALLENGER_RESULTS.md").write_text(
        "\n".join(
            [
                "# Released Learned-Harmony Challenger",
                "",
                f"The released Micchi learned-harmony outputs resolve {results['resolved_count']} of {results['example_count']} event candidates by predicting either the prior or candidate key. With all other predictions mapped conservatively to tonicization, balanced accuracy is {metrics['balanced_accuracy']:.3f}, modulation F1 is {metrics['per_class']['modulation']['f1']:.3f}, and tonicization F1 is {metrics['per_class']['tonicization']['f1']:.3f}.",
                "",
                "The evaluation reuses released model outputs and therefore avoids installing the legacy TensorFlow runtime into MeloPresto. It is a learned evidence challenger, not a new runtime dependency.",
                "",
            ]
        ),
        encoding="utf-8",
    )
    print(json.dumps({"resolved_coverage": results["resolved_coverage"], "operational_metrics": metrics}, sort_keys=True))
    return results


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("benchmark_root", type=Path)
    parser.add_argument("experiment_repo", type=Path)
    parser.add_argument("output_root", type=Path)
    parser.add_argument("--revision", default="origin/experiments_rebased")
    args = parser.parse_args()
    run(args.benchmark_root, args.experiment_repo, args.revision, args.output_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
