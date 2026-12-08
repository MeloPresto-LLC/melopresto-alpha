# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Measure Do/La core coverage and cross-mode MeloPresto vocabulary reuse."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import random
import re
from typing import Any, Iterable, Mapping

from tools.chord_normalizer import tables
from tools.tims_to_melo.canonical_records import _write_json


SEED = 20260802
BOOTSTRAP_ITERATIONS = 10_000
MODES = ("Do-mode", "La-mode")
_STACK_RE = re.compile(r"(Do|Re|Mi|Fa|So|La|Ti)(3|5|7|9|11|13)")
_CORE_RE = re.compile(r"(?:(?:Do|Re|Mi|Fa|So|La|Ti)(?:3|5|7|9|11|13)|m3³|M3²)")


def identity_body(identity: str) -> str:
    plain = identity[1:] if identity.startswith("!") else identity
    return plain.rsplit("@", 1)[-1].split(":", 1)[-1]


def is_core(identity: str) -> bool:
    body = identity_body(identity)
    if body == "m3²":
        return True
    return "+" not in body and _CORE_RE.fullmatch(body) is not None


def core_interval_pattern(identity: str) -> str | None:
    """Return the interval-pattern member of the 29-pattern a priori inventory."""
    body = identity_body(identity)
    if "+" in body:
        return None
    if body == "m3²":
        stack = tables.canonical_stack_ngen("Ti", 5)
        return repr(tuple(value - stack[0] for value in stack))
    if body in {"m3³", "M3²"}:
        return body
    match = _STACK_RE.fullmatch(body)
    if match is None:
        return None
    stack = tables.canonical_stack_ngen(match.group(1), int(match.group(2)))
    return repr(tuple(value - stack[0] for value in stack))


def _quantile(values: list[float], probability: float) -> float:
    ordered = sorted(values)
    position = (len(ordered) - 1) * probability
    lower = int(position)
    upper = min(lower + 1, len(ordered) - 1)
    fraction = position - lower
    return ordered[lower] * (1 - fraction) + ordered[upper] * fraction


def _interval(values: list[float]) -> dict[str, float]:
    return {
        "lower_95": _quantile(values, 0.025),
        "median": _quantile(values, 0.5),
        "upper_95": _quantile(values, 0.975),
    }


def _mode_summary(rows: list[Mapping[str, Any]], other_identities: set[str]) -> dict[str, Any]:
    identities = {str(row["canonical_melo_identity"]) for row in rows}
    full_names = {str(row["canonical_melo_name"]) for row in rows}
    shapes = {identity_body(identity) for identity in identities}
    patterns = {
        pattern
        for identity in identities
        if (pattern := core_interval_pattern(identity)) is not None
    }
    core_count = sum(is_core(str(row["canonical_melo_identity"])) for row in rows)
    reused_count = sum(
        str(row["canonical_melo_identity"]) in other_identities for row in rows
    )
    return {
        "named_token_count": len(rows),
        "core_token_count": core_count,
        "core_coverage": core_count / len(rows),
        "distinct_identities": len(identities),
        "distinct_full_names": len(full_names),
        "distinct_shape_labels": len(shapes),
        "observed_core_interval_patterns": len(patterns),
        "tokens_using_cross_mode_identity": reused_count,
        "cross_mode_identity_token_share": reused_count / len(rows),
    }


def _inventory_comparison(
    left: set[str], right: set[str], *, label: str
) -> dict[str, Any]:
    shared = left & right
    union = left | right
    separate = len(left) + len(right)
    return {
        "unit": label,
        "do_mode_entries": len(left),
        "la_mode_entries": len(right),
        "shared_entries": len(shared),
        "melo_shared_inventory_entries": len(union),
        "mode_separated_counterfactual_entries": separate,
        "entries_avoided_by_sharing": separate - len(union),
        "inventory_reduction_vs_mode_separated": (separate - len(union)) / separate,
        "jaccard_overlap": len(shared) / len(union),
    }


