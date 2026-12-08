# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Freeze the first 100 adjudicated whole works and their AI packets."""

from __future__ import annotations

import argparse
import json
from pathlib import Path


def run(corpus_manifest_path: Path, transition_path: Path, output_root: Path) -> dict:
    corpus = json.loads(corpus_manifest_path.read_text(encoding="utf-8"))
    receipts = {item["work_id"]: item for item in corpus["work_receipts"]}
    eligible = [
        item
        for item in corpus["works"]
        if item["score_features"]["part_count"] == 4 and receipts[item["work_id"]]["parse_status"] == "parsed"
    ]
    eligible.sort(
        key=lambda item: (
            receipts[item["work_id"]]["source_state_change_count"],
            item["difficulty_score"],
            item["work_id"],
        )
    )
    works = eligible[:100]
    selected_ids = {item["work_id"] for item in works}
    transitions = [
        json.loads(line)
        for line in transition_path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
    packets = [item for item in transitions if item["work_id"] in selected_ids]
    packets.sort(key=lambda item: item["candidate_id"])
    result = {
        "schema": "melo.mt-production-100.v1",
        "selection_rule": "100 strict-four-part parsed works with the fewest inherited tonal-state changes, then lowest preregistered conversion difficulty and work identifier",
        "work_count": len(works),
        "transition_candidate_count": len(packets),
        "works": works,
        "candidates": packets,
    }
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "PRODUCTION_100_SET.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps({"works": len(works), "transition_candidates": len(packets)}, sort_keys=True))
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus_manifest", type=Path)
    parser.add_argument("transition_population", type=Path)
    parser.add_argument("output_root", type=Path)
    args = parser.parse_args()
    run(args.corpus_manifest, args.transition_population, args.output_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
