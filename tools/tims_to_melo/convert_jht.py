# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Convert published Jazz Harmony Treebank analyses into an inferred MeloPresto tier."""

from __future__ import annotations

import argparse
from collections import Counter
from dataclasses import replace
import json
from pathlib import Path
from typing import Any

from tools.tims_to_melo.canonical_records import (
    naming_provenance,
    _normalizer_fields,
    _replace_corpus_rows,
    _write_json,
    authority_overwrites_source_data,
    canonical_name_digest,
    canonical_structure_fields,
    emit_summary_report,
    summary_overwrites_authority_partition,
    summary_overwrites_source_data,
)
from tools.tims_to_melo.jht import JhtInterpretation, interpret_symbols, tree_leaves
from tools.tims_to_melo.naming_pipeline import NamingOutcome, name_chord
from tools.tims_to_melo.naming_seam import ChordNeighbourhood, NamingChord, NamingEvidence


CORPUS_ID = "jazz-harmony-treebank"
CITATION = "Harasim et al. (2020), The Jazz Harmony Treebank, ISMIR 2020, https://doi.org/10.5281/zenodo.4245406"
RIGHTS = "CC-BY-NC-SA-4.0; restricted local derived partition"


def _provenance() -> dict[str, str]:
    return {
        "corpus_id": CORPUS_ID,
        "citation": CITATION,
        "rights": RIGHTS,
        "transformation_version": "tims-to-melo/v1",
        "consumer": "transcription_and_inferred_compression_tier",
    }


def _token(
    row: JhtInterpretation, *, work_id: str, analysis_id: str, region_id: str,
    tree_index: int, leaf_index: int,
) -> dict[str, Any]:
    interpretation = row.interpretation
    if interpretation is None:
        root_sounded = None
        borrowed = None
        result = {"kind": "Unparseable", "detail": row.failure or "adapter refusal", "folds": 0}
        shape_status = "unknown"
        equivalent = False
    else:
        native = interpretation.native_input
        root = native.get("analytical_root_ngen")
        root_sounded = (
            None if root is None else bool(native.get("analytical_root_sounded", True))
        )
        borrowed = interpretation.borrowed_from_mode
        result = interpretation.normalizer_result
        shape_status = interpretation.function_status
        equivalent = interpretation.transposition_equivalent
    structure = canonical_structure_fields(interpretation)
    root = structure["analytical_root_ngen"]
    bass = structure["bass_ngen"]
    alternatives: list[dict[str, Any]] = []
    if row.failure:
        alternatives.append({"adapter_failure": row.failure})
    return {
        "token_id": f"{analysis_id}:leaf:{leaf_index}",
        "analysis_id": analysis_id,
        "region_id": region_id,
        "work_id": work_id,
        "corpus_id": CORPUS_ID,
        "source_location": f"treebank.json:tree={tree_index},leaf={leaf_index}",
        "duration": None,
        "source_function_label": "hierarchical-tree-leaf",
        "source_chord_symbol": row.symbol,
        "source_bass_evidence": "root-position chord-symbol format",
        "mode": row.mode,
        "analytical_root_sounded": root_sounded,
        **structure,
        "borrowed_from_mode": borrowed,
        "linear_status": "suspension" if row.symbol.endswith("sus") else "unknown",
        **_normalizer_fields(result),
        "evidence_status": {
            "analytical_root": "source_stated" if root is not None else "unknown",
            "application_base": (
                "defaulted_to_analytical_root" if root is not None else "unknown"
            ),
            "bass": "derived" if bass is not None else "unknown",
            "shape_root": shape_status,
            "mode": "source_stated",
        },
        "confidence": "medium" if interpretation is not None and result.get("kind") == "Named" else "low",
        "alternatives": alternatives,
        "provenance": _provenance(),
        "_equivalent": equivalent,
    }


def _name_analysis(
    rows: list[JhtInterpretation], locations: list[str]
) -> tuple[list[JhtInterpretation], list[NamingOutcome]]:
    """Run one ordered Jazz Treebank analysis through the shared cascade."""
    if len(rows) != len(locations):
        raise ValueError("each Jazz Treebank chord requires one stable location")
    chords = tuple(
        NamingChord(
            location=location,
            ordinal=index,
            interpretation=row.interpretation,
            reinterpret=row.reinterpret,
        )
        for index, (row, location) in enumerate(zip(rows, locations, strict=True))
    )
    outcomes = [
        name_chord(
            ChordNeighbourhood(chords, index),
            NamingEvidence.empty(),
        )
        for index in range(len(chords))
    ]
    return (
        [
            replace(row, interpretation=outcome.interpretation)
            for row, outcome in zip(rows, outcomes, strict=True)
        ],
        outcomes,
    )


