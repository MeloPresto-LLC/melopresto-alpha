# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Does an adopted score surface assert a note class the score actually writes?

A MeloPresto chord name is a claim about notes, and a note class is a position on the
stack of fifths, so two spellings that sound alike are different objects there.
A surface that asserts a class the score never writes is therefore false on the
staff even when every one of its pitches sounds. That is exactly the defect the
fifty-two expansion corrections adopted under owner ruling 8a of 2026-08-06
carry: each was verified by matching pitch classes rather than note classes, and
twenty-three of them assert a class the score never writes.

This module is the check, and nothing more. It makes no musical judgement, and
it never rewrites a record: it reports, per surface, which members the score
writes in the annotated span, which sound only within one quarterbeat beside it
(the alignment admission of owner decision 2a of 2026-08-05), which the score
never writes at all, and — where the score writes exactly one other spelling of
the same pitch — what that staff spelling is. The note-class comparison itself is
not reimplemented here; it is `tools.tims_to_melo.dispose.note_class_counterpart`,
implemented once and used by every rule that needs it.

Command line, over the committed adjudication records and the corpus:

    python3 -m tools.tims_to_melo.surface_check \
        --source-root /path/to/distant_listening_corpus \
        --adjudications research/tims_to_melopresto/adjudications.json \
        --detail /path/to/surface-check-detail.json
