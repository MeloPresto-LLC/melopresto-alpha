#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Write a chord name of the earlier spelling as the Kernel names the same chord now.

A one-time tool for files outside this repository (the choral corpus, mei-melo,
musicxml-melo, melopresto-score) that still hold chord names in the spelling
used before tail notes and exceptional basses were written as intervals. It
reads no chord name: `chord_name_translate.json` beside it holds, for every
earlier-spelling name found in those files, the chord that name denotes (its
notes, bass, analytical root, application base and stated shape root), and
this tool hands that chord to the Kernel's normalizer through the Python
chord-naming client and prints the name the Kernel gives it.

Input: JSON lines, each `{"name": "..."}` (other fields pass through).
Output: each line with `"now"` added: the Kernel's name, or null with
`"result"` and `"code"` saying why (a name not in the lookup has the result
`not_in_lookup`).

    python3 tools/chord_name_translate.py < names.jsonl > translated.jsonl

The Kernel's chord_name program must be built first, from `Libraries/melo/`:
`cargo build --release -p melo-api --example chord_name`.
"""

from __future__ import annotations

import json
import pathlib
import sys
from typing import Any, Dict

ROOT = pathlib.Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from tools.chord_normalizer.normalize import ChordInput, FunctionalStatement, Named, normalize  # noqa: E402

LOOKUP = pathlib.Path(__file__).with_suffix(".json")


def translate(name: str, chords: Dict[str, Dict[str, Any]]) -> Dict[str, Any]:
    chord = chords.get(name)
    if chord is None:
        return {"now": None, "result": "not_in_lookup", "code": None}
    result = normalize(ChordInput(
        notes_ngen=chord["notes_nGen"],
        mode="Do-mode",
        bass_ngen=chord.get("bass_nGen"),
        analytical_root_ngen=chord.get("analytical_root_nGen"),
        analytical_root_sounded=chord.get("analytical_root_sounded", True),
        application_base_ngen=chord.get("application_base_nGen"),
        function=FunctionalStatement(shape_root=chord["shape_root"]) if chord.get("shape_root") else None,
    ))
    if isinstance(result, Named) and result.folds == 0:
        return {"now": result.name, "result": "Named", "code": None}
    return {"now": None, "result": result.kind, "code": getattr(result, "detail", None) or getattr(result, "reason", None)}


def main() -> int:
    chords = json.loads(LOOKUP.read_text(encoding="utf-8"))["names"]
    for line in sys.stdin:
        if not line.strip():
            continue
        record = json.loads(line)
        record.update(translate(str(record.get("name")), chords))
        sys.stdout.write(json.dumps(record, ensure_ascii=False) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
