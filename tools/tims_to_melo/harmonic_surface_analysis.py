# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Separate MeloPresto harmonic-identity coverage from exact surface coverage."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import csv
from fractions import Fraction
import json
from pathlib import Path
import re
from typing import Any, Mapping

from tools.tims_to_melo.canonical_records import _write_json
from tools.tims_to_melo.dcml import interpret_harmony_row, interpret_tonal_region
from tools.tims_to_melo.source_structure import (
    recover_missing_chord_structures,
    structural_outlier_reason,
)
from tools.tims_to_melo.work_failure_audit import is_non_chord_annotation


_ROMAN_RE = re.compile(r"^[#b]*([ivIV]+)$")
_SEVENTH_FIGBASS = {"7", "65", "43", "2", "42"}
_CHANGE_TOKEN_RE = re.compile(r"([+-]?)(?:[\^v])?[#b]*(?:13|11|10|[0-9])")


def change_components(changes: str) -> set[str]:
    """Return the semantic operations encoded in a compact DCML change field."""
    operators = _CHANGE_TOKEN_RE.findall(changes)
    if not operators:
        raise ValueError(f"unparseable chord-tone changes {changes!r}")
    return {
        "addition" if operator == "+" else "omission" if operator == "-" else "replacement"
        for operator in operators
    }


def change_kind(changes: str) -> str:
    """Distinguish replacements from additions and explicit omissions."""
    components = change_components(changes)
    return next(iter(components)) if len(components) == 1 else "mixed"


def _underlying_intervals(row: Mapping[str, str]) -> tuple[int, ...]:
    numeral = str(row.get("numeral") or "")
    match = _ROMAN_RE.fullmatch(numeral)
    if match is None:
        raise ValueError(f"unsupported numeral {numeral!r}")
    is_major_numeral = match.group(1).isupper()
    form = str(row.get("form") or "")
    figbass = str(row.get("figbass") or "")
    if form in {"o", "%"}:
        intervals = [0, -3, -6]
    elif form in {"+", "+M"}:
        intervals = [0, 4, 8]
    else:
        intervals = [0, 4 if is_major_numeral else -3, 1]
    is_seventh = figbass in _SEVENTH_FIGBASS or form in {"%", "M", "+M"}
    if not is_seventh:
        return tuple(intervals)
    if form == "o":
        seventh = -9
    elif form in {"M", "+M"}:
        seventh = 5
    else:
        seventh = -2
    return tuple(intervals + [seventh])


def reconstruct_expansion_base_row(row: Mapping[str, str]) -> dict[str, str]:
    """Reconstruct the template from which DCML expanded the chord tones."""
    root_text = str(row.get("root") or "")
    if not root_text:
        raise ValueError("published analytical root is required")
    root = int(root_text)
    reconstructed = dict(row)
    reconstructed["added_tones"] = ""
    reconstructed["chord_tones"] = ",".join(
        str(root + interval) for interval in _underlying_intervals(row)
    )
    return reconstructed


def reconstruct_underlying_row(row: Mapping[str, str]) -> dict[str, str]:
    """Replace surface membership with the asserted harmonic identity."""
    if str(row.get("special") or "") in {"It", "Fr", "Ger"}:
        return dict(row)
    return reconstruct_expansion_base_row(row)


def _integer_set(value: str) -> set[int]:
    return {int(part.strip()) for part in value.split(",") if part.strip()}


def _fraction(value: object) -> Fraction:
    text = str(value or "0")
    return Fraction(text)


