# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Audit whether every actual chord in each work receives a MeloPresto name."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path
import re
from typing import Any, Iterable, Mapping

from tools.tims_to_melo.canonical_records import _write_json
from tools.tims_to_melo.dcml import interpret_harmony_row


def is_non_chord_annotation(record: Mapping[str, Any]) -> bool:
    """Identify source rows that mark form or no harmony rather than a chord."""
    label = str(record.get("source_function_label") or "")
    content = label.replace("{", "").replace("}", "").strip()
    marker_only = (
        not content
        or content == "@none"
        or content == "\\\\"
        or content.startswith("|")
    )
    return marker_only and record.get("normalizer_result") not in {"Named", "DocumentedUnknown"}


def classify_failure(record: Mapping[str, Any]) -> str:
    """Assign one evidence-bounded cause to an unnamed chord record."""
    result = record.get("normalizer_result")
    dimension = record.get("ambiguity_dimension")
    if result == "DocumentedUnknown":
        raise ValueError("a note-list name is not a naming failure")
    if result == "InsufficientInterpretation" and dimension == "shape_root":
        return "adapter_function_mapping_missing"
    if result == "InsufficientInterpretation" and dimension == "chord_membership":
        return "source_chord_structure_unavailable"
    if result == "Unparseable" and any(
        alternative.get("status") == "source_inconsistent"
        for alternative in record.get("alternatives", [])
    ):
        return "root_omission_policy_required"
    if result == "Unparseable" and dimension == "note_field":
        decision = record.get("tonal_event_decision_status")
        if decision in {"unresolved", "nature_supported_boundaries_unresolved"}:
            return "tonal_event_unresolved"
        if decision in {"source_established", "resolved"}:
            if record.get("tonal_context_nature") == "tonicization_supported_by_return":
                return "tonal_event_evidence_reaudit_required"
            return "adapter_tonal_event_construction_missing"
        return "scale_or_unnotated_tonal_event_review"
    detail = str(record.get("normalizer_detail") or "")
    if detail.startswith("no-legal-name"):
        return "potential_melo_no_legal_name"
    if detail.startswith("stated-shape-root-mismatch"):
        return "published_function_shape_mismatch"
    return "potential_melo_grammar_gap"


def field_analysis_failure_overrides(
    analysis: Mapping[str, Any]
) -> dict[str, str]:
    """Map the score-grounded field audit back onto canonical token failures."""
    overrides: dict[str, str] = {}
    for detail in analysis.get("details", []):
        token_id = str(detail["token_id"])
        spelling = detail.get("score_spelling_status")
        if spelling in {
            "score_confirmed_remote",
            "score_confirmed_remote_and_enharmonic",
        }:
            audit = detail.get("tonal_event_reaudit") or {}
            overrides[token_id] = (
                "deferred_note_field_boundary"
                if audit.get("status") == "return_confirmed_tonicization"
                else "tonal_event_boundary_review"
            )
        elif spelling == "score_confirmed_near_enharmonic":
            overrides[token_id] = "published_analysis_score_enharmonic_disagreement"
        elif spelling == "expanded_tone_absent":
            overrides[token_id] = (
                "harmony_score_alignment_review"
                if detail.get("absent_tone_diagnosis") == "span_alignment_candidate"
                else "analytical_skeleton_surface_review"
            )
    return overrides


def _row_ordinal(record: Mapping[str, Any]) -> int:
    return int(str(record["token_id"]).rsplit(":", 1)[-1])


