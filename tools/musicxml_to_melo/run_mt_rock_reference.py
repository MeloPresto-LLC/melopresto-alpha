# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build or evaluate the answer-hidden RockCorpus M/T experiment."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any

from .mt_challenger import load_batches
from .mt_rock_reference import build_experiment, evaluate_experiment


def _write(path: Path, value: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )


def _batch_challenge(challenge: dict[str, Any], output_root: Path, count: int) -> None:
    if count < 1:
        raise ValueError("batch count must be positive")
    candidates = challenge["candidates"]
    for index in range(count):
        selected = candidates[index::count]
        _write(
            output_root / "challenge_batches" / f"batch-{index + 1:02d}.json",
            {
                **{key: value for key, value in challenge.items() if key != "candidates"},
                "candidate_count": len(selected),
                "batch_ordinal": index + 1,
                "batch_count": count,
                "candidates": selected,
            },
        )


def build(source_root: Path, output_root: Path, *, batch_count: int) -> dict[str, Any]:
    challenge, reference, manifest = build_experiment(
        source_root / "expanded" / "rs200_harmony_exp",
        source_root / "timed" / "rs200_harmony_clt",
    )
    _write(output_root / "ROCK_CHALLENGE.json", challenge)
    _write(output_root / "ROCK_REFERENCE.json", reference)
    _write(output_root / "ROCK_MANIFEST.json", manifest)
    _batch_challenge(challenge, output_root, batch_count)
    return manifest


def evaluate(
    challenge_path: Path,
    reference_path: Path,
    decision_root: Path,
    output_path: Path,
    *,
    bootstrap_iterations: int,
) -> dict[str, Any]:
    challenge = json.loads(challenge_path.read_text(encoding="utf-8"))
    reference = json.loads(reference_path.read_text(encoding="utf-8"))
    batches = load_batches(decision_root)
    decisions = [
        {**decision, "batch_ordinal": batch.get("batch_ordinal")}
        for batch in batches
        for decision in batch["decisions"]
    ]
    result = evaluate_experiment(
        challenge,
        reference,
        decisions,
        bootstrap_iterations=bootstrap_iterations,
    )
    _write(output_path, result)
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    build_parser = commands.add_parser("build")
    build_parser.add_argument("source_root", type=Path)
    build_parser.add_argument("output_root", type=Path)
    build_parser.add_argument("--batch-count", type=int, default=3)
    evaluate_parser = commands.add_parser("evaluate")
    evaluate_parser.add_argument("challenge", type=Path)
    evaluate_parser.add_argument("reference", type=Path)
    evaluate_parser.add_argument("decision_root", type=Path)
    evaluate_parser.add_argument("output", type=Path)
    evaluate_parser.add_argument("--bootstrap-iterations", type=int, default=10_000)
    args = parser.parse_args()
    if args.command == "build":
        result = build(args.source_root, args.output_root, batch_count=args.batch_count)
    else:
        result = evaluate(
            args.challenge,
            args.reference,
            args.decision_root,
            args.output,
            bootstrap_iterations=args.bootstrap_iterations,
        )
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
