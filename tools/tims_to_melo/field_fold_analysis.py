# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Diagnose interval loss at the finite MeloPresto note-field boundary."""

from __future__ import annotations

import argparse
from collections import Counter
import csv
from dataclasses import asdict
import json
import math
from pathlib import Path
from typing import Any, Mapping, Sequence

from tools.chord_normalizer import tables
from tools.chord_normalizer.construct import fold_to_scope
from tools.chord_normalizer.normalize import ChordInput, FunctionalStatement, normalize
from tools.tims_to_melo.canonical_records import _write_json
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.published_harmony import _is_diminished_triad


def _common_scope_shifts(values: Sequence[int]) -> list[int]:
    low = min(values)
    high = max(values)
    minimum_multiple = math.ceil((tables.NGEN_MIN - low) / 12)
    maximum_multiple = math.floor((tables.NGEN_MAX - high) / 12)
    return [12 * multiple for multiple in range(minimum_multiple, maximum_multiple + 1)]


def diagnose_positions(
    *, notes: Sequence[int], root: int | None, bass: int | None
) -> dict[str, Any]:
    """Describe what independent twelve-fifth folding does to one source set."""
    if not notes:
        raise ValueError("at least one note position is required")
    positions = list(notes) + [value for value in (root, bass) if value is not None]
    folded_notes = [fold_to_scope(value).ngen for value in notes]
    fold_deltas = {fold_to_scope(value).ngen - value for value in set(positions)}
    common_shifts = _common_scope_shifts(positions)
    in_field = all(tables.in_scope(value) for value in positions)
    changes_intervals = len(fold_deltas) > 1
    if in_field:
        classification = "in_field"
    elif not common_shifts:
        classification = "no_common_field_representative"
    elif changes_intervals:
        classification = "mixed_fold_changes_intervals"
    else:
        classification = "uniform_fold_preserves_intervals"
    common_shift = common_shifts[0] if len(common_shifts) == 1 else None
    return {
        "classification": classification,
        "source_notes": list(notes),
        "source_root": root,
        "source_bass": bass,
        "individual_folded_notes": folded_notes,
        "individual_folded_root": None if root is None else fold_to_scope(root).ngen,
        "individual_folded_bass": None if bass is None else fold_to_scope(bass).ngen,
        "individual_fold_changes_intervals": changes_intervals,
        "common_scope_shifts": common_shifts,
        "common_shifted_notes": (
            None if common_shift is None else [value + common_shift for value in notes]
        ),
        "common_shifted_root": None if common_shift is None or root is None else root + common_shift,
        "common_shifted_bass": None if common_shift is None or bass is None else bass + common_shift,
    }


