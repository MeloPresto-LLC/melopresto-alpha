#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Census symmetric MeloPresto stacks without conflating stack base and root."""

from __future__ import annotations

import argparse
from collections import Counter
import csv
import json
from pathlib import Path
from typing import Any, Iterable, Mapping, Sequence

from tools.chord_normalizer import tables
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.source_structure import (
    recover_missing_chord_structures,
    structural_outlier_reason,
)
from tools.tims_to_melo.symmetric_evidence import (
    FAMILY_SIZE,
    FAMILY_STEP,
    contiguous_stack_base,
    overlapping_notes as _shared_overlapping_notes,
    score_spelled_members as _shared_score_spelled_members,
    symmetric_family,
)
from tools.tims_to_melo.symmetric_evidence import fraction as _fraction
from tools.tims_to_melo.symmetric_evidence import integer_sequence as _integer_sequence


def _read_tsv(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def classify_root_relationship(
    members: Sequence[int], stack_base: int | None, analytical_root: int | None
) -> str:
    """Classify analytical root independently of symmetric-stack spelling."""
    if analytical_root is None:
        return "analytical_root_unavailable"
    if stack_base is None:
        return "score_spelling_has_no_contiguous_stack_base"
    if analytical_root == stack_base:
        return "analytical_root_equals_stack_base"
    if analytical_root in members:
        return "analytical_root_is_nonbase_stack_member"
    if any((analytical_root - member) % 12 == 0 for member in members):
        return "analytical_root_is_enharmonic_respelling_of_stack_member"
    return "analytical_root_is_outside_sounding_set"


def classify_bass_relationship(
    members: Sequence[int], stack_base: int | None, bass: int | None
) -> str:
    """Classify the published bass independently of root and stack base."""
    if bass is None:
        return "bass_unavailable"
    if stack_base is None:
        return "score_spelling_has_no_contiguous_stack_base"
    if bass == stack_base:
        return "bass_equals_stack_base"
    if bass in members:
        return "bass_is_nonbase_stack_member"
    if any((bass - member) % 12 == 0 for member in members):
        return "bass_is_enharmonic_respelling_of_stack_member"
    return "bass_is_outside_sounding_set"


def _overlapping_notes(
    row: Mapping[str, str], score_notes: Iterable[Mapping[str, str]]
) -> list[Mapping[str, str]]:
    return _shared_overlapping_notes(row, score_notes)


def score_spelled_members(
    row: Mapping[str, str],
    score_notes: Sequence[Mapping[str, str]],
    *,
    interpretation: Any | None = None,
) -> tuple[tuple[int, ...] | None, str, int | None]:
    """Recover each analytical member's unique spelling from the score span."""
    interpretation = interpretation or interpret_harmony_row(row)
    return _shared_score_spelled_members(
        row, score_notes, interpretation=interpretation
    )


def _piece_name(path: Path) -> str:
    suffix = ".harmonies.tsv"
    return path.name[: -len(suffix)]


def census(
    source_root: Path, authority_root: Path | None = None
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """Return aggregate and restricted-detail symmetric-stack census records."""
    records: list[dict[str, Any]] = []
    excluded_rows = 0
    canonical_by_location: dict[str, Mapping[str, Any]] = {}
    if authority_root is not None:
        chord_payload = json.loads(
            (authority_root / "data" / "chord-tokens.json").read_text(
                encoding="utf-8"
            )
        )
        canonical_by_location = {
            str(record["source_location"]): record
            for record in chord_payload["rows"]
            if record.get("corpus_id") == "distant-listening-corpus"
        }
    for harmony_path in sorted(source_root.glob("*/harmonies/*.harmonies.tsv")):
        rows = _read_tsv(harmony_path)
        if not rows:
            continue
        if structural_outlier_reason(source_root, harmony_path) is not None:
            excluded_rows += len(rows)
            continue
        rows = recover_missing_chord_structures(source_root, harmony_path, rows)
        relative = harmony_path.relative_to(source_root)
        subcorpus = relative.parts[0]
        piece = _piece_name(harmony_path)
        note_path = source_root / subcorpus / "notes" / f"{piece}.notes.tsv"
        score_notes = _read_tsv(note_path) if note_path.is_file() else []
        for ordinal, row in enumerate(rows):
            if not row.get("chord_tones"):
                continue
            raw_family = symmetric_family(_integer_sequence(row["chord_tones"]))
            if raw_family is None:
                continue
            interpretation = interpret_harmony_row(row)
            analytical_members = tuple(
                sorted(set(interpretation.native_input["notes_ngen"]))
            )
            family = symmetric_family(analytical_members)
            if family is None:
                continue
            assert family == raw_family
            score_members, score_status, score_bass = (
                score_spelled_members(
                    row, score_notes, interpretation=interpretation
                )
                if score_notes
                else (None, "score_notes_unavailable", None)
            )
            source_base = contiguous_stack_base(analytical_members, family)
            score_base = (
                None
                if score_members is None
                else contiguous_stack_base(score_members, family)
            )
            root = interpretation.native_input["analytical_root_ngen"]
            bass = interpretation.native_input["bass_ngen"]
            relationship_members = (
                analytical_members if score_members is None else score_members
            )
            relationship_base = source_base if score_members is None else score_base
            canonical_location = (
                f"{relative}:mc={row.get('mc', '')};mn={row.get('mn', '')};"
                f"onset={row.get('mc_onset', '')}"
            )
            canonical = canonical_by_location.get(canonical_location, {})
            records.append(
                {
                    "source_location": canonical_location,
                    "source_row_ordinal": ordinal,
                    "source_function_label": row.get("label", ""),
                    "source_form": row.get("form", ""),
                    "source_figbass": row.get("figbass", ""),
                    "family": family,
                    "analytical_expansion_members_ngen": list(analytical_members),
                    "analytical_expansion_stack_base_ngen": source_base,
                    "score_spelling_status": score_status,
                    "score_members_ngen": (
                        None if score_members is None else list(score_members)
                    ),
                    "score_stack_base_ngen": score_base,
                    "analytical_root_ngen": root,
                    "published_bass_ngen": bass,
                    "score_bass_ngen": score_bass,
                    "root_to_stack_base": classify_root_relationship(
                        relationship_members, relationship_base, root
                    ),
                    "published_bass_to_stack_base": classify_bass_relationship(
                        relationship_members, relationship_base, bass
                    ),
                    "published_bass_matches_score": (
                        None
                        if bass is None or score_bass is None
                        else bass == score_bass
                    ),
                    "current_canonical_melo_identity": canonical.get(
                        "canonical_melo_identity"
                    ),
                    "current_canonical_melo_name": canonical.get(
                        "canonical_melo_name"
                    ),
                    "current_canonical_analytical_root_ngen": canonical.get(
                        "analytical_root_ngen"
                    ),
                    "current_canonical_application_base_ngen": canonical.get(
                        "application_base_ngen"
                    ),
                }
            )
    by_family: dict[str, Any] = {}
    for family in FAMILY_STEP:
        family_records = [record for record in records if record["family"] == family]
        verified = [
            record
            for record in family_records
            if record["score_spelling_status"] == "complete_unique_score_spelling"
        ]
        explicitly_symmetric = [
            record
            for record in family_records
            if family in str(record.get("current_canonical_melo_identity") or "")
        ]
        verified_explicitly_symmetric = [
            record
            for record in explicitly_symmetric
            if record["score_spelling_status"] == "complete_unique_score_spelling"
        ]
        by_family[family] = {
            "token_count": len(family_records),
            "score_spelling_status": dict(
                sorted(Counter(record["score_spelling_status"] for record in family_records).items())
            ),
            "score_verified_root_to_stack_base": dict(
                sorted(Counter(record["root_to_stack_base"] for record in verified).items())
            ),
            "score_verified_published_bass_to_stack_base": dict(
                sorted(
                    Counter(
                        record["published_bass_to_stack_base"]
                        for record in verified
                    ).items()
                )
            ),
            "score_verified_root_and_bass_roles": dict(
                sorted(
                    Counter(
                        record["root_to_stack_base"]
                        + " | "
                        + record["published_bass_to_stack_base"]
                        for record in verified
                    ).items()
                )
            ),
            "score_verified_published_bass_matches_score": dict(
                sorted(
                    Counter(
                        str(record["published_bass_matches_score"]).lower()
                        for record in verified
                    ).items()
                )
            ),
            "score_verified_contiguous_stack_count": sum(
                record["score_stack_base_ngen"] is not None for record in verified
            ),
            "current_explicit_symmetric_identity": {
                "token_count": len(explicitly_symmetric),
                "score_verified_token_count": len(verified_explicitly_symmetric),
                "score_verified_root_to_stack_base": dict(
                    sorted(
                        Counter(
                            record["root_to_stack_base"]
                            for record in verified_explicitly_symmetric
                        ).items()
                    )
                ),
                "score_verified_canonical_root_differs_from_published_root_count": sum(
                    record["current_canonical_analytical_root_ngen"]
                    != record["analytical_root_ngen"]
                    for record in verified_explicitly_symmetric
                ),
            },
        }
    summary = {
        "schema_version": "melo-symmetric-stack-census/v1",
        "scope": "Distant Listening Corpus published harmony rows",
        "token_count": len(records),
        "excluded_structural_outlier_row_count": excluded_rows,
        "by_family": by_family,
    }
    return summary, records


def _write_json(path: Path, payload: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(payload, ensure_ascii=False, separators=(",", ":"), sort_keys=True)
        + "\n",
        encoding="utf-8",
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--summary", type=Path, required=True)
    parser.add_argument("--detail", type=Path, required=True)
    parser.add_argument("--authority-root", type=Path)
    args = parser.parse_args()
    summary, records = census(args.source_root, args.authority_root)
    _write_json(args.summary, summary)
    _write_json(
        args.detail,
        {
            "schema_version": "melo-symmetric-stack-census-detail/v1",
            "rows": records,
        },
    )


if __name__ == "__main__":
    main()
