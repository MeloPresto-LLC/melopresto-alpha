# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Run the stratified TiMS-to-MeloPresto adapter and transposition pilot."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import csv
from dataclasses import asdict
import json
import os
from pathlib import Path
from typing import Any, Iterable

from tools.chord_normalizer.adapter import TiMSChordInput
from tools.chord_normalizer.normalize import FunctionalStatement
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.source_frame import normalize_direct_and_via_c


DEFAULT_SUMMARY = Path("research/tims_to_melopresto/reports/pilot-summary.json")


DCML_CASES = (
    ("dcml-major-tonic", "ABC/harmonies/n01op18-1_01.harmonies.tsv", "1", "F.I", None),
    ("dcml-dominant-inversion", "ABC/harmonies/n01op18-1_01.harmonies.tsv", "6", "V65", None),
    ("dcml-minor-region", "ABC/harmonies/n01op18-1_01.harmonies.tsv", "40", "v.i", None),
    ("dcml-applied-dominant", "ABC/harmonies/n01op18-1_01.harmonies.tsv", "43", "V43/VI", None),
    ("dcml-neapolitan", "ABC/harmonies/n01op18-1_02.harmonies.tsv", "33", "bII6", "Do"),
    ("dcml-italian-sixth", "ABC/harmonies/n01op18-1_01.harmonies.tsv", "303", "It6", None),
    ("dcml-german-sixth", "cpe_bach_keyboard/harmonies/wq117n13.harmonies.tsv", "7", "Ger65", None),
    ("dcml-french-sixth", "bartok_bagatelles/harmonies/op06n10.harmonies.tsv", "67", "Fr43", None),
)


def _read_row(path: Path, measure_count: str, label: str) -> dict[str, str]:
    with path.open(newline="", encoding="utf-8") as handle:
        for row in csv.DictReader(handle, delimiter="\t"):
            if row.get("mc") == measure_count and row.get("label") == label:
                return row
    raise ValueError(f"pilot row {measure_count}:{label} not found in {path}")


def _dcml_rows(source_root: Path) -> Iterable[dict[str, Any]]:
    root = source_root / "distant_listening_corpus"
    for case_id, relative, measure_count, label, override in DCML_CASES:
        row = _read_row(root / relative, measure_count, label)
        interpretation = interpret_harmony_row(row, shape_root_override=override)
        yield {
            "case_id": case_id,
            "corpus_id": "distant-listening-corpus",
            "stratum": "common_practice",
            "source_locator": f"{relative}:mc={measure_count}",
            "source_claims": {
                "globalkey": row.get("globalkey"),
                "localkey": row.get("localkey"),
                "label": row.get("label"),
            },
            **asdict(interpretation),
        }


def _phrygian_gap(source_root: Path) -> dict[str, Any]:
    relative = (
        "frescobaldi_fiori_musicali/harmonies/"
        "12.16_Toccata_cromaticha_per_l’elevatione_phrygian.harmonies.tsv"
    )
    row = _read_row(source_root / "distant_listening_corpus" / relative, "1", ".e.i{")
    return {
        "case_id": "dcml-phrygian-membership-gap",
        "corpus_id": "distant-listening-corpus",
        "stratum": "common_practice",
        "source_locator": f"{relative}:mc=1",
        "source_claims": {
            "globalkey": row.get("globalkey"),
            "localkey": row.get("localkey"),
            "label": row.get("label"),
        },
        "mode": "Mi-mode",
        "function_status": "source_stated_mode_only",
        "normalizer_result": {
            "kind": "InsufficientInterpretation",
            "field": "chord_membership",
            "candidates": [],
            "folds": 0,
            "detail": "this corpus table version has no chord_tones, root, or bass columns",
        },
        "transposition_equivalent": None,
    }


def _proof_row(
    *, case_id: str, corpus_id: str, stratum: str, source_locator: str,
    source_claims: dict[str, Any], source: TiMSChordInput, function_status: str
) -> dict[str, Any]:
    proof = normalize_direct_and_via_c(source)
    return {
        "case_id": case_id,
        "corpus_id": corpus_id,
        "stratum": stratum,
        "source_locator": source_locator,
        "source_claims": source_claims,
        "mode": source.mode,
        "function_status": function_status,
        "native_input": proof.direct_input,
        "normalizer_result": proof.direct_result,
        "transposition_ngen": proof.transposition_ngen,
        "transposition_equivalent": proof.equivalent,
    }


