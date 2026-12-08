# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The single ordered, format-neutral chord-naming cascade."""

from __future__ import annotations

import dataclasses
from dataclasses import dataclass, field
from typing import Any, Mapping, MutableMapping

from tools.chord_normalizer import tables
from tools.tims_to_melo.naming_seam import (
    KERNEL_RULE_STATUS,
    NOTE_LIST_STATUS,
    ChordInterpretation,
    ChordNeighbourhood,
    EvidenceResult,
    NamingEvidence,
)


ROUTE_AS_WRITTEN = "as_written"
ROUTE_ADJUDICATED_FRAME_SHIFT = "adjudicated_surface_frame_shift"
ROUTE_ADJUDICATED_SOURCE_SURFACE = "adjudicated_source_surface"
ROUTE_RECENTRED_TONICIZATION = "recentred_tonicization"
ROUTE_RENOTATED_READING = "renotated_reading"
ROUTE_ADJUDICATED_FUNCTIONAL_SHAPE = "adjudicated_functional_shape"
ROUTE_EXTENDED_FIELD = "extended_field"
ROUTE_DOCUMENTED_UNKNOWN = "documented_unknown"
FUNCTIONAL_ROUTES = (
    ROUTE_AS_WRITTEN,
    ROUTE_ADJUDICATED_FRAME_SHIFT,
    ROUTE_RECENTRED_TONICIZATION,
    ROUTE_RENOTATED_READING,
    ROUTE_EXTENDED_FIELD,
)


@dataclass(frozen=True)
class NamingOutcome:
    """The interpretation and complete observable state produced by naming."""

    interpretation: ChordInterpretation | None
    markers: dict[str, str]
    counter_bumps: Mapping[str, int]
    attempted_routes: tuple[str, ...]
    selected_route: str | None


@dataclass(frozen=True)
class AdoptedEvidence:
    """The adopted adjudications and gates the naming rules consult."""

    surfaces: Mapping[str, Any]
    readings: Mapping[str, Any]
    event_adoptions: Mapping[str, Any]
    event_resolutions: set
    nonfunctional: set
    literature_locations: set
    displacement_resolved: set
    functional_shapes: Mapping[str, str] = field(default_factory=dict)
    modes: Mapping[str, str] = field(default_factory=dict)


def name_evidence(span, observations, *, neighbourhood=None, evidence=None):
    """The shared conversion entry: contextual analysis, then observed intervals.

    Both corpus and native-score readers enter here. Source claims remain on
    the analytical span; optional adopted readings are explicit additional
    evidence, and the common interval processor owns performed membership/bass.
    """
    from tools.tims_to_melo.chord_evidence import input_from_record, name_input, process_evidence
    from tools.tims_to_melo.naming_seam import NamingChord

    if neighbourhood is None:
        initial = name_input(span.chord, span.construction_choice)
        function = span.chord.function
        interpretation = ChordInterpretation(
            source_global_key_claim=str(span.source.get("tonic", "")),
            source_local_key_claim=str(span.source.get("tonic", "")),
            source_function_label=str(span.source.get("label", "")),
            source_local_tonic_ngen=0,
            mode=span.chord.mode,
            shape_root=None if function is None else function.shape_root,
            borrowed_from_mode=None if function is None else function.borrowed_from_mode,
            function_status="source_declared" if function else "source_does_not_establish_shape",
            native_notes_ngen=tuple(span.chord.notes_ngen),
            native_input=initial["native_input"], normalizer_result=initial["result"],
            transposition_ngen=0, transposition_equivalent=True, naming_field="extended",
        )
        neighbourhood = ChordNeighbourhood((NamingChord(span.identifier, 0, interpretation, None),), 0)
    outcome = name_chord(neighbourhood, evidence or NamingEvidence.empty())
    effective = span
    if outcome.interpretation is not None:
        effective = dataclasses.replace(span, chord=input_from_record(outcome.interpretation.native_input))
    if callable(observations):
        observations = observations(outcome.interpretation)
    result = process_evidence(effective, observations)
    result["analysis"]["source_native_input"] = dataclasses.asdict(span.chord)
    result["analysis"]["selected_route"] = outcome.selected_route
    result["analysis"]["attempted_routes"] = list(outcome.attempted_routes)
    result["analysis"]["adopted_result"] = (
        None if outcome.interpretation is None else outcome.interpretation.normalizer_result
    )
    return result, outcome


