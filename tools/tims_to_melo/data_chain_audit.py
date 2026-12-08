#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Verify each unnamed chord's data chain, link by link.

For every residual unnamed chord: what the staff actually holds in the
annotated span (and within one quarterbeat of it), what the analyst's label
says, what the machine expansion claims, and how they agree. Each expansion
member is classified — exact, enharmonic, nearby-only, pc-absent, or the
Medtner signature (its pitch class absent while a semitone neighbor sounds) —
and the chord's chain receives the verdict of its worst link. The audit
verifies and flags; it changes no data. Corrections flow through adjudication
records, never through this tool.
"""

from __future__ import annotations

import argparse
import csv
import json
from collections import Counter, defaultdict
from fractions import Fraction
from pathlib import Path
from typing import Any, Mapping

from tools.chord_normalizer import tables
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.source_structure import recover_missing_chord_structures
from tools.tims_to_melo.symmetric_evidence import fraction
from tools.tims_to_melo.work_failure_audit import (
    classify_failure,
    is_non_chord_annotation,
)

NEARBY_QUARTERBEATS = Fraction(1)


def member_verdicts(
    expansion_native: list, in_span: set, nearby: set
) -> dict[int, str]:
    """Classify every machine-expansion member against the staff evidence."""
    verdicts: dict[int, str] = {}
    span_pcs = {value % 12 for value in in_span}
    nearby_pcs = {value % 12 for value in nearby}
    for member in expansion_native:
        pc = member % 12
        if member in in_span:
            verdicts[member] = "exact"
        elif pc in span_pcs:
            verdicts[member] = "enharmonic"
        elif pc in nearby_pcs:
            verdicts[member] = "nearby_only"
        elif ((pc + 5) % 12 in span_pcs) or ((pc + 7) % 12 in span_pcs):
            # A semitone on the staff is seven or five fifths on the chain of
            # fifths; the Medtner signature is the member's own class absent
            # while a chromatic-semitone neighbor class sounds in the span.
            verdicts[member] = "pc_absent_semitone_neighbor_present"
        else:
            verdicts[member] = "pc_absent"
    return verdicts


def chain_verdict(verdicts: Mapping[int, str]) -> str:
    """The chord's chain takes the verdict of its worst link."""
    if not verdicts:
        return "score_silent"
    ranking = (
        "pc_absent",
        "pc_absent_semitone_neighbor_present",
        "nearby_only",
        "enharmonic",
        "exact",
    )
    worst = min(verdicts.values(), key=ranking.index)
    return {
        "exact": "verified_exact",
        "enharmonic": "enharmonic_divergence",
        "nearby_only": "member_outside_span",
        "pc_absent_semitone_neighbor_present": "expansion_contradicts_score",
        "pc_absent": "expansion_contradicts_score",
    }[worst]


