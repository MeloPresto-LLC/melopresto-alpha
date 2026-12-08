# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Create a same-identity production-set revision from replacement score sources."""

from __future__ import annotations

import argparse
import json
from pathlib import Path


from .mt_production_revision import revise_score_sources


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("parent", type=Path)
    parser.add_argument("replacements", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    parent = json.loads(args.parent.read_text(encoding="utf-8"))
    manifest = json.loads(args.replacements.read_text(encoding="utf-8"))
    replacements = {
        item["work_id"]: {**item, "path": Path(item["path"])}
        for item in manifest["replacements"]
    }
    revision = revise_score_sources(parent, replacements)
    args.output.write_text(json.dumps(revision, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(
        json.dumps(
            {
                "work_count": len(revision["works"]),
                "candidate_count": len(revision["candidates"]),
                "replacement_count": len(replacements),
                "set_sha256": revision["set_sha256"],
            },
            sort_keys=True,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
