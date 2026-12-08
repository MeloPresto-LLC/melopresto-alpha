# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Convert the pinned Distant Listening Corpus into restricted MeloPresto records."""

from __future__ import annotations

import argparse
from collections import Counter
import csv
from dataclasses import asdict, replace
from itertools import groupby
from fractions import Fraction
import json
from pathlib import Path
from typing import Any, Mapping, Sequence

from tools.chord_normalizer import tables
from tools.chord_normalizer.construct import fold_to_scope
from tools.tims_to_melo import canonical_records
from tools.tims_to_melo.chord_evidence import AnalysisSpan, input_from_record
from tools.tims_to_melo.dcml_observations import DcmlObservations, written_offset
from tools.tims_to_melo.alignment_repair import alignment_admitted_row
from tools.tims_to_melo.arpeggiation_admission import (
    ADMITTED_BY_ARPEGGIATION,
    arpeggiation_admitted_row,
    surface_warrant,
)
from tools.tims_to_melo.dcml import interpret_harmony_row, interpret_tonal_region
from tools.tims_to_melo import naming_pipeline
from tools.tims_to_melo.naming_seam import (
    ChordNeighbourhood,
    EvidenceResult,
    NamingChord,
    NamingEvidence,
    next_chord_contexts,
)
from tools.tims_to_melo.source_structure import (
    recover_missing_chord_structures,
    structural_outlier_reason,
)
from tools.tims_to_melo.score_spelling_repair import (
    ESTABLISHED_SYMMETRIC_SURFACE_STATUSES,
    score_confirmed_field_spelling_row,
    score_established_symmetric_row,
)
from tools.tims_to_melo.symmetric_evidence import (
    integer_sequence,
    symmetric_family,
)
from tools.tims_to_melo.tonal_events import analyze_piece_rows


CORPUS_ID = "distant-listening-corpus"
TRANSFORMATION_VERSION = "tims-to-melo/v1"
CITATION = "Hentschel et al. (2025), The Distant Listening Corpus, https://doi.org/10.1038/s41597-025-04976-z"
RIGHTS = "CC-BY-NC-SA-4.0; restricted local derived partition"
CONSUMER = "compression_and_transcription"


def _read_tsv(path: Path) -> list[dict[str, str]]:
    with path.open(newline="", encoding="utf-8") as handle:
        return list(csv.DictReader(handle, delimiter="\t"))


def _read_json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def _metadata(root: Path) -> dict[tuple[str, str], dict[str, str]]:
    rows = _read_tsv(root / "distant_listening_corpus.metadata.tsv")
    return {(row.get("corpus", ""), row.get("piece", "")): row for row in rows}


def _piece_name(path: Path) -> str:
    suffix = ".harmonies.tsv"
    return path.name[: -len(suffix)] if path.name.endswith(suffix) else path.stem


def _location(row: Mapping[str, str]) -> str:
    return f"mc={row.get('mc', '')};mn={row.get('mn', '')};onset={row.get('mc_onset', '')}"


def _provenance() -> dict[str, str]:
    return {
        "corpus_id": CORPUS_ID,
        "citation": CITATION,
        "rights": RIGHTS,
        "transformation_version": TRANSFORMATION_VERSION,
        "consumer": CONSUMER,
    }


def _mode_claim(row: Mapping[str, str]) -> str:
    global_claim = row.get("globalkey", "")
    if "." in global_claim:
        return global_claim.split(".", 1)[1]
    return "minor" if row.get("localkey", "").islower() else "major"


def _linear_status(row: Mapping[str, str]) -> str:
    """Preserve explicit source evidence without treating silence as negation."""
    return "pedal" if row.get("pedal") else "unknown"


def _structure_evidence_status(
    row: Mapping[str, str],
    *,
    has_membership: bool,
    analytical_root: int | None,
    bass: int | None,
    application_base_evidence: str,
    function_status: str,
    analytical_root_from: str = "stated",
) -> dict[str, str]:
    if analytical_root is None:
        root_status = "unknown"
    elif analytical_root_from == "stated":
        root_status = "source_stated"
    else:
        root_status = "kernel_rule_" + analytical_root_from.replace("-", "_")
    return {
        "membership": row.get("_melo_membership_evidence")
        or ("source_stated" if has_membership else "unknown"),
        "analytical_root": row.get("_melo_analytical_root_evidence") or root_status,
        "application_base": application_base_evidence,
        "bass": row.get("_melo_bass_evidence")
        or ("source_stated" if bass is not None else "unknown"),
        "shape_root": function_status,
    }


def _empty_interpretation(row: Mapping[str, str]) -> tuple[dict[str, Any], dict[str, Any]]:
    local_tonic, mode = interpret_tonal_region(row["globalkey"], row["localkey"])
    result = {
        "kind": "InsufficientInterpretation",
        "field": "chord_membership",
        "candidates": (),
        "folds": 0,
        "detail": "source harmony table has no chord-member/root/bass columns",
    }
    native = {
        "notes_ngen": [],
        "mode": mode,
        "bass_ngen": None,
        "analytical_root_ngen": None,
        "analytical_root_sounded": None,
    }
    return native, result | {"source_local_tonic_ngen": local_tonic}