def summarize_works(
    records: Iterable[Mapping[str, Any]],
    harmonic_identity_named_token_ids: set[str] | None = None,
    failure_overrides: Mapping[str, str] | None = None,
) -> dict[str, Any]:
    """Return work-level completeness and first/all-failure classifications."""
    identity_named = harmonic_identity_named_token_ids or set()
    overrides = failure_overrides or {}

    def failure_class(row: Mapping[str, Any]) -> str:
        return overrides.get(str(row["token_id"]), classify_failure(row))
    rows = list(records)
    excluded = [record for record in rows if is_non_chord_annotation(record)]
    chord_rows = [record for record in rows if not is_non_chord_annotation(record)]
    by_work: dict[str, list[Mapping[str, Any]]] = defaultdict(list)
    for record in chord_rows:
        by_work[str(record["work_id"])].append(record)

    first_counts: Counter[str] = Counter()
    all_counts: Counter[str] = Counter()
    works_by_class: Counter[str] = Counter()
    harmonic_first_counts: Counter[str] = Counter()
    harmonic_all_counts: Counter[str] = Counter()
    work_results: list[dict[str, Any]] = []
    for work_id, work_rows in sorted(by_work.items()):
        ordered = sorted(work_rows, key=lambda row: (str(row.get("analysis_id", "")), _row_ordinal(row)))
        failures = [row for row in ordered if row.get("normalizer_result") not in {"Named", "DocumentedUnknown"}]
        harmonic_failures = [
            row for row in failures if str(row["token_id"]) not in identity_named
        ]
        class_counts = Counter(failure_class(row) for row in failures)
        all_counts.update(class_counts)
        works_by_class.update(class_counts.keys())
        first = failures[0] if failures else None
        first_class = None if first is None else failure_class(first)
        if first_class is not None:
            first_counts[first_class] += 1
        harmonic_class_counts = Counter(
            failure_class(row) for row in harmonic_failures
        )
        harmonic_all_counts.update(harmonic_class_counts)
        harmonic_first = harmonic_failures[0] if harmonic_failures else None
        harmonic_first_class = (
            None if harmonic_first is None else failure_class(harmonic_first)
        )
        if harmonic_first_class is not None:
            harmonic_first_counts[harmonic_first_class] += 1
        work_results.append(
            {
                "work_id": work_id,
                "actual_chord_count": len(ordered),
                "named_chord_count": len(ordered) - len(failures),
                "failure_count": len(failures),
                "completely_named": not failures,
                "harmonically_complete": not harmonic_failures,
                "first_failure_class": first_class,
                "first_failure_token_id": None if first is None else first["token_id"],
                "first_failure_source_location": None if first is None else first.get("source_location"),
                "first_failure_source_label": None if first is None else first.get("source_function_label"),
                "all_failure_class_counts": dict(sorted(class_counts.items())),
                "all_harmonic_failure_class_counts": dict(
                    sorted(harmonic_class_counts.items())
                ),
            }
        )

    complete = sum(work["completely_named"] for work in work_results)
    harmonic_complete = sum(work["harmonically_complete"] for work in work_results)
    return {
        "schema_version": "melo-work-failure-audit/v1",
        "population": "Distant Listening Corpus actual chord annotations",
        "work_count": len(work_results),
        "actual_chord_count": len(chord_rows),
        "named_chord_count": sum(row.get("normalizer_result") in {"Named", "DocumentedUnknown"} for row in chord_rows),
        "functional_name_count": sum(row.get("normalizer_result") == "Named" for row in chord_rows),
        "note_list_name_count": sum(row.get("normalizer_result") == "DocumentedUnknown" for row in chord_rows),
        "excluded_non_chord_annotation_count": len(excluded),
        "excluded_non_chord_work_count": len({str(row["work_id"]) for row in excluded}),
        "completely_named_work_count": complete,
        "incompletely_named_work_count": len(work_results) - complete,
        "harmonic_identity_complete_work_count": harmonic_complete,
        "harmonic_identity_incomplete_work_count": len(work_results)
        - harmonic_complete,
        "works_promoted_by_identity_surface_separation": harmonic_complete - complete,
        "first_failure_class_counts": dict(sorted(first_counts.items())),
        "all_failure_token_class_counts": dict(sorted(all_counts.items())),
        "works_affected_by_class_counts": dict(sorted(works_by_class.items())),
        "first_harmonic_failure_class_counts": dict(
            sorted(harmonic_first_counts.items())
        ),
        "all_harmonic_failure_token_class_counts": dict(
            sorted(harmonic_all_counts.items())
        ),
        "works": work_results,
    }


def enrich_normalizer_details(
    records: Iterable[Mapping[str, Any]], source_root: Path
) -> list[dict[str, Any]]:
    """Recompute details omitted from canonical records for the small review set."""
    cache: dict[Path, list[dict[str, str]]] = {}
    enriched: list[dict[str, Any]] = []
    for original in records:
        record = dict(original)
        needs_detail = (
            record.get("normalizer_result") == "Unparseable"
            and record.get("ambiguity_dimension") is None
            and not record.get("alternatives")
        )
        if needs_detail:
            relative = str(record["source_location"]).split(":mc=", 1)[0]
            path = source_root / relative
            if path not in cache:
                with path.open(newline="", encoding="utf-8") as handle:
                    cache[path] = list(csv.DictReader(handle, delimiter="\t"))
            source_row = cache[path][_row_ordinal(record)]
            record["normalizer_detail"] = interpret_harmony_row(
                source_row
            ).normalizer_result.get("detail")
        enriched.append(record)
    return enriched


_FAILURE_LABELS = {
    "construction_choice_unresolved": "Equally supported constructions; explicit choice unresolved",
    "adapter_function_mapping_missing": "Adapter function mapping missing",
    "adapter_tonal_event_construction_missing": "Adapter tonal-event construction missing",
    "deferred_note_field_boundary": "Deferred note-field boundary",
    "analytical_skeleton_surface_review": "Analytical skeleton versus sounding surface review",
    "harmony_score_alignment_review": "Harmony-to-score alignment review",
    "published_analysis_score_enharmonic_disagreement": "Published analysis versus score enharmonic disagreement",
    "tonal_event_boundary_review": "Tonal-event boundary review",
    "tonal_event_evidence_reaudit_required": "Tonal-event evidence re-audit required",
    "potential_melo_no_legal_name": "Potential MeloPresto no-legal-name failure",
    "published_function_shape_mismatch": "Published-function shape mismatch",
    "scale_or_unnotated_tonal_event_review": "Scale or unnotated tonal-event review",
    "source_chord_structure_unavailable": "Source chord structure unavailable",
    "tonal_event_unresolved": "Tonal event unresolved",
}


