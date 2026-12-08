# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Validate and package the fixed pre-analyzed SATB release corpus."""

from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path

from typing import Any

from lxml import etree

from .preanalyzed_satb import MELO, _local


EXPECTED_LABELS = [("Soprano", "S"), ("Alto", "A"), ("Tenor", "T"), ("Bass", "B")]
UNRESOLVED_OUTCOMES = {"ambiguous", "insufficient-evidence"}
J = f"{{{MELO}}}"


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def _metadata_and_semantics(path: Path) -> dict[str, Any]:
    root = etree.parse(str(path)).getroot()
    title = next(((item.text or "").strip() for item in root.iter() if _local(item) in {"work-title", "movement-title"} and (item.text or "").strip()), "")
    composer = next(((item.text or "").strip() for item in root.iter() if _local(item) == "creator" and item.get("type") == "composer"), "")
    part_list = next((item for item in root if _local(item) == "part-list"), None)
    labels = []
    if part_list is not None:
        for score_part in (item for item in part_list if _local(item) == "score-part"):
            name = next((item for item in score_part if _local(item) == "part-name"), None)
            abbreviation = next((item for item in score_part if _local(item) == "part-abbreviation"), None)
            labels.append(((name.text or "").strip() if name is not None else "", (abbreviation.text or "").strip() if abbreviation is not None else ""))
    parts = [item for item in root if _local(item) == "part"]
    lyrics_by_part = [sum(1 for item in part.iter() if _local(item) == "lyric" and any(_local(child) == "text" and (child.text or "").strip() for child in item)) for part in parts]
    chord_names = [(item.text or "").strip() for item in root.iter(J + "chord-name")]
    states = list(root.iter(J + "staff-state"))
    ambits = {(item.text or "").strip() for item in root.iter(J + "tonic-ambit")}
    return {
        "title": title,
        "composer": composer,
        "labels": labels,
        "part_count": len(parts),
        "lyrics_by_part": lyrics_by_part,
        "chord_names": chord_names,
        "state_count": len(states),
        "all_states_have_extent": all(state.find(J + "extent") is not None for state in states),
        "tonic_ambits": sorted(ambits),
    }


def _focused_review(review: dict[str, Any]) -> dict[str, Any]:
    flags = []
    for item in review["transitions"]:
        reasons = []
        if item["final_outcome"] in UNRESOLVED_OUTCOMES:
            reasons.append(f"accepted {item['final_outcome']} harmonic reading")
        if item.get("future_focused_review_reason"):
            reasons.append(item["future_focused_review_reason"])
        if item.get("changed_from_earlier_research"):
            reasons.append("final review changed the earlier research classification")
        if item.get("changed_from_frozen"):
            reasons.append("final review differs from the frozen conversion classification")
        if not reasons:
            continue
        location = item["output_location"]
        flags.append(
            {
                "flag_id": f"focused:{item['transition_id']}",
                "work_id": item["work_id"],
                "transition_id": item["transition_id"],
                "measure": location["measure"],
                "displayed_bar": location.get("displayed_bar"),
                "beat": str(location["beat"]),
                "offset_quarter_notes": item["offset_quarter_notes"],
                "reasons": reasons,
                "final_outcome": item["final_outcome"],
                "confidence": item["confidence"],
            }
        )
    return {"schema": "melo.preanalyzed-satb-focused-review.v1", "flag_count": len(flags), "flags": flags}


