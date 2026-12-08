# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Census of chords whose labelled span also carries linear motion.

Owner directive of 2026-08-06: capture the finding in code, so that chords of
this kind never have to be hand-adjudicated one at a time. The finding is that
a chord can be perfectly well stated by the analyst — a determinate three- or
four-note stack — while the notes sounding across its labelled span are a
chromatic run that no score-surface verification can resolve into a single
vertical. Those chords are not unnameable; they are chords whose functional
status is the only open question, which is what a `?@notelist` name answers.

This tool finds every such chord in a converted authority: a chord that the
analyst stated, whose sounding span holds materially more note classes than
the stated stack, and whose conversion did not produce an exact-surface name.
The output is the class, ready for one ruling rather than many, together with
the documented-nonfunctional name each chord would carry if that ruling were
made and the required published-literature record existed at its location.
"""

from __future__ import annotations

import argparse
import csv
import json
from fractions import Fraction
from pathlib import Path
from typing import Any, Mapping

from tools.tims_to_melo.convert_dcml import _location
from tools.tims_to_melo.naming_pipeline import documented_nonfunctional_result
from tools.tims_to_melo.dcml import interpret_harmony_row
from tools.tims_to_melo.source_structure import recover_missing_chord_structures
from tools.tims_to_melo.symmetric_evidence import fraction

#: A span counts as carrying linear motion when it sounds at least this many
#: note classes beyond the analyst's stated stack. Two keeps ordinary
#: doublings and a single passing tone out of the census.
LINEAR_EXCESS = 2


def sounding_classes(
    score_notes: list[Mapping[str, str]], start: Fraction, end: Fraction
) -> set[int]:
    """Note classes (as written) sounding anywhere inside the span."""
    classes: set[int] = set()
    for note in score_notes:
        raw = str(note.get("tpc", "") or "")
        if not raw:
            continue
        onset = fraction(note.get("quarterbeats"))
        offset = onset + fraction(note.get("duration_qb"))
        if min(end, offset) > max(start, onset):
            classes.add(int(raw))
    return classes


def census(source_root: Path, authority_root: Path) -> list[dict[str, Any]]:
    """Return one record per stated chord whose span carries linear motion."""
    from .stream_rows import rows as canonical_rows
    records = canonical_rows(authority_root / "data" / "chord-tokens.json")
    unnamed = {
        str(record.get("source_location")): record
        for record in records
        if record.get("corpus_id") == "distant-listening-corpus"
        and record.get("normalizer_result") not in {"Named", "DocumentedUnknown"}
        and record.get("source_location")
    }
    findings: list[dict[str, Any]] = []
    for harmony_path in sorted(source_root.glob("*/harmonies/*.harmonies.tsv")):
        subcorpus = harmony_path.parents[1].name
        piece = harmony_path.name[: -len(".harmonies.tsv")]
        prefix = f"{subcorpus}/harmonies/{piece}.harmonies.tsv:"
        if not any(key.startswith(prefix) for key in unnamed):
            continue
        with harmony_path.open(newline="", encoding="utf-8") as handle:
            rows = recover_missing_chord_structures(
                source_root, harmony_path, list(csv.DictReader(handle, delimiter="\t"))
            )
        notes_path = source_root / subcorpus / "notes" / f"{piece}.notes.tsv"
        if not notes_path.is_file():
            continue
        with notes_path.open(newline="", encoding="utf-8") as handle:
            score_notes = list(csv.DictReader(handle, delimiter="\t"))
        for row in rows:
            locator = prefix + _location(row)
            if locator not in unnamed or not row.get("chord_tones"):
                continue
            try:
                interpretation = interpret_harmony_row(dict(row))
            except Exception:
                continue
            stated = interpretation.native_input.get("notes_ngen") or []
            if len(stated) < 2:
                continue
            start = fraction(row.get("quarterbeats"))
            end = start + fraction(row.get("duration_qb"))
            heard = sounding_classes(score_notes, start, end)
            if len(heard) - len(set(stated)) < LINEAR_EXCESS:
                continue
            candidate = documented_nonfunctional_result(interpretation)
            findings.append(
                {
                    "source_location": locator,
                    "label": row.get("chord") or row.get("label"),
                    "stated_chord_tone_count": len(set(stated)),
                    "sounding_class_count": len(heard),
                    "nonfunctional_name_if_ruled": (
                        candidate["name"] if candidate else None
                    ),
                    "current_result": unnamed[locator].get("normalizer_result"),
                }
            )
    return findings


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--authority-root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    findings = census(args.source_root, args.authority_root)
    args.output.write_text(
        json.dumps({"linear_span_chords": findings}, indent=1) + "\n", encoding="utf-8"
    )
    print(f"chords whose labelled span carries linear motion: {len(findings)}")
    nameable = sum(1 for f in findings if f["nonfunctional_name_if_ruled"])
    print(f"of these, would carry a documented-nonfunctional name if ruled: {nameable}")


if __name__ == "__main__":
    main()
