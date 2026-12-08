#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Measure how far the disposition tool agrees with the corpus it explains.

`convert_dcml.convert` and `dispose` are two front ends over one body of
chord-naming rules. The converter writes the corpus; the disposition tool
explains, chord by chord, which rule fired and why. They are only useful
together if they agree, and nothing measured whether they did.

They did not. On 2026-08-08 the tool was found to be missing four rules the
converter applies — the arpeggiation admission, the adjudicated frame shift,
the 35-class field of that day's owner ruling, and the supersession of a
standing owner park — so it reported chords as unnameable that the corpus had
in fact named. That is worse than no tool: it is a confident wrong answer.

Adding those four rules is not the whole story, and this tool exists so that
the rest of the story is a number rather than an assumption. The two front ends
still reconstruct a chord's surface by separate code paths, and where those
paths differ the names differ even though every naming rule now matches.

Run it against any population of chords the corpus has named. It reports
agreement, disagreement, and the cause of each disagreement, so the number can
be tracked and can only be argued about with evidence.
"""

from __future__ import annotations

import argparse
import collections
import json
import pathlib
import sys
from typing import Any, Iterable


def load_rows(payload: Any) -> list[dict]:
    """The row list of a canonical partition file or a records file."""
    if isinstance(payload, dict):
        for key in ("rows", "records", "entries"):
            if isinstance(payload.get(key), list):
                return payload[key]
    if isinstance(payload, list):
        return payload
    raise ValueError("no row list found in payload")


def expected_names(chord_tokens: pathlib.Path, token_ids: Iterable[str]) -> dict[str, str]:
    """What the corpus calls each chord, keyed by token identifier.

    Keyed by `token_id` rather than by source location because a location is
    not unique: 49 of them carry two harmony rows, sharing a measure, measure
    number and onset while differing in staff or duration. Matching by location
    compared one row's disposition against the other row's name and reported a
    disagreement that did not exist.
    """
    wanted = set(token_ids)
    names: dict[str, str] = {}
    from .stream_rows import rows
    for row in rows(chord_tokens):
        token_id = str(row.get("token_id") or "")
        if token_id in wanted and row.get("canonical_melo_name"):
            names[token_id] = str(row["canonical_melo_name"])
    return names


def compare(records: list[dict], expected: dict[str, str]) -> dict[str, Any]:
    """Agreement between the tool's dispositions and the corpus's names."""
    agreed: list[dict] = []
    disagreed: list[dict] = []
    for record in records:
        location = str(record.get("source_location") or "")
        want = expected.get(str(record.get("chord_id") or ""))
        if want is None:
            continue
        disposition = record.get("disposition") or {}
        got = disposition.get("name")
        entry = {
            "source_location": location,
            "corpus_name": want,
            "tool_name": got,
            "route": disposition.get("route"),
            "failing_condition": disposition.get("failing_condition"),
            "outcome": disposition.get("outcome"),
        }
        (agreed if got == want else disagreed).append(entry)
    causes: collections.Counter = collections.Counter()
    for entry in disagreed:
        if entry["tool_name"] is None:
            causes[str(entry["failing_condition"] or entry["outcome"])] += 1
        else:
            causes["different_name"] += 1
    total = len(agreed) + len(disagreed)
    return {
        "schema_version": "melo-dispose-parity/v1",
        "compared": total,
        "agreed": len(agreed),
        "disagreed": len(disagreed),
        "agreement": (len(agreed) / total) if total else None,
        "causes": dict(sorted(causes.items())),
        "disagreements": disagreed,
    }


def main(argv: Iterable[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("records", type=pathlib.Path, help="dispose --records-out file")
    parser.add_argument(
        "chord_tokens", type=pathlib.Path, help="canonical data/chord-tokens.json"
    )
    parser.add_argument("--summary-output", type=pathlib.Path)
    parser.add_argument(
        "--require-agreement",
        type=float,
        default=None,
        help="fail when agreement falls below this fraction, for use as a gate",
    )
    args = parser.parse_args(list(argv) if argv is not None else None)

    records = load_rows(json.loads(args.records.read_text(encoding="utf-8")))
    locations = [str(record.get("chord_id") or "") for record in records]
    result = compare(records, expected_names(args.chord_tokens, locations))

    if args.summary_output:
        args.summary_output.write_text(
            json.dumps(result, indent=1, sort_keys=True) + "\n", encoding="utf-8"
        )

    agreement = result["agreement"]
    print(
        f"dispose parity: {result['agreed']}/{result['compared']} agree"
        + (f" ({agreement:.1%})" if agreement is not None else "")
    )
    for cause, count in result["causes"].items():
        print(f"  {count:4d}  {cause}")
    if args.require_agreement is not None and (
        agreement is None or agreement < args.require_agreement
    ):
        print(
            f"parity below the required {args.require_agreement:.1%}",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":  # pragma: no cover - script entry point
    # Invoked as a module rather than through the single command line.
    # Still supported, because the reports and the progress ledger cite
    # this form by name and the record has to stay reproducible.
    from tools.tims_to_melo.__main__ import deprecated_entry_point

    deprecated_entry_point("dispose_parity", "parity")
    raise SystemExit(main())
