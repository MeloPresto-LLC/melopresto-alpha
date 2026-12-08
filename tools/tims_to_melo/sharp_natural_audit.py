#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build the focused DCML sharp-versus-natural review inventory."""

from __future__ import annotations

import argparse
import csv
import json
import re
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path
from typing import Any, Mapping


NATURAL_TPC_MIN = -1
NATURAL_TPC_MAX = 5
SHARP_TPC_MIN = 6
SHARP_TPC_MAX = 12

CHANGE_GROUP_RE = re.compile(r"\(([^()]*)\)")


def _is_natural_tpc(tpc: int) -> bool:
    return NATURAL_TPC_MIN <= tpc <= NATURAL_TPC_MAX


def _is_sharp_tpc(tpc: int) -> bool:
    return SHARP_TPC_MIN <= tpc <= SHARP_TPC_MAX


def _change_annotation_class(source_label: str, direction: str) -> str:
    """Classify whether a conflicting sharp is written in a change group."""
    changes = CHANGE_GROUP_RE.findall(source_label)
    if direction == "published_sharp_score_natural" and any("#" in group for group in changes):
        return "explicit_sharp_in_change_annotation"
    if direction == "published_sharp_score_natural":
        return "sharp_implied_by_dcml_expansion"
    return "sharp_present_in_score_only"


def sharp_natural_direction(detail: Mapping[str, Any]) -> str | None:
    """Return the exact sharp/natural conflict direction, if any.

    DCML tonal pitch classes run on the line of fifths. The same nominal note
    differs by seven positions between its natural and sharp spellings.
    """
    if detail.get("source_spelling_status") != "source_score_tone_conflict_candidate":
        return None
    evidence = detail.get("source_spelling_evidence") or {}
    substitutions = evidence.get("unambiguous_substitutions") or []
    if len(substitutions) != 1:
        return None
    published = int(substitutions[0]["published_tpc"])
    score = int(substitutions[0]["score_tpc"])
    if abs(published - score) != 7:
        return None
    if _is_sharp_tpc(published) and _is_natural_tpc(score):
        return "published_sharp_score_natural"
    if _is_natural_tpc(published) and _is_sharp_tpc(score):
        return "published_natural_score_sharp"
    return None


def _inventory_row(detail: Mapping[str, Any], direction: str) -> dict[str, Any]:
    substitution = detail["source_spelling_evidence"]["unambiguous_substitutions"][0]
    location = str(detail["source_location"])
    sounding_at_start = substitution.get("score_tone_sounding_at_start")
    first_attack_offset = substitution.get("score_tone_first_attack_offset_qb")
    timing_class = (
        "sounding_at_harmony_start"
        if sounding_at_start
        else "enters_after_harmony_start"
        if first_attack_offset is not None
        else "timing_unavailable"
    )
    return {
        "token_id": detail["token_id"],
        "work_id": detail["work_id"],
        "corpus_id": location.split("/", 1)[0],
        "source_location": location,
        "source_label": detail["source_label"],
        "change_annotation_class": _change_annotation_class(detail["source_label"], direction),
        "published_tpc": int(substitution["published_tpc"]),
        "score_tpc": int(substitution["score_tpc"]),
        "direction": direction,
        "score_timing_class": timing_class,
        "score_tone_first_attack_offset_qb": first_attack_offset,
        "raw_score_encoding_status": "not_checked",
        "adjudication": "needs_source_score_review",
        "evidence_note": "",
    }


