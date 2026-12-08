# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Evaluate deterministic music21 key baselines against When-in-Rome analyses."""

from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import time
from typing import Any, Iterable

from tools.tims_to_melo.canonical_records import _write_json


SEED = 20260802
_KEY_RE = re.compile(r"(?<![A-Za-z#b-])([A-Ga-g](?:[#b-])?):")
_MEASURE_RE = re.compile(r"^m(\d+)\s+(.*)$")


def normalize_key_claim(claim: str) -> tuple[str, str]:
    spelling = claim.replace("-", "b")
    mode = "La-mode" if spelling[0].islower() else "Do-mode"
    return spelling[0].upper() + spelling[1:], mode


def first_declared_key(text: str) -> tuple[str, str] | None:
    match = _KEY_RE.search(text)
    return None if match is None else normalize_key_claim(match.group(1))


def measure_start_keys(text: str) -> tuple[dict[int, tuple[str, str]], int]:
    """Return source key at each explicitly analyzed measure start.

    Within-measure changes update the following measure but do not rewrite the
    start state of the measure in which they occur.
    """
    current: tuple[str, str] | None = None
    result: dict[int, tuple[str, str]] = {}
    within_measure_changes = 0
    for line in text.splitlines():
        measure = _MEASURE_RE.fullmatch(line.strip())
        if measure is None or "=" in measure.group(2):
            continue
        number = int(measure.group(1))
        body = measure.group(2)
        keys = list(_KEY_RE.finditer(body))
        if keys and keys[0].start() == 0:
            current = normalize_key_claim(keys[0].group(1))
            keys = keys[1:]
        if current is not None:
            result[number] = current
        if keys:
            within_measure_changes += len(keys)
            current = normalize_key_claim(keys[-1].group(1))
    return result, within_measure_changes


def _prediction(key: Any) -> tuple[str, str]:
    tonic = key.tonic.name.replace("-", "b")
    mode = "La-mode" if key.mode == "minor" else "Do-mode"
    return tonic, mode


def _selected_pairs(root: Path, maximum: int | None) -> list[tuple[Path, Path]]:
    pairs = [
        (analysis, analysis.with_name("score.mxl"))
        for analysis in root.rglob("analysis.txt")
        if analysis.with_name("score.mxl").is_file()
    ]
    pairs.sort(
        key=lambda pair: hashlib.sha256(
            f"{SEED}:{pair[0].relative_to(root)}".encode("utf-8")
        ).hexdigest()
    )
    return pairs if maximum is None else pairs[:maximum]


def evaluate(root: Path, maximum: int | None = None) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    try:
        import music21
        from music21 import analysis as music21_analysis
        from music21 import converter
    except ImportError as exc:
        raise RuntimeError("music21 is required for this optional baseline") from exc
    pairs = _selected_pairs(root, maximum)
    global_counts: Counter[str] = Counter()
    local_counts: Counter[str] = Counter()
    errors: Counter[str] = Counter()
    detail: list[dict[str, Any]] = []
    started = time.monotonic()
    for analysis_path, score_path in pairs:
        text = analysis_path.read_text(encoding="utf-8")
        truth = first_declared_key(text)
        if truth is None:
            errors["missing_source_key"] += 1
            continue
        measure_truth, within = measure_start_keys(text)
        global_counts["eligible"] += 1
        local_counts["eligible"] += len(measure_truth)
        try:
            score = converter.parse(score_path)
            global_prediction = _prediction(score.analyze("key"))
        except Exception as exc:  # music21 uses format-specific exception classes
            errors[f"global:{type(exc).__name__}"] += 1
            detail.append(
                {
                    "source_id_sha256": hashlib.sha256(
                        str(analysis_path.relative_to(root)).encode("utf-8")
                    ).hexdigest(),
                    "truth": truth,
                    "global_prediction": None,
                    "global_exact": False,
                    "local": None,
                    "within_measure_key_changes": within,
                    "error": f"global:{type(exc).__name__}",
                }
            )
            continue
        global_counts["evaluated"] += 1
        global_counts["exact"] += global_prediction == truth
        global_counts["tonic"] += global_prediction[0] == truth[0]
        global_counts["mode"] += global_prediction[1] == truth[1]
        local_result: dict[str, Any] = {"evaluated": 0, "exact": 0, "tonic": 0, "mode": 0}
        try:
            analyzer = music21_analysis.floatingKey.KeyAnalyzer(score)
            predicted = analyzer.run()
            first_part = score.parts[0] if score.parts else score
            measures = list(first_part.getElementsByClass("Measure"))
            by_number = {
                int(measure.number): _prediction(key)
                for measure, key in zip(measures, predicted)
                if measure.number is not None
            }
            for number, expected in measure_truth.items():
                if number not in by_number:
                    continue
                actual = by_number[number]
                local_counts["evaluated"] += 1
                local_counts["exact"] += actual == expected
                local_counts["tonic"] += actual[0] == expected[0]
                local_counts["mode"] += actual[1] == expected[1]
                local_result["evaluated"] += 1
                local_result["exact"] += actual == expected
                local_result["tonic"] += actual[0] == expected[0]
                local_result["mode"] += actual[1] == expected[1]
        except Exception as exc:
            errors[f"local:{type(exc).__name__}"] += 1
        detail.append(
            {
                "source_id_sha256": hashlib.sha256(str(analysis_path.relative_to(root)).encode("utf-8")).hexdigest(),
                "truth": truth,
                "global_prediction": global_prediction,
                "global_exact": global_prediction == truth,
                "local": local_result,
                "within_measure_key_changes": within,
            }
        )
    def rates(counter: Counter[str]) -> dict[str, Any]:
        evaluated = counter["evaluated"]
        eligible = counter["eligible"]
        return {
            "eligible": eligible,
            "evaluated": evaluated,
            "coverage": evaluated / eligible if eligible else None,
            "exact_accuracy": counter["exact"] / evaluated if evaluated else None,
            "end_to_end_exact_accuracy": counter["exact"] / eligible if eligible else None,
            "tonic_accuracy": counter["tonic"] / evaluated if evaluated else None,
            "mode_accuracy": counter["mode"] / evaluated if evaluated else None,
        }
    summary = {
        "schema_version": "melo-tims-to-melo-music21-baseline/v1",
        "music21_version": music21.__version__,
        "algorithm_global": "music21 Stream.analyze('key') default Krumhansl-Schmuckler",
        "algorithm_local": "music21.analysis.floatingKey.KeyAnalyzer default four-measure window",
        "selection_seed": SEED,
        "available_complete_work_pairs": len(_selected_pairs(root, None)),
        "selected_work_count": len(pairs),
        "global": rates(global_counts),
        "local_measure_start": rates(local_counts),
        "errors": dict(sorted(errors.items())),
        "elapsed_seconds": time.monotonic() - started,
        "restricted_work_detail_committed": False,
    }
    return summary, detail


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--max-works", type=int)
    parser.add_argument("--summary-output", type=Path, required=True)
    parser.add_argument("--detail-output", type=Path, required=True)
    args = parser.parse_args(argv)
    summary, detail = evaluate(args.root, args.max_works)
    _write_json(args.summary_output, summary)
    _write_json(
        args.detail_output,
        {"schema_version": summary["schema_version"], "rows": detail},
    )
    print(json.dumps(summary, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