def dropped_member_surface_is_authorized(
    locator: str,
    adopts: Mapping[str, Any],
    engraving_locations: set[str],
    decreed_locations: set[str] = frozenset(),
) -> bool:
    """Return whether evidence authorizes a score surface to drop members."""
    if not adopts.get("dropped_members_relative"):
        return True
    return locator in engraving_locations or locator in decreed_locations


def gating_literature_source_kinds() -> frozenset[str]:
    """Return the source kinds that gate a documented-unknown name."""
    return frozenset(
        {"published_literature", "literature_silence", "independent_expert_analysis"}
    )


def displacement_is_resolved(locator: str, resolving_locations: set[str]) -> bool:
    """Return whether evidence has settled uniform-displacement ambiguity."""
    return locator in resolving_locations


def functional_name_on_the_extended_field(
    interpretation: Any,
) -> dict[str, Any] | None:
    """Name a function on the 35-class field without changing its spelling."""
    from tools.chord_normalizer.normalize import (
        ChordInput,
        DocumentedUnknown,
        FunctionalStatement,
        Named,
        normalize,
    )

    native = getattr(interpretation, "native_input", None)
    if not native:
        return None
    notes = sorted(set(native.get("notes_ngen") or []))
    if len(notes) < 2:
        return None
    if any(not tables.in_extended_scope(value) for value in notes):
        return None
    bass = native.get("bass_ngen")
    if bass is not None and not tables.in_extended_scope(bass):
        return None
    declared = native.get("function") or {}
    function = None
    if declared.get("shape_root"):
        function = FunctionalStatement(
            shape_root=declared.get("shape_root"),
            borrowed_from_mode=declared.get("borrowed_from_mode"),
        )
    chord = ChordInput(
        notes_ngen=notes,
        mode=native.get("mode"),
        bass_ngen=bass,
        analytical_root_ngen=native.get("analytical_root_ngen"),
        analytical_root_sounded=bool(native.get("analytical_root_sounded", True)),
        application_base_ngen=native.get("application_base_ngen"),
        function=function,
        next_application_base_ngen=native.get("next_application_base_ngen"),
        next_bass_ngen=native.get("next_bass_ngen"),
    )
    # The Kernel's normalizer names on the inner field of 21 note classes
    # first and on the whole field of 35 only when the inner field gives no
    # unfolded name. A chord whose notes all lie in the inner field already
    # has its name; the whole field is reached only by a note outside it.
    stated = [notes, [bass], [native.get("analytical_root_ngen")], [native.get("application_base_ngen")]]
    if all(tables.in_inner_scope(value) for group in stated for value in group if value is not None):
        return None
    result = normalize(chord)
    if not isinstance(result, (Named, DocumentedUnknown)) or result.folds != 0:
        return None
    if isinstance(result, DocumentedUnknown):
        # No source states the shape root and no Kernel rule chooses one: the
        # `?@` note-list name of the notes as the source spells them.
        return {
            **dataclasses.asdict(result),
            "kind": "DocumentedUnknown",
            "name": result.name,
            "identity": result.name,
            "candidates": tuple(result.candidates),
            "folds": 0,
            "detail": "named on the 35-class chord-naming field: the source spelling is kept exactly",
        }
    return {
        **dataclasses.asdict(result),
        "kind": "Named",
        "name": result.name,
        "identity": result.identity,
        "candidates": tuple(result.candidates),
        "shape_root_from": result.shape_root_from,
        "folds": 0,
        "detail": (
            "named on the 35-class chord-naming field, owner ruling 2026-08-08: "
            "the source spelling is kept exactly and no member is folded"
        ),
    }


