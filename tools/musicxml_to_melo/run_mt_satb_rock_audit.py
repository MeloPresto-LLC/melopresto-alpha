# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Build the independent score-surface SATB M/T audit."""

from __future__ import annotations

import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path

from typing import Any

from .mt_challenger import load_batches, validate_decisions
from .mt_satb_rock_audit import (
    build_blind_case,
    compare_decisions,
    extract_score_evidence,
    load_aligned_transition_context,
    replay_state_timeline,
    score_surface_outcome,
)
from .run_mt_production_conversion import _verify_frozen_inputs, _verify_set_digest


SEED = "JiMS-SATB-Rock-Audit-2026-08-25-v2"


def _json(path: Path, value: Any) -> None:
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")


def _sha256(path: Path) -> str:
    digest = sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _seed(candidate_id: str) -> bytes:
    return sha256(f"{SEED}:{candidate_id}".encode("utf-8")).digest()


def _operational_ai(decision: dict[str, Any]) -> str:
    return "modulation" if decision["outcome"] == "modulation" else "tonicization"


def _comparison_key(ai: str, challenger: str) -> str:
    return f"ai_{ai}__score_surface_{challenger}"


def run(
    production_set_path: Path,
    decision_root: Path,
    output_root: Path,
    *,
    control_count: int = 24,
    duplicate_count: int = 8,
) -> dict[str, Any]:
    production = json.loads(production_set_path.read_text(encoding="utf-8"))
    _verify_set_digest(production)
    _verify_frozen_inputs(production)
    decisions = validate_decisions(production, load_batches(decision_root))
    candidates = sorted(production["candidates"], key=lambda item: item["candidate_id"])
    decisions_by_id = {item["candidate_id"]: item for item in decisions}
    candidates_by_work: dict[str, list[dict[str, Any]]] = {}
    for candidate in candidates:
        candidates_by_work.setdefault(candidate["work_id"], []).append(candidate)

    evidence_by_id: dict[str, dict[str, Any]] = {}
    normalized_candidates_by_id: dict[str, dict[str, Any]] = {}
    alignment_by_work: dict[str, dict[str, Any]] = {}
    for work in production["works"]:
        work_candidates = sorted(
            candidates_by_work.get(work["work_id"], ()), key=lambda item: item["candidate_id"]
        )
        if not work_candidates:
            continue
        score, transitions, alignment = load_aligned_transition_context(
            Path(work["score_path"]), Path(work["analysis_path"])
        )
        if len(transitions) != len(work_candidates):
            raise ValueError(
                f"aligned transition count mismatch for {work['work_id']}: "
                f"{len(transitions)} != {len(work_candidates)}"
            )
        alignment_by_work[work["work_id"]] = alignment
        for candidate, transition in zip(work_candidates, transitions):
            normalized_candidate = {
                **candidate,
                "prior_state": transition["prior_state"],
                "candidate_state": transition["candidate_state"],
            }
            normalized_candidates_by_id[candidate["candidate_id"]] = normalized_candidate
            evidence = extract_score_evidence(
                score,
                boundary=transition["offset"],
                region_duration=transition["region_duration"],
            )
            evidence["aligned_score_offset_quarter_notes"] = (
                f"{transition['offset'].numerator}/{transition['offset'].denominator}"
            )
            evidence_by_id[candidate["candidate_id"]] = evidence

    rows = []
    counts: Counter[str] = Counter()
    methods = {
        "literal_source": {},
        "annotation_proxy": {},
        "score_surface": {},
        "prior_ai": {},
    }
    for candidate in candidates:
        candidate_id = candidate["candidate_id"]
        ai = _operational_ai(decisions_by_id[candidate_id])
        annotation = "modulation" if candidate["boundary_on_tonic"] else "tonicization"
        normalized_candidate = normalized_candidates_by_id[candidate_id]
        score_surface = score_surface_outcome(normalized_candidate, evidence_by_id[candidate_id])
        challenger = score_surface["outcome"]
        counts[_comparison_key(ai, challenger)] += 1
        methods["literal_source"][candidate_id] = "modulation"
        methods["annotation_proxy"][candidate_id] = annotation
        methods["score_surface"][candidate_id] = challenger
        methods["prior_ai"][candidate_id] = ai
        rows.append(
            {
                "candidate_id": candidate_id,
                "work_id": candidate["work_id"],
                "mid_measure": candidate["mid_measure"],
                "raw_prior_state": candidate["prior_state"],
                "raw_candidate_state": candidate["candidate_state"],
                "prior_state": normalized_candidate["prior_state"],
                "candidate_state": normalized_candidate["candidate_state"],
                "raw_analysis_offset_quarter_notes": candidate["offset_quarter_notes"],
                "aligned_score_offset_quarter_notes": evidence_by_id[candidate_id][
                    "aligned_score_offset_quarter_notes"
                ],
                "prior_ai_outcome": ai,
                "prior_ai_research_outcome": decisions_by_id[candidate_id]["outcome"],
                "annotation_proxy_outcome": annotation,
                "score_surface": score_surface,
                "ai_score_surface_agreement": ai == challenger,
            }
        )

    disagreements = [item for item in rows if not item["ai_score_surface_agreement"]]
    agreements = [item for item in rows if item["ai_score_surface_agreement"]]
    controls = sorted(agreements, key=lambda item: _seed(item["candidate_id"]))[:control_count]
    selected = [
        *[(item, "ai-score-surface-disagreement", None) for item in disagreements],
        *[(item, "agreement-control", None) for item in controls],
    ]
    duplicate_source = sorted(selected, key=lambda item: _seed(item[0]["candidate_id"] + ":duplicate"))[
        : min(duplicate_count, len(selected))
    ]
    selected.extend(
        (item, "reviewer-consistency-duplicate", item["candidate_id"])
        for item, _, _ in duplicate_source
    )
    selected.sort(
        key=lambda item: _seed(
            item[0]["candidate_id"] + ":" + item[1] + ":" + str(item[2])
        )
    )

    review_cases = []
    audit_key = []
    for number, (row, stratum, duplicate_of) in enumerate(selected, start=1):
        candidate = normalized_candidates_by_id[row["candidate_id"]]
        review = build_blind_case(candidate, evidence_by_id[row["candidate_id"]], case_number=number)
        review_cases.append(review)
        audit_key.append(
            {
                "case_id": review["case_id"],
                "candidate_id": row["candidate_id"],
                "selection_stratum": stratum,
                "duplicate_of_candidate_id": duplicate_of,
                "prior_ai_outcome": row["prior_ai_outcome"],
                "annotation_proxy_outcome": row["annotation_proxy_outcome"],
                "score_surface_outcome": row["score_surface"]["outcome"],
                "score_surface_decision_status": row["score_surface"]["decision_status"],
            }
        )

    replays = {name: replay_state_timeline(candidates, outcomes) for name, outcomes in methods.items()}
    annotation_diagnostic = compare_decisions(candidates, decisions)
    summary = {
        "schema": "melo.mt-satb-rock-audit.v2",
        "seed": SEED,
        "production_set_embedded_sha256": production.get("set_sha256"),
        "production_set_file_sha256": _sha256(production_set_path),
        "decision_batch_sha256": {
            path.name: _sha256(path) for path in sorted(decision_root.glob("batch-*.json"))
        },
        "work_count": len(production["works"]),
        "candidate_count": len(candidates),
        "score_evidence_count": len(evidence_by_id),
        "score_surface_status_counts": dict(
            sorted(Counter(item["score_surface"]["decision_status"] for item in rows).items())
        ),
        "comparison_counts": dict(sorted(counts.items())),
        "ai_score_surface_agreement_count": len(agreements),
        "ai_score_surface_disagreement_count": len(disagreements),
        "disagreement_mid_measure_count": sum(item["mid_measure"] for item in disagreements),
        "review_case_count": len(review_cases),
        "review_disagreement_count": len(disagreements),
        "review_control_count": len(controls),
        "review_duplicate_count": len(duplicate_source),
        "method_replays": {
            name: {
                "candidate_count": result["candidate_count"],
                "emitted_state_change_count": result["emitted_state_change_count"],
            }
            for name, result in replays.items()
        },
        "annotation_proxy_diagnostic": annotation_diagnostic,
        "interpretation_limit": (
            "The score-surface challenger is independent of RomanText figures but is not a gold standard. "
            "The disagreement set is enriched for difficult cases; controls measure review drift."
        ),
    }

    output_root.mkdir(parents=True, exist_ok=True)
    _json(output_root / "METHOD_COMPARISON.json", {"summary": summary, "candidates": rows, "replays": replays})
    _json(
        output_root / "BLIND_REVIEW_PACKET.json",
        {
            "schema": "melo.mt-satb-blind-review.v2",
            "seed": SEED,
            "forbidden_evidence": [
                "source Roman figures",
                "prior AI outcomes",
                "annotation-proxy outcomes",
                "score-surface root estimates and outcomes",
                "work, composer, title, and source paths",
            ],
            "default_rule": "A justified ambiguous or insufficient-evidence result is operationally tonicization.",
            "case_count": len(review_cases),
            "cases": review_cases,
        },
    )
    _json(
        output_root / "AUDIT_KEY.json",
        {
            "schema": "melo.mt-satb-audit-key.v2",
            "warning": "Keep separate from answer-hidden review.",
            "cases": audit_key,
            "alignment_by_work": alignment_by_work,
        },
    )
    _json(output_root / "AUDIT_SUMMARY.json", summary)
    print(
        json.dumps(
            {
                key: summary[key]
                for key in (
                    "candidate_count",
                    "ai_score_surface_agreement_count",
                    "ai_score_surface_disagreement_count",
                    "review_case_count",
                )
            },
            sort_keys=True,
        )
    )
    return summary


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("production_set", type=Path)
    parser.add_argument("decision_root", type=Path)
    parser.add_argument("output_root", type=Path)
    parser.add_argument("--control-count", type=int, default=24)
    parser.add_argument("--duplicate-count", type=int, default=8)
    args = parser.parse_args()
    run(
        args.production_set,
        args.decision_root,
        args.output_root,
        control_count=args.control_count,
        duplicate_count=args.duplicate_count,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