def _read_rows(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _legacy_adapter_result(
    row: Mapping[str, str], interpretation: Any, independent_result: Any
) -> dict[str, Any]:
    """Reproduce the adapter result before the interval-loss guard."""
    result = asdict(independent_result)
    symmetric = (
        result.get("kind") == "Named"
        and any(marker in str(result.get("identity", "")) for marker in (":m3", ":M3"))
    )
    if symmetric:
        return result
    if interpretation.shape_root is None and (row.get("numeral") or row.get("special")):
        return {
            "kind": "InsufficientInterpretation",
            "field": "shape_root",
            "candidates": (),
            "folds": result.get("folds", 0),
            "detail": "published chromatic or special function awaits reviewed MeloPresto mapping",
        }
    return result


def analyze_corpus(source_root: Path) -> dict[str, Any]:
    """Analyze every source harmony row that supplies chord membership."""
    classification_counts: Counter[str] = Counter()
    result_counts: Counter[str] = Counter()
    legacy_result_counts: Counter[str] = Counter()
    mixed_mode_counts: Counter[str] = Counter()
    mixed_shape_counts: Counter[str] = Counter()
    mixed_label_counts: Counter[str] = Counter()
    legacy_to_coherent_result_pairs: Counter[str] = Counter()
    named_comparison_counts: Counter[str] = Counter()
    current_named_identities: Counter[str] = Counter()
    coherent_named_identities: Counter[str] = Counter()
    diminished_cases: list[dict[str, Any]] = []
    analyzed = 0
    for harmony_path in sorted(source_root.glob("*/harmonies/*.harmonies.tsv")):
        for row_index, row in enumerate(_read_rows(harmony_path)):
            if not row.get("chord_tones"):
                continue
            analyzed += 1
            interpretation = interpret_harmony_row(row)
            native = interpretation.native_input
            diagnosis = diagnose_positions(
                notes=native["notes_ngen"],
                root=native.get("analytical_root_ngen"),
                bass=native.get("bass_ngen"),
            )
            classification = str(diagnosis["classification"])
            classification_counts[classification] += 1
            result_counts[f"{classification}:{interpretation.normalizer_result['kind']}"] += 1
            function = (
                None
                if interpretation.shape_root is None
                else FunctionalStatement(shape_root=interpretation.shape_root)
            )
            independent_result = normalize(
                ChordInput(
                    notes_ngen=native["notes_ngen"],
                    mode=interpretation.mode,
                    bass_ngen=native.get("bass_ngen"),
                    analytical_root_ngen=native.get("analytical_root_ngen"),
                    function=function,
                )
            )
            legacy_result = _legacy_adapter_result(row, interpretation, independent_result)
            legacy_result_counts[f"{classification}:{legacy_result['kind']}"] += 1
            if classification != "mixed_fold_changes_intervals":
                continue
            mixed_mode_counts[interpretation.mode] += 1
            mixed_shape_counts[interpretation.shape_root or "unknown"] += 1
            mixed_label_counts[str(row.get("label") or "")] += 1
            shift = diagnosis["common_scope_shifts"][0]
            coherent_result = normalize(
                ChordInput(
                    notes_ngen=[value + shift for value in native["notes_ngen"]],
                    mode=interpretation.mode,
                    bass_ngen=(
                        None if native.get("bass_ngen") is None else native["bass_ngen"] + shift
                    ),
                    analytical_root_ngen=(
                        None if native.get("analytical_root_ngen") is None else native["analytical_root_ngen"] + shift
                    ),
                    function=function,
                )
            )
            pair = f"{legacy_result['kind']}->{coherent_result.kind}"
            legacy_to_coherent_result_pairs[pair] += 1
            if legacy_result["kind"] == "Named":
                current_named_identities[str(legacy_result["identity"])] += 1
            if coherent_result.kind == "Named":
                coherent_named_identities[str(coherent_result.identity)] += 1
            if legacy_result["kind"] == "Named" and coherent_result.kind == "Named":
                comparison = (
                    "same_name"
                    if legacy_result["name"] == coherent_result.name
                    else "different_name"
                )
                named_comparison_counts[comparison] += 1
            if interpretation.shape_root == "Ti" and _is_diminished_triad(row):
                relative = harmony_path.relative_to(source_root)
                diminished_cases.append(
                    {
                        "source": f"{relative}:{row_index}",
                        "label": row.get("label", ""),
                        "mode": interpretation.mode,
                        "normalizer_result": interpretation.normalizer_result["kind"],
                        "normalizer_name": interpretation.normalizer_result.get("name"),
                        "normalizer_identity": interpretation.normalizer_result.get("identity"),
                        "legacy_fold_result": legacy_result["kind"],
                        "legacy_fold_name": legacy_result.get("name"),
                        "legacy_fold_identity": legacy_result.get("identity"),
                        "coherent_result": coherent_result.kind,
                        "coherent_name": getattr(coherent_result, "name", None),
                        "coherent_identity": getattr(coherent_result, "identity", None),
                        "source_notes": diagnosis["source_notes"],
                        "source_root": diagnosis["source_root"],
                        "source_bass": diagnosis["source_bass"],
                        "independent_folded_notes": diagnosis["individual_folded_notes"],
                        "common_shift": diagnosis["common_scope_shifts"][0],
                        "common_shifted_notes": diagnosis["common_shifted_notes"],
                        "common_shifted_root": diagnosis["common_shifted_root"],
                        "common_shifted_bass": diagnosis["common_shifted_bass"],
                    }
                )
    return {
        "schema_version": "melo-field-fold-analysis/v1",
        "population": "Distant Listening Corpus harmony rows with published chord tones",
        "analyzed_token_count": analyzed,
        "classification_counts": dict(sorted(classification_counts.items())),
        "normalizer_result_by_classification": dict(sorted(result_counts.items())),
        "legacy_fold_result_by_classification": dict(
            sorted(legacy_result_counts.items())
        ),
        "mixed_fold_mode_counts": dict(sorted(mixed_mode_counts.items())),
        "mixed_fold_shape_root_counts": dict(sorted(mixed_shape_counts.items())),
        "mixed_fold_top_source_labels": [
            {"label": label, "token_count": count}
            for label, count in mixed_label_counts.most_common(30)
        ],
        "mixed_fold_legacy_to_coherent_result_counts": dict(
            sorted(legacy_to_coherent_result_pairs.items())
        ),
        "mixed_fold_legacy_vs_coherent_named_counts": dict(
            sorted(named_comparison_counts.items())
        ),
        "mixed_fold_top_legacy_named_identities": [
            {"identity": identity, "token_count": count}
            for identity, count in current_named_identities.most_common(30)
        ],
        "mixed_fold_top_coherent_named_identities": [
            {"identity": identity, "token_count": count}
            for identity, count in coherent_named_identities.most_common(30)
        ],
        "diminished_function_case_count": len(diminished_cases),
        "diminished_function_cases": diminished_cases,
        "interpretation": (
            "Independent twelve-fifth folding changes generator intervals whenever different "
            "members receive different fold deltas. A common twelve-fifth shift preserves the "
            "interval shape but respells every member and is equivalent to the source only at "
            "a 700-cent generator."
        ),
        "restricted_token_data_committed": False,
    }


def public_summary(result: Mapping[str, Any]) -> dict[str, Any]:
    """Remove token-level source details while retaining reproducible findings."""
    classifications = result["classification_counts"]
    analyzed = int(result["analyzed_token_count"])
    mixed = int(classifications.get("mixed_fold_changes_intervals", 0))
    no_common = int(classifications.get("no_common_field_representative", 0))
    cases = result["diminished_function_cases"]
    return {
        "schema_version": "melo-field-fold-public-summary/v1",
        "population": result["population"],
        "analyzed_token_count": analyzed,
        "classification_counts": classifications,
        "boundary_crossing_token_count": mixed + no_common,
        "boundary_crossing_token_share": (mixed + no_common) / analyzed,
        "mixed_fold_token_share": mixed / analyzed,
        "normalizer_result_by_classification": result["normalizer_result_by_classification"],
        "legacy_fold_result_by_classification": result[
            "legacy_fold_result_by_classification"
        ],
        "mixed_fold_legacy_to_coherent_result_counts": result[
            "mixed_fold_legacy_to_coherent_result_counts"
        ],
        "mixed_fold_legacy_vs_coherent_named_counts": result[
            "mixed_fold_legacy_vs_coherent_named_counts"
        ],
        "mixed_fold_mode_counts": result["mixed_fold_mode_counts"],
        "mixed_fold_shape_root_counts": result["mixed_fold_shape_root_counts"],
        "diminished_function_case_count": len(cases),
        "diminished_function_mode_counts": dict(
            sorted(Counter(str(case["mode"]) for case in cases).items())
        ),
        "diminished_function_legacy_result_counts": dict(
            sorted(Counter(str(case["legacy_fold_result"]) for case in cases).items())
        ),
        "diminished_function_guarded_result_counts": dict(
            sorted(Counter(str(case["normalizer_result"]) for case in cases).items())
        ),
        "interpretation": result["interpretation"],
        "restricted_token_data_committed": False,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--summary-output", type=Path)
    args = parser.parse_args(argv)
    result = analyze_corpus(args.source_root)
    if args.output is not None:
        _write_json(args.output, result)
    if args.summary_output is not None:
        _write_json(args.summary_output, public_summary(result))
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