def score_spelling_evidence(
    row: Mapping[str, str], score_notes: list[Mapping[str, str]]
) -> dict[str, Any]:
    """Compare published analytical spellings with notes sounding in the score.

    The published expansion remains authoritative evidence of the analysis. This
    comparison adds a separate score-derived candidate only when the published
    and observed sets differ by one unambiguous member; it never folds or
    overwrites the published lattice position.
    """
    local_tonic, _ = interpret_tonal_region(
        str(row.get("globalkey") or ""), str(row.get("localkey") or "")
    )
    published_relative = sorted(_integer_set(str(row.get("chord_tones") or "")))
    published_absolute = sorted(local_tonic + value for value in published_relative)
    underlying_relative = _integer_set(
        reconstruct_expansion_base_row(row)["chord_tones"]
    )
    replacement_absolute = {
        local_tonic + value
        for value in set(published_relative) - underlying_relative
    }
    start = _fraction(row.get("quarterbeats"))
    end = start + _fraction(row.get("duration_qb"))
    observed_absolute: set[int] = set()
    score_tone_sounding_at_start: dict[int, bool] = defaultdict(bool)
    score_tone_attack_offsets: dict[int, list[Fraction]] = defaultdict(list)
    for note in score_notes:
        note_start = _fraction(note.get("quarterbeats"))
        note_end = note_start + _fraction(note.get("duration_qb"))
        if min(end, note_end) <= max(start, note_start):
            continue
        try:
            tpc = int(str(note.get("tpc") or ""))
        except ValueError:
            continue
        observed_absolute.add(tpc)
        score_tone_sounding_at_start[tpc] |= note_start <= start < note_end
        if start <= note_start < end:
            score_tone_attack_offsets[tpc].append(note_start - start)
    missing_published = sorted(replacement_absolute - observed_absolute)
    unexpected_score = sorted(observed_absolute - set(published_absolute))
    substitutions: list[dict[str, int]] = []
    if len(missing_published) == len(unexpected_score) == 1:
        score_tpc = unexpected_score[0]
        offsets = score_tone_attack_offsets[score_tpc]
        substitutions.append(
            {
                "published_tpc": missing_published[0],
                "score_tpc": score_tpc,
                "score_tone_sounding_at_start": score_tone_sounding_at_start[score_tpc],
                "score_tone_first_attack_offset_qb": (
                    str(min(offsets)) if offsets else None
                ),
            }
        )
    corrected_absolute = set(published_absolute)
    for substitution in substitutions:
        corrected_absolute.remove(substitution["published_tpc"])
        corrected_absolute.add(substitution["score_tpc"])
    status = (
        "source_score_tone_conflict_candidate"
        if substitutions
        else "no_unambiguous_replacement_tone_conflict"
    )
    return {
        "status": status,
        "published_absolute_tpcs": published_absolute,
        "observed_absolute_tpcs": sorted(observed_absolute),
        "unambiguous_substitutions": substitutions,
        "score_derived_relative_members": sorted(
            value - local_tonic for value in corrected_absolute
        ),
    }


def analyze_replacement_row(
    row: Mapping[str, str], *, score_notes: list[Mapping[str, str]] | None = None
) -> dict[str, Any]:
    """Run independent underlying-identity and exact-surface tests."""
    reconstructed = reconstruct_underlying_row(row)
    identity = interpret_harmony_row(reconstructed)
    surface = (
        interpret_harmony_row(row)
        if identity.shape_root is None
        else interpret_harmony_row(row, shape_root_override=identity.shape_root)
    )
    spelling = (
        score_spelling_evidence(row, score_notes) if score_notes is not None else None
    )
    score_surface = None
    if (
        spelling is not None
        and spelling["status"] == "source_score_tone_conflict_candidate"
    ):
        score_row = dict(row)
        score_row["added_tones"] = ""
        score_row["chord_tones"] = ",".join(
            str(value) for value in spelling["score_derived_relative_members"]
        )
        score_surface = (
            interpret_harmony_row(score_row)
            if identity.shape_root is None
            else interpret_harmony_row(
                score_row, shape_root_override=identity.shape_root
            )
        )
    root = int(str(row["root"]))
    surface_members = _integer_set(str(row["chord_tones"]))
    root_present = root in surface_members
    surface_kind = str(surface.normalizer_result["kind"])
    if surface_kind == "DocumentedUnknown":
        surface_classification = "surface_named_note_list"
    elif surface_kind == "Named" and not root_present:
        surface_classification = "surface_named_with_omitted_analytical_root"
    elif surface_kind == "Named":
        surface_classification = "surface_named"
    elif not root_present:
        surface_classification = "surface_omitted_analytical_root_unresolved"
    elif surface_kind == "InsufficientInterpretation":
        surface_classification = "surface_function_mapping_missing"
    else:
        surface_classification = "surface_other_refusal"
    result = {
        "change_kind": change_kind(str(row.get("changes") or "")),
        "source_label": row.get("label"),
        "source_members": sorted(surface_members),
        "underlying_members": sorted(_integer_set(reconstructed["chord_tones"])),
        "analytical_root": root,
        "root_present_in_surface": root_present,
        "mode": identity.mode,
        "shape_root": identity.shape_root,
        "identity_result": str(identity.normalizer_result["kind"]),
        "identity_name": identity.normalizer_result.get("name"),
        "identity_detail": identity.normalizer_result.get("detail"),
        "surface_result": surface_kind,
        "surface_name": surface.normalizer_result.get("name"),
        "surface_detail": surface.normalizer_result.get("detail"),
        "published_surface_result": surface_kind,
        "published_surface_name": surface.normalizer_result.get("name"),
        "published_surface_detail": surface.normalizer_result.get("detail"),
        "surface_classification": surface_classification,
        "transposition_equivalent": (
            identity.transposition_equivalent and surface.transposition_equivalent
        ),
    }
    if spelling is not None:
        result.update(
            {
                "source_spelling_status": spelling["status"],
                "source_spelling_evidence": spelling,
                "score_surface_result": (
                    None
                    if score_surface is None
                    else str(score_surface.normalizer_result["kind"])
                ),
                "score_surface_name": (
                    None
                    if score_surface is None
                    else score_surface.normalizer_result.get("name")
                ),
                "score_surface_detail": (
                    None
                    if score_surface is None
                    else score_surface.normalizer_result.get("detail")
                ),
            }
        )
    return result