def convert(source_path: Path, authority_root: Path) -> dict[str, Any]:
    source = json.loads(source_path.read_text(encoding="utf-8"))
    works: list[dict[str, Any]] = []
    regions: list[dict[str, Any]] = []
    chords: list[dict[str, Any]] = []
    counts: Counter[str] = Counter()
    analysis_count = 0
    for source_index, item in enumerate(source):
        trees = item.get("trees", [])
        if not trees:
            continue
        work_id = f"jht:{source_index}"
        analyses: list[dict[str, Any]] = []
        for tree_index, tree in enumerate(trees):
            analysis_count += 1
            analysis_id = f"{work_id}:tree:{tree_index}"
            region_id = f"{analysis_id}:region:1"
            leaves = tree_leaves(tree["complete_constituent_tree"])
            interpreted = interpret_symbols(leaves, item["key"])
            interpreted, outcomes = _name_analysis(
                interpreted,
                [
                    f"treebank.json:tree={tree_index},leaf={leaf_index}"
                    for leaf_index in range(len(interpreted))
                ],
            )
            for outcome in outcomes:
                for route in outcome.attempted_routes:
                    counts[f"attempted_route:{route}"] += 1
                result = (
                    None
                    if outcome.interpretation is None
                    else outcome.interpretation.normalizer_result
                )
                if result is not None and result.get("kind") == "Named":
                    if outcome.selected_route is None:
                        raise ValueError(
                            "a Named Jazz Harmony Treebank row has no recognized route"
                        )
                    counts[f"final_route:{outcome.selected_route}"] += 1
            tokens = [
                _token(
                    row,
                    work_id=work_id,
                    analysis_id=analysis_id,
                    region_id=region_id,
                    tree_index=tree_index,
                    leaf_index=leaf_index,
                )
                for leaf_index, row in enumerate(interpreted)
            ]
            equivalences: list[bool] = []
            for token in tokens:
                equivalent = token.pop("_equivalent")
                if token["normalizer_result"] != "Unparseable":
                    equivalences.append(equivalent)
                counts[f"result:{token['normalizer_result']}"] += 1
                counts[f"mode:{token['mode']}"] += 1
                counts[f"linear:{token['linear_status']}"] += 1
                counts[f"shape_status:{token['evidence_status']['shape_root']}"] += 1
                counts[
                    f"function_status:{token['evidence_status']['shape_root']}"
                ] += 1
            chords.extend(tokens)
            analyses.append(
                {
                    "analysis_id": analysis_id,
                    "analyst": "Jazz Harmony Treebank annotators",
                    "citation": CITATION,
                    "source_tims_key_claims": [item["key"]],
                    "source_mode_claims": ["minor" if item["key"][0].islower() else "major"],
                    "location_system": "complete-constituent-tree-leaf-order",
                }
            )
            regions.append(
                {
                    "region_id": region_id,
                    "work_id": work_id,
                    "analysis_id": analysis_id,
                    "source_start": "leaf=0",
                    "source_end": f"leaf={len(leaves) - 1}",
                    "source_tims_key_claim": item["key"],
                    "diatonic_pitch_set_evidence": [f"source key={item['key']}"],
                    "mode": interpreted[0].mode,
                    "reference_pitch_re0": None,
                    "status": "source_stated",
                    "confidence": "high",
                    "alternatives": [],
                    "direct_transposition_equivalence": (
                        "equivalent" if equivalences and all(equivalences)
                        else "disagrees" if equivalences else "not_tested"
                    ),
                    "provenance": _provenance(),
                }
            )
        works.append(
            {
                "work_id": work_id,
                "corpus_id": CORPUS_ID,
                "source_work_id": str(source_index),
                "title": item["title"],
                "composer": item.get("composers"),
                "stratum": "jazz",
                "source_files": ["treebank.json"],
                "rights": RIGHTS,
                "analyses": analyses,
            }
        )
    _replace_corpus_rows(authority_root / "data" / "works.json", works, corpus_id=CORPUS_ID)
    _replace_corpus_rows(authority_root / "data" / "regions.json", regions, corpus_id=CORPUS_ID)
    _replace_corpus_rows(authority_root / "data" / "chord-tokens.json", chords, corpus_id=CORPUS_ID)
    return {
        "schema_version": "melo-tims-to-melo-jht-conversion/v1",
        "corpus_id": CORPUS_ID,
        "work_count": len(works),
        "analysis_count": analysis_count,
        "region_count": len(regions),
        "chord_token_count": len(chords),
        "naming_provenance": naming_provenance(),
        "canonical_name_digest": canonical_name_digest(chords),
        "counts": dict(sorted(counts.items())),
        "transposition_disagreement_count": sum(
            region["direct_transposition_equivalence"] == "disagrees" for region in regions
        ),
        "published_function_headline_eligible": False,
        "restricted_token_data_committed": False,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--authority-root", type=Path, required=True)
    parser.add_argument("--summary-output", type=Path, required=True)
    args = parser.parse_args(argv)
    if summary_overwrites_authority_partition(args.summary_output, args.authority_root):
        parser.error("--summary-output must not overwrite an authority partition")
    if summary_overwrites_source_data(
        args.summary_output,
        args.source,
        source_is_directory=False,
    ):
        parser.error("--summary-output must not overwrite source data")
    if authority_overwrites_source_data(
        args.authority_root,
        args.source,
        source_is_directory=False,
    ):
        parser.error("--authority-root must not overwrite source data")
    summary = convert(args.source, args.authority_root)
    _write_json(args.summary_output, summary)
    return emit_summary_report(summary)


if __name__ == "__main__":
    from tools.tims_to_melo.__main__ import deprecated_entry_point

    deprecated_entry_point("convert_jht", "convert --format jht")
    raise SystemExit(main())
