#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Locate the first failing boundary in DCML-to-MeloPresto pitch evidence."""

from __future__ import annotations

import argparse
import csv
import json
from collections import Counter
from pathlib import Path
from typing import Any, Iterable, Mapping


def _integer_set(value: Any) -> set[int]:
    if value is None:
        return set()
    if isinstance(value, str):
        return {int(part.strip()) for part in value.split(",") if part.strip()}
    return {int(item) for item in value}


def _read_tsv(path: Path) -> list[dict[str, str]]:
    with path.open(encoding="utf-8", newline="") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _is_engraved_confirmation(adjudication: str) -> bool:
    return adjudication.startswith("engraved_score_confirms_score_")


def _classify_row(
    audit: Mapping[str, Any],
    ms3: Mapping[str, Any] | None,
    detail: Mapping[str, Any] | None,
) -> dict[str, Any]:
    published_tpc = int(audit["published_tpc"])
    score_tpc = int(audit["score_tpc"])
    engraved = _is_engraved_confirmation(str(audit.get("adjudication") or ""))
    raw_present = (
        audit.get("raw_score_encoding_status")
        == "score_tpc_present_in_raw_mscx_measure"
    )

    if ms3 is None:
        observed_tpcs: set[int] = set()
        asserted_tpcs: set[int] = set()
        stored_current = "not_tested"
        replacement_status = "not_tested"
    else:
        observed_tpcs = _integer_set(ms3.get("observed_tpcs"))
        asserted_tpcs = _integer_set(ms3.get("asserted_replacement_tpcs"))
        stored_current = (
            "confirmed_equal"
            if ms3.get("expansion_reproduction_status")
            == "stored_expansion_matches_current_ms3"
            else "conflict"
        )
        replacement_status = str(ms3.get("replacement_validation_status") or "")

    spelling = (detail or {}).get("source_spelling_evidence") or {}
    published_members = _integer_set(spelling.get("published_absolute_tpcs"))
    score_members = _integer_set(spelling.get("observed_absolute_tpcs"))
    substitutions = spelling.get("unambiguous_substitutions") or []
    substitution_preserved = any(
        int(item.get("published_tpc")) == published_tpc
        and int(item.get("score_tpc")) == score_tpc
        for item in substitutions
    )
    melo_preserved = (
        published_tpc in published_members
        and score_tpc in score_members
        and substitution_preserved
    )

    if ms3 is None:
        first_boundary = "ms3_validation_evidence_missing"
    elif stored_current == "conflict":
        first_boundary = "historical_to_current_ms3_expansion"
    elif not raw_present or score_tpc not in observed_tpcs:
        first_boundary = "raw_musescore_to_notes_table"
    elif replacement_status != "replacement_tone_absent_from_score_segment":
        first_boundary = "no_reproduced_expansion_score_conflict"
    elif engraved:
        first_boundary = "dcml_annotation_semantics_to_score"
    else:
        first_boundary = "dcml_annotation_semantics_to_score_candidate"

    return {
        "token_id": audit["token_id"],
        "work_id": audit["work_id"],
        "corpus_id": audit["corpus_id"],
        "source_location": audit["source_location"],
        "source_label": audit["source_label"],
        "published_tpc": published_tpc,
        "score_tpc": score_tpc,
        "engraving_to_raw_score_status": (
            "confirmed_equal" if engraved else "not_reviewed"
        ),
        "raw_score_to_notes_table_status": (
            "confirmed_equal"
            if raw_present and score_tpc in observed_tpcs
            else "conflict_or_missing"
        ),
        "stored_to_current_ms3_expansion_status": stored_current,
        "ms3_expansion_to_score_status": replacement_status,
        "upstream_to_melo_evidence_status": (
            "confirmed_preserved" if melo_preserved else "conflict_or_missing"
        ),
        "published_surface_result": (detail or {}).get(
            "published_surface_result"
        ),
        "score_surface_result": (detail or {}).get("score_surface_result"),
        "asserted_replacement_tpcs": sorted(asserted_tpcs),
        "observed_score_tpcs": sorted(observed_tpcs),
        "first_failing_boundary": first_boundary,
        "adjudication": audit.get("adjudication"),
        "evidence_note": audit.get("evidence_note"),
    }


def build_provenance_audit(
    audit_rows: Iterable[Mapping[str, Any]],
    ms3_rows: Iterable[Mapping[str, Any]],
    harmonic_details: Iterable[Mapping[str, Any]],
) -> dict[str, Any]:
    """Join all evidence layers without promoting candidates into corrections."""
    ms3_by_token = {str(row["token_id"]): row for row in ms3_rows}
    detail_by_token = {str(row["token_id"]): row for row in harmonic_details}
    rows = [
        _classify_row(
            audit,
            ms3_by_token.get(str(audit["token_id"])),
            detail_by_token.get(str(audit["token_id"])),
        )
        for audit in audit_rows
    ]
    rows.sort(key=lambda row: (row["corpus_id"], row["work_id"], row["source_location"]))
    boundary_counts = Counter(row["first_failing_boundary"] for row in rows)
    preservation_counts = Counter(
        row["upstream_to_melo_evidence_status"] for row in rows
    )
    summary = {
        "schema_version": "melo-dcml-provenance-audit/v1",
        "token_count": len(rows),
        "work_count": len({row["work_id"] for row in rows}),
        "engraved_confirmation_count": sum(
            row["engraving_to_raw_score_status"] == "confirmed_equal" for row in rows
        ),
        "first_failing_boundary_counts": dict(sorted(boundary_counts.items())),
        "upstream_to_melo_evidence_counts": dict(sorted(preservation_counts.items())),
    }
    return {"summary": summary, "rows": rows}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sharp_natural_audit", type=Path)
    parser.add_argument("ms3_validation", type=Path)
    parser.add_argument("harmonic_surface_detail", type=Path)
    parser.add_argument("detail_output", type=Path)
    parser.add_argument("summary_output", type=Path)
    args = parser.parse_args()
    harmonic = json.loads(args.harmonic_surface_detail.read_text(encoding="utf-8"))
    result = build_provenance_audit(
        _read_tsv(args.sharp_natural_audit),
        _read_tsv(args.ms3_validation),
        harmonic.get("details", []),
    )
    args.detail_output.parent.mkdir(parents=True, exist_ok=True)
    args.detail_output.write_text(
        json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    args.summary_output.parent.mkdir(parents=True, exist_ok=True)
    args.summary_output.write_text(
        json.dumps(result["summary"], indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