def _tonal_context_fields(
    *,
    analysis_id: str,
    context: Mapping[str, Any],
    applied_events: Mapping[str, Mapping[str, Any]],
) -> dict[str, Any]:
    persistent_id = str(context["persistent_event_id"])
    applied_id = context.get("applied_event_id")
    candidate_ids = [
        str(event_id)
        for event_id in context.get("candidate_applied_event_ids", [])
    ]
    applied_event = None if applied_id is None else applied_events[str(applied_id)]
    adjudication = (
        {} if applied_event is None else applied_event.get("adjudication", {})
    )
    return {
        "persistent_tonal_event_id": f"{analysis_id}:{persistent_id}",
        "applied_tonal_event_id": (
            None if applied_id is None else f"{analysis_id}:{applied_id}"
        ),
        "candidate_applied_tonal_event_ids": [
            f"{analysis_id}:{event_id}"
            for event_id in candidate_ids
        ],
        "tonal_context_nature": (
            "persistent_region"
            if applied_id is None
            else str(
                adjudication.get(
                    "adjudicated_nature", applied_event["tonal_nature"]
                )
            )
        ),
        "tonal_event_decision_status": (
            "not_applicable"
            if applied_event is None
            else str(adjudication.get("decision_status", "source_only"))
        ),
        "evidence_supported_tonal_nature": (
            None
            if applied_event is None
            else str(
                adjudication.get(
                    "evidence_supported_nature",
                    adjudication.get(
                        "adjudicated_nature", applied_event["tonal_nature"]
                    ),
                )
            )
        ),
        "candidate_evidence_supported_tonal_natures": [
            str(
                applied_events[event_id]
                .get("adjudication", {})
                .get(
                    "evidence_supported_nature",
                    applied_events[event_id].get("tonal_nature"),
                )
            )
            for event_id in candidate_ids
        ],
    }


def _chord_record(
    *,
    row: Mapping[str, str],
    work_id: str,
    analysis_id: str,
    region_id: str,
    source_locator: str,
    source_row_ordinal: int,
    interpretation: Any | None,
    tonal_context: Mapping[str, Any],
    applied_events: Mapping[str, Mapping[str, Any]],
) -> tuple[dict[str, Any], bool]:
    if interpretation is None:
        native, result = _empty_interpretation(row)
        function_status = "unknown"
        equivalent = False
    else:
        native = interpretation.native_input
        result = interpretation.normalizer_result
        function_status = interpretation.function_status
        equivalent = interpretation.transposition_equivalent
    structure = canonical_records.canonical_structure_fields(
        interpretation,
        native_input=native,
    )
    root = structure["analytical_root_ngen"]
    root_sounded = (
        None if root is None else bool(native.get("analytical_root_sounded", True))
    )
    bass = structure["bass_ngen"]
    base = structure["application_base_ngen"]
    base_evidence = row.get("_melo_application_base_evidence") or (
        "defaulted_to_analytical_root" if base is not None else "unknown"
    )
    displacement = row.get("_melo_uniform_displacement_conflict")
    if displacement:
        result = {
            "kind": "InsufficientInterpretation",
            "field": "exact_score_surface",
            "candidates": (),
            "folds": result.get("folds", 0),
            "detail": (
                "digital-score-and-published-analysis-disagree-by-uniform-"
                "twelve-displacement"
            ),
        }
    alternatives: list[dict[str, Any]] = []
    if displacement:
        alternatives.append(
            {
                "kind": "upstream_spelling_disagreement",
                "detail": (
                    "published analytical expansion and digital score spell the "
                    "entire chord a uniform twelve lattice positions apart"
                ),
                "displacement_ngen": int(displacement),
                "status": "requires_authoritative_score_inspection",
            }
        )
    recentered_event = row.get("_melo_recentered_event")
    if recentered_event:
        alternatives.append(
            {
                "kind": "recentered_tonicization_frame",
                "detail": (
                    "the parent-frame spelling crosses the 21-class note field; "
                    "the chord is measured from the published target of its "
                    "established applied tonicization event"
                ),
                "applied_tonal_event_id": f"{analysis_id}:{recentered_event}",
                "target_mode": row.get("_melo_recentered_target_mode"),
                "target_tonic_source_ngen": int(
                    row.get("_melo_recentered_target_tonic") or 0
                ),
            }
        )
    renotation_shift = row.get("_melo_renotation_shift")
    if renotation_shift:
        alternatives.append(
            {
                "kind": "inferred_enharmonic_renotation",
                "detail": (
                    "an adopted published adjudication names the renotated "
                    "reading; the frame is respelled accordingly"
                    if row.get("_melo_renotation_evidence") == "adjudicated"
                    else "no tonal event is notated; the declared frame's "
                    "spelling crosses the 21-class note field, and the passage "
                    "names coherently in the frame respelled twelve fifths "
                    "over, so the re-notation is inferred"
                ),
                "shift_ngen": int(renotation_shift),
                "status": (
                    "adjudicated"
                    if row.get("_melo_renotation_evidence") == "adjudicated"
                    else "inferred"
                ),
            }
        )
    surface_frame_shift = row.get("_melo_surface_frame_shift")
    if surface_frame_shift:
        alternatives.append(
            {
                "kind": "adjudicated_surface_frame_shift",
                "detail": (
                    "an adopted score-surface adjudication states the frame "
                    "its membership is measured in; the chord is measured "
                    "that many stack-of-fifths positions over, which is where "
                    "the score writes it"
                ),
                "shift_ngen": int(surface_frame_shift),
                "status": "adjudicated",
            }
        )
    score_bass_disagreement = row.get("_melo_score_bass_disagreement")
    if score_bass_disagreement:
        alternatives.append(
            {
                "kind": "score_bass_disagreement",
                "detail": (
                    "the lowest-sounding score note at chord onset differs from "
                    "the published bass; the analyst's bass is retained"
                ),
                "score_bass_ngen": fold_to_scope(
                    int(score_bass_disagreement)
                    + tables.class_ngen(tables.mode_tonic(native["mode"]))
                ).ngen,
                "status": "tracked_upstream_annotation_question",
            }
        )
    warning = row.get("_melo_structure_warning")
    if warning:
        alternatives.append(
            {
                "kind": "source_structure_warning",
                "detail": warning,
            }
        )
    if row.get("_melo_published_chord_tones") is not None:
        functional_identity = row.get("_melo_published_functional_identity")
        alternatives.append(
            {
                "kind": "published_analytical_spelling",
                "status": (
                    "retained_as_functional_enharmonic_interpretation"
                    if functional_identity
                    else "superseded_for_exact_surface_by_score"
                ),
                "chord_tones": row["_melo_published_chord_tones"],
                "analytical_root": row.get("_melo_published_root", row.get("root")),
                "bass_note": row.get(
                    "_melo_published_bass_note", row.get("bass_note")
                ),
                **(
                    {
                        "functional_melo_identity": functional_identity,
                        "functional_melo_name": row.get(
                            "_melo_published_functional_name"
                        ),
                    }
                    if functional_identity
                    else {}
                ),
            }
        )
    dropped_members = row.get("_melo_dropped_members")
    if dropped_members:
        alternatives.append(
            {
                "kind": "labelled_member_dropped_on_engraving_evidence",
                "detail": (
                    "the published label states a member that the authoritative "
                    "engraving shows not sounding at this onset; the member is "
                    "dropped rather than respelled, and the drop is authorized "
                    "only by the engraving adjudication at this location "
                    "(owner ruling 4a, 2026-08-06)"
                ),
                "dropped_members_relative": dropped_members,
                "status": "adjudicated_on_authoritative_engraving",
            }
        )
    confidence = row.get("_melo_confidence") or "high"
    normalizer = canonical_records._normalizer_fields(result)
    record = {
        "token_id": f"{analysis_id}:row:{source_row_ordinal}",
        "analysis_id": analysis_id,
        "region_id": region_id,
        "work_id": work_id,
        "corpus_id": CORPUS_ID,
        "source_location": source_locator,
        "duration": row.get("duration_qb") or None,
        "source_function_label": row.get("label", ""),
        "source_chord_symbol": row.get("chord") or None,
        "source_bass_evidence": (
            row.get("_melo_published_bass_note") or row.get("bass_note") or None
        ),
        "mode": native["mode"],
        "analytical_root_sounded": root_sounded,
        **structure,
        "borrowed_from_mode": (
            None if interpretation is None else interpretation.borrowed_from_mode
        ),
        "linear_status": _linear_status(row),
        **normalizer,
        "evidence_status": _structure_evidence_status(
            row,
            has_membership=bool(native["notes_ngen"]),
            analytical_root=root,
            bass=bass,
            application_base_evidence=base_evidence,
            function_status=function_status,
            analytical_root_from=result.get("analytical_root_from") or "stated",
        ),
        "confidence": confidence if function_status != "contested" else "low",
        "alternatives": alternatives,
        **_tonal_context_fields(
            analysis_id=analysis_id,
            context=tonal_context,
            applied_events=applied_events,
        ),
        "provenance": _provenance(),
    }
    return record, equivalent


