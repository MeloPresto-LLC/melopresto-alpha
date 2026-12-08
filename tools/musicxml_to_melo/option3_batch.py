# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

"""Execute immutable Option 3 work assignments and write separate receipts."""

from __future__ import annotations

import argparse
import json
import time
from collections import Counter
from pathlib import Path

from typing import Any

from .preanalyzed_satb import convert_preanalyzed_satb


SCHEMA = "melo.musicxml-to-melo.option3-batch-result.v1"


def run_batch(
    manifest_path: Path,
    output_root: Path,
    *,
    cohort: str,
    calibration_batch: int | None = None,
) -> dict[str, Any]:
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    selected = [row for row in manifest["works"] if row["cohort"] == cohort]
    if calibration_batch is not None:
        selected = [row for row in selected if row.get("calibration_batch") == calibration_batch]
    selected.sort(key=lambda row: row["work_id"])
    if not selected:
        raise ValueError("the requested Option 3 batch is empty")
    label = f"batch-{calibration_batch:02d}" if calibration_batch is not None else cohort
    run_root = output_root / cohort / label
    started = time.time()
    receipts = []
    for row in selected:
        work_root = run_root / row["work_id"]
        output = work_root / f"{row['work_id']}.melo.musicxml"
        report_path = work_root / "conversion-report.json"
        work_started = time.time()
        report = convert_preanalyzed_satb(
            Path(row["score_path"]),
            Path(row["analysis_path"]),
            output,
            report_path,
        )
        receipts.append(
            {
                "work_id": row["work_id"],
                "status": report["status"],
                "refusal": report.get("refusal"),
                "elapsed_seconds": round(time.time() - work_started, 6),
                "report_path": str(report_path.resolve()),
                "output_path": str(output.resolve()) if output.exists() else None,
                "chord_result_counts": report.get("chords", {}).get("result_counts", {}),
                "xsd_passed": report.get("validation", {}).get("xsd", {}).get("passed"),
                "schematron_passed": report.get("validation", {}).get("schematron", {}).get("passed"),
            }
        )
    result = {
        "schema": SCHEMA,
        "manifest_path": str(manifest_path.resolve()),
        "manifest_sha256": manifest["manifest_sha256"],
        "cohort": cohort,
        "calibration_batch": calibration_batch,
        "work_count": len(receipts),
        "status_counts": dict(sorted(Counter(item["status"] for item in receipts).items())),
        "elapsed_seconds": round(time.time() - started, 6),
        "receipts": receipts,
    }
    run_root.mkdir(parents=True, exist_ok=True)
    (run_root / "batch-summary.json").write_text(
        json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--output-root", type=Path, required=True)
    parser.add_argument("--cohort", choices=("calibration", "learning", "confirmation"), required=True)
    parser.add_argument("--calibration-batch", type=int, choices=range(1, 9))
    args = parser.parse_args()
    if args.cohort != "calibration" and args.calibration_batch is not None:
        parser.error("--calibration-batch is only valid for the calibration cohort")
    result = run_batch(
        args.manifest,
        args.output_root,
        cohort=args.cohort,
        calibration_batch=args.calibration_batch,
    )
    print(json.dumps({key: result[key] for key in ("work_count", "status_counts", "elapsed_seconds")}, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