def package_release(
    result_root: Path,
    production_set_path: Path,
    review_register_path: Path,
    source_manifest_path: Path,
    lyric_manifest_path: Path,
) -> dict[str, Any]:
    production = _json(production_set_path)
    review = _json(review_register_path)
    source_manifest = _json(source_manifest_path)
    lyric_manifest = _json(lyric_manifest_path)
    results = _json(result_root / "PRODUCTION_100_RESULTS.json")
    native = _json(result_root / "native" / "native-batch-summary.json")
    receipt_by_id = {item["work_id"]: item for item in results["receipts"]}
    native_by_id = {item["work_id"]: item for item in native["receipts"]}
    lyric_by_id = {item["work_id"]: item for item in lyric_manifest["works"]}
    review_by_id = {item["work_id"]: item for item in review["works"]}
    transitions_by_work: dict[str, list[dict[str, Any]]] = {}
    for item in review["transitions"]:
        transitions_by_work.setdefault(item["work_id"], []).append(item)
    focused = _focused_review(review)
    focused_by_work = Counter(item["work_id"] for item in focused["flags"])
    works = []
    for row in production["works"]:
        work_id = row["work_id"]
        output = result_root / work_id / f"{work_id}.melo.musicxml"
        report_path = result_root / work_id / "conversion-report.json"
        lyric_receipt_path = result_root / work_id / "lyric-alignment-receipt.json"
        native_receipt_path = result_root / "native" / work_id / "native-receipt.json"
        report = _json(report_path)
        lyric_receipt = _json(lyric_receipt_path)
        conversion_receipt = receipt_by_id[work_id]
        native_receipt = native_by_id[work_id]
        semantics = _metadata_and_semantics(output)
        timeline = report["tonal_timeline"]
        candidate_records = transitions_by_work.get(work_id, [])
        checks = {
            "input_score_hash": _sha256(Path(row["score_path"])) == row["score_sha256"],
            "input_analysis_hash": _sha256(Path(row["analysis_path"])) == row["analysis_sha256"],
            "conversion_accepted": conversion_receipt["accepted"] is True,
            "xsd": report["validation"]["xsd"]["passed"] is True,
            "schematron": report["validation"]["schematron"]["passed"] is True,
            "source_preservation": report["output"]["source_preservation_passed"] is True,
            "title": bool(semantics["title"]),
            "composer": bool(semantics["composer"]),
            "four_parts": semantics["part_count"] == 4,
            "satb_labels": semantics["labels"] == EXPECTED_LABELS,
            "note_linked_lyrics": len(semantics["lyrics_by_part"]) == 4 and sum(semantics["lyrics_by_part"]) > 0,
            "lyric_receipt": lyric_receipt["status"] in {"preserved", "restored", "score_corrected"} and not lyric_receipt.get("refusal"),
            "chord_names": len(semantics["chord_names"]) == report["chords"]["emitted_count"] and all(semantics["chord_names"]),
            "one_tonic_ambit": len(semantics["tonic_ambits"]) == 1,
            "four_extents_per_state": semantics["state_count"] == 4 * len(timeline) and semantics["all_states_have_extent"],
            "transition_records": len(candidate_records) == len(report["mt_adjudication"]["candidates"]),
            "native_open_save_export": native_receipt["status"] == "passed",
            "native_semantics": all(native_receipt["semantic_roundtrip"].values()),
            "native_xsd": native_receipt["validation"]["xsd"]["passed"] is True,
            "native_schematron": native_receipt["validation"]["schematron"]["passed"] is True,
        }
        works.append(
            {
                "work_id": work_id,
                "title": semantics["title"],
                "composer": semantics["composer"],
                "canonical_output": {"path": str(output.resolve()), "sha256": _sha256(output), "media_type": "application/vnd.recordare.musicxml+xml", "canonical": True},
                "source_score": {"path": row["score_path"], "source": row["score_source"], "revision": row["score_revision"], "sha256": row["score_sha256"], "license": row["rights"]["score"]},
                "source_analysis": {"path": row["analysis_path"], "revision": row["analysis_revision"], "sha256": row["analysis_sha256"], "license": row["rights"]["analysis"]},
                "reconstruction": {"production_set": str(production_set_path.resolve()), "decision_packet": str((result_root / "decision-packet.json").resolve()), "decision_record_receipt": str((result_root / "decision-record-receipt.json").resolve()), "lyric_source_manifest": str(lyric_manifest_path.resolve())},
                "receipts": {"conversion": str(report_path.resolve()), "lyrics": str(lyric_receipt_path.resolve()), "native": str(native_receipt_path.resolve())},
                "native_derivatives": {"musescore": native_receipt["native_path"], "roundtrip_musicxml": native_receipt["roundtrip_path"], "pdf": native_receipt["pdf_path"]},
                "part_labels": semantics["labels"],
                "lyrics_by_part": semantics["lyrics_by_part"],
                "transition_ids": [item["transition_id"] for item in candidate_records],
                "focused_review_flag_count": focused_by_work[work_id],
                "review_status": review_by_id[work_id].get("status"),
                "lyric_policy": lyric_by_id[work_id]["policy"],
                "checks": checks,
                "passed": all(checks.values()),
            }
        )
    outcomes = Counter(item["final_outcome"] for item in review["transitions"])
    emitted = sum(bool(item["emitted_marker"]) for item in review["transitions"])
    check_failures = {name: [item["work_id"] for item in works if not item["checks"].get(name, True)] for name in sorted({name for item in works for name in item["checks"]})}
    mei_transitions = [
        {
            "transition_id": item["transition_id"],
            "work_id": item["work_id"],
            "measure": item["output_location"]["measure"],
            "beat": str(item["output_location"]["beat"]),
            "offset_quarter_notes": item["offset_quarter_notes"],
            "prior_state": item["prior_state"],
            "proposed_state": item["proposed_state"],
            "final_outcome": item["final_outcome"],
            "operational_action": item["operational_action"],
            "emitted_marker": item["emitted_marker"],
            "confidence": item["confidence"],
            "reasons": item["reasons"],
            "review_record": f"{review_register_path.resolve()}#transition:{item['transition_id']}",
        }
        for item in review["transitions"]
    ]
    mei = {
        "schema": "melo.preanalyzed-satb-mei-handoff.v1",
        "work_count": len(works),
        "transition_count": len(mei_transitions),
        "works": [{"work_id": item["work_id"], "source_score_sha256": item["source_score"]["sha256"], "source_analysis_sha256": item["source_analysis"]["sha256"], "canonical_output_sha256": item["canonical_output"]["sha256"], "canonical_output_path": item["canonical_output"]["path"]} for item in works],
        "transitions": mei_transitions,
    }
    release = {
        "schema": "melo.preanalyzed-satb-release-manifest.v1",
        "canonical_format": "MeloPresto-MusicXML version 4",
        "work_count": len(works),
        "passed_count": sum(item["passed"] for item in works),
        "transition_count": len(review["transitions"]),
        "transition_outcomes": dict(sorted(outcomes.items())),
        "emitted_state_change_count": emitted,
        "production_set": {"path": str(production_set_path.resolve()), "sha256": _sha256(production_set_path), "set_sha256": production["set_sha256"]},
        "review_register": {"path": str(review_register_path.resolve()), "sha256": _sha256(review_register_path)},
        "source_manifest": {"path": str(source_manifest_path.resolve()), "sha256": _sha256(source_manifest_path), "sources": source_manifest["sources"], "web_sources": source_manifest.get("web_sources", [])},
        "lyric_manifest": {"path": str(lyric_manifest_path.resolve()), "sha256": _sha256(lyric_manifest_path), "manifest_sha256": lyric_manifest["manifest_sha256"], "source_repositories": lyric_manifest["source_repositories"]},
        "decision_records": {"accepted_review_register": str(review_register_path.resolve()), "conversion_decision_packet": str((result_root / "decision-packet.json").resolve()), "conversion_decision_receipt": str((result_root / "decision-record-receipt.json").resolve())},
        "focused_review": {"path": str((result_root / "FOCUSED_REVIEW.json").resolve()), "flag_count": focused["flag_count"]},
        "mei_handoff": {"path": str((result_root / "MEI_HANDOFF.json").resolve()), "work_count": mei["work_count"], "transition_count": mei["transition_count"]},
        "native_batch": {"path": str((result_root / "native" / "native-batch-summary.json").resolve()), "musescore": native["musescore"], "status_counts": native["status_counts"]},
        "check_failures": check_failures,
        "works": works,
        "complete": len(works) == 100 and len(review["transitions"]) == 176 and sum(item["passed"] for item in works) == 100 and dict(outcomes) == {"modulation": 103, "tonicization": 64, "ambiguous": 8, "insufficient-evidence": 1} and emitted == 45,
    }
    (result_root / "FOCUSED_REVIEW.json").write_text(json.dumps(focused, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")
    (result_root / "MEI_HANDOFF.json").write_text(json.dumps(mei, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")
    (result_root / "RELEASE_MANIFEST.json").write_text(json.dumps(release, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")
    validation = {"schema": "melo.preanalyzed-satb-corpus-validation.v1", "work_count": len(works), "passed_count": release["passed_count"], "transition_count": release["transition_count"], "transition_outcomes": release["transition_outcomes"], "emitted_state_change_count": emitted, "check_failures": check_failures, "complete": release["complete"]}
    (result_root / "CORPUS_VALIDATION.json").write_text(json.dumps(validation, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return release


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--result-root", type=Path, required=True)
    parser.add_argument("--production-set", type=Path, required=True)
    parser.add_argument("--review-register", type=Path, required=True)
    parser.add_argument("--source-manifest", type=Path, required=True)
    parser.add_argument("--lyric-manifest", type=Path, required=True)
    args = parser.parse_args()
    release = package_release(args.result_root, args.production_set, args.review_register, args.source_manifest, args.lyric_manifest)
    print(json.dumps({key: release[key] for key in ("work_count", "passed_count", "transition_count", "transition_outcomes", "emitted_state_change_count", "complete")}, sort_keys=True))
    failures = {key: value for key, value in release["check_failures"].items() if value}
    if failures:
        print(json.dumps({"check_failures": failures}, sort_keys=True))
    return 0 if release["complete"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