def recentered_interpretation(
    row: Mapping[str, str],
    interpretation: Any,
    tonal_context: Mapping[str, Any],
    applied_events: Mapping[str, Mapping[str, Any]],
    externally_adjudicated: bool = False,
    adjudicated_event_id: str | None = None,
    shape_root: str | None = None,
) -> tuple[Any | None, dict[str, Any] | None]:
    """Re-measure a field-crossing row from its established tonicization target.

    Owner decision 2a of 2026-08-05: a chord whose exact spelling crosses the
    21-class field in the parent frame, but which sits inside an applied
    tonicization event whose evidence is already established (source return or
    score-confirmed resolution), is measured from the event's published target
    tonic instead — the published spellings themselves never change, only the
    frame they are measured from. The result is adopted only when the
    re-centered frame yields a Named exact surface; everything else is left
    for adjudication. This changes no in-field name and widens no field.

    Owner instruction of 2026-08-06 adds two adjudication-gated openings, both
    of which do nothing at all unless an adopted tonal-event adjudication sits
    at the chord's own location. First, a row lying inside an applied event's
    end-boundary range carries no assigned event, only candidates; an
    adjudication may name which candidate applies, and only a candidate the
    row itself lists may be named. Second, a label whose numeral carries an
    accidental yields no shape root of its own, so the adjudication may supply
    the reviewed shape root that the re-centered reading requires.
    """
    if interpretation is None or interpretation.normalizer_result.get("detail") != (
        "legacy-source-field-crossing-changes-lattice-intervals"
    ):
        return None, None
    event_id = tonal_context.get("applied_event_id")
    if event_id is None and externally_adjudicated and adjudicated_event_id is not None:
        candidates = [
            str(value)
            for value in (tonal_context.get("candidate_applied_event_ids") or ())
        ]
        if str(adjudicated_event_id) in candidates:
            event_id = adjudicated_event_id
    if event_id is None:
        return None, None
    event = applied_events.get(str(event_id))
    if event is None:
        return None, None
    if not externally_adjudicated:
        adjudication = event.get("adjudication", {}) or {}
        status = str(adjudication.get("decision_status", "source_only"))
        nature = str(
            adjudication.get("adjudicated_nature", event.get("tonal_nature", ""))
        )
        if status not in ("source_established", "resolved"):
            return None, None
        if not nature.startswith("tonicization"):
            return None, None
    target = event.get("target_state") or {}
    try:
        frame = (int(target["source_tonic_spelling_ngen"]), str(target["mode"]))
    except (KeyError, TypeError, ValueError):
        return None, None
    recentered = interpret_harmony_row(
        row,
        frame_override=frame,
        shape_root_override=shape_root if externally_adjudicated else None,
    )
    if recentered.normalizer_result.get("kind") != "Named":
        return None, None
    marker = {
        "applied_tonal_event_id": str(event_id),
        "target_mode": frame[1],
        "target_tonic_source_ngen": frame[0],
        "adjudicated_shape_root": shape_root if externally_adjudicated else None,
    }
    return recentered, marker