def documented_nonfunctional_result(
    interpretation: Any,
) -> dict[str, Any] | None:
    """Build a rule-17 documented-unknown name from an exact surface."""
    from tools.chord_normalizer.construct import documented_unknown_name

    native = interpretation.native_input
    notes = sorted(set(native.get("notes_ngen") or []))
    bass = native.get("bass_ngen")
    if not notes or len(notes) < 2 or bass is None:
        return None
    if any(not tables.in_extended_scope(value) for value in notes) or not (
        tables.in_extended_scope(bass)
    ):
        return None
    if bass not in notes:
        return None
    name = documented_unknown_name(bass, notes)
    return {"kind": "Named", "name": name, "identity": name, "candidates": (), "folds": 0}


def _merge_result(
    result: EvidenceResult | None,
    interpretation: ChordInterpretation | None,
    markers: dict[str, str],
    counters: dict[str, int],
) -> ChordInterpretation | None:
    if result is None:
        return interpretation
    markers.clear()
    markers.update(result.markers)
    for key, value in result.counter_bumps.items():
        counters[key] = counters.get(key, 0) + int(value)
    return result.interpretation


def _adopt_functional_shape(
    interpretation: ChordInterpretation, shape_root: str
) -> ChordInterpretation:
    """Replace only the function claim while preserving the exact surface."""
    from dataclasses import asdict

    from tools.chord_normalizer.normalize import (
        ChordInput,
        FunctionalStatement,
        normalize,
    )

    native = dict(interpretation.native_input)
    function = FunctionalStatement(shape_root=shape_root)
    chord = ChordInput(
        notes_ngen=native.get("notes_ngen") or (),
        mode=native.get("mode"),
        bass_ngen=native.get("bass_ngen"),
        analytical_root_ngen=native.get("analytical_root_ngen"),
        analytical_root_sounded=bool(native.get("analytical_root_sounded", True)),
        application_base_ngen=native.get("application_base_ngen"),
        function=function,
        next_application_base_ngen=native.get("next_application_base_ngen"),
        next_bass_ngen=native.get("next_bass_ngen"),
    )
    native["function"] = asdict(function)
    return dataclasses.replace(
        interpretation,
        shape_root=shape_root,
        borrowed_from_mode=None,
        function_status="adjudicated_functional_shape",
        native_input=native,
        normalizer_result=asdict(normalize(chord)),
        naming_field="inner",
    )


def _retain_next_context(interpretation, original):
    """Transport ordered context through a repaired source frame, without inferring music."""
    if interpretation is None or original is None or interpretation is original:
        return interpretation
    fields = ('next_application_base_ngen', 'next_bass_ngen')
    old = original.native_input
    if not any(old.get(field) is not None for field in fields):
        return interpretation
    def frame(item):
        return item.source_local_tonic_ngen - tables.class_ngen(tables.mode_tonic(item.mode))
    delta = frame(original) - frame(interpretation)
    native = dict(interpretation.native_input)
    native.update({field: None if old.get(field) is None else old[field] + delta for field in fields})
    if native == interpretation.native_input:
        return interpretation
    from tools.tims_to_melo.chord_evidence import input_from_record
    from tools.chord_normalizer.normalize import normalize
    result = interpretation.normalizer_result
    # A source refusal is evidence; contextualization must not erase it.
    if result.get('kind') in {'Named', 'DocumentedUnknown'}:
        result = dataclasses.asdict(normalize(input_from_record(native)))
    status = interpretation.function_status
    if status in {*KERNEL_RULE_STATUS.values(), NOTE_LIST_STATUS, 'shape_root_not_stated'}:
        status = NOTE_LIST_STATUS if result.get('kind') == 'DocumentedUnknown' else KERNEL_RULE_STATUS.get(result.get('shape_root_from'), status)
    return dataclasses.replace(interpretation, native_input=native, normalizer_result=result, function_status=status)


