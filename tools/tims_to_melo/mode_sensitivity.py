# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Compare declared and independently inferred MeloPresto modes in DCML analyses."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import csv
from itertools import groupby
import json
from pathlib import Path
import random
from typing import Any, Mapping, Sequence

from tools.tims_to_melo.canonical_records import _write_json
from tools.tims_to_melo.dcml import interpret_harmony_row, interpret_tonal_region


SEED = 20260802
BOOTSTRAP_ITERATIONS = 10_000


def tonic_quality(row: Mapping[str, object]) -> str | None:
    """Use only an unaltered, unapplied tonic triad's published quality."""
    if str(row.get("special", "")) or str(row.get("relativeroot", "")):
        return None
    numeral = str(row.get("numeral", ""))
    if numeral == "I":
        return "Do-mode"
    if numeral == "i":
        return "La-mode"
    return None


def infer_nearest_tonic_modes(rows: Sequence[Mapping[str, object]]) -> list[tuple[str | None, str]]:
    """Infer each row's Do/La mode without reading TiMS key capitalization."""
    evidence = [(index, mode) for index, row in enumerate(rows) if (mode := tonic_quality(row))]
    decisions: list[tuple[str | None, str]] = []
    for index in range(len(rows)):
        if not evidence:
            decisions.append((None, "no_tonic_quality_evidence"))
            continue
        nearest_distance = min(abs(index - evidence_index) for evidence_index, _ in evidence)
        modes = {
            mode
            for evidence_index, mode in evidence
            if abs(index - evidence_index) == nearest_distance
        }
        if len(modes) != 1:
            decisions.append((None, "equidistant_conflicting_tonic_quality"))
        else:
            decisions.append((next(iter(modes)), "nearest_tonic_quality"))
    return decisions