def _read_tsv(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _observed(
    notes: list[dict[str, str]],
    start: Fraction,
    end: Fraction,
    frame_offset: int,
) -> tuple[set, set]:
    in_span: set = set()
    nearby: set = set()
    lo, hi = start - NEARBY_QUARTERBEATS, end + NEARBY_QUARTERBEATS
    for note in notes:
        if not str(note.get("tpc", "")):
            continue
        n_start = fraction(note.get("quarterbeats"))
        n_end = n_start + fraction(note.get("duration_qb"))
        native = int(str(note["tpc"])) - frame_offset
        if min(end, n_end) > max(start, n_start):
            in_span.add(native)
        elif min(hi, n_end) > max(lo, n_start):
            nearby.add(native)
    nearby |= in_span
    return in_span, nearby


def audit(source_root: Path, authority_root: Path) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    from .stream_rows import rows as canonical_rows
    records = canonical_rows(authority_root / "data" / "chord-tokens.json")
    unnamed = [
        record
        for record in records
        if record.get("corpus_id") == "distant-listening-corpus"
        and record["normalizer_result"] not in {"Named", "DocumentedUnknown"}
        and not is_non_chord_annotation(record)
    ]
    rows_cache: dict[str, list] = {}
    notes_cache: dict[str, list] = {}
    details: list[dict[str, Any]] = []
    for record in unnamed:
        _, subcorpus, piece = record["work_id"].split(":")
        if record["work_id"] not in rows_cache:
            harmony_path = source_root / subcorpus / "harmonies" / f"{piece}.harmonies.tsv"
            rows_cache[record["work_id"]] = recover_missing_chord_structures(
                source_root, harmony_path, _read_tsv(harmony_path)
            )
            note_path = source_root / subcorpus / "notes" / f"{piece}.notes.tsv"
            notes_cache[record["work_id"]] = (
                _read_tsv(note_path) if note_path.is_file() else []
            )
        rows = rows_cache[record["work_id"]]
        ordinal = int(record["token_id"].rsplit(":", 1)[1])
        row = rows[ordinal]
        interpretation = interpret_harmony_row(row)
        native = interpretation.native_input
        expansion = sorted(set(native.get("notes_ngen") or []))
        mode_tonic = tables.class_ngen(tables.mode_tonic(interpretation.mode))
        frame_offset = interpretation.source_local_tonic_ngen - mode_tonic
        notes = notes_cache[record["work_id"]]
        start = fraction(row.get("quarterbeats"))
        end = start + fraction(row.get("duration_qb"))
        if notes:
            in_span, nearby = _observed(notes, start, end, frame_offset)
        else:
            in_span, nearby = set(), set()
        verdicts = member_verdicts(expansion, in_span, nearby) if expansion else {}
        verdict = chain_verdict(verdicts) if (expansion and notes) else (
            "no_expansion" if not expansion else "score_silent"
        )
        root = native.get("analytical_root_ngen")
        bass = native.get("bass_ngen")
        details.append(
            {
                "token_id": record["token_id"],
                "source_location": record["source_location"],
                "failure_class": classify_failure(record),
                "label": record.get("source_chord_symbol"),
                "chain_verdict": verdict,
                "member_verdicts": {
                    str(member): kind for member, kind in sorted(verdicts.items())
                },
                "root_in_span": (root in in_span) if root is not None else None,
                "root_pc_in_span": (
                    (root % 12) in {v % 12 for v in in_span}
                    if root is not None
                    else None
                ),
                "bass_in_span": (bass in in_span) if bass is not None else None,
                "off_field_members": [
                    value for value in expansion if not tables.in_scope(value)
                ],
            }
        )
    summary = {
        "schema_version": "melo-data-chain-audit/v1",
        "population": "residual unnamed actual chords, Distant Listening Corpus",
        "token_count": len(details),
        "chain_verdicts": dict(
            sorted(Counter(d["chain_verdict"] for d in details).items())
        ),
        "verdicts_by_failure_class": {
            cls: dict(sorted(Counter(d["chain_verdict"] for d in group).items()))
            for cls, group in sorted(
                _group(details, "failure_class").items()
            )
        },
    }
    return summary, details


def _group(details: list, key: str) -> dict[str, list]:
    grouped: dict[str, list] = defaultdict(list)
    for detail in details:
        grouped[detail[key]].append(detail)
    return grouped


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--authority-root", type=Path, required=True)
    parser.add_argument("--summary", type=Path, required=True)
    parser.add_argument("--detail", type=Path, required=True)
    args = parser.parse_args()
    summary, details = audit(args.source_root, args.authority_root)
    args.summary.parent.mkdir(parents=True, exist_ok=True)
    args.summary.write_text(
        json.dumps(summary, ensure_ascii=False, indent=1, sort_keys=True) + "\n",
        encoding="utf-8",
    )
    args.detail.parent.mkdir(parents=True, exist_ok=True)
    args.detail.write_text(
        json.dumps(
            {"schema_version": "melo-data-chain-audit-detail/v1", "rows": details},
            ensure_ascii=False,
            indent=0,
        )
        + "\n",
        encoding="utf-8",
    )
    print(json.dumps(summary, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