def _validate_raw_score_encoding(row: Mapping[str, Any], dcml_root: Path) -> str:
    """Check the candidate spelling directly in the source MuseScore XML."""
    location = str(row["source_location"])
    corpus_id = location.split("/", 1)[0]
    basename = location.split("/harmonies/", 1)[1].split(".harmonies.tsv", 1)[0]
    match = re.search(r"mc=(\d+)", location)
    if match is None:
        return "measure_location_unavailable"
    measure_count = int(match.group(1))
    score_path = dcml_root / corpus_id / "MS3" / f"{basename}.mscx"
    if not score_path.exists():
        return "raw_score_unavailable"
    expected_musescore_tpc = int(row["score_tpc"]) + 14
    observed_tpcs = []
    root = ET.parse(score_path).getroot()
    for staff in root.findall(".//Score/Staff"):
        measures = staff.findall("Measure")
        if measure_count <= len(measures):
            observed_tpcs.extend(
                int(element.text)
                for element in measures[measure_count - 1].findall(".//Note/tpc")
                if element.text is not None
            )
    if expected_musescore_tpc in observed_tpcs:
        return "score_tpc_present_in_raw_mscx_measure"
    return "score_tpc_absent_from_raw_mscx_measure"


def build_inventory(
    analysis: Mapping[str, Any],
    adjudications: Mapping[str, Mapping[str, Any]] | None = None,
    dcml_root: Path | None = None,
) -> dict[str, Any]:
    """Select exact sharp/natural conflicts and prepare review bookkeeping."""
    adjudications = adjudications or {}
    rows = []
    for detail in analysis.get("details", []):
        direction = sharp_natural_direction(detail)
        if direction is not None:
            row = _inventory_row(detail, direction)
            row.update(adjudications.get(str(row["token_id"]), {}))
            if dcml_root is not None:
                row["raw_score_encoding_status"] = _validate_raw_score_encoding(row, dcml_root)
            rows.append(row)
    rows.sort(key=lambda row: (row["corpus_id"], row["work_id"], row["source_location"]))
    direction_counts = Counter(row["direction"] for row in rows)
    annotation_counts = Counter(row["change_annotation_class"] for row in rows)
    corpus_counts = Counter(row["corpus_id"] for row in rows)
    timing_counts = Counter(row["score_timing_class"] for row in rows)
    adjudication_counts = Counter(row["adjudication"] for row in rows)
    raw_score_encoding_counts = Counter(row["raw_score_encoding_status"] for row in rows)
    return {
        "schema_version": "melo-sharp-natural-audit/v1",
        "population": "exact natural-versus-sharp substitutions among unambiguous source/score conflict candidates",
        "token_count": len(rows),
        "work_count": len({row["work_id"] for row in rows}),
        "direction_counts": dict(sorted(direction_counts.items())),
        "change_annotation_counts": dict(sorted(annotation_counts.items())),
        "score_timing_counts": dict(sorted(timing_counts.items())),
        "corpus_counts": dict(sorted(corpus_counts.items())),
        "adjudication_counts": dict(sorted(adjudication_counts.items())),
        "raw_score_encoding_counts": dict(sorted(raw_score_encoding_counts.items())),
        "rows": rows,
    }


def _write_tsv(path: Path, rows: list[Mapping[str, Any]]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fieldnames = list(rows[0]) if rows else ["token_id"]
    with path.open("w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fieldnames=fieldnames, delimiter="\t")
        writer.writeheader()
        writer.writerows(rows)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("harmonic_surface_detail", type=Path)
    parser.add_argument("review_inventory", type=Path)
    parser.add_argument("public_summary", type=Path)
    parser.add_argument("--adjudications", type=Path)
    parser.add_argument("--dcml-root", type=Path)
    args = parser.parse_args()
    analysis = json.loads(args.harmonic_surface_detail.read_text(encoding="utf-8"))
    adjudications = (
        json.loads(args.adjudications.read_text(encoding="utf-8"))
        if args.adjudications is not None
        else {}
    )
    result = build_inventory(analysis, adjudications, args.dcml_root)
    _write_tsv(args.review_inventory, result["rows"])
    public = {key: value for key, value in result.items() if key != "rows"}
    args.public_summary.parent.mkdir(parents=True, exist_ok=True)
    args.public_summary.write_text(
        json.dumps(public, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
