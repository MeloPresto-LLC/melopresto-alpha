# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Revise frozen score sources without changing experiment identities."""

from __future__ import annotations

from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path

from typing import Any

from .option3_experiment import _score_features


def _sha256(path: Path) -> str:
    digest = sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def revise_score_sources(
    parent: dict[str, Any], replacements: dict[str, dict[str, Any]]
) -> dict[str, Any]:
    revision = deepcopy(parent)
    revision.pop("set_sha256", None)
    revision["schema"] = "melo.mt-production-100.v3"
    revision["parent_set_sha256"] = parent.get("set_sha256")
    revision["revision_reason"] = (
        "Replace score editions that fail harmonic pitch alignment while preserving every work and candidate identity."
    )
    seen = set()
    for work in revision["works"]:
        replacement = replacements.get(work["work_id"])
        if replacement is None:
            continue
        path = Path(replacement["path"]).resolve()
        if not path.is_file():
            raise FileNotFoundError(path)
        digest = _sha256(path)
        work.update(
            {
                "score_path": str(path),
                "score_sha256": digest,
                "score_source": replacement["score_source"],
                "score_revision": replacement["score_revision"],
                "score_features": _score_features(path),
                "related_group": f"score-sha256:{digest}",
                "score_source_completion": replacement.get("source_completion"),
            }
        )
        work.setdefault("rights", {})["score"] = replacement["rights"]
        seen.add(work["work_id"])
    missing = set(replacements) - seen
    if missing:
        raise ValueError(f"replacement work identifiers are absent from the frozen set: {sorted(missing)}")
    for candidate in revision["candidates"]:
        replacement = replacements.get(candidate["work_id"])
        if replacement is None:
            continue
        candidate["score_path"] = str(Path(replacement["path"]).resolve())
    encoded = json.dumps(revision, sort_keys=True, separators=(",", ":")).encode("utf-8")
    revision["set_sha256"] = sha256(encoded).hexdigest()
    return revision