def analyze(rows: Iterable[Mapping[str, Any]]) -> dict[str, Any]:
    selected = [
        row
        for row in rows
        if row["corpus_id"] in {"distant-listening-corpus", "rock-corpus"}
        and row["normalizer_result"] == "Named"
        and row["mode"] in MODES
    ]
    by_mode = {
        mode: [row for row in selected if row["mode"] == mode] for mode in MODES
    }
    identities = {
        mode: {str(row["canonical_melo_identity"]) for row in by_mode[mode]}
        for mode in MODES
    }
    full_names = {
        mode: {str(row["canonical_melo_name"]) for row in by_mode[mode]}
        for mode in MODES
    }
    shapes = {
        mode: {identity_body(identity) for identity in identities[mode]} for mode in MODES
    }
    patterns = {
        mode: {
            pattern
            for identity in identities[mode]
            if (pattern := core_interval_pattern(identity)) is not None
        }
        for mode in MODES
    }
    by_work: dict[str, dict[str, Counter[str]]] = defaultdict(
        lambda: {mode: Counter() for mode in MODES}
    )
    corpus_mode: dict[str, dict[str, Counter[str]]] = defaultdict(
        lambda: {mode: Counter() for mode in MODES}
    )
    for row in selected:
        mode = str(row["mode"])
        core = is_core(str(row["canonical_melo_identity"]))
        by_work[str(row["work_id"])][mode]["named"] += 1
        by_work[str(row["work_id"])][mode]["core"] += core
        corpus_mode[str(row["corpus_id"])][mode]["named"] += 1
        corpus_mode[str(row["corpus_id"])][mode]["core"] += core
    rng = random.Random(SEED)
    works = sorted(by_work)
    bootstrap: dict[str, list[float]] = {"Do-mode": [], "La-mode": [], "La-minus-Do": []}
    for _ in range(BOOTSTRAP_ITERATIONS):
        counts = {mode: Counter() for mode in MODES}
        for _ in works:
            sampled = by_work[rng.choice(works)]
            for mode in MODES:
                counts[mode].update(sampled[mode])
        rates = {
            mode: counts[mode]["core"] / counts[mode]["named"] for mode in MODES
        }
        for mode in MODES:
            bootstrap[mode].append(rates[mode])
        bootstrap["La-minus-Do"].append(rates["La-mode"] - rates["Do-mode"])
    shared_identities = identities["Do-mode"] & identities["La-mode"]
    pooled_reused = sum(
        str(row["canonical_melo_identity"]) in shared_identities for row in selected
    )
    return {
        "schema_version": "melo-la-based-minor-analysis/v1",
        "seed": SEED,
        "bootstrap_iterations": BOOTSTRAP_ITERATIONS,
        "population": "primary published-analysis tier; functional Do-mode and La-mode names; note-list names, jazz and Hooktheory excluded",
        "mode_results": {
            "Do-mode": _mode_summary(by_mode["Do-mode"], identities["La-mode"]),
            "La-mode": _mode_summary(by_mode["La-mode"], identities["Do-mode"]),
        },
        "core_coverage_work_bootstrap_10000": {
            "Do-mode": _interval(bootstrap["Do-mode"]),
            "La-mode": _interval(bootstrap["La-mode"]),
            "La-minus-Do": _interval(bootstrap["La-minus-Do"]),
        },
        "corpus_mode_core_coverage": {
            corpus: {
                mode: {
                    "named": values[mode]["named"],
                    "core": values[mode]["core"],
                    "coverage": values[mode]["core"] / values[mode]["named"],
                }
                for mode in MODES
            }
            for corpus, values in sorted(corpus_mode.items())
        },
        "cross_mode_token_reuse": {
            "shared_identity_count": len(shared_identities),
            "pooled_tokens_using_shared_identity": pooled_reused,
            "pooled_cross_mode_identity_token_share": pooled_reused / len(selected),
        },
        "inventory_counterfactuals": {
            "canonical_identity": _inventory_comparison(
                identities["Do-mode"], identities["La-mode"], label="canonical MeloPresto identity"
            ),
            "inversion_bearing_full_name": _inventory_comparison(
                full_names["Do-mode"], full_names["La-mode"], label="canonical MeloPresto full name"
            ),
            "shape_label": _inventory_comparison(
                shapes["Do-mode"], shapes["La-mode"], label="identity body after optional analytical-root prefix"
            ),
            "observed_core_interval_pattern": _inventory_comparison(
                patterns["Do-mode"], patterns["La-mode"], label="observed member of the 29-pattern a priori inventory"
            ),
        },
        "counterfactual_definition": (
            "The mode-separated counterfactual stores each observed vocabulary entry once for Do-mode "
            "and once for La-mode. MeloPresto stores their union once and supplies mode as context. This "
            "isolates mode-specific relabeling cost; it is not a full model of TiMS pedagogy."
        ),
        "restricted_token_data_committed": False,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--authority-root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    from .stream_rows import rows as canonical_rows
    rows = ({key: value for key, value in row.items() if key != "chord_evidence"}
            for row in canonical_rows(args.authority_root / "data" / "chord-tokens.json"))
    result = analyze(rows)
    _write_json(args.output, result)
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
