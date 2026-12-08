# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Freeze a label-hidden musical benchmark for frontier-AI M/T review."""

from __future__ import annotations

import argparse
from fractions import Fraction
from hashlib import sha256
import json
from pathlib import Path
import random
from typing import Any

from .mt_baselines import build_transition_examples
from .mt_benchmark import parse_key_modulation_dataset


SEED = "JiMS-MT-AI-Benchmark-2026-08-25-v1"


def _fraction(value: Any) -> Fraction:
    numerator = getattr(value, "numerator", None)
    denominator = getattr(value, "denominator", None)
    if numerator is not None and denominator is not None:
        return Fraction(int(numerator), int(denominator))
    return Fraction(str(value))


def _sonority_context(path: Path, start: Fraction, duration: Fraction) -> list[dict[str, Any]]:
    from music21 import converter

    score = converter.parse(str(path))
    chordified = score.chordify()
    lower = max(Fraction(0), start - 4)
    upper = min(_fraction(score.highestTime), start + duration + 4)
    result = []
    for event in chordified.flatten().notesAndRests:
        offset = _fraction(event.getOffsetInHierarchy(chordified))
        if not lower <= offset < upper:
            continue
        pitches = sorted(pitch.nameWithOctave for pitch in getattr(event, "pitches", ()))
        result.append(
            {
                "offset_from_candidate": str(offset - start),
                "duration_quarter_notes": str(_fraction(event.duration.quarterLength)),
                "pitches": pitches,
            }
        )
    return result


def run(benchmark_root: Path, output_root: Path) -> dict[str, Any]:
    examples = build_transition_examples(parse_key_modulation_dataset(benchmark_root))
    rng = random.Random(int.from_bytes(sha256(SEED.encode()).digest()[:8], "big"))
    selected = []
    for label in ("modulation", "tonicization"):
        population = sorted((item for item in examples if item.label == label), key=lambda item: item.example_id)
        selected.extend(rng.sample(population, 50))
    selected.sort(key=lambda item: item.example_id)
    packets = []
    reference = []
    for ordinal, item in enumerate(selected, start=1):
        candidate_id = f"kmd-hidden:{ordinal:03d}"
        packets.append(
            {
                "candidate_id": candidate_id,
                "source_family": item.source_family,
                "prior_key": item.prior_key,
                "candidate_key": item.destination_key,
                "candidate_offset_quarter_notes": item.offset_quarter_notes,
                "candidate_duration_quarter_notes": item.duration_quarter_notes,
                "sonority_context": _sonority_context(
                    benchmark_root / item.source_file,
                    Fraction(str(item.offset_quarter_notes)),
                    Fraction(str(item.duration_quarter_notes)),
                ),
            }
        )
        reference.append({"candidate_id": candidate_id, "label": item.label, "source_example_id": item.example_id})
    challenge = {
        "schema": "melo.mt-ai-benchmark-challenge.v1",
        "seed": SEED,
        "instruction": "Judge whether the candidate key becomes the governing tonal state. Do not inspect the source Humdrum file or reference artifact; all annotation text has intentionally been omitted from this packet.",
        "candidate_count": len(packets),
        "candidates": packets,
    }
    references = {
        "schema": "melo.mt-ai-benchmark-reference.v1",
        "seed": SEED,
        "label_counts": {"modulation": 50, "tonicization": 50},
        "references": reference,
    }
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "AI_BENCHMARK_CHALLENGE.json").write_text(json.dumps(challenge, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    (output_root / "AI_BENCHMARK_REFERENCE.json").write_text(json.dumps(references, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps({"candidate_count": len(packets), "label_counts": references["label_counts"]}, sort_keys=True))
    return challenge


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("benchmark_root", type=Path)
    parser.add_argument("output_root", type=Path)
    args = parser.parse_args()
    run(args.benchmark_root, args.output_root)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