def _plain_metadata_text(value: Any) -> str:
    return re.sub(r"<[^>]+>", "", str(value or "")).strip()


def render_all_but_one_report(
    audit: Mapping[str, Any], metadata_rows: Iterable[Mapping[str, str]]
) -> str:
    """Render the restricted, human-readable list of works with one failure."""
    metadata = {
        (str(row.get("corpus", "")), str(row.get("piece", ""))): row
        for row in metadata_rows
    }
    works = [work for work in audit["works"] if work["failure_count"] == 1]
    class_counts = Counter(str(work["first_failure_class"]) for work in works)
    lines = [
        "# Works With All But One Chord Named",
        "",
        "This restricted local report lists every Distant Listening Corpus work with exactly one unnamed actual chord after the current MeloPresto adapter rerun.",
        "",
        f"- Works: {len(works)}",
        f"- Harmonically complete despite one exact-surface failure: {sum(bool(work['harmonically_complete']) for work in works)}",
    ]
    for failure_class, count in sorted(class_counts.items(), key=lambda item: (-item[1], item[0])):
        lines.append(f"- {_FAILURE_LABELS.get(failure_class, failure_class)}: {count}")
    lines.extend(
        [
            "",
            "| Composer | Work | Source work | Named | Remaining TiMS label | Failure | Source location |",
            "|---|---|---|---:|---|---|---|",
        ]
    )
    for work in works:
        _, corpus, piece = str(work["work_id"]).split(":", 2)
        row = metadata.get((corpus, piece), {})
        composer = _plain_metadata_text(row.get("composer") or row.get("composer_text") or "Unknown")
        title = _plain_metadata_text(row.get("workTitle") or row.get("title_text") or piece)
        movement = _plain_metadata_text(row.get("movementTitle"))
        display_title = f"{title}: {movement}" if movement and movement not in title else title
        cells = [
            composer,
            display_title,
            f"{corpus}/{piece}",
            f"{work['named_chord_count']}/{work['actual_chord_count']}",
            f"`{work['first_failure_source_label']}`",
            _FAILURE_LABELS.get(str(work["first_failure_class"]), str(work["first_failure_class"])),
            f"`{work['first_failure_source_location']}`",
        ]
        lines.append("| " + " | ".join(cell.replace("|", "\\|").replace("\n", " ") for cell in cells) + " |")
    return "\n".join(lines) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("canonical_chords", type=Path)
    parser.add_argument("public_summary", type=Path)
    parser.add_argument("--restricted-audit", type=Path)
    parser.add_argument("--dcml-source-root", type=Path)
    parser.add_argument("--harmonic-surface-detail", type=Path)
    parser.add_argument("--all-but-one-report", type=Path)
    parser.add_argument("--metadata", type=Path)
    parser.add_argument("--tonicization-field-detail", type=Path)
    args = parser.parse_args()
    from .stream_rows import rows as canonical_rows
    records = [
        {key: value for key, value in record.items() if key != "chord_evidence"}
        for record in canonical_rows(args.canonical_chords)
        if record.get("corpus_id") == "distant-listening-corpus"
    ]
    if args.dcml_source_root is not None:
        records = enrich_normalizer_details(records, args.dcml_source_root)
    identity_named: set[str] = set()
    if args.harmonic_surface_detail is not None:
        surface_payload = json.loads(
            args.harmonic_surface_detail.read_text(encoding="utf-8")
        )
        identity_named = {
            str(detail["token_id"])
            for detail in surface_payload["details"]
            if detail.get("identity_result") in {"Named", "DocumentedUnknown"}
        }
    failure_overrides: dict[str, str] = {}
    if args.tonicization_field_detail is not None:
        field_payload = json.loads(
            args.tonicization_field_detail.read_text(encoding="utf-8")
        )
        failure_overrides = field_analysis_failure_overrides(field_payload)
    audit = summarize_works(records, identity_named, failure_overrides)
    if args.restricted_audit is not None:
        _write_json(args.restricted_audit, audit)
    if args.all_but_one_report is not None:
        if args.metadata is None:
            parser.error("--all-but-one-report requires --metadata")
        with args.metadata.open(newline="", encoding="utf-8") as handle:
            report = render_all_but_one_report(audit, csv.DictReader(handle, delimiter="\t"))
        args.all_but_one_report.parent.mkdir(parents=True, exist_ok=True)
        args.all_but_one_report.write_text(report, encoding="utf-8")
    public = {key: value for key, value in audit.items() if key != "works"}
    _write_json(args.public_summary, public)


if __name__ == "__main__":
    main()
