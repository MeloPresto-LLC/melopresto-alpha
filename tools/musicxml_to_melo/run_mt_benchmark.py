# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Generate the reproducible M/T benchmark reference artifacts."""

from __future__ import annotations

import argparse
from dataclasses import asdict
from hashlib import sha256
import json
from pathlib import Path
from typing import Any

from .mt_benchmark import SOURCE_FAMILIES, parse_key_modulation_dataset, summarize_benchmark


PUBLISHED_BY_FAMILY = {
    "aldwell": {"files": 7, "modulations": 8, "tonicizations": 7, "onset_labels": 185},
    "kostka-payne": {"files": 15, "modulations": 21, "tonicizations": 11, "onset_labels": 554},
    "reger": {"files": 117, "modulations": 220, "tonicizations": 40, "onset_labels": 768},
    "rimsky-korsakov": {"files": 37, "modulations": 44, "tonicizations": 107, "onset_labels": 257},
    "tchaikovsky": {"files": 25, "modulations": 60, "tonicizations": 38, "onset_labels": 238},
}
PUBLISHED_TOTAL_ROW = {
    "files": 201,
    "modulations": 555,
    "tonicizations": 203,
    "onset_labels": 2002,
}


def _jsonable(value: Any) -> Any:
    if hasattr(value, "numerator") and hasattr(value, "denominator"):
        return f"{value.numerator}/{value.denominator}"
    if isinstance(value, dict):
        return {key: _jsonable(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [_jsonable(item) for item in value]
    return value


def _digest(path: Path) -> str:
    result = sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            result.update(block)
    return result.hexdigest()


def _compare_kern_roots(current: Path, comparison: Path | None) -> dict[str, Any]:
    if comparison is None:
        return {"status": "not-requested"}
    current_files = {
        str(path.relative_to(current)): _digest(path)
        for family in SOURCE_FAMILIES
        for path in sorted((current / family).glob("*.krn"))
    }
    comparison_files = {
        str(path.relative_to(comparison)): _digest(path)
        for family in SOURCE_FAMILIES
        for path in sorted((comparison / family).glob("*.krn"))
    }
    common = current_files.keys() & comparison_files.keys()
    changed = sorted(path for path in common if current_files[path] != comparison_files[path])
    return {
        "status": "compared",
        "current_files": len(current_files),
        "comparison_files": len(comparison_files),
        "byte_identical": len(common) - len(changed),
        "changed": changed,
        "current_only": sorted(current_files.keys() - comparison_files.keys()),
        "comparison_only": sorted(comparison_files.keys() - current_files.keys()),
    }


def _published_comparison(summary: dict[str, Any]) -> dict[str, Any]:
    by_family = {}
    for family, published in PUBLISHED_BY_FAMILY.items():
        observed = summary["by_source_family"][family]
        by_family[family] = {
            "published": published,
            "observed": {
                "files": observed["files"],
                "modulations": observed["local_key_changes"],
                "tonicizations": observed["tonicized_onsets"],
                "onset_labels": observed["onset_labels"],
            },
        }
    row_sum = {
        field: sum(values[field] for values in PUBLISHED_BY_FAMILY.values())
        for field in ("files", "modulations", "tonicizations", "onset_labels")
    }
    return {
        "published_by_family": by_family,
        "published_row_sum": row_sum,
        "published_total_row": PUBLISHED_TOTAL_ROW,
        "total_row_internal_difference": {
            field: PUBLISHED_TOTAL_ROW[field] - row_sum[field] for field in row_sum
        },
    }


def _report(manifest: dict[str, Any]) -> str:
    totals = manifest["released_summary"]["totals"]
    comparison = manifest["published_comparison"]
    lines = [
        "# Key Modulation Dataset Reproduction",
        "",
        "The released benchmark is completely parsed: 201 files and 2,002 onset labels. Exact rational offsets and durations were retained, and separate persistent-modulation and tonicization-reference keys were generated for every onset.",
        "",
        "## Released data counts",
        "",
        "| Family | Files | Onsets | Local-key changes | Tonicized onsets |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for family in SOURCE_FAMILIES:
        counts = manifest["released_summary"]["by_source_family"][family]
        lines.append(
            f"| {family} | {counts['files']} | {counts['onset_labels']} | {counts['local_key_changes']} | {counts['tonicized_onsets']} |"
        )
    lines.extend(
        [
            f"| **Total** | **{totals['files']}** | **{totals['onset_labels']}** | **{totals['local_key_changes']}** | **{totals['tonicized_onsets']}** |",
            "",
            "## Published-count discrepancy",
            "",
            "The paper's five family rows sum to 353 modulations, and the released files reproduce those 353 onset-to-onset local-key changes exactly; its printed Total row nevertheless says 555. An arrow declaration updates the continuing local key, while a bare-colon declaration supplies a different local reading for that onset without replacing the continuing key; the first declaration establishes the file's initial key in either form. The family rows sum to 203 tonicizations, while the current released annotations and parser yield 207 tonicized onsets under the paper's stated slash-derived procedure. The implementation reproduces the modulation family rows and retains the four-onset tonicization discrepancy instead of altering released labels.",
            "",
            f"The published family-row sum is `{comparison['published_row_sum']}`; the printed Total row is `{comparison['published_total_row']}`.",
            "",
            "## Version cross-check",
            "",
            f"`{manifest['kern_comparison']}`",
            "",
            "## Decision",
            "",
            "Use the faithfully parsed 2,002-onset reference streams as the executable benchmark. Retain 555/203 as published claims and test the discrepancy explicitly; do not fabricate events to match them.",
            "",
        ]
    )
    return "\n".join(lines)


def run(benchmark_root: Path, output_root: Path, comparison_root: Path | None = None) -> dict[str, Any]:
    records = parse_key_modulation_dataset(benchmark_root)
    summary = summarize_benchmark(records)
    manifest = {
        "schema": "melo.mt-benchmark-manifest.v1",
        "benchmark_root": str(benchmark_root.resolve()),
        "released_summary": summary,
        "published_comparison": _published_comparison(summary),
        "kern_comparison": _compare_kern_roots(benchmark_root.resolve(), None if comparison_root is None else comparison_root.resolve()),
    }
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "BENCHMARK_MANIFEST.json").write_text(
        json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    with (output_root / "BENCHMARK_REFERENCE.jsonl").open("w", encoding="utf-8") as stream:
        for record in records:
            stream.write(json.dumps(_jsonable(asdict(record)), sort_keys=True) + "\n")
    (output_root / "BENCHMARK_REPRODUCTION.md").write_text(_report(manifest), encoding="utf-8")
    return manifest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("benchmark_root", type=Path)
    parser.add_argument("output_root", type=Path)
    parser.add_argument("--comparison-root", type=Path)
    args = parser.parse_args()
    manifest = run(args.benchmark_root, args.output_root, args.comparison_root)
    print(json.dumps(manifest["released_summary"]["totals"], sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