def name_chord(
    neighbourhood: ChordNeighbourhood,
    evidence: NamingEvidence,
) -> NamingOutcome:
    """Run the one ordered naming cascade for the current seam chord."""
    chord = neighbourhood.current
    interpretation = chord.interpretation
    score = evidence.score
    markers = dict(score.markers()) if score is not None else {}
    counters: dict[str, int] = {}
    attempted: list[str] = []
    adopted = evidence.adjudications
    surface = None if adopted is None else adopted.surfaces.get(chord.location)

    if interpretation is not None:
        attempted.append(ROUTE_AS_WRITTEN)
    interpretation = _merge_result(
        score.surface(chord, surface) if score is not None else None,
        interpretation,
        markers,
        counters,
    )
    if any(key.startswith("adjudicated_surface_frame_shift:") for key in counters):
        attempted.append(ROUTE_ADJUDICATED_FRAME_SHIFT)
    elif any(key.startswith("adjudicated_source_surface:") for key in counters):
        attempted.append(ROUTE_ADJUDICATED_SOURCE_SURFACE)

    symmetric = score.symmetric(chord) if score is not None else None
    interpretation = _merge_result(symmetric, interpretation, markers, counters)
    if symmetric is None:
        interpretation = _merge_result(
            score.field_spelling(chord) if score is not None else None,
            interpretation,
            markers,
            counters,
        )

    event_adoption = None if adopted is None else adopted.event_adoptions.get(chord.location)
    recentered = score.recenter(chord, event_adoption) if score is not None else None
    interpretation = _merge_result(recentered, interpretation, markers, counters)
    if recentered is not None:
        attempted.append(ROUTE_RECENTRED_TONICIZATION)
    else:
        interpretation = _merge_result(
            score.respell(neighbourhood) if score is not None else None,
            interpretation,
            markers,
            counters,
        )

    reading = None if adopted is None else adopted.readings.get(chord.location)
    adopted_reading = (
        score.adopted_reading(chord, reading)
        if score is not None and reading is not None
        else None
    )
    interpretation = _merge_result(
        adopted_reading, interpretation, markers, counters
    )
    if adopted_reading is not None:
        attempted.append(ROUTE_RENOTATED_READING)

    interpretation = _retain_next_context(interpretation, chord.interpretation)
    shape_root = (
        None if adopted is None else adopted.functional_shapes.get(chord.location)
    )
    if shape_root is not None and interpretation is not None:
        interpretation = _adopt_functional_shape(interpretation, shape_root)
        result_kind = interpretation.normalizer_result.get("kind", "unknown")
        counters[f"adjudicated_functional_shape:{result_kind}"] = 1
        attempted.append(ROUTE_ADJUDICATED_FUNCTIONAL_SHAPE)

    gated_unknown = bool(
        adopted is not None
        and chord.location in adopted.nonfunctional
        and chord.location in adopted.literature_locations
    )
    at_functional_gate = bool(
        interpretation is not None
        and (
            gated_unknown
            or interpretation.normalizer_result.get("kind") != "Named"
        )
    )
    if at_functional_gate:
        attempted.append(ROUTE_EXTENDED_FIELD)
        widened = functional_name_on_the_extended_field(interpretation)
        if gated_unknown and widened is not None and (
            widened["kind"] != "Named" or widened.get("shape_root_from") in KERNEL_RULE_STATUS
        ):
            # Literature documents that the chord has no function here: a
            # Kernel rule's choice of shape root does not overrule the source.
            widened = None
        if widened is not None:
            interpretation = dataclasses.replace(
                interpretation,
                normalizer_result=widened,
                naming_field="extended",
                function_status=(
                    NOTE_LIST_STATUS
                    if widened["kind"] == "DocumentedUnknown"
                    else KERNEL_RULE_STATUS.get(widened.get("shape_root_from"), interpretation.function_status)
                ),
            )
            counter = f"extended_field:{widened['kind']}"
            counters[counter] = counters.get(counter, 0) + 1
        attempted.append(ROUTE_DOCUMENTED_UNKNOWN)
        if gated_unknown and widened is None:
            nonfunctional = documented_nonfunctional_result(interpretation)
            if nonfunctional is not None:
                interpretation = dataclasses.replace(
                    interpretation,
                    normalizer_result=nonfunctional,
                    naming_field="extended",
                )
                counters["documented_nonfunctional:Named"] = (
                    counters.get("documented_nonfunctional:Named", 0) + 1
                )

    if interpretation is not None and interpretation.normalizer_result.get("kind") != "Named":
        interpretation = _merge_result(
            score.alignment(chord) if score is not None else None,
            interpretation,
            markers,
            counters,
        )
    if interpretation is not None and interpretation.normalizer_result.get("kind") != "Named":
        interpretation = _merge_result(
            score.arpeggiation(chord) if score is not None else None,
            interpretation,
            markers,
            counters,
        )

    interpretation = _retain_next_context(interpretation, chord.interpretation)
    if markers.get("_melo_uniform_displacement_conflict"):
        if adopted is not None and displacement_is_resolved(
            chord.location, adopted.displacement_resolved
        ):
            markers.pop("_melo_uniform_displacement_conflict", None)
            markers["_melo_displacement_resolved_by_evidence"] = "true"
            counters["uniform_displacement:resolved_by_evidence"] = (
                counters.get("uniform_displacement:resolved_by_evidence", 0) + 1
            )
        else:
            counters["uniform_displacement:awaiting_consultation"] = (
                counters.get("uniform_displacement:awaiting_consultation", 0) + 1
            )
    selected_route = None
    if interpretation is not None and interpretation.normalizer_result.get("kind") in {"Named", "DocumentedUnknown"}:
        if interpretation.normalizer_result.get("kind") == "DocumentedUnknown":
            selected_route = ROUTE_DOCUMENTED_UNKNOWN
        elif counters.get("documented_nonfunctional:Named"):
            selected_route = ROUTE_DOCUMENTED_UNKNOWN
        elif counters.get("extended_field:Named"):
            selected_route = ROUTE_EXTENDED_FIELD
        elif any(key.startswith("adjudicated_functional_shape:") for key in counters):
            selected_route = ROUTE_ADJUDICATED_FUNCTIONAL_SHAPE
        elif any(key.startswith("adjudicated_source_surface:") for key in counters):
            selected_route = ROUTE_ADJUDICATED_SOURCE_SURFACE
        else:
            selected_route = next(
                (
                    route
                    for route in reversed(attempted)
                    if route not in {ROUTE_EXTENDED_FIELD, ROUTE_DOCUMENTED_UNKNOWN}
                ),
                None,
            )
    return NamingOutcome(
        interpretation, markers, counters, tuple(attempted), selected_route
    )


