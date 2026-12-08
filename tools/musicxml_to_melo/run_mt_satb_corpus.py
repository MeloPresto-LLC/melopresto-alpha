# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Generate complete-work SATB M/T population artifacts."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from .mt_satb_corpus import build_corpus


def _report(manifest: dict, transitions: list[dict], challenge: dict) -> str:
    works = manifest["source_population_count"]
    parsed = manifest["parse_status_counts"].get("parsed", 0)
    failed = manifest["parse_status_counts"].get("failed", 0)
    calibration_transitions = sum(item["cohort"] == "calibration" for item in transitions)
    return "\n".join(
        [
            "# Complete-work SATB M/T Corpus",
            "",
            f"The source population contains {works} complete score-analysis pairs: 371 Bach chorales and 41 Goudimel psalms. The frozen Option 3 experiment uses the 400 lowest preregistered-difficulty pairs; the other 12 remain in the complete population rather than disappearing from the research record.",
            "",
            f"RomanText parsing succeeded for {parsed} works and failed for {failed}. The parsed analyses contain {len(transitions)} inherited tonal-state changes. These are candidate boundaries, not accepted MeloPresto state changes.",
            "",
            f"The already-exposed 40-work calibration cohort contributes {calibration_transitions} candidates. The locked challenge set contains {challenge['selected_count']} candidates: {challenge['probability_count']} selected by deterministic probability sampling and {challenge['disagreement_enriched_count']} selected because simple persistence/cadence heuristics have the greatest reason to contest the inherited change.",
            "",
            "The 100-work confirmation cohort remains untouched by challenge selection and method development. Source family and score digest remain attached for leakage control; rights metadata is retained only for lawful redistribution decisions.",
            "",
        ]
    )


def run(
    manifest_path: Path,
    when_root: Path,
    goudimel_score_root: Path,
    output_root: Path,
) -> dict:
    manifest, transitions, challenge = build_corpus(
        manifest_path, when_root, goudimel_score_root
    )
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "SATB_CORPUS_MANIFEST.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    with (output_root / "SATB_TRANSITION_POPULATION.jsonl").open("w", encoding="utf-8") as stream:
        for item in transitions:
            stream.write(json.dumps(item, sort_keys=True) + "\n")
    (output_root / "SATB_CHALLENGE_SET.json").write_text(json.dumps(challenge, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    (output_root / "SATB_CORPUS_REPORT.md").write_text(_report(manifest, transitions, challenge), encoding="utf-8")
    print(json.dumps({"works": manifest["source_population_count"], "transitions": len(transitions), "challenge": challenge["selected_count"]}, sort_keys=True))
    return manifest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("when_root", type=Path)
    parser.add_argument("goudimel_score_root", type=Path)
    parser.add_argument("output_root", type=Path)
    args = parser.parse_args()
    run(
        args.manifest,
        args.when_root,
        args.goudimel_score_root,
        args.output_root,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
