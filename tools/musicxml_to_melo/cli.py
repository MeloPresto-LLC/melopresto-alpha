# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

"""Supported command line for stock and pre-analyzed SATB conversion."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys
from typing import Any

from .analysis import convert_document
from .decision_contract import build_manifest_packet, build_single_packet, load_decision_source, write_packet
from .lyric_manifest import load_manifest, record_for
from .mt_challenger import transition_decisions_for_work
from .native_batch import run_native_batch
from .preanalyzed_satb import convert_preanalyzed_satb
from .run_mt_production_conversion import run as run_manifest
from .score_correction import apply_corrections


def _stock(args: argparse.Namespace) -> int:
    result = convert_document(args.source, args.output, args.analysis)
    print(json.dumps({"schema": "melo.musicxml-to-melo.command-receipt.v1", **result}, sort_keys=True))
    return 0 if result["status"] == "converted" else 3


def _single_challenge(packet: dict[str, Any]) -> dict[str, Any]:
    return {"candidates": [{"candidate_id": item["candidate_id"]} for item in packet["candidates"]]}


def _single(args: argparse.Namespace, packet: dict[str, Any]) -> tuple[dict[str, Any], Path]:
    if args.analysis is None or not args.work_id:
        raise ValueError("single-work SATB conversion requires --analysis and --work-id")
    if packet["candidate_count"] and args.decisions is None:
        raise ValueError("single-work analysis has tonal candidates; pass a versioned --decisions response")
    if packet["candidate_count"]:
        decisions, decision_contract = load_decision_source(args.decisions, packet, _single_challenge(packet))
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
    lyric_record = None
    if args.lyric_manifest is not None:
        lyric_record = record_for(load_manifest(args.lyric_manifest), args.work_id)
    work_root = args.output / args.work_id
    source_path = args.score
    source_correction = None
    if lyric_record is not None and lyric_record.get("score_correction"):
        corrected = work_root / "corrected-source.musicxml"
        work_root.mkdir(parents=True, exist_ok=True)
        source_correction = apply_corrections(source_path, lyric_record["score_correction"]["corrections"], corrected)
        source_correction["work_id"] = args.work_id
        source_correction["sources"] = lyric_record["score_correction"].get("sources")
        source_correction["reason"] = lyric_record["score_correction"].get("reason")
        source_path = corrected
    output = work_root / f"{args.work_id}.melo.musicxml"
    report_path = work_root / "conversion-report.json"
    report = convert_preanalyzed_satb(
        source_path,
        args.analysis,
        output,
        report_path,
        adjudication_decisions=transition_decisions_for_work(decisions, args.work_id),
        adjudication_mode="adjudicated",
        lyric_source=lyric_record,
        lyric_receipt_path=work_root / "lyric-alignment-receipt.json" if lyric_record else None,
        source_correction=source_correction,
        musicxml_melo_root=args.musicxml_melo_root,
    )
    labels = [(item["role"], item["part_name"], item["part_abbreviation"]) for item in report.get("part_labels", [])]
    accepted = (
        report.get("status") == "converted"
        and report.get("validation", {}).get("xsd", {}).get("passed") is True
        and report.get("validation", {}).get("schematron", {}).get("passed") is True
        and labels == [("soprano", "Soprano", "S"), ("alto", "Alto", "A"), ("tenor", "Tenor", "T"), ("bass", "Bass", "B")]
    )
    result = {
        "schema": "melo.preanalyzed-satb-command-result.v1",
        "work_count": 1,
        "accepted_count": int(accepted),
        "complete": accepted,
        "decision_count": len(decisions),
        "decision_contract": decision_contract,
        "receipts": [
            {
                "work_id": args.work_id,
                "status": report.get("status"),
                "accepted": accepted,
                "refusal": report.get("refusal"),
                "output_path": str(output.resolve()) if output.exists() else None,
                "report_path": str(report_path.resolve()),
                "lyrics": report.get("lyrics"),
            }
        ],
    }
    result_path = args.output / "SATB_RESULTS.json"
    args.output.mkdir(parents=True, exist_ok=True)
    result_path.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return result, result_path


def _satb(args: argparse.Namespace) -> int:
    if args.manifest is not None:
        packet = build_manifest_packet(args.manifest)
    else:
        if args.score is None or args.analysis is None or not args.work_id:
            raise ValueError("SATB conversion requires --manifest or the --score/--analysis/--work-id set")
        packet = build_single_packet(args.score, args.analysis, args.work_id)
    if args.emit_decision_packet is not None:
        write_packet(args.emit_decision_packet, packet)
        print(json.dumps({"schema": "melo.musicxml-to-melo.command-receipt.v1", "status": "decision-packet-emitted", "path": str(args.emit_decision_packet.resolve()), "packet_sha256": packet["packet_sha256"], "candidate_count": packet["candidate_count"]}, sort_keys=True))
        return 0
    if args.output is None:
        raise ValueError("SATB conversion requires --output")
    if packet["candidate_count"] and args.decisions is None:
        raise ValueError("SATB conversion has tonal candidates; pass --decisions")
    if args.manifest is not None:
        result = run_manifest(args.manifest, args.decisions, args.output, args.lyric_manifest, args.musicxml_melo_root)
        result_path = args.output / "PRODUCTION_100_RESULTS.json"
    else:
        result, result_path = _single(args, packet)
    native = None
    if args.musescore is not None and result.get("complete"):
        native = run_native_batch(result_path, args.output / "native", args.musescore)
    command_receipt = {
        "schema": "melo.musicxml-to-melo.command-receipt.v1",
        "status": "converted" if result.get("complete") else "refused",
        "mode": "manifest" if args.manifest is not None else "single-work",
        "work_count": result.get("work_count"),
        "accepted_count": result.get("accepted_count"),
        "decision_count": result.get("decision_count"),
        "decision_contract": result.get("decision_contract"),
        "native": None if native is None else {"passed_count": native.get("status_counts", {}).get("passed", 0), "work_count": native.get("work_count")},
        "result_path": str(result_path.resolve()),
    }
    receipt_path = args.output / "command-receipt.json"
    receipt_path.write_text(json.dumps(command_receipt, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps(command_receipt, sort_keys=True))
    native_complete = native is None or native.get("status_counts", {}).get("passed", 0) == native.get("work_count")
    return 0 if result.get("complete") and native_complete else 3


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    stock = commands.add_parser("stock", help="run the bounded one-part stock converter")
    stock.add_argument("source", type=Path)
    stock.add_argument("--output", type=Path, required=True)
    stock.add_argument("--analysis", type=Path, required=True)
    stock.set_defaults(handler=_stock)
    satb = commands.add_parser("satb", help="convert pre-analyzed Soprano, Alto, Tenor, and Bass scores")
    source = satb.add_mutually_exclusive_group(required=True)
    source.add_argument("--manifest", type=Path)
    source.add_argument("--score", type=Path)
    satb.add_argument("--analysis", type=Path)
    satb.add_argument("--work-id")
    satb.add_argument("--decisions", type=Path)
    satb.add_argument("--lyric-manifest", type=Path)
    satb.add_argument("--output", type=Path)
    satb.add_argument("--musicxml-melo-root", dest="musicxml_melo_root", type=Path)
    satb.add_argument("--musescore", type=Path)
    satb.add_argument("--emit-decision-packet", type=Path)
    satb.set_defaults(handler=_satb)
    return parser


def main() -> int:
    try:
        args = _parser().parse_args()
        return int(args.handler(args))
    except Exception as error:
        print(json.dumps({"schema": "melo.musicxml-to-melo.command-receipt.v1", "status": "refused", "error": f"{type(error).__name__}: {error}"}, sort_keys=True), file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