def build_adopted_evidence(
    adjudication_payload: Mapping[str, Any] | None,
    *,
    counts: MutableMapping[str, int] | None = None,
) -> AdoptedEvidence:
    """Index the adopted adjudications the naming rules consult."""
    adopted_surfaces: dict[str, Mapping[str, Any]] = {}
    adopted_event_resolutions: set[str] = set()
    adopted_event_adoptions: dict[str, Mapping[str, Any]] = {}
    adopted_readings: dict[str, Mapping[str, Any]] = {}
    adopted_nonfunctional: set[str] = set()
    adopted_functional_shapes: dict[str, str] = {}
    adopted_modes: dict[str, str] = {}
    literature_locations: set[str] = set()
    engraving_locations: set[str] = set()
    decreed_drop_locations: set[str] = set()
    displacement_resolved_locations: set[str] = set()
    if adjudication_payload is not None:
        from tools.check_tims_to_melo_data import validate_adjudication_entry

        adjudication_entries = adjudication_payload.get("entries", [])
        adjudication_errors: list[str] = []
        for index, adjudication in enumerate(adjudication_entries):
            validate_adjudication_entry(
                adjudication, f"adjudications[{index}]", adjudication_errors
            )
        if adjudication_errors:
            raise ValueError(
                "malformed adjudications: " + "; ".join(adjudication_errors)
            )
        seen_adoptions: dict[tuple[str, str], str] = {}
        for adjudication in adjudication_entries:
            adopts = adjudication.get("adopts") or {}
            location = str((adjudication.get("attach") or {}).get("source_location") or "")
            kind = str(adopts.get("kind") or "")
            if not location or not kind:
                continue
            semantic_kind = "surface" if kind in {"score_surface", "source_surface"} else kind
            key = (location, semantic_kind)
            if key in seen_adoptions:
                raise ValueError(
                    "duplicate adopted evidence for "
                    f"{location} and {semantic_kind}: "
                    f"{seen_adoptions[key]}, {adjudication.get('adjudication_id')}"
                )
            seen_adoptions[key] = str(adjudication.get("adjudication_id"))
        for adjudication in adjudication_entries:
            if adjudication.get("source_kind") == "authoritative_engraving":
                engraved_location = (adjudication.get("attach") or {}).get(
                    "source_location"
                )
                if engraved_location:
                    engraving_locations.add(str(engraved_location))
            if (
                adjudication.get("source_kind") == "owner_decision"
                and adjudication.get("status") == "adopted"
                and (adjudication.get("adopts") or {}).get("kind") == "score_surface"
                and (adjudication.get("adopts") or {}).get("dropped_members_relative")
            ):
                decreed_location = (adjudication.get("attach") or {}).get(
                    "source_location"
                )
                if decreed_location:
                    decreed_drop_locations.add(str(decreed_location))
        for adjudication in adjudication_entries:
            if adjudication.get("source_kind") in {
                "authoritative_engraving",
                "corpus_note_table",
            } and adjudication.get("status") in {"adopted", "recorded"}:
                resolved_location = (adjudication.get("attach") or {}).get(
                    "source_location"
                )
                if resolved_location:
                    displacement_resolved_locations.add(str(resolved_location))
            if adjudication.get("source_kind") in gating_literature_source_kinds():
                lit_location = (adjudication.get("attach") or {}).get("source_location")
                if lit_location:
                    literature_locations.add(str(lit_location))
            adopts = adjudication.get("adopts")
            location = (adjudication.get("attach") or {}).get("source_location")
            if not adopts or not location:
                continue
            if adopts.get("kind") in {"score_surface", "source_surface"}:
                if not dropped_member_surface_is_authorized(
                    str(location), adopts, engraving_locations, decreed_drop_locations
                ):
                    if counts is not None:
                        counts["dropped_member_surface_refused_without_engraving"] += 1
                    continue
                adopted_surfaces[str(location)] = adopts
            elif adopts.get("kind") == "tonal_event_tonicization":
                adopted_event_resolutions.add(str(location))
                adopted_event_adoptions[str(location)] = adopts
            elif adopts.get("kind") == "renotated_reading":
                adopted_readings[str(location)] = adopts
            elif adopts.get("kind") == "documented_nonfunctional":
                adopted_nonfunctional.add(str(location))
            elif adopts.get("kind") == "functional_shape":
                adopted_functional_shapes[str(location)] = str(adopts["shape_root"])
            elif adopts.get("kind") == "mode":
                adopted_modes[str(location)] = str(adopts["mode"])
    return AdoptedEvidence(
        surfaces=adopted_surfaces,
        readings=adopted_readings,
        event_adoptions=adopted_event_adoptions,
        event_resolutions=adopted_event_resolutions,
        nonfunctional=adopted_nonfunctional,
        literature_locations=literature_locations,
        displacement_resolved=displacement_resolved_locations,
        functional_shapes=adopted_functional_shapes,
        modes=adopted_modes,
    )