_FIELD_CROSSING = "legacy-source-field-crossing-changes-lattice-intervals"



def adjudicated_surface_row(row: Mapping[str, str], adopts: Mapping[str, Any]) -> dict:
    """Apply an adopted score-surface adjudication to a source row.

    The published expansion is stashed and the corrected relative members
    (and optionally root and bass) take its place, with evidence markers so
    the record shows the surface was adjudicated, not machine-expanded. A
    record carrying `dropped_members_relative` states which of the label's
    members the engraving shows not sounding; the drop is marked on the row so
    that the emitted evidence names it (owner ruling 4a, 2026-08-06).
    """
    corrected = dict(row)
    corrected["_melo_published_chord_tones"] = str(row.get("chord_tones") or "")
    corrected["_melo_published_added_tones"] = str(row.get("added_tones") or "")
    corrected["added_tones"] = ""
    corrected["chord_tones"] = ",".join(
        str(value) for value in adopts["members_relative"]
    )
    dropped = adopts.get("dropped_members_relative") or ()
    evidence = "adjudicated_score_surface"
    if dropped:
        corrected["_melo_dropped_members"] = ",".join(str(value) for value in dropped)
        evidence = "adjudicated_score_surface_with_dropped_member"
    corrected["_melo_membership_evidence"] = evidence
    if adopts.get("root_relative") is not None:
        corrected["_melo_published_root"] = str(row.get("root") or "")
        corrected["root"] = str(adopts["root_relative"])
        corrected["_melo_analytical_root_evidence"] = evidence
    if adopts.get("bass_relative") is not None:
        corrected["_melo_published_bass_note"] = str(row.get("bass_note") or "")
        corrected["bass_note"] = str(adopts["bass_relative"])
        corrected["_melo_bass_evidence"] = evidence
    return corrected



def _positions_off_field(interpretation: Any) -> bool:
    native = interpretation.native_input
    positions = list(native["notes_ngen"]) + [
        value
        for value in (
            native.get("analytical_root_ngen"),
            native.get("bass_ngen"),
            native.get("application_base_ngen"),
        )
        if value is not None
    ]
    return any(not tables.in_scope(value) for value in positions)


def respelled_interpretation(
    rows: list[Mapping[str, str]],
    index: int,
    interpretation: Any,
    tonal_context: Mapping[str, Any],
) -> tuple[Any | None, dict[str, Any] | None]:
    """Infer an enharmonic re-notation frame for an off-field no-event row.

    Owner decision 1a of 2026-08-05: when no tonal event is notated and the
    declared frame's exact spelling crosses the 21-class field, the passage may
    be measured in the declared frame respelled twelve fifths over — the
    enharmonic comma — but only on span-level evidence: the respelled frame
    must name this chord AND every off-field neighbor in the window under the
    same shift, with at least one such neighbor. A lone off-field chord infers
    nothing; rows inside notated applied events are left to the established
    re-centering path. The result is an inference and is recorded as one.
    """
    if interpretation is None or interpretation.normalizer_result.get("detail") != (
        _FIELD_CROSSING
    ):
        return None, None
    if tonal_context.get("applied_event_id") is not None:
        return None, None
    row = rows[index]
    region = (row.get("globalkey"), row.get("localkey"))
    declared_tonic = interpretation.source_local_tonic_ngen
    mode = interpretation.native_input["mode"]
    for shift in (12, -12):
        candidate = interpret_harmony_row(
            row, frame_override=(declared_tonic + shift, mode)
        )
        if candidate.normalizer_result.get("kind") != "Named":
            continue
        fixed = broken = 0
        for j in range(max(0, index - 3), min(len(rows), index + 4)):
            if j == index:
                continue
            neighbor_row = rows[j]
            if not neighbor_row.get("chord_tones"):
                continue
            if (neighbor_row.get("globalkey"), neighbor_row.get("localkey")) != region:
                continue
            try:
                neighbor = interpret_harmony_row(neighbor_row)
            except ValueError:
                continue
            if not _positions_off_field(neighbor):
                continue
            try:
                respelled = interpret_harmony_row(
                    neighbor_row,
                    frame_override=(
                        neighbor.source_local_tonic_ngen + shift,
                        neighbor.native_input["mode"],
                    ),
                )
            except ValueError:
                broken += 1
                continue
            if respelled.normalizer_result.get("kind") == "Named":
                fixed += 1
            else:
                broken += 1
        if fixed >= 1 and broken == 0:
            return candidate, {"shift_ngen": shift}
    return None, None


