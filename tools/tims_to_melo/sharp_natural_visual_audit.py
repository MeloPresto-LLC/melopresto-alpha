#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build an exact engraved-versus-digital review manifest."""

from __future__ import annotations

import argparse
import csv
import json
import re
from fractions import Fraction
from pathlib import Path
from typing import Any, Mapping


LOCATION_RE = re.compile(r"mc=(\d+);mn=([^;]+);onset=([^;]+)$")
REVERSE_LOOKUP_RE = re.compile(r"ReverseLookup/(\d+)")


def _fraction(value: Any) -> Fraction:
    return Fraction(str(value))


def _read_tsv(path: Path) -> list[dict[str, str]]:
    with path.open(encoding="utf-8", newline="") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _score_occurrences(
    note_rows: list[Mapping[str, str]],
    harmony_start: Fraction,
    score_tpc: int,
    sounding_at_start: bool,
    first_attack_offset: Fraction | None,
) -> list[dict[str, Any]]:
    target_attack = (
        harmony_start + first_attack_offset
        if first_attack_offset is not None
        else harmony_start
    )
    occurrences = []
    for note in note_rows:
        if not note.get("quarterbeats") or not note.get("duration_qb") or not note.get("tpc"):
            continue
        if int(note["tpc"]) != score_tpc:
            continue
        note_start = _fraction(note["quarterbeats"])
        note_end = note_start + _fraction(note["duration_qb"])
        matches = (
            note_start <= harmony_start < note_end
            if sounding_at_start
            else note_start == target_attack
        )
        if not matches:
            continue
        occurrences.append(
            {
                "staff": int(note["staff"]),
                "voice": int(note["voice"]),
                "name": note.get("name", ""),
                "octave": note.get("octave", ""),
                "quarterbeats": note["quarterbeats"],
                "duration_qb": note["duration_qb"],
                "tied": note.get("tied", ""),
            }
        )
    return occurrences


def _find_harmony_row(
    harmony_rows: list[Mapping[str, str]], mc: str, onset: str, source_label: str
) -> Mapping[str, str]:
    candidates = [
        row
        for row in harmony_rows
        if row["mc"] == mc and row["mc_onset"] == onset
    ]
    exact = [row for row in candidates if row.get("label") == source_label]
    if len(exact) == 1:
        return exact[0]
    if len(candidates) == 1:
        return candidates[0]
    raise ValueError(f"Could not uniquely locate harmony {mc=} {onset=} {source_label=}")


def _source_pdf_candidates(
    corpus_root: Path, basename: str, cache: dict[Path, list[dict[str, str]]]
) -> list[Path]:
    pdfs = sorted((corpus_root / "pdf").rglob("*.pdf"))
    metadata_path = corpus_root / "metadata.tsv"
    if not metadata_path.exists():
        return pdfs
    metadata_rows = cache.setdefault(metadata_path, _read_tsv(metadata_path))
    matching_rows = [row for row in metadata_rows if row.get("piece") == basename]
    if len(matching_rows) != 1:
        return pdfs
    lookup = REVERSE_LOOKUP_RE.search(matching_rows[0].get("pdf", ""))
    if lookup is None:
        return pdfs
    imslp_id = int(lookup.group(1))
    narrowed = [
        path
        for path in pdfs
        if (match := re.search(r"IMSLP(\d+)", path.name))
        and int(match.group(1)) == imslp_id
    ]
    return narrowed or pdfs


def build_manifest(audit_rows: list[Mapping[str, str]], dcml_root: Path) -> dict[str, Any]:
    """Enrich unresolved candidates with exact note and source locations."""
    rows = []
    cache: dict[Path, list[dict[str, str]]] = {}
    for audit in audit_rows:
        if audit.get("adjudication") != "needs_source_score_review":
            continue
        location = audit["source_location"]
        relative_harmony, encoded_location = location.split(":mc=", 1)
        match = LOCATION_RE.search(f"mc={encoded_location}")
        if match is None:
            raise ValueError(f"Unparseable source location: {location}")
        mc, mn, onset = match.groups()
        corpus_id = relative_harmony.split("/", 1)[0]
        basename = Path(relative_harmony).name.removesuffix(".harmonies.tsv")
        harmony_path = dcml_root / relative_harmony
        note_path = dcml_root / corpus_id / "notes" / f"{basename}.notes.tsv"
        digital_score_path = dcml_root / corpus_id / "MS3" / f"{basename}.mscx"
        harmony_rows = cache.setdefault(harmony_path, _read_tsv(harmony_path))
        note_rows = cache.setdefault(note_path, _read_tsv(note_path))
        harmony = _find_harmony_row(harmony_rows, mc, onset, audit["source_label"])
        harmony_start = _fraction(harmony["quarterbeats"])
        sounding_at_start = audit["score_timing_class"] == "sounding_at_harmony_start"
        offset_text = audit.get("score_tone_first_attack_offset_qb", "")
        first_attack_offset = _fraction(offset_text) if offset_text else None
        occurrences = _score_occurrences(
            note_rows,
            harmony_start,
            int(audit["score_tpc"]),
            sounding_at_start,
            first_attack_offset,
        )
        pdf_candidates = _source_pdf_candidates(
            dcml_root / corpus_id, basename, cache
        )
        rows.append(
            {
                "token_id": audit["token_id"],
                "work_id": audit["work_id"],
                "corpus_id": corpus_id,
                "source_label": audit["source_label"],
                "mc": int(mc),
                "mn": mn,
                "onset": onset,
                "direction": audit["direction"],
                "published_tpc": int(audit["published_tpc"]),
                "score_tpc": int(audit["score_tpc"]),
                "score_timing_class": audit["score_timing_class"],
                "score_occurrences": occurrences,
                "digital_score_path": str(digital_score_path),
                "source_pdf_candidates": [str(path) for path in pdf_candidates],
                "visual_adjudication": "needs_visual_review",
                "engraved_spelling": "",
                "engraved_source_pdf": "",
                "engraved_source_page": "",
                "evidence_note": "",
            }
        )
    rows.sort(key=lambda row: (row["corpus_id"], row["work_id"], row["mc"], row["onset"]))
    return {
        "schema_version": "melo-sharp-natural-visual-audit/v1",
        "token_count": len(rows),
        "work_count": len({row["work_id"] for row in rows}),
        "corpus_count": len({row["corpus_id"] for row in rows}),
        "all_candidates_have_score_occurrences": all(row["score_occurrences"] for row in rows),
        "all_candidates_have_source_pdfs": all(row["source_pdf_candidates"] for row in rows),
        "rows": rows,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("audit_tsv", type=Path)
    parser.add_argument("dcml_root", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    result = build_manifest(_read_tsv(args.audit_tsv), args.dcml_root)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