def _rock_row(source_root: Path) -> dict[str, Any]:
    path = source_root / "RockCorpus" / "expanded" / "rs200_harmony_exp" / "a_change_is_gonna_come_dt.txt"
    first_line = path.read_text(encoding="utf-8").splitlines()[0]
    if not first_line.startswith("[Bb] I "):
        raise ValueError("RockCorpus pilot source no longer begins with the pinned [Bb] I claim")
    return _proof_row(
        case_id="rock-published-tonic",
        corpus_id="rock-corpus",
        stratum="popular",
        source_locator="expanded/rs200_harmony_exp/a_change_is_gonna_come_dt.txt:first-token",
        source_claims={"tims_key": "Bb major", "function": "I"},
        source=TiMSChordInput(
            notes_ngen=(-2, 2, -1),
            tonic_ngen=-2,
            mode="Do-mode",
            bass_ngen=-2,
            analytical_root_ngen=-2,
            function=FunctionalStatement(shape_root="Do"),
        ),
        function_status="source_stated",
    )


def _jazz_row(source_root: Path) -> dict[str, Any]:
    path = source_root / "JazzHarmonyTreebank" / "treebank.json"
    rows = json.loads(path.read_text(encoding="utf-8"))
    source_row = rows[1]
    if source_row.get("title") != "Red Clay" or source_row.get("key") != "c":
        raise ValueError("Jazz Harmony Treebank pilot row no longer matches the pinned snapshot")
    if not source_row.get("trees") or source_row.get("chords", [None])[0] != "Cm7":
        raise ValueError("Jazz Harmony Treebank pilot chord or tree analysis is absent")
    return _proof_row(
        case_id="jazz-inferred-degree-from-symbol",
        corpus_id="jazz-harmony-treebank",
        stratum="jazz",
        source_locator="treebank.json:index=1,chord=0",
        source_claims={"tims_key": "c minor", "chord_symbol": "Cm7", "tree_analysis": True},
        source=TiMSChordInput(
            notes_ngen=(0, -3, 1, -2),
            tonic_ngen=0,
            mode="La-mode",
            analytical_root_ngen=0,
            function=FunctionalStatement(shape_root="La"),
        ),
        function_status="inferred_from_absolute_symbol_and_tonic",
    )


def build_pilot(source_root: Path) -> list[dict[str, Any]]:
    rows = list(_dcml_rows(source_root))
    rows.append(_phrygian_gap(source_root))
    rows.append(_rock_row(source_root))
    rows.append(_jazz_row(source_root))
    return rows


def summarize(rows: Iterable[dict[str, Any]]) -> dict[str, Any]:
    materialized = list(rows)
    by_stratum: dict[str, Counter[str]] = defaultdict(Counter)
    by_mode: Counter[str] = Counter()
    for row in materialized:
        kind = row["normalizer_result"]["kind"]
        by_stratum[row["stratum"]][kind] += 1
        by_mode[row["mode"]] += 1
    tested = [row for row in materialized if row.get("transposition_equivalent") is not None]
    return {
        "schema_version": "melo-tims-to-melo-pilot/v1",
        "case_count": len(materialized),
        "transposition_tested_count": len(tested),
        "equivalent_count": sum(row["transposition_equivalent"] is True for row in tested),
        "disagreement_count": sum(row["transposition_equivalent"] is False for row in tested),
        "by_stratum": {
            stratum: dict(sorted(counts.items())) for stratum, counts in sorted(by_stratum.items())
        },
        "by_mode": dict(sorted(by_mode.items())),
        "restricted_case_data_committed": False,
    }


def _write_json(path: Path, payload: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    configured_root = os.environ.get("MELO_TIMS_SOURCE_ROOT")
    parser.add_argument("--source-root", type=Path, default=Path(configured_root) if configured_root else None)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--summary-output", type=Path, default=DEFAULT_SUMMARY)
    args = parser.parse_args(argv)
    if args.source_root is None:
        parser.error("--source-root or MELO_TIMS_SOURCE_ROOT is required")
    if args.output is None:
        args.output = args.source_root / "_derived" / "canonical" / "pilot" / "pilot-results.json"
    rows = build_pilot(args.source_root)
    _write_json(
        args.output,
        {"schema_version": "melo-tims-to-melo-pilot/v1", "rows": rows, "summary": summarize(rows)},
    )
    _write_json(args.summary_output, summarize(rows))
    print(f"wrote {len(rows)} restricted pilot cases to {args.output}")
    print(f"wrote provenance-safe summary to {args.summary_output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