"""

from __future__ import annotations

import argparse
import csv
import json
import sys
from pathlib import Path
from typing import Any, Iterable, Mapping, Sequence

from tools.tims_to_melo.dispose import (
    SOUNDS_BESIDE_SPAN,
    SOUNDS_ENHARMONICALLY,
    SOUNDS_EXACTLY,
    note_class_counterpart,
    same_pitch_class,
)

#: Every member is a note class the score writes inside the annotated span.
EVERY_MEMBER_IN_SPAN = "every_member_in_span"
#: Every member is written, but at least one only within one quarterbeat beside
#: the span, which the alignment admission of owner decision 2a admits.
SURVIVES_UNDER_ALIGNMENT_ADMISSION = "survives_under_alignment_admission"
#: At least one member is a note class the score writes nowhere in or beside the
#: annotated span. The surface is false on the staff.
ASSERTS_CLASS_THE_SCORE_NEVER_WRITES = "asserts_class_the_score_never_writes"

#: Why a mechanical respelling of a flagged surface was refused.
RESPELLING_HAS_NO_UNIQUE_STAFF_SPELLING = "no_unique_staff_spelling"
RESPELLING_DUPLICATES_A_MEMBER = "respelling_duplicates_a_member"


def staff_spelling(
    member: int, in_span: Iterable[int], beside_span: Iterable[int] = ()
) -> int | None:
    """The one spelling of this member's pitch class that the score writes.

    Returns the member itself where the span writes it; the unique other
    spelling of the same pitch class where the span writes exactly one; then,
    failing that, the same two tests just beside the span, which is the
    alignment admission of owner decision 2a of 2026-08-05 and the order
    `note_class_counterpart` already applies. Returns None where the score
    writes no spelling of the pitch, or more than one. A class seven chain
    positions away is a chromatic semitone away and therefore a different
    pitch, so it is never a spelling of this member.
    """
    span = set(in_span)
    beside = set(beside_span) | span
    for pool in (span, beside):
        if member in pool:
            return member
        candidates = {value for value in pool if same_pitch_class(value, member)}
        if len(candidates) == 1:
            return next(iter(candidates))
        if candidates:
            return None
    return None


def check_surface(
    *,
    members: Sequence[int],
    in_span: Iterable[int],
    beside_span: Iterable[int],
) -> dict[str, Any]:
    """Report what the staff offers for every member of one adopted surface.

    `in_span` and `beside_span` are note classes in the surface's own frame;
    `beside_span` may or may not already include `in_span`, and is unioned with
    it here so a caller cannot get that wrong.
    """
    span = set(in_span)
    beside = set(beside_span) | span
    member_reports: list[dict[str, Any]] = []
    for member in members:
        _counterpart, status = note_class_counterpart(member, span, beside)
        member_reports.append(
            {
                "member": member,
                "status": status,
                "in_span": member in span,
                "beside_span": member in beside and member not in span,
                "staff_spelling": staff_spelling(member, span, beside),
            }
        )
    unwritten = [
        report["member"]
        for report in member_reports
        if not report["in_span"] and not report["beside_span"]
    ]
    beside_only = [report["member"] for report in member_reports if report["beside_span"]]
    if unwritten:
        verdict = ASSERTS_CLASS_THE_SCORE_NEVER_WRITES
    elif beside_only:
        verdict = SURVIVES_UNDER_ALIGNMENT_ADMISSION
    else:
        verdict = EVERY_MEMBER_IN_SPAN
    respelled: list[int] | None = None
    refused: str | None = None
    if unwritten:
        proposed = [
            report["staff_spelling"] if report["member"] in unwritten else report["member"]
            for report in member_reports
        ]
        if any(value is None for value in proposed):
            refused = RESPELLING_HAS_NO_UNIQUE_STAFF_SPELLING
        elif len(set(proposed)) != len(proposed):
            refused = RESPELLING_DUPLICATES_A_MEMBER
        else:
            respelled = [int(value) for value in proposed]
    return {
        "verdict": verdict,
        "members": member_reports,
        "unwritten": unwritten,
        "beside_only": beside_only,
        "staff_spelling": {
            report["member"]: report["staff_spelling"] for report in member_reports
        },
        "respelled_members": respelled,
        "respelling_refused": refused,
    }


# --------------------------------------------------------------------------
# The corpus front end
# --------------------------------------------------------------------------


def _read_tsv(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _location_parts(location: str) -> tuple[str, str, dict[str, str]]:
    file_part, _, locus = location.partition(".harmonies.tsv:")
    subcorpus, _, piece = file_part.partition("/harmonies/")
    keys = {}
    for field in locus.split(";"):
        name, _, value = field.partition("=")
        keys[name] = value
    return subcorpus, piece, keys


def check_adjudications(
    *, source_root: Path, adjudications: Path
) -> list[dict[str, Any]]:
    """Check every adopted score-surface record against the corpus note tables."""
    from tools.tims_to_melo.alignment_repair import NEARBY_QUARTERBEATS
    from tools.tims_to_melo.dcml import interpret_harmony_row
    from tools.tims_to_melo.source_structure import recover_missing_chord_structures
    from tools.tims_to_melo.symmetric_evidence import fraction

    entries = json.loads(adjudications.read_text(encoding="utf-8"))["entries"]
    rows_cache: dict[str, list[dict[str, str]]] = {}
    notes_cache: dict[str, list[dict[str, str]]] = {}
    results: list[dict[str, Any]] = []
    for entry in entries:
        adopts = entry.get("adopts") or {}
        if adopts.get("kind") != "score_surface" or entry.get("status") != "adopted":
            continue
        location = str((entry.get("attach") or {}).get("source_location") or "")
        if not location:
            continue
        subcorpus, piece, keys = _location_parts(location)
        work_key = f"{subcorpus}:{piece}"
        if work_key not in rows_cache:
            harmony_path = source_root / subcorpus / "harmonies" / f"{piece}.harmonies.tsv"
            if not harmony_path.is_file():
                results.append(
                    {
                        "adjudication_id": entry["adjudication_id"],
                        "source_location": location,
                        "verdict": "source_unavailable",
                    }
                )
                continue
            rows_cache[work_key] = recover_missing_chord_structures(
                source_root, harmony_path, _read_tsv(harmony_path)
            )
            note_path = source_root / subcorpus / "notes" / f"{piece}.notes.tsv"
            notes_cache[work_key] = _read_tsv(note_path) if note_path.is_file() else []
        matches = [
            row
            for row in rows_cache[work_key]
            if str(row.get("mc", "")) == keys.get("mc")
            and str(row.get("mn", "")) == keys.get("mn")
            and str(row.get("mc_onset", "")) == keys.get("onset")
        ]
        if len(matches) != 1:
            results.append(
                {
                    "adjudication_id": entry["adjudication_id"],
                    "source_location": location,
                    "verdict": "row_not_uniquely_located",
                }
            )
            continue
        row = matches[0]
        interpretation = interpret_harmony_row(row)
        local_tonic = interpretation.source_local_tonic_ngen
        start = fraction(row.get("quarterbeats"))
        end = start + fraction(row.get("duration_qb"))
        low, high = start - NEARBY_QUARTERBEATS, end + NEARBY_QUARTERBEATS
        in_span: set[int] = set()
        beside: set[int] = set()
        for note in notes_cache[work_key]:
            raw = str(note.get("tpc", "") or "")
            if not raw:
                continue
            onset = fraction(note.get("quarterbeats"))
            offset = onset + fraction(note.get("duration_qb"))
            value = int(raw)
            if min(end, offset) > max(start, onset):
                in_span.add(value)
            elif min(high, offset) > max(low, onset):
                beside.add(value)
        # An adopted surface may state the frame its membership is measured in.
        # Test it where it claims to live, or the check reports it false for
        # saying exactly what the score says.
        shift = int(adopts.get("shift_ngen") or 0)
        local_tonic += shift
        report = check_surface(
            members=[int(value) + local_tonic for value in adopts["members_relative"]],
            in_span=in_span,
            beside_span=beside,
        )
        results.append(
            {
                "adjudication_id": entry["adjudication_id"],
                "source_location": location,
                "label": row.get("chord"),
                "local_tonic_ngen": local_tonic,
                "verdict": report["verdict"],
                "unwritten_relative": [value - local_tonic for value in report["unwritten"]],
                "respelled_relative": (
                    None
                    if report["respelled_members"] is None
                    else [value - local_tonic for value in report["respelled_members"]]
                ),
                "respelling_refused": report["respelling_refused"],
            }
        )
    return results


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--adjudications", type=Path, required=True)
    parser.add_argument("--detail", type=Path)
    args = parser.parse_args(argv)
    results = check_adjudications(
        source_root=args.source_root, adjudications=args.adjudications
    )
    if args.detail:
        args.detail.parent.mkdir(parents=True, exist_ok=True)
        args.detail.write_text(
            json.dumps(results, indent=1, ensure_ascii=False) + "\n", encoding="utf-8"
        )
    from collections import Counter

    summary = {
        "schema_version": "melo-surface-check/v1",
        "surfaces_checked": len(results),
        "verdicts": dict(sorted(Counter(row["verdict"] for row in results).items())),
    }
    json.dump(summary, sys.stdout, indent=2, sort_keys=True)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":  # pragma: no cover - script entry point
    raise SystemExit(main())
