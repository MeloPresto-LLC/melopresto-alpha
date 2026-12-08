# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

"""Versioned file contract for frontier-AI modulation decisions."""

from __future__ import annotations

from fractions import Fraction
import hashlib
import json
from pathlib import Path
from typing import Any

from .mt_challenger import load_batches, validate_decisions


PACKET_SCHEMA = "melo.mt-decision-packet.v1"
RESPONSE_SCHEMA = "melo.mt-decision-response.v1"
RECEIPT_SCHEMA = "melo.mt-decision-record-receipt.v1"
OUTCOMES = frozenset({"modulation", "tonicization", "ambiguous", "insufficient-evidence"})


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _digest(document: dict[str, Any], excluded: str) -> str:
    payload = {key: value for key, value in document.items() if key != excluded}
    encoded = json.dumps(payload, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def packet_digest(packet: dict[str, Any]) -> str:
    return _digest(packet, "packet_sha256")


def _timing(candidate: dict[str, Any]) -> dict[str, Any]:
    return {
        "measure_number": candidate["measure_number"],
        "beat": str(candidate["beat"]),
        "offset_quarter_notes": str(candidate["offset_quarter_notes"]),
        "mid_measure": bool(candidate["mid_measure"]),
    }


def _packet_candidate(candidate: dict[str, Any]) -> dict[str, Any]:
    ignored = {"analysis_path", "score_path", "measure_number", "beat", "offset_quarter_notes", "mid_measure"}
    return {
        "candidate_id": candidate["candidate_id"],
        "work_id": candidate["work_id"],
        "timing": _timing(candidate),
        "context": {key: value for key, value in candidate.items() if key not in ignored and key not in {"candidate_id", "work_id"}},
    }


def build_manifest_packet(manifest_path: Path, production: dict[str, Any] | None = None) -> dict[str, Any]:
    production = production or json.loads(manifest_path.read_text(encoding="utf-8"))
    inputs = [
        {
            "work_id": work["work_id"],
            "score_sha256": work["score_sha256"],
            "analysis_sha256": work["analysis_sha256"],
        }
        for work in production["works"]
    ]
    packet: dict[str, Any] = {
        "schema": PACKET_SCHEMA,
        "input_kind": "manifest",
        "input_digest": sha256_of(manifest_path),
        "input_set_sha256": production.get("set_sha256"),
        "inputs": inputs,
        "candidate_count": len(production["candidates"]),
        "candidates": [_packet_candidate(candidate) for candidate in production["candidates"]],
        "instructions": {
            "outcomes": sorted(OUTCOMES),
            "default": "ambiguous and insufficient-evidence are applied as tonicization with no tonal-state change",
            "reason": "Give a substantive musical reason for the selected outcome; an inapplicable alternative need not be manufactured.",
        },
    }
    packet["packet_sha256"] = packet_digest(packet)
    return packet


def build_single_packet(score: Path, analysis: Path, work_id: str) -> dict[str, Any]:
    from music21 import converter, roman

    parsed = converter.parse(analysis, format="romanText")
    numerals = list(parsed.recurse().getElementsByClass(roman.RomanNumeral))
    candidates = []
    previous_state: tuple[str, str] | None = None
    ordinal = 0
    for numeral in numerals:
        state = (numeral.key.tonic.name, numeral.key.mode)
        if previous_state is None:
            previous_state = state
            continue
        if state == previous_state:
            continue
        ordinal += 1
        measure = numeral.getContextByClass("Measure")
        beat = Fraction(str(numeral.beat)).limit_denominator(10080)
        offset = Fraction(str(numeral.getOffsetInHierarchy(parsed))).limit_denominator(10080)
        candidate = {
            "candidate_id": f"{work_id}:transition:{ordinal:03d}",
            "work_id": work_id,
            "measure_number": int(measure.number),
            "beat": str(beat),
            "offset_quarter_notes": str(offset),
            "mid_measure": beat != 1,
            "prior_state": f"{previous_state[0]} {previous_state[1]}",
            "candidate_state": f"{state[0]} {state[1]}",
            "boundary_figure": numeral.figure,
        }
        candidates.append(candidate)
        previous_state = state
    input_binding = {
        "work_id": work_id,
        "score_sha256": sha256_of(score),
        "analysis_sha256": sha256_of(analysis),
    }
    input_digest = hashlib.sha256(
        json.dumps(input_binding, sort_keys=True, separators=(",", ":")).encode("utf-8")
    ).hexdigest()
    packet: dict[str, Any] = {
        "schema": PACKET_SCHEMA,
        "input_kind": "single-work",
        "input_digest": input_digest,
        "inputs": [input_binding],
        "candidate_count": len(candidates),
        "candidates": [_packet_candidate(candidate) for candidate in candidates],
        "instructions": {
            "outcomes": sorted(OUTCOMES),
            "default": "ambiguous and insufficient-evidence are applied as tonicization with no tonal-state change",
            "reason": "Give a substantive musical reason for the selected outcome; an inapplicable alternative need not be manufactured.",
        },
    }
    packet["packet_sha256"] = packet_digest(packet)
    return packet


def write_packet(path: Path, packet: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(packet, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")


def response_from_review(packet: dict[str, Any], review: dict[str, Any], source_path: Path) -> dict[str, Any]:
    """Translate the accepted transition register into the versioned response contract."""
    records = {item["transition_id"]: item for item in review["transitions"]}
    decisions = []
    for candidate in packet["candidates"]:
        candidate_id = candidate["candidate_id"]
        if candidate_id not in records:
            raise ValueError(f"accepted review register lacks {candidate_id}")
        record = records[candidate_id]
        reason = " ".join(record.get("musical_review", {}).get("notes") or record.get("reasons") or [])
        outcome = record["final_outcome"]
        unresolved = outcome in {"ambiguous", "insufficient-evidence"}
        decisions.append(
            {
                "candidate_id": candidate_id,
                "timing": candidate["timing"],
                "outcome": outcome,
                "reason": reason,
                "confidence": record["confidence"],
                "reason_codes": record.get("reasons") or [outcome],
                "modulation_reading": [reason] if outcome == "modulation" or unresolved else [],
                "tonicization_reading": [reason] if outcome == "tonicization" or unresolved else [],
                "operational_state_change": outcome == "modulation",
            }
        )
    return {
        "schema": RESPONSE_SCHEMA,
        "packet_sha256": packet["packet_sha256"],
        "input_digest": packet["input_digest"],
        "source_review_register": {"path": str(source_path.resolve()), "sha256": sha256_of(source_path)},
        "decisions": decisions,
    }


def _reading(value: Any, field: str, required: bool) -> list[str]:
    if value is None and not required:
        return []
    if not isinstance(value, list) or (required and not value) or any(not isinstance(item, str) or not item.strip() for item in value):
        qualifier = "nonempty " if required else ""
        raise ValueError(f"{field} must be a {qualifier}string array")
    return value


def validate_response(packet: dict[str, Any], response: dict[str, Any]) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    if response.get("schema") != RESPONSE_SCHEMA:
        raise ValueError(f"unexpected decision response schema {response.get('schema')!r}")
    if packet_digest(packet) != packet.get("packet_sha256"):
        raise ValueError("decision packet digest mismatch")
    if response.get("packet_sha256") != packet["packet_sha256"]:
        raise ValueError("stale decision response packet hash")
    if response.get("input_digest") != packet["input_digest"]:
        raise ValueError("stale decision response input hash")
    items = response.get("decisions")
    if not isinstance(items, list):
        raise ValueError("decision response lacks a decisions array")
    ids = [item.get("candidate_id") for item in items if isinstance(item, dict)]
    if len(items) != len(ids):
        raise ValueError("decision response contains a non-object decision")
    if len(ids) != len(set(ids)):
        raise ValueError("decision response contains duplicate candidates")
    expected = {item["candidate_id"]: item for item in packet["candidates"]}
    if set(ids) != set(expected):
        missing = sorted(set(expected) - set(ids))
        extra = sorted(set(ids) - set(expected))
        raise ValueError(f"decision response coverage mismatch; missing={missing}, extra={extra}")
    normalized = []
    for item in items:
        candidate_id = item["candidate_id"]
        if item.get("timing") != expected[candidate_id]["timing"]:
            raise ValueError(f"invalid or stale timing for {candidate_id}")
        outcome = item.get("outcome")
        if outcome not in OUTCOMES:
            raise ValueError(f"invalid decision outcome for {candidate_id}: {outcome!r}")
        reason = item.get("reason")
        if not isinstance(reason, str) or len(reason.strip()) < 12 or len(reason.split()) < 2:
            raise ValueError(f"decision reason is not substantive for {candidate_id}")
        expected_state_change = outcome == "modulation"
        if item.get("operational_state_change") is not expected_state_change:
            raise ValueError(f"unsupported operational state change for {candidate_id}")
        confidence = item.get("confidence")
        if not isinstance(confidence, (int, float)) or isinstance(confidence, bool) or not 0 <= confidence <= 1:
            raise ValueError(f"invalid confidence for {candidate_id}")
        unresolved = outcome in {"ambiguous", "insufficient-evidence"}
        modulation = _reading(item.get("modulation_reading"), "modulation_reading", outcome == "modulation" or unresolved)
        tonicization = _reading(item.get("tonicization_reading"), "tonicization_reading", outcome == "tonicization" or unresolved)
        reason_codes = item.get("reason_codes", [])
        if not isinstance(reason_codes, list) or any(not isinstance(code, str) or not code.strip() for code in reason_codes):
            raise ValueError(f"invalid reason codes for {candidate_id}")
        if unresolved and not reason_codes:
            raise ValueError(f"unresolved decision lacks reason codes for {candidate_id}")
        normalized.append(
            {
                "candidate_id": candidate_id,
                "modulation_reading": modulation,
                "tonicization_reading": tonicization,
                "critic_evidence": [reason.strip()],
                "outcome": outcome,
                "confidence": float(confidence),
                "reason_codes": reason_codes,
                "operational_state_change": expected_state_change,
            }
        )
    challenge = {"candidates": [{"candidate_id": item["candidate_id"]} for item in packet["candidates"]]}
    decisions = validate_decisions(challenge, [{"decisions": normalized}])
    receipt = {
        "schema": RECEIPT_SCHEMA,
        "format": RESPONSE_SCHEMA,
        "packet_sha256": packet["packet_sha256"],
        "input_digest": packet["input_digest"],
        "decision_count": len(decisions),
        "validated": True,
    }
    return decisions, receipt


def load_decision_source(source: Path, packet: dict[str, Any], challenge: dict[str, Any]) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    if source.is_file():
        return validate_response(packet, json.loads(source.read_text(encoding="utf-8")))
    versioned = source / "decision-response.json"
    if versioned.is_file():
        return validate_response(packet, json.loads(versioned.read_text(encoding="utf-8")))
    batches = load_batches(source)
    decisions = validate_decisions(challenge, batches)
    receipt = {
        "schema": RECEIPT_SCHEMA,
        "format": "melo.mt-production-v2-ai-batches.v1",
        "packet_sha256": packet["packet_sha256"],
        "input_digest": packet["input_digest"],
        "decision_count": len(decisions),
        "source_files": [
            {"path": str(path.resolve()), "sha256": sha256_of(path)}
            for path in sorted(source.glob("batch-*.json"))
        ],
        "validated": True,
        "validation_scope": "historical fixed-corpus coverage, outcome, evidence, confidence, reason-code, and operational-mapping contract",
    }
    return decisions, receipt
