# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Lyric-source manifest helpers for the SATB-100 lyric restoration (single lyric authority)."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

from typing import Any

MANIFEST_SCHEMA = "melo.satb100-lyric-source-manifest.v1"
FROZEN_SCHEMA = "melo.satb100-frozen-tree-hashes.v1"


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def freeze_tree_hashes(root: Path) -> dict[str, Any]:
    """Hash every file under ``root`` so a later gate can prove the tree was never modified."""
    files = {str(path.relative_to(root)): sha256_of(path) for path in sorted(root.rglob("*")) if path.is_file()}
    return {"schema": FROZEN_SCHEMA, "root": str(root), "file_count": len(files), "files": files}


def verify_frozen_tree(frozen: dict[str, Any]) -> list[str]:
    root = Path(frozen["root"])
    current = freeze_tree_hashes(root)["files"]
    problems = []
    for name, digest in frozen["files"].items():
        if name not in current:
            problems.append(f"missing: {name}")
        elif current[name] != digest:
            problems.append(f"modified: {name}")
    for name in current:
        if name not in frozen["files"]:
            problems.append(f"added: {name}")
    return problems


def manifest_digest(manifest: dict[str, Any]) -> str:
    payload = {key: value for key, value in manifest.items() if key != "manifest_sha256"}
    return hashlib.sha256(json.dumps(payload, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")).hexdigest()


def write_manifest(path: Path, manifest: dict[str, Any]) -> str:
    manifest = dict(manifest)
    manifest.pop("manifest_sha256", None)
    manifest["manifest_sha256"] = manifest_digest(manifest)
    path.write_text(json.dumps(manifest, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")
    return manifest["manifest_sha256"]


def load_manifest(path: Path) -> dict[str, Any]:
    manifest = json.loads(path.read_text(encoding="utf-8"))
    if manifest.get("schema") != MANIFEST_SCHEMA:
        raise ValueError(f"unexpected lyric manifest schema {manifest.get('schema')!r}")
    if manifest_digest(manifest) != manifest.get("manifest_sha256"):
        raise ValueError("lyric manifest digest mismatch")
    return manifest


def record_for(manifest: dict[str, Any], work_id: str) -> dict[str, Any]:
    return next(item for item in manifest["works"] if item["work_id"] == work_id)
