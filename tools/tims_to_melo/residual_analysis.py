# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Rank La-mode naming tails and refusals by evidence-backed cause."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import re
from typing import Any, Iterable, Mapping

from tools.tims_to_melo.canonical_records import _write_json
from tools.tims_to_melo.la_based_minor_analysis import identity_body, is_core


MODES = ("Do-mode", "La-mode")
RANKED_CLUSTER_LIMIT = 50
_EXPLICIT_CHANGE_RE = re.compile(r"\(|(?:^|[^A-Za-z])s(?:us)?\d|\+|add", re.IGNORECASE)
_DIMINISHED_FUNCTION_STATUSES = {
    "source_stated_diminished_function",
    "source_stated_applied_function",
}


def classify_residual(row: Mapping[str, Any]) -> str | None:
    """Return a diagnostic class, or ``None`` when the token is core and named."""
    result = str(row["normalizer_result"])
    label = str(row.get("source_function_label") or "")
    if result == "DocumentedUnknown":
        return "named_note_list"
    if result == "Named":
        identity = str(row["canonical_melo_identity"])
        if is_core(identity):
            return None
        if _EXPLICIT_CHANGE_RE.search(label):
            return "named_explicit_extension_or_alteration"
        return "named_plain_function_noncore"
    if result == "InsufficientInterpretation":
        dimension = row.get("ambiguity_dimension")
        if dimension == "chord_membership":
            return "source_missing_chord_membership"
        if dimension == "shape_root":
            return "legacy_shape_root_mapping_gap"
        if dimension == "analytical_root_nGen":
            return "source_missing_analytical_root"
        return "other_insufficient_interpretation"
    if result == "Unparseable":
        if row.get("ambiguity_dimension") == "note_field":
            return "legacy_source_note_field_limit"
        root = row.get("analytical_root_ngen")
        members = set(row.get("member_ngens") or ())
        shape_status = (row.get("evidence_status") or {}).get("shape_root")
        if root is None:
            return "source_missing_analytical_root"
        if (
            shape_status in _DIMINISHED_FUNCTION_STATUSES
            and "o" in label
            and root in members
        ):
            return "normalizer_field_fold_candidate"
        if root not in members:
            return "source_root_member_inconsistency"
        return "normalizer_or_adapter_mismatch"
    return "other_normalizer_result"


def _top(counter: Counter[str], limit: int = 20) -> list[dict[str, Any]]:
    return [
        {"value": value, "token_count": count}
        for value, count in sorted(counter.items(), key=lambda item: (-item[1], item[0]))[:limit]
    ]


def _category_summary(rows: list[Mapping[str, Any]]) -> dict[str, Any]:
    labels = Counter(str(row.get("source_function_label") or "") for row in rows)
    identities = Counter(
        str(row.get("canonical_melo_identity") or "")
        for row in rows
        if row.get("canonical_melo_identity")
    )
    return {
        "token_count": len(rows),
        "work_count": len({str(row["work_id"]) for row in rows}),
        "distinct_source_label_count": len(labels),
        "corpus_counts": dict(sorted(Counter(str(row["corpus_id"]) for row in rows).items())),
        "normalizer_result_counts": dict(
            sorted(Counter(str(row["normalizer_result"]) for row in rows).items())
        ),
        "top_source_labels": _top(labels),
        "top_melo_identities": _top(identities),
    }


def _tail_clusters(rows: list[Mapping[str, Any]]) -> list[dict[str, Any]]:
    groups: dict[str, list[Mapping[str, Any]]] = defaultdict(list)
    for row in rows:
        groups[identity_body(str(row["canonical_melo_identity"]))].append(row)
    result = []
    for body, grouped in groups.items():
        result.append(
            {
                "shape_body": body,
                "token_count": len(grouped),
                "work_count": len({str(row["work_id"]) for row in grouped}),
                "diagnostic_class_counts": dict(
                    sorted(Counter(str(classify_residual(row)) for row in grouped).items())
                ),
                "corpus_counts": dict(
                    sorted(Counter(str(row["corpus_id"]) for row in grouped).items())
                ),
                "top_source_labels": _top(
                    Counter(str(row.get("source_function_label") or "") for row in grouped), 12
                ),
            }
        )
    return sorted(result, key=lambda row: (-row["token_count"], row["shape_body"]))


