# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Consolidate frontier-AI adversarial M/T challenge decisions."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from .mt_challenger import load_batches, summarize, validate_decisions


def _report(results: dict) -> str:
    counts = results["outcome_counts"]
    return "\n".join(
        [
            "# Frontier-AI Adversarial Challenger Results",
            "",
            f"The challenger completed all {results['challenge_count']} locked complete-work cases. It accepted {results['accepted_state_change_count']} inherited changes and rejected or conservatively withheld {results['avoided_source_state_change_count']}. Outcomes were {counts}.",
            "",
            f"The unresolved rate is {results['unresolved_rate']:.3f}. Every unresolved case passed the structural gate requiring substantive modulation and tonicization readings, critic evidence, and explicit reason codes; operational export therefore keeps the prior state for those cases.",
            "",
            "These numbers measure coverage, source disagreement, and disciplined use of unresolved outcomes. They are not an accuracy claim because the complete-work challenge does not have musician-created M/T labels. Accuracy is evaluated separately against the released textbook benchmark and by an independent adversarial review sample.",
            "",
        ]
    )


def run(challenge_path: Path, batch_root: Path, output_root: Path) -> dict:
    challenge = json.loads(challenge_path.read_text(encoding="utf-8"))
    decisions = validate_decisions(challenge, load_batches(batch_root))
    results = summarize(challenge, decisions)
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "CHALLENGER_RESULTS.json").write_text(json.dumps(results, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    (output_root / "CHALLENGER_RESULTS.md").write_text(_report(results), encoding="utf-8")
    print(json.dumps({key: results[key] for key in ("challenge_count", "outcome_counts", "unresolved_rate")}, sort_keys=True))
    return results


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("challenge", type=Path)
    parser.add_argument("batch_root", type=Path)
    parser.add_argument("output_root", type=Path)
    args = parser.parse_args()
    run(args.challenge, args.batch_root, args.output_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