def _notes_loader(note_path: Path):
    """Read a piece's note table at most once, and only if a rule asks for it."""
    cache: list[Any] = []

    def load() -> list:
        if not cache:
            cache.append(_read_tsv(note_path) if note_path.is_file() else [])
        return cache[0]

    return load


class DcmlScoreEvidence:
    """Translate DCML score evidence into format-neutral repaired seam values."""

    def __init__(
        self,
        *,
        row: Mapping[str, str],
        rows: Sequence[Mapping[str, str]],
        row_index: int,
        contexts: Sequence[Mapping[str, Any]],
        applied_events: Mapping[str, Any],
        adopted: naming_pipeline.AdoptedEvidence,
        notes_loader: Any,
    ) -> None:
        self.source_row = row
        self.row = row
        self.rows = rows
        self.row_index = row_index
        self.contexts = contexts
        self.applied_events = applied_events
        self.adopted = adopted
        self.notes_loader = notes_loader
        self.interpretation = (
            interpret_harmony_row(row) if row.get("chord_tones") else None
        )

    def markers(self) -> dict[str, str]:
        return {
            str(key): value
            for key, value in self.row.items()
            if str(key).startswith("_melo_")
        }

    def _result(
        self,
        interpretation: Any,
        counters: Mapping[str, int],
    ) -> EvidenceResult:
        self.interpretation = interpretation
        return EvidenceResult(interpretation, self.markers(), counters)

    def surface(self, chord: NamingChord | None, adoption: Any) -> EvidenceResult | None:
        if adoption is None or not self.row.get("chord_tones"):
            return None
        self.row = adjudicated_surface_row(self.row, adoption)
        counters: Counter[str] = Counter({"adjudicated_score_surface_applied": 1})
        score_notes = self.notes_loader()
        if (
            score_notes
            and surface_warrant(
                self.row,
                score_notes,
                shift_ngen=int(adoption.get("shift_ngen") or 0),
            )
            == ADMITTED_BY_ARPEGGIATION
        ):
            self.row = dict(self.row)
            self.row["_melo_membership_evidence"] = (
                "adjudicated_score_surface_admitted_by_arpeggiation"
            )
            self.row["_melo_confidence"] = "medium"
            counters["arpeggiation_admitted_surface"] += 1
        interpretation = interpret_harmony_row(self.row)
        surface_shift = adoption.get("shift_ngen")
        if surface_shift:
            interpretation = interpret_harmony_row(
                self.row,
                frame_override=(
                    interpretation.source_local_tonic_ngen + int(surface_shift),
                    interpretation.native_input["mode"],
                ),
            )
            self.row = dict(self.row)
            self.row["_melo_surface_frame_shift"] = str(int(surface_shift))
            counters[
                "adjudicated_surface_frame_shift:"
                + str(interpretation.normalizer_result["kind"])
            ] += 1
        return self._result(interpretation, counters)

    def symmetric(self, chord: NamingChord | None) -> EvidenceResult | None:
        interpretation = self.interpretation
        if (
            interpretation is None
            or not self.row.get("chord_tones")
            or symmetric_family(integer_sequence(self.row["chord_tones"])) is None
            or interpretation.shape_root is not None
        ):
            return None
        score_notes = self.notes_loader()
        repaired, status = (
            score_established_symmetric_row(
                self.row, score_notes, interpretation=interpretation
            )
            if score_notes
            else (dict(self.row), "score_notes_unavailable")
        )
        counters: Counter[str] = Counter({f"symmetric_surface:{status}": 1})
        if repaired is not self.row and status in ESTABLISHED_SYMMETRIC_SURFACE_STATUSES:
            interpretation = interpret_harmony_row(repaired)
            counters[
                "symmetric_surface_result:"
                + str(interpretation.normalizer_result["kind"])
            ] += 1
        self.row = repaired
        return self._result(interpretation, counters)

    def field_spelling(self, chord: NamingChord | None) -> EvidenceResult | None:
        interpretation = self.interpretation
        if interpretation is None or interpretation.normalizer_result.get("detail") != (
            "legacy-source-field-crossing-changes-lattice-intervals"
        ):
            return None
        score_notes = self.notes_loader()
        repaired, status = (
            score_confirmed_field_spelling_row(
                self.row, score_notes, interpretation=interpretation
            )
            if score_notes
            else (dict(self.row), "score_notes_unavailable")
        )
        counters: Counter[str] = Counter({f"score_spelling:{status}": 1})
        if repaired is not self.row:
            interpretation = interpret_harmony_row(repaired)
        if status == "score_confirmed_field_spelling_repair":
            counters[
                "score_spelling_repair_result:"
                + str(interpretation.normalizer_result["kind"])
            ] += 1
        self.row = repaired
        return self._result(interpretation, counters)

    def recenter(self, chord: NamingChord | None, adoption: Any) -> EvidenceResult | None:
        if chord is None:
            return None
        adoption = adoption or {}
        recentered, marker = recentered_interpretation(
            self.row,
            self.interpretation,
            self.contexts[self.row_index],
            self.applied_events,
            externally_adjudicated=chord.location in self.adopted.event_resolutions,
            adjudicated_event_id=adoption.get("applied_event_id"),
            shape_root=adoption.get("shape_root"),
        )
        if recentered is None:
            return None
        self.row = dict(self.row)
        self.row["_melo_recentered_event"] = marker["applied_tonal_event_id"]
        self.row["_melo_recentered_target_mode"] = marker["target_mode"]
        self.row["_melo_recentered_target_tonic"] = str(
            marker["target_tonic_source_ngen"]
        )
        return self._result(recentered, {"recentered_tonicization_frame:Named": 1})

    def respell(self, neighbourhood: ChordNeighbourhood | None) -> EvidenceResult | None:
        respelled, marker = respelled_interpretation(
            self.rows,
            self.row_index,
            self.interpretation,
            self.contexts[self.row_index],
        )
        if respelled is None:
            return None
        self.row = dict(self.row)
        self.row["_melo_renotation_shift"] = str(marker["shift_ngen"])
        self.row["_melo_confidence"] = "medium"
        return self._result(respelled, {"inferred_enharmonic_renotation:Named": 1})

    def adopted_reading(
        self, chord: NamingChord | None, adoption: Any
    ) -> EvidenceResult | None:
        interpretation = self.interpretation
        if (
            adoption is None
            or interpretation is None
            or interpretation.normalizer_result.get("kind") == "Named"
        ):
            return None
        adopted = interpret_harmony_row(
            self.row,
            frame_override=(
                interpretation.source_local_tonic_ngen + int(adoption["shift_ngen"]),
                interpretation.native_input["mode"],
            ),
            shape_root_override=adoption.get("shape_root"),
        )
        if adopted.normalizer_result.get("kind") != "Named":
            return None
        self.row = dict(self.row)
        self.row["_melo_renotation_shift"] = str(adoption["shift_ngen"])
        self.row["_melo_renotation_evidence"] = "adjudicated"
        return self._result(adopted, {"adjudicated_renotated_reading:Named": 1})

    def alignment(self, chord: NamingChord | None) -> EvidenceResult | None:
        if not str(self.source_row.get("chord_tones", "") or "").strip():
            return None
        repaired, marker = alignment_admitted_row(
            self.source_row, self.notes_loader()
        )
        if repaired is None:
            return None
        interpretation = interpret_harmony_row(repaired)
        if interpretation.normalizer_result.get("kind") != "Named":
            return None
        merged = dict(repaired)
        for key, value in self.row.items():
            if key.startswith("_melo_") and key not in merged:
                merged[key] = value
        merged["_melo_membership_evidence"] = "inferred_alignment"
        merged["_melo_confidence"] = "medium"
        merged["_melo_alignment_admitted_members"] = str(marker["admitted"])
        self.row = merged
        return self._result(interpretation, {"alignment_admitted:Named": 1})

    def arpeggiation(self, chord: NamingChord | None) -> EvidenceResult | None:
        if not str(self.source_row.get("chord_tones", "") or "").strip():
            return None
        repaired, marker = arpeggiation_admitted_row(
            self.source_row, self.notes_loader()
        )
        if repaired is None:
            return None
        interpretation = interpret_harmony_row(repaired)
        if interpretation.normalizer_result.get("kind") != "Named":
            return None
        merged = dict(repaired)
        for key, value in self.row.items():
            if key.startswith("_melo_") and key not in merged:
                merged[key] = value
        merged["_melo_membership_evidence"] = "admitted_by_arpeggiation"
        merged["_melo_confidence"] = "medium"
        merged["_melo_arpeggiation_admitted_members"] = str(marker["admitted"])
        self.row = merged
        return self._result(interpretation, {"arpeggiation_admitted:Named": 1})