def _mode_tail_excess(rows: list[Mapping[str, Any]]) -> list[dict[str, Any]]:
    named = {
        mode: [
            row
            for row in rows
            if row["mode"] == mode and row["normalizer_result"] == "Named"
        ]
        for mode in MODES
    }
    bodies = {
        mode: Counter(
            identity_body(str(row["canonical_melo_identity"]))
            for row in named[mode]
            if not is_core(str(row["canonical_melo_identity"]))
        )
        for mode in MODES
    }
    result = []
    for body in sorted(set(bodies["Do-mode"]) | set(bodies["La-mode"])):
        do_count = bodies["Do-mode"][body]
        la_count = bodies["La-mode"][body]
        do_share = do_count / len(named["Do-mode"])
        la_share = la_count / len(named["La-mode"])
        result.append(
            {
                "shape_body": body,
                "do_token_count": do_count,
                "la_token_count": la_count,
                "do_named_token_share": do_share,
                "la_named_token_share": la_share,
                "la_minus_do_percentage_points": 100 * (la_share - do_share),
            }
        )
    return sorted(
        result,
        key=lambda row: (-row["la_minus_do_percentage_points"], -row["la_token_count"], row["shape_body"]),
    )


def analyze(rows: Iterable[Mapping[str, Any]]) -> dict[str, Any]:
    primary = [
        row
        for row in rows
        if row["corpus_id"] in {"distant-listening-corpus", "rock-corpus"} and row["mode"] in MODES
    ]
    residuals = [row for row in primary if classify_residual(row) is not None]
    la_rows = [row for row in primary if row["mode"] == "La-mode"]
    la_residuals = [row for row in la_rows if classify_residual(row) is not None]
    la_categories: dict[str, list[Mapping[str, Any]]] = defaultdict(list)
    for row in la_residuals:
        category = classify_residual(row)
        assert category is not None
        la_categories[category].append(row)
    la_tails = [
        row
        for row in la_rows
        if row["normalizer_result"] == "Named"
        and not is_core(str(row["canonical_melo_identity"]))
    ]
    mode_counts = {}
    for mode in MODES:
        mode_rows = [row for row in primary if row["mode"] == mode]
        named = [row for row in mode_rows if row["normalizer_result"] == "Named"]
        tails = [
            row for row in named if not is_core(str(row["canonical_melo_identity"]))
        ]
        note_lists = [row for row in mode_rows if row["normalizer_result"] == "DocumentedUnknown"]
        refused = [row for row in mode_rows if row["normalizer_result"] not in {"Named", "DocumentedUnknown"}]
        mode_counts[mode] = {
            "token_count": len(mode_rows),
            "named_count": len(named) + len(note_lists),
            "functional_name_count": len(named),
            "note_list_name_count": len(note_lists),
            "named_noncore_count": len(tails),
            "named_noncore_share": len(tails) / len(named),
            "refusal_count": len(refused),
            "refusal_share": len(refused) / len(mode_rows),
        }
    return {
        "schema_version": "melo-la-mode-residual-analysis/v1",
        "population": "primary published-analysis tier; Do-mode and La-mode tokens; jazz excluded",
        "mode_counts": mode_counts,
        "la_mode_category_summaries": {
            category: _category_summary(grouped)
            for category, grouped in sorted(la_categories.items())
        },
        "la_mode_named_tail_clusters": _tail_clusters(la_tails)[:RANKED_CLUSTER_LIMIT],
        "la_minus_do_named_tail_excess": _mode_tail_excess(primary)[:RANKED_CLUSTER_LIMIT],
        "primary_residual_count": len(residuals),
        "la_mode_residual_count": len(la_residuals),
        "classification_limits": (
            "Classes localize the next evidence check; they do not declare a MeloPresto defect. "
            "Only reviewed cluster evidence may promote a class to a naming-system weakness."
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