def analyze_corpus(
    source_root: Path, canonical_chords_path: Path
) -> dict[str, Any]:
    """Analyze every source chord-tone change and propagate work completeness."""
    from .stream_rows import rows as canonical_rows
    canonical = canonical_rows(canonical_chords_path)
    dcml_records = [
        {key: value for key, value in record.items() if key != "chord_evidence"}
        for record in canonical
        if record.get("corpus_id") == "distant-listening-corpus"
    ]
    canonical_by_token = {str(record["token_id"]): record for record in dcml_records}
    details: list[dict[str, Any]] = []
    change_counts: Counter[str] = Counter()
    identity_counts: Counter[str] = Counter()
    surface_counts: Counter[str] = Counter()
    root_replacement_identity_counts: Counter[str] = Counter()
    pitch_class_relation_counts: Counter[str] = Counter()
    source_spelling_counts: Counter[str] = Counter()
    score_surface_result_counts: Counter[str] = Counter()
    transposition_disagreements = 0
    abstention_counts: Counter[str] = Counter()
    replacement_token_results: dict[str, dict[str, Any]] = {}
    replacement_works: set[str] = set()

    for harmony_path in sorted(source_root.glob("*/harmonies/*.harmonies.tsv")):
        relative = harmony_path.relative_to(source_root)
        piece = harmony_path.name[: -len(".harmonies.tsv")]
        analysis_id = f"dcml:{relative.parts[0]}:{piece}:published"
        with harmony_path.open(newline="", encoding="utf-8") as handle:
            rows = list(csv.DictReader(handle, delimiter="\t"))
        if structural_outlier_reason(source_root, harmony_path) is not None:
            continue
        rows = recover_missing_chord_structures(source_root, harmony_path, rows)
        note_path = source_root / relative.parts[0] / "notes" / f"{piece}.notes.tsv"
        score_notes: list[dict[str, str]] | None = None
        if note_path.exists():
            with note_path.open(newline="", encoding="utf-8") as handle:
                score_notes = list(csv.DictReader(handle, delimiter="\t"))
        for row_index, row in enumerate(rows):
            changes = str(row.get("changes") or "")
            if not changes or not row.get("chord_tones"):
                continue
            kind = change_kind(changes)
            change_counts[kind] += 1
            components = change_components(changes)
            if "replacement" not in components:
                continue
            token_id = f"{analysis_id}:row:{row_index}"
            canonical_record = canonical_by_token[token_id]
            replacement_works.add(str(canonical_record["work_id"]))
            try:
                result = analyze_replacement_row(row, score_notes=score_notes)
            except (ValueError, KeyError) as error:
                abstention_counts[type(error).__name__] += 1
                result = {
                    "change_kind": kind,
                    "identity_result": "ReconstructionAbstention",
                    "identity_detail": str(error),
                    "surface_classification": "not_tested",
                    "root_present_in_surface": None,
                    "transposition_equivalent": False,
                }
            result.update(
                {
                    "token_id": token_id,
                    "work_id": canonical_record["work_id"],
                    "source_location": canonical_record["source_location"],
                }
            )
            details.append(result)
            replacement_token_results[token_id] = result
            identity_counts[str(result["identity_result"])] += 1
            surface_counts[str(result["surface_classification"])] += 1
            if result.get("source_spelling_status") is not None:
                source_spelling_counts[str(result["source_spelling_status"])] += 1
            if result.get("score_surface_result") is not None:
                score_surface_result_counts[str(result["score_surface_result"])] += 1
            pitch_class_relation_counts[
                "unchanged"
                if result.get("source_members") == result.get("underlying_members")
                else "changed"
            ] += 1
            transposition_disagreements += not result["transposition_equivalent"]
            if result.get("root_present_in_surface") is False:
                root_replacement_identity_counts[str(result["identity_result"])] += 1

    by_work: dict[str, list[Mapping[str, Any]]] = defaultdict(list)
    for record in dcml_records:
        if not is_non_chord_annotation(record):
            by_work[str(record["work_id"])].append(record)
    strict_complete = 0
    score_candidate_surface_complete = 0
    identity_complete = 0
    promoted_works = 0
    for work_rows in by_work.values():
        strict = all(record.get("normalizer_result") in {"Named", "DocumentedUnknown"} for record in work_rows)
        score_candidate_surface = all(
            record.get("normalizer_result") in {"Named", "DocumentedUnknown"}
            or replacement_token_results.get(str(record["token_id"]), {}).get(
                "score_surface_result"
            )
            in {"Named", "DocumentedUnknown"}
            for record in work_rows
        )
        identity = all(
            record.get("normalizer_result") in {"Named", "DocumentedUnknown"}
            or replacement_token_results.get(str(record["token_id"]), {}).get(
                "identity_result"
            )
            in {"Named", "DocumentedUnknown"}
            for record in work_rows
        )
        strict_complete += strict
        score_candidate_surface_complete += score_candidate_surface
        identity_complete += identity
        promoted_works += identity and not strict

    return {
        "schema_version": "melo-harmonic-surface-analysis/v2",
        "population": "Distant Listening Corpus rows with published chord-tone changes",
        "change_token_count": sum(change_counts.values()),
        "change_kind_counts": dict(sorted(change_counts.items())),
        "replacement_token_count": sum(identity_counts.values()),
        "replacement_work_count": len(replacement_works),
        "identity_result_counts": dict(sorted(identity_counts.items())),
        "surface_classification_counts": dict(sorted(surface_counts.items())),
        "source_spelling_status_counts": dict(sorted(source_spelling_counts.items())),
        "score_surface_result_counts": dict(
            sorted(score_surface_result_counts.items())
        ),
        "surface_vs_identity_pitch_class_counts": dict(
            sorted(pitch_class_relation_counts.items())
        ),
        "transposition_disagreement_count": transposition_disagreements,
        "root_replacement_token_count": sum(root_replacement_identity_counts.values()),
        "root_replacement_identity_result_counts": dict(
            sorted(root_replacement_identity_counts.items())
        ),
        "reconstruction_abstention_counts": dict(sorted(abstention_counts.items())),
        "work_count": len(by_work),
        "strict_exact_surface_complete_work_count": strict_complete,
        "score_candidate_surface_complete_work_count": score_candidate_surface_complete,
        "harmonic_identity_complete_work_count": identity_complete,
        "works_promoted_by_identity_surface_separation": promoted_works,
        "restricted_token_data_committed": False,
        "details": details,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source_root", type=Path)
    parser.add_argument("canonical_chords", type=Path)
    parser.add_argument("public_summary", type=Path)
    parser.add_argument("--restricted-detail", type=Path)
    args = parser.parse_args()
    result = analyze_corpus(args.source_root, args.canonical_chords)
    if args.restricted_detail is not None:
        _write_json(args.restricted_detail, result)
    public = {key: value for key, value in result.items() if key != "details"}
    _write_json(args.public_summary, public)


if __name__ == "__main__":
    main()
