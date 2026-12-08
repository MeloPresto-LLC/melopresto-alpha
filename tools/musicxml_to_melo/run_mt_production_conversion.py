# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Convert and validate the first 100 whole works with cached AI decisions."""

from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path

import time

from .decision_contract import build_manifest_packet, load_decision_source, write_packet
from .lyric_manifest import load_manifest, record_for
from .mt_challenger import transition_decisions_for_work
from .preanalyzed_satb import convert_preanalyzed_satb
from .score_correction import apply_corrections


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _verify_frozen_inputs(production: dict) -> None:
    for row in production["works"]:
        for kind in ("score", "analysis"):
            path = Path(row[f"{kind}_path"])
            if _sha256(path) != row[f"{kind}_sha256"]:
                raise ValueError(f"frozen {kind} hash mismatch for {row['work_id']}: {path}")


def _verify_set_digest(production: dict) -> None:
    expected = production.get("set_sha256")
    if expected is None:
        return
    payload = dict(production)
    payload.pop("set_sha256")
    encoded = json.dumps(payload, sort_keys=True, separators=(",", ":")).encode("utf-8")
    if hashlib.sha256(encoded).hexdigest() != expected:
        raise ValueError("production-set digest mismatch")


def run(
    production_set_path: Path,
    decision_source: Path,
    output_root: Path,
    lyric_manifest_path: Path | None = None,
    musicxml_melo_root: Path | None = None,
) -> dict:
    production = json.loads(production_set_path.read_text(encoding="utf-8"))
    _verify_set_digest(production)
    _verify_frozen_inputs(production)
    packet = build_manifest_packet(production_set_path, production)
    if production["candidates"]:
        decisions, decision_contract = load_decision_source(decision_source, packet, production)
    else:
        decisions = []
        decision_contract = {
            "schema": "melo.mt-decision-record-receipt.v1",
            "format": "no-candidates",
            "packet_sha256": packet["packet_sha256"],
            "input_digest": packet["input_digest"],
            "decision_count": 0,
            "validated": True,
        }
    lyric_manifest = load_manifest(lyric_manifest_path) if lyric_manifest_path else None
    if lyric_manifest is not None:
        manifest_ids = [item["work_id"] for item in lyric_manifest["works"]]
        if manifest_ids != [row["work_id"] for row in production["works"]]:
            raise ValueError("lyric manifest work list does not match the frozen production set")
    output_root.mkdir(parents=True, exist_ok=True)
    write_packet(output_root / "decision-packet.json", packet)
    (output_root / "decision-record-receipt.json").write_text(
        json.dumps(decision_contract, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    if lyric_manifest_path is not None:
        (output_root / "lyric-source-manifest.json").write_bytes(lyric_manifest_path.read_bytes())
    started = time.perf_counter()
    receipts = []
    for row in production["works"]:
        work_root = output_root / row["work_id"]
        output = work_root / f"{row['work_id']}.melo.musicxml"
        report_path = work_root / "conversion-report.json"
        work_decisions = transition_decisions_for_work(decisions, row["work_id"])
        work_started = time.perf_counter()
        lyric_record = record_for(lyric_manifest, row["work_id"]) if lyric_manifest is not None else None
        source_path = Path(row["score_path"])
        source_correction = None
        if lyric_record is not None and lyric_record.get("score_correction"):
            # v4-only, source-witnessed repair of the declared measures; the frozen v3 inputs are never modified.
            corrected = work_root / "corrected-source.musicxml"
            work_root.mkdir(parents=True, exist_ok=True)
            source_correction = apply_corrections(source_path, lyric_record["score_correction"]["corrections"], corrected)
            source_correction["work_id"] = row["work_id"]
            source_correction["sources"] = lyric_record["score_correction"].get("sources")
            source_correction["reason"] = lyric_record["score_correction"].get("reason")
            (work_root / "score-correction-receipt.json").write_text(json.dumps(source_correction, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")
            source_path = corrected
        report = convert_preanalyzed_satb(
            source_path,
            Path(row["analysis_path"]),
            output,
            report_path,
            adjudication_decisions=work_decisions,
            adjudication_mode="adjudicated",
            lyric_source=lyric_record,
            lyric_receipt_path=work_root / "lyric-alignment-receipt.json" if lyric_manifest is not None else None,
            source_correction=source_correction,
            musicxml_melo_root=musicxml_melo_root,
            identity_metadata={"title": row.get("title", ""), "composer": row.get("composer", "")},
        )
        validation = report.get("validation", {})
        chord_counts = report.get("chords", {}).get("result_counts", {})
        named_chords = int(chord_counts.get("Named", 0))
        total_chords = sum(int(value) for value in chord_counts.values())
        chord_coverage = named_chords / total_chords if total_chords else 0.0
        accepted = (
            report.get("status") == "converted"
            and validation.get("xsd", {}).get("passed") is True
            and validation.get("schematron", {}).get("passed") is True
            and report.get("output", {}).get("source_preservation_passed") is True
            and len(report.get("mt_adjudication", {}).get("candidates", ())) == len(work_decisions)
            and report.get("chords", {}).get("emitted_count", 0) > 0
            and int(chord_counts.get("Unparseable", 0)) == 0
            and chord_coverage >= 0.6
            and [
                (item["role"], item["part_name"], item["part_abbreviation"])
                for item in report.get("part_labels", [])
            ]
            == [("soprano", "Soprano", "S"), ("alto", "Alto", "A"), ("tenor", "Tenor", "T"), ("bass", "Bass", "B")]
        )
        receipts.append(
            {
                "work_id": row["work_id"],
                "status": report.get("status"),
                "accepted": accepted,
                "refusal": report.get("refusal"),
                "decision_count": len(work_decisions),
                "emitted_state_change_count": sum(item["emitted_state_change"] for item in report.get("mt_adjudication", {}).get("candidates", ())),
                "chord_result_counts": report.get("chords", {}).get("result_counts", {}),
                "named_chord_coverage": chord_coverage,
                "output_path": str(output.resolve()) if output.exists() else None,
                "report_path": str(report_path.resolve()),
                "lyrics": report.get("lyrics"),
                "part_labels": report.get("part_labels"),
                "score_correction": None if source_correction is None else {"receipt_path": str((work_root / "score-correction-receipt.json").resolve()), "measures": [item["measure"] for item in source_correction["corrections"]]},
                "elapsed_seconds": round(time.perf_counter() - work_started, 6),
            }
        )
    result = {
        "schema": "melo.mt-production-100-results.v2",
        "production_set_sha256": production.get("set_sha256"),
        "work_count": len(receipts),
        "accepted_count": sum(item["accepted"] for item in receipts),
        "status_counts": dict(sorted(Counter(item["status"] for item in receipts).items())),
        "decision_count": len(decisions),
        "decision_contract": decision_contract,
        "emitted_state_change_count": sum(item["emitted_state_change_count"] for item in receipts),
        "lyric_manifest_sha256": None if lyric_manifest is None else lyric_manifest.get("manifest_sha256"),
        "lyric_status_counts": dict(sorted(Counter((item.get("lyrics") or {}).get("status", "not-run") for item in receipts).items())),
        "elapsed_seconds": round(time.perf_counter() - started, 6),
        "receipts": receipts,
    }
    result["complete"] = result["accepted_count"] == result["work_count"]
    (output_root / "PRODUCTION_100_RESULTS.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps({key: result[key] for key in ("work_count", "accepted_count", "decision_count", "emitted_state_change_count", "elapsed_seconds")}, sort_keys=True))
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("production_set", type=Path)
    parser.add_argument("decision_root", type=Path)
    parser.add_argument("output_root", type=Path)
    parser.add_argument("--lyric-manifest", type=Path, default=None)
    parser.add_argument("--musicxml-melo-root", dest="musicxml_melo_root", type=Path)
    args = parser.parse_args()
    result = run(
        args.production_set,
        args.decision_root,
        args.output_root,
        args.lyric_manifest,
        args.musicxml_melo_root,
    )
    return 0 if result["complete"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
