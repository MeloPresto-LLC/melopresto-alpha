# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Recover missing DCML chord structure without hiding its provenance."""

from __future__ import annotations

import csv
from fractions import Fraction
from pathlib import Path
from typing import Iterable, Mapping

from tools.tims_to_melo.dcml import interpret_tonal_region
from tools.tims_to_melo.source_frame import interpret_local_key


_SEVENTH_FIGBASS = {"7", "65", "43", "2"}
STRUCTURAL_OUTLIER_ANALYSES = {
    "frescobaldi_fiori_musicali/harmonies/12.16_Toccata_cromaticha_per_l’elevatione_phrygian.harmonies.tsv": (
        "the generated harmony table omits chord membership, analytical root, and bass for the entire analysis"
    )
}


def _read_tsv(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _piece_name(path: Path) -> str:
    suffix = ".harmonies.tsv"
    return path.name[: -len(suffix)] if path.name.endswith(suffix) else path.stem


def structural_outlier_reason(source_root: Path, harmony_path: Path) -> str | None:
    """Return the explicit population-exclusion reason for an outlier analysis."""
    relative = str(harmony_path.relative_to(source_root))
    return STRUCTURAL_OUTLIER_ANALYSES.get(relative)


def _fraction(value: object) -> Fraction:
    return Fraction(str(value or "0"))


def _notes_path(source_root: Path, harmony_path: Path) -> Path:
    relative = harmony_path.relative_to(source_root)
    return source_root / relative.parts[0] / "notes" / f"{_piece_name(harmony_path)}.notes.tsv"


def _analytical_root_offset(row: Mapping[str, str]) -> tuple[int, int]:
    local_tonic, mode = interpret_tonal_region(row["globalkey"], row["localkey"])
    relative_root = row.get("relativeroot", "")
    target_tonic, target_mode = (
        (local_tonic, mode)
        if not relative_root
        else interpret_local_key(local_tonic, mode, relative_root)
    )
    analytical_root, _ = interpret_local_key(
        target_tonic, target_mode, row["numeral"]
    )
    return local_tonic, analytical_root - local_tonic


def _recover_malformed_half_diminished_from_score(
    row: dict[str, str],
    score_notes: Iterable[Mapping[str, str]],
    *,
    notes_source: str,
) -> bool:
    if row.get("form") != "%" or row.get("figbass", "") in _SEVENTH_FIGBASS:
        return False
    start = _fraction(row.get("quarterbeats"))
    end = start + _fraction(row.get("duration_qb"))
    overlapping: list[Mapping[str, str]] = []
    at_start: list[Mapping[str, str]] = []
    for note in score_notes:
        note_start = _fraction(note.get("quarterbeats"))
        note_end = note_start + _fraction(note.get("duration_qb"))
        if min(end, note_end) <= max(start, note_start):
            continue
        overlapping.append(note)
        if note_start <= start < note_end:
            at_start.append(note)
    if not overlapping:
        return False
    try:
        local_tonic, root_offset = _analytical_root_offset(row)
        member_offsets = sorted(
            {int(str(note["tpc"])) - local_tonic for note in overlapping}
        )
        bass_pool = at_start or overlapping
        bass_note = min(bass_pool, key=lambda note: int(str(note["midi"])))
        bass_offset = int(str(bass_note["tpc"])) - local_tonic
    except (KeyError, TypeError, ValueError):
        return False
    row.update(
        chord_tones=",".join(str(value) for value in member_offsets),
        added_tones="",
        root=str(root_offset),
        bass_note=str(bass_offset),
    )
    row["_melo_membership_evidence"] = "score_span_observation"
    row["_melo_analytical_root_evidence"] = "label_derived"
    row["_melo_bass_evidence"] = "score_span_observation"
    row["_melo_structure_source"] = notes_source
    row["_melo_structure_warning"] = (
        "invalid DCML half-diminished inversion; membership and bass observed in score span"
    )
    row["_melo_confidence"] = "medium"
    return True


def recover_missing_chord_structures(
    source_root: Path | None,
    harmony_path: Path | None,
    rows: Iterable[Mapping[str, str]],
) -> list[dict[str, str]]:
    """Return rows with missing structure recovered from bounded source evidence."""
    recovered = [dict(row) for row in rows]
    notes: list[dict[str, str]] = []
    notes_source = ""
    if source_root is not None and harmony_path is not None:
        path = _notes_path(source_root, harmony_path)
        if path.exists():
            notes = _read_tsv(path)
            notes_source = str(path.relative_to(source_root))
    for row in recovered:
        if row.get("chord_tones"):
            continue
        if notes:
            _recover_malformed_half_diminished_from_score(
                row, notes, notes_source=notes_source
            )
    return recovered
