#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Offline validator for MeloPresto note-label packs."""

from __future__ import annotations

import json
import pathlib
import sys
from typing import Any


CANONICAL_NAMES = [
    "Fu",
    "Du",
    "Su",
    "Ru",
    "Lu",
    "Mu",
    "Tu",
    "Fe",
    "De",
    "Se",
    "Ra",
    "Le",
    "Me",
    "Te",
    "Fa",
    "Do",
    "So",
    "Re",
    "La",
    "Mi",
    "Ti",
    "Fi",
    "Di",
    "Si",
    "Ri",
    "Li",
    "My",
    "Ty",
    "Fy",
    "Dy",
    "Sy",
    "Ry",
    "Ly",
    "Mw",
    "Tw",
]

REQUIRED_FIELDS = {
    "schema",
    "id",
    "display_name",
    "tradition",
    "description",
    "language",
    "script",
    "direction",
    "canonical_basis",
    "pitch_model",
    "labels",
    "source_notes",
    "rights",
}


def repo_root() -> pathlib.Path:
    here = pathlib.Path(__file__).resolve()
    for candidate in [here.parent, *here.parents]:
        if (candidate / ".split-units.toml").is_file():
            return candidate
    raise SystemExit("cannot locate MeloPresto repo root")


def sidecar(path: pathlib.Path) -> pathlib.Path:
    return path.with_name(path.name + ".license")


def has_spdx_sidecar(path: pathlib.Path) -> bool:
    license_path = sidecar(path)
    if not license_path.is_file():
        return False
    text = license_path.read_text(encoding="utf-8", errors="ignore")
    return "SPDX-License-Identifier:" in text and "SPDX-FileCopyrightText:" in text


def validate_pack(path: pathlib.Path, seen_ids: set[str]) -> list[str]:
    errors: list[str] = []
    try:
        data: dict[str, Any] = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        return [f"{path}: invalid JSON: {exc}"]

    missing = sorted(REQUIRED_FIELDS - set(data))
    if missing:
        errors.append(f"{path}: missing fields: {', '.join(missing)}")

    pack_id = data.get("id")
    if not isinstance(pack_id, str):
        errors.append(f"{path}: id must be a string")
    elif pack_id in seen_ids:
        errors.append(f"{path}: duplicate pack id: {pack_id}")
    else:
        seen_ids.add(pack_id)
        if path.stem != pack_id:
            errors.append(f"{path}: file name must match id {pack_id!r}")

    expected_literals = {
        "schema": "note-label-pack/31NoteClassNames",
        "canonical_basis": "31NoteClassNames",
        "pitch_model": "relative-movable",
    }
    for key, expected in expected_literals.items():
        if data.get(key) != expected:
            errors.append(f"{path}: {key} must be {expected!r}")

    if "aliases" in data:
        errors.append(f"{path}: aliases are out of scope for note-label-pack/31NoteClassNames")

    labels = data.get("labels")
    if not isinstance(labels, dict):
        errors.append(f"{path}: labels must be an object")
    else:
        keys = set(labels)
        expected = set(CANONICAL_NAMES)
        missing_keys = sorted(expected - keys, key=CANONICAL_NAMES.index)
        extra_keys = sorted(keys - expected)
        if missing_keys:
            errors.append(f"{path}: missing canonical labels: {', '.join(missing_keys)}")
        if extra_keys:
            errors.append(f"{path}: extra label keys: {', '.join(extra_keys)}")
        for key in CANONICAL_NAMES:
            if key in labels and not isinstance(labels[key], str):
                errors.append(f"{path}: label for {key} must be a string")
        values = [labels[key] for key in CANONICAL_NAMES if isinstance(labels.get(key), str)]
        duplicates = sorted({value for value in values if values.count(value) > 1})
        if duplicates:
            errors.append(f"{path}: display labels must be one-to-one: {', '.join(duplicates)}")
        if "Fu" not in labels or "Tw" not in labels:
            errors.append(f"{path}: nGen=-17 and nGen=+17 must be keyed by Fu and Tw")

    if not has_spdx_sidecar(path):
        errors.append(f"{path}: missing SPDX .license sidecar")

    return errors


def main() -> int:
    root = repo_root()
    pack_dir = root / "sdk" / "notation" / "note-labels" / "packs"
    paths = sorted(pack_dir.glob("*.json")) if pack_dir.is_dir() else []
    errors: list[str] = []
    seen_ids: set[str] = set()
    for path in paths:
        errors.extend(validate_pack(path, seen_ids))
    if errors:
        print("note-label pack validation failed:", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    print(f"validated {len(paths)} note-label packs")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