def convert(
    source_root: Path,
    authority_root: Path,
    tonal_event_evidence: Path | None = None,
    adjudications: Path | None = None,
    construction_choices: Path | None = None,
) -> dict[str, Any]:
    choices = {} if construction_choices is None else _read_json(construction_choices)["choices"]
    metadata = _metadata(source_root)
    works: list[dict[str, Any]] = []
    regions: list[dict[str, Any]] = []
    chords: list[dict[str, Any]] = []
    counts: Counter[str] = Counter()
    exclusions: list[dict[str, Any]] = []
    evidence_pieces: dict[str, Mapping[str, Any]] = {}
    if tonal_event_evidence is not None:
        evidence_payload = _read_json(tonal_event_evidence)
        evidence_pieces = {
            str(piece["piece_id"]): piece for piece in evidence_payload["pieces"]
        }
    adjudication_entries: list = []
    _adjudication_payload = (
        None if adjudications is None else _read_json(adjudications)
    )
    adjudication_entries = (
        [] if _adjudication_payload is None
        else _adjudication_payload.get("entries", [])
    )
    adopted_evidence = naming_pipeline.build_adopted_evidence(
        _adjudication_payload, counts=counts
    )
    for harmony_path in sorted(source_root.glob("*/harmonies/*.harmonies.tsv")):
        relative = harmony_path.relative_to(source_root)
        subcorpus = relative.parts[0]
        piece = _piece_name(harmony_path)
        rows = _read_tsv(harmony_path)
        if not rows:
            continue
        outlier_reason = structural_outlier_reason(source_root, harmony_path)
        if outlier_reason is not None:
            exclusions.append(
                {
                    "source_file": str(relative),
                    "row_count": len(rows),
                    "reason": outlier_reason,
                }
            )
            continue
        rows = recover_missing_chord_structures(source_root, harmony_path, rows)
        note_path = source_root / subcorpus / "notes" / f"{piece}.notes.tsv"
        notes_loader = _notes_loader(note_path)
        observations = DcmlObservations(notes_loader)
        meta = metadata.get((subcorpus, piece), {})
        work_id = f"dcml:{subcorpus}:{piece}"
        analysis_id = f"{work_id}:published"
        piece_id = str(harmony_path.relative_to(source_root))
        tonal_events = evidence_pieces.get(piece_id) or analyze_piece_rows(
            rows, piece_id=analysis_id
        )
        contexts = tonal_events["row_contexts"]
        applied_events = {
            event["event_id"]: event for event in tonal_events["applied_events"]
        }
        persistent_events = {
            event["event_id"]: event for event in tonal_events["persistent_events"]
        }
        naming_chords: list[NamingChord] = []
        for ordinal, naming_row in enumerate(rows):
            interpretation = (
                interpret_harmony_row(naming_row)
                if naming_row.get("chord_tones")
                else None
            )

            def reinterpret(
                *,
                frame_override: tuple[int, str] | None = None,
                shape_root_override: str | None = None,
                source_row: Mapping[str, str] = naming_row,
            ) -> Any:
                return interpret_harmony_row(
                    source_row,
                    frame_override=frame_override,
                    shape_root_override=shape_root_override,
                )

            naming_chords.append(
                NamingChord(
                    location=f"{relative}:{_location(naming_row)}",
                    ordinal=ordinal,
                    interpretation=interpretation,
                    reinterpret=reinterpret if interpretation is not None else None,
                    tonal_context=contexts[ordinal],
                )
            )
        following = next_chord_contexts([chord.interpretation for chord in naming_chords])
        for index, (next_base, next_bass) in enumerate(following):
            if next_base is not None:
                naming_chords[index] = replace(naming_chords[index], interpretation=interpret_harmony_row(
                    rows[index], next_application_base_ngen=next_base, next_bass_ngen=next_bass))
        key_claims = list(dict.fromkeys(f"{row.get('globalkey', '')} | {row.get('localkey', '')}" for row in rows))
        mode_claims = list(dict.fromkeys(_mode_claim(row) for row in rows))
        support_files = list(
            dict.fromkeys(
                row["_melo_structure_source"]
                for row in rows
                if row.get("_melo_structure_source")
                and row["_melo_structure_source"] != str(relative)
            )
        )
        works.append(
            {
                "work_id": work_id,
                "corpus_id": CORPUS_ID,
                "source_work_id": f"{subcorpus}/{piece}",
                "title": meta.get("workTitle") or meta.get("title_text") or piece,
                "composer": meta.get("composer") or meta.get("composer_text") or None,
                "stratum": "common_practice",
                "source_files": [str(relative), *support_files],
                "rights": RIGHTS,
                "analyses": [
                    {
                        "analysis_id": analysis_id,
                        "analyst": meta.get("annotators") or "Distant Listening Corpus analysts; see pinned metadata",
                        "citation": CITATION,
                        "source_tims_key_claims": key_claims,
                        "source_mode_claims": mode_claims,
                        "location_system": "measure_count_and_onset",
                    }
                ],
            }
        )
        keyed = groupby(enumerate(rows), key=lambda pair: (pair[1].get("globalkey", ""), pair[1].get("localkey", "")))
        for region_number, ((global_claim, local_claim), indexed_rows) in enumerate(keyed, start=1):
            group = list(indexed_rows)
            region_id = f"{analysis_id}:region:{region_number}"
            local_tonic, mode = interpret_tonal_region(global_claim, local_claim)
            group_records: list[dict[str, Any]] = []
            equivalences: list[bool] = []
            for row_index, row in group:
                locator = f"{relative}:{_location(row)}"
                score_evidence = DcmlScoreEvidence(
                    row=row,
                    rows=rows,
                    row_index=row_index,
                    contexts=contexts,
                    applied_events=applied_events,
                    adopted=adopted_evidence,
                    notes_loader=notes_loader,
                )
                neighbourhood = ChordNeighbourhood(tuple(naming_chords), row_index)
                naming_evidence = NamingEvidence(adjudications=adopted_evidence, score=score_evidence)
                chord_evidence = None
                current = neighbourhood.current.interpretation
                if current is not None and written_offset(row) and row.get("duration_qb") and Fraction(row["duration_qb"]) > 0:
                    start = Fraction(written_offset(row))
                    span = AnalysisSpan(f"{analysis_id}:row:{row_index}", start,
                        start + Fraction(row["duration_qb"]), input_from_record(current.native_input),
                        {"reader": "distant-listening-harmony-table", "timeline": "notated_all_endings", "source_file": str(relative),
                         "note_file": str(note_path.relative_to(source_root)),
                         "label": row.get("label", ""), "published_row": dict(row),
                         "declared_added_tones": row.get("added_tones", ""),
                         "declared_chord_tones": row.get("chord_tones", "")},
                        construction_choice=choices.get(f"{analysis_id}:row:{row_index}"))
                    chord_evidence, outcome = naming_pipeline.name_evidence(
                        span, observations, neighbourhood=neighbourhood, evidence=naming_evidence)
                else:
                    outcome = naming_pipeline.name_chord(neighbourhood, naming_evidence)
                counts.update(outcome.counter_bumps)
                interpreted_row = canonical_records.merge_naming_markers(
                    score_evidence.row, outcome.markers
                )
                interpretation = outcome.interpretation
                token, equivalent = _chord_record(
                    row=interpreted_row,
                    work_id=work_id,
                    analysis_id=analysis_id,
                    region_id=region_id,
                    source_locator=locator,
                    source_row_ordinal=row_index,
                    interpretation=interpretation,
                    tonal_context=contexts[row_index],
                    applied_events=applied_events,
                )
                if chord_evidence is not None:
                    token["chord_evidence"] = chord_evidence
                    token["observation_status"] = chord_evidence["observation_status"]
                    selected_analysis = chord_evidence["analysis"]
                    token["construction_choice"] = selected_analysis["construction_choice"]
                    shape_root_open = token["normalizer_result"] == "DocumentedUnknown" or (
                        interpretation is not None
                        and interpretation.normalizer_result.get("shape_root_from") not in (None, "notes", "stated")
                    )
                    if shape_root_open and selected_analysis["result"]["kind"] == "Named":
                        token.update(canonical_records._normalizer_fields(selected_analysis["result"]))
                group_records.append(token)
                if interpretation is not None:
                    equivalences.append(equivalent)
                counts[f"result:{token['normalizer_result']}"] += 1
                counts[f"mode:{token['mode']}"] += 1
                counts[f"linear:{token['linear_status']}"] += 1
            chords.extend(group_records)
            first_row = group[0][1]
            last_row = group[-1][1]
            persistent_event = persistent_events[
                str(contexts[group[0][0]]["persistent_event_id"])
            ]
            regions.append(
                {
                    "region_id": region_id,
                    "work_id": work_id,
                    "analysis_id": analysis_id,
                    "source_start": _location(first_row),
                    "source_end": _location(last_row),
                    "source_tims_key_claim": f"{global_claim} | {local_claim}",
                    "diatonic_pitch_set_evidence": [
                        f"globalkey={global_claim}",
                        f"localkey={local_claim}",
                        f"source_local_tonic_ngen={local_tonic}",
                    ],
                    "mode": mode,
                    "reference_pitch_re0": None,
                    "reference_pitch_re0_spelling_ngen": persistent_event["state"][
                        "reference_pitch_re0_spelling_ngen"
                    ],
                    "persistent_tonal_event_id": (
                        f"{analysis_id}:{persistent_event['event_id']}"
                    ),
                    "timeline_change": persistent_event["timeline_change"],
                    "status": "source_stated" if "." in global_claim else "derived",
                    "confidence": "high",
                    "alternatives": [],
                    "direct_transposition_equivalence": (
                        "equivalent" if equivalences and all(equivalences)
                        else "disagrees" if equivalences else "not_tested"
                    ),
                    "provenance": _provenance(),
                }
            )
    if adjudication_entries:
        canonical_records.attach_adjudications(adjudication_entries, works, chords)
        counts["adjudications_attached"] = sum(
            len(record.get("adjudications", ())) for record in works + chords
        )
    canonical_records._replace_corpus_rows(authority_root / "data" / "works.json", works)
    canonical_records._replace_corpus_rows(authority_root / "data" / "regions.json", regions)
    canonical_records._replace_corpus_rows(authority_root / "data" / "chord-tokens.json", chords)
    from .work_failure_audit import is_non_chord_annotation
    summary = {
        "non_chord_annotation_count": sum(is_non_chord_annotation(row) for row in chords),
        "schema_version": "melo-tims-to-melo-dcml-conversion/v1",
        "corpus_id": CORPUS_ID,
        "work_count": len(works),
        "region_count": len(regions),
        "chord_token_count": len(chords),
        "naming_provenance": canonical_records.naming_provenance(),
        "canonical_name_digest": canonical_records.canonical_name_digest(chords),
        "counts": dict(sorted(counts.items())),
        "excluded_structural_outlier_analysis_count": len(exclusions),
        "excluded_structural_outlier_row_count": sum(
            exclusion["row_count"] for exclusion in exclusions
        ),
        "structural_outlier_exclusions": exclusions,
        "transposition_disagreement_count": sum(
            region["direct_transposition_equivalence"] == "disagrees" for region in regions
        ),
        "restricted_token_data_committed": False,
    }
    return summary


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--authority-root", type=Path, required=True)
    parser.add_argument("--summary-output", type=Path, required=True)
    parser.add_argument("--tonal-event-evidence", type=Path)
    parser.add_argument("--adjudications", type=Path)
    parser.add_argument("--construction-choices", type=Path)
    args = parser.parse_args(argv)
    if canonical_records.summary_overwrites_authority_partition(
        args.summary_output,
        args.authority_root,
    ):
        parser.error("--summary-output must not overwrite an authority partition")
    if canonical_records.summary_overwrites_source_data(
        args.summary_output,
        args.source_root,
        source_is_directory=True,
    ):
        parser.error("--summary-output must not overwrite source data")
    if canonical_records.authority_overwrites_source_data(
        args.authority_root,
        args.source_root,
        source_is_directory=True,
    ):
        parser.error("--authority-root must not overwrite source data")
    summary = convert(
        args.source_root,
        args.authority_root,
        tonal_event_evidence=args.tonal_event_evidence,
        adjudications=args.adjudications,
        construction_choices=args.construction_choices,
    )
    canonical_records._write_json(args.summary_output, summary)
    return canonical_records.emit_summary_report(summary)


if __name__ == "__main__":
    # Invoked as a module rather than through the single command line.
    # Still supported, because the reports and the progress ledger cite
    # this form by name and the record has to stay reproducible.
    from tools.tims_to_melo.__main__ import deprecated_entry_point

    deprecated_entry_point("convert_dcml", "convert")
    raise SystemExit(main())