def _read_tsv(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _mode_blind_region_key(row: Mapping[str, str]) -> tuple[str, int]:
    tonic, _ = interpret_tonal_region(row["globalkey"], row["localkey"])
    return row["globalkey"].lower(), tonic


def _rate(counts: Mapping[str, int]) -> float | None:
    named = counts.get("named", 0)
    return counts.get("colon_free", 0) / named if named else None


def _quantile(values: list[float], probability: float) -> float:
    ordered = sorted(values)
    position = (len(ordered) - 1) * probability
    lower = int(position)
    upper = min(lower + 1, len(ordered) - 1)
    fraction = position - lower
    return ordered[lower] * (1 - fraction) + ordered[upper] * fraction


def _jazz_comparison(
    authority_root: Path, common_by_work: Mapping[str, Mapping[str, Counter[str]]]
) -> dict[str, Any]:
    tokens = json.loads((authority_root / "data" / "chord-tokens.json").read_text(encoding="utf-8"))["rows"]
    jazz_by_work: dict[str, Counter[str]] = defaultdict(Counter)
    for row in tokens:
        if row["corpus_id"] != "jazz-harmony-treebank" or row["normalizer_result"] != "Named":
            continue
        counts = jazz_by_work[str(row["work_id"])]
        counts["named"] += 1
        counts["colon_free"] += ":" not in str(row["canonical_melo_identity"])
    common = {work: passes["pass_b"] for work, passes in common_by_work.items()}
    jazz_works = sorted(jazz_by_work)
    common_works = sorted(common)
    rng = random.Random(SEED + 1)
    differences: list[float] = []
    for _ in range(BOOTSTRAP_ITERATIONS):
        sampled_jazz: Counter[str] = Counter()
        sampled_common: Counter[str] = Counter()
        for _ in jazz_works:
            sampled_jazz.update(jazz_by_work[rng.choice(jazz_works)])
        for _ in common_works:
            sampled_common.update(common[rng.choice(common_works)])
        jazz_d = _rate(sampled_jazz)
        common_d = _rate(sampled_common)
        if jazz_d is not None and common_d is not None:
            differences.append(jazz_d - common_d)
    jazz_all: Counter[str] = Counter()
    common_all: Counter[str] = Counter()
    for counts in jazz_by_work.values():
        jazz_all.update(counts)
    for counts in common.values():
        common_all.update(counts)
    jazz_d = _rate(jazz_all)
    common_d = _rate(common_all)
    assert jazz_d is not None and common_d is not None
    return {
        "jazz_colon_free_share_D": jazz_d,
        "common_pass_b_colon_free_share_D": common_d,
        "raw_difference": jazz_d - common_d,
        "work_bootstrap_10000": {
            "lower_95": _quantile(differences, 0.025),
            "median": _quantile(differences, 0.5),
            "upper_95": _quantile(differences, 0.975),
        },
        "eligibility": "exploratory only because jazz shape roots are inferred",
    }


def evaluate(source_root: Path, authority_root: Path | None = None) -> dict[str, Any]:
    totals: Counter[str] = Counter()
    by_work: dict[str, dict[str, Counter[str]]] = defaultdict(
        lambda: {"pass_a": Counter(), "pass_b": Counter()}
    )
    reasons: Counter[str] = Counter()
    for path in sorted(source_root.glob("*/harmonies/*.harmonies.tsv")):
        rows = _read_tsv(path)
        work_id = str(path.relative_to(source_root))
        for _, grouped in groupby(rows, key=_mode_blind_region_key):
            region = list(grouped)
            decisions = infer_nearest_tonic_modes(region)
            if len(region) != len(decisions):
                raise ValueError("mode inference returned the wrong number of decisions")
            for row, (inferred_mode, reason) in zip(region, decisions):
                totals["source_rows"] += 1
                reasons[reason] += 1
                if not row.get("chord_tones"):
                    totals["missing_chord_membership"] += 1
                    continue
                _, declared_mode = interpret_tonal_region(row["globalkey"], row["localkey"])
                if declared_mode not in {"Do-mode", "La-mode"}:
                    totals["unsupported_declared_mode"] += 1
                    continue
                if inferred_mode is None:
                    totals["mode_abstentions"] += 1
                    continue
                totals["paired_tokens"] += 1
                totals["mode_agreements"] += inferred_mode == declared_mode
                for pass_name, mode in (("pass_a", declared_mode), ("pass_b", inferred_mode)):
                    result = interpret_harmony_row(row, mode_override=mode).normalizer_result
                    if result["kind"] != "Named":
                        totals[f"{pass_name}_unnamed"] += 1
                        continue
                    totals[f"{pass_name}_named"] += 1
                    identity = str(result["identity"])
                    colon_free = ":" not in identity
                    totals[f"{pass_name}_colon_free"] += colon_free
                    by_work[work_id][pass_name]["named"] += 1
                    by_work[work_id][pass_name]["colon_free"] += colon_free
    if not totals["source_rows"]:
        raise ValueError(f"no Distant Listening harmony tables found under {source_root}")
    if not totals["pass_a_named"] or not totals["pass_b_named"]:
        raise ValueError("mode comparison has no paired named tokens")
    pass_a_d = totals["pass_a_colon_free"] / totals["pass_a_named"]
    pass_b_d = totals["pass_b_colon_free"] / totals["pass_b_named"]
    works = sorted(by_work)
    rng = random.Random(SEED)
    differences: list[float] = []
    for _ in range(BOOTSTRAP_ITERATIONS):
        sampled_a: Counter[str] = Counter()
        sampled_b: Counter[str] = Counter()
        for _ in works:
            selected = rng.choice(works)
            sampled_a.update(by_work[selected]["pass_a"])
            sampled_b.update(by_work[selected]["pass_b"])
        a = _rate(sampled_a)
        b = _rate(sampled_b)
        if a is not None and b is not None:
            differences.append(b - a)
    result = {
        "schema_version": "melo-tims-to-melo-mode-sensitivity/v1",
        "seed": SEED,
        "bootstrap_iterations": BOOTSTRAP_ITERATIONS,
        "inference_rule": "nearest unaltered, unapplied published tonic-triad quality within a mode-blind tonic region",
        "source_work_count": len({str(path.relative_to(source_root)) for path in source_root.glob("*/harmonies/*.harmonies.tsv")}),
        "source_row_count": totals["source_rows"],
        "paired_token_count": totals["paired_tokens"],
        "mode_inference_coverage": totals["paired_tokens"] / max(1, totals["source_rows"] - totals["missing_chord_membership"] - totals["unsupported_declared_mode"]),
        "mode_agreement": totals["mode_agreements"] / totals["paired_tokens"],
        "mode_disagreement": 1 - totals["mode_agreements"] / totals["paired_tokens"],
        "pass_a": {
            "named": totals["pass_a_named"],
            "unnamed": totals["pass_a_unnamed"],
            "colon_free": totals["pass_a_colon_free"],
            "colon_free_share_D": pass_a_d,
        },
        "pass_b": {
            "named": totals["pass_b_named"],
            "unnamed": totals["pass_b_unnamed"],
            "colon_free": totals["pass_b_colon_free"],
            "colon_free_share_D": pass_b_d,
        },
        "pass_b_minus_pass_a_D": pass_b_d - pass_a_d,
        "pass_b_minus_pass_a_work_bootstrap_10000": {
            "lower_95": _quantile(differences, 0.025),
            "median": _quantile(differences, 0.5),
            "upper_95": _quantile(differences, 0.975),
        },
        "abstention_reasons": dict(sorted(reasons.items())),
        "counts": dict(sorted(totals.items())),
        "restricted_token_data_committed": False,
    }
    if authority_root is not None:
        result["jazz_minus_common_pass_b_D"] = _jazz_comparison(authority_root, by_work)
    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--authority-root", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    result = evaluate(args.source_root, args.authority_root)
    _write_json(args.output, result)
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
