# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""One source-neutral evidence boundary for analytical and performed chords.

Readers decode source coordinates and timing; this module alone assembles
declared membership, partitions observations and selects the performed bass.
Naming and modal degrees remain delegated to the existing naming authority.
No harmonic function is inferred from a note snapshot or a character-count tie.
"""

from __future__ import annotations

from dataclasses import asdict, dataclass, replace
from fractions import Fraction
from functools import lru_cache
import bisect
import json
import math
from typing import Any, Iterable, Mapping

from tools.chord_normalizer import construct, grammar, tables
from tools.chord_normalizer.normalize import ChordInput, DocumentedUnknown, FunctionalStatement, Named, normalize


SCHEMA = "melo.chord-evidence.v1"


def complete_members(members: Iterable[int], additions: Iterable[int] = ()) -> tuple[int, ...]:
    """Preserve every declared tone, removing only exact duplicate identities."""
    values = tuple(dict.fromkeys((*members, *additions)))
    if any(not isinstance(value, int) or isinstance(value, bool) for value in values):
        raise ValueError("declared members must be integer note-class coordinates")
    return values


@dataclass(frozen=True)
class AnalysisSpan:
    identifier: str
    start: Fraction
    end: Fraction
    chord: ChordInput
    source: Mapping[str, Any]
    added_members: tuple[int, ...] = ()
    construction_choice: Mapping[str, Any] | None = None


@dataclass(frozen=True)
class ObservedNote:
    identifier: str
    start: Fraction
    end: Fraction
    n_gen: int
    n_per: int | None
    height: float


class ObservationIndex:
    """Reusable interval index; sustained notes beginning earlier stay visible."""

    def __init__(self, notes: Iterable[ObservedNote]):
        self.notes = tuple(sorted(notes, key=lambda note: (note.start, note.end, note.identifier)))
        self.starts = tuple(note.start for note in self.notes)
        latest = Fraction(-10**30)
        ends = []
        for note in self.notes:
            if note.end <= note.start or not math.isfinite(note.height):
                raise ValueError("invalid observed note interval")
            latest = max(latest, note.end)
            ends.append(latest)
        self.ends = tuple(ends)

    def between(self, start: Fraction, end: Fraction) -> tuple[ObservedNote, ...]:
        lower = bisect.bisect_right(self.ends, start)
        upper = bisect.bisect_left(self.starts, end)
        return tuple(note for note in self.notes[lower:upper] if note.end > start)


def input_from_record(record: Mapping[str, Any]) -> ChordInput:
    """Restore explicit naming input without consulting an older name string."""
    values = dict(record)
    values["notes_ngen"] = tuple(values["notes_ngen"])
    function = values.get("function")
    if function is not None:
        values["function"] = FunctionalStatement(**function)
    return ChordInput(**values)


def _json_value(value: Any) -> Any:
    if isinstance(value, Fraction):
        return str(value)
    if isinstance(value, Mapping):
        return {str(key): _json_value(item) for key, item in value.items()}
    if isinstance(value, (tuple, list)):
        return [_json_value(item) for item in value]
    return value


@lru_cache(maxsize=65536)
def _normalize_json(native_json: str):
    with tables.extended_field():
        return normalize(input_from_record(json.loads(native_json)))


def _normalize(chord: ChordInput):
    return _normalize_json(json.dumps(asdict(chord), sort_keys=True, separators=(",", ":")))


def construction_choice(name: str | None, basis: str) -> dict[str, str] | None:
    """Capture a selected construction explicitly at production/migration time."""
    if not name or name.startswith("?@"):
        return None
    with tables.extended_field():
        parsed = grammar.parse(name)
    if isinstance(parsed.identity, grammar.TertianIdentity):
        return {"shape_root": parsed.identity.shape_root, "basis": basis}
    return None


def name_input(chord: ChordInput, choice: Mapping[str, Any] | None = None) -> dict[str, Any]:
    """Name explicit evidence, preserving a recorded selection only when valid.

The unrestricted normalizer still reports an unresolved functional shape.
A recorded prior construction is not relabelled as a published analytical claim.
"""
    with tables.extended_field():
        result = _normalize(chord)
        unrestricted = asdict(result)
        selected = None
        # The notes and the source leave the shape root open when the Kernel
        # answers with a rule-given name or with the `?@` note-list name.
        open_shape_root = isinstance(result, DocumentedUnknown) or (isinstance(result, Named) and result.chosen_by_rule)
        automatic = choice is not None and str(choice.get("basis", "")).startswith("kernel_rule:")
        if open_shape_root and choice is not None and not automatic:
            shape = choice.get("shape_root")
            if shape not in result.candidates or not choice.get("basis"):
                raise ValueError("recorded construction choice is not supported by this evidence")
            result = _normalize(replace(chord, function=FunctionalStatement(str(shape))))
            selected = dict(choice)
        # A result with folds names a different chord, one with a note shifted
        # by twelve fifths. It is not a name of this chord.
        exact = isinstance(result, Named) and result.folds == 0
        # The `?@` note-list name is a name of the chord; it has no shape root to record.
        note_list = isinstance(result, DocumentedUnknown) and result.folds == 0
        if not exact:
            selected = None
        if exact:
            parsed = grammar.parse(result.name)
            if isinstance(parsed.identity, grammar.TertianIdentity) and selected is None:
                selected = {
                    "shape_root": parsed.identity.shape_root,
                    "basis": "declared_function" if chord.function and (
                        chord.function.shape_root or chord.function.borrowed_from_mode
                    ) else f"kernel_rule:{result.shape_root_from}" if result.chosen_by_rule
                    else "unique_normalizer_result",
                }
        if automatic and selected != dict(choice):
            raise ValueError("recorded Kernel choice no longer matches current naming rules")
        return {
            "native_input": _json_value(asdict(chord)),
            "result": _json_value(asdict(result)),
            "unrestricted_result": _json_value(unrestricted),
            "name": result.name if exact or note_list else None,
            "identity": result.identity if exact else result.name if note_list else None,
            "construction_choice": selected,
        }


def _observed_points(notes: Iterable[ObservedNote]) -> list[dict[str, Any]]:
    points = {(note.n_per, note.n_gen, note.height) for note in notes}
    return [dict(n_per=period, n_gen=generator, height=height)
            for period, generator, height in sorted(points, key=lambda p: (p[2], p[1], str(p[0])))]


def process_evidence(span: AnalysisSpan, notes: Iterable[ObservedNote] | ObservationIndex | None) -> dict[str, Any]:
    """Return one analytical record and its complete performed interval sequence."""
    start, end = Fraction(span.start), Fraction(span.end)
    if not span.identifier or end <= start:
        raise ValueError("an analysis span requires an identifier and a positive ordered interval")
    members = complete_members(span.chord.notes_ngen, span.added_members)
    chord = replace(span.chord, notes_ngen=members)
    analysis = {
        "id": span.identifier, "offset": str(start), "duration": str(end - start),
        "source": _json_value(span.source), "declared_members": list(span.chord.notes_ngen),
        "declared_additions": list(span.added_members), "bass_basis": "source_declared",
        **name_input(chord, span.construction_choice),
    }
    output = {"schema": SCHEMA, "analysis": analysis,
              "observation_status": "unavailable" if notes is None else "score_observed", "performed": []}
    if notes is None:
        return output
    if isinstance(notes, ObservationIndex):
        notes = notes.between(start, end)
    overlapping = []
    for note in notes:
        if note.end <= note.start or not math.isfinite(note.height):
            raise ValueError("observed notes require a positive duration and finite sounding order")
        if min(end, note.end) > max(start, note.start):
            overlapping.append(note)
    boundaries = sorted({start, end, *(max(start, note.start) for note in overlapping),
                         *(min(end, note.end) for note in overlapping)})
    for left, right in zip(boundaries, boundaries[1:]):
        active = [note for note in overlapping if note.start <= left < note.end]
        points = _observed_points(active)
        observed_members = sorted({point["n_gen"] for point in points})
        bass = None if not points else points[0]["n_gen"]
        root = chord.analytical_root_ngen
        function = chord.function
        inherited = analysis["construction_choice"]
        if function is None and inherited is not None:
            function = FunctionalStatement(inherited["shape_root"])
        base = chord.application_base_ngen
        if base not in observed_members and base != root:
            base = root
        performed_input = replace(chord, notes_ngen=tuple(observed_members), bass_ngen=bass,
            analytical_root_sounded=(root in observed_members) if root is not None else True,
            application_base_ngen=base, function=function)
        # An observed spelling is evidence, not an invitation to substitute an
        # enharmonic class at the naming namespace boundary. Keep it and return
        # the normalizer's explicit out-of-scope result instead of a false name.
        with tables.extended_field():
            outside = sorted({value for value in (*observed_members, root, base)
                              if value is not None and not tables.in_scope(value)})
        if outside:
            performed_input = replace(performed_input, out_of_scope_reason=
                "note-class-namespace")
        named = name_input(performed_input) if points else {
            "native_input": _json_value(asdict(performed_input)), "result": {"kind": "Silent"},
            "unrestricted_result": {"kind": "Silent"}, "name": None, "identity": None,
            "construction_choice": None,
        }
        status = "score_observed" if points else "silent"
        event = {
            "id": f"{span.identifier}@{left}:{right}", "analysis_id": span.identifier,
            "offset": str(left), "duration": str(right - left), "observation_status": status,
            "member_ngens": observed_members, "bass_ngen": bass,
            "analytical_root_ngen": root, "analytical_root_sounded": performed_input.analytical_root_sounded,
            "name": named["name"], "identity": named["identity"], "result": named["result"],
            "construction_choice": named["construction_choice"],
        }
        event["evidence"] = {
            "schema": SCHEMA, "analysis": analysis,
            "interval": {"offset": str(left), "duration": str(right - left)},
            "observation": {"status": status, "notes": points, "bass_ngen": bass},
            "naming": named,
            "function_basis": "inherited_analysis_construction" if function is not chord.function else "source_declared",
            "disagreements": {
                "declared_only_members": sorted(set(members) - set(observed_members)),
                "observed_only_members": sorted(set(observed_members) - set(members)),
                "bass_differs": bool(points and chord.bass_ngen is not None and bass != chord.bass_ngen),
            },
        }
        previous = output["performed"][-1] if output["performed"] else None
        if previous and previous["evidence"]["observation"] == event["evidence"]["observation"]:
            previous["duration"] = str(right - Fraction(previous["offset"]))
            previous["id"] = f"{span.identifier}@{previous['offset']}:{right}"
            previous["evidence"]["interval"]["duration"] = previous["duration"]
        else:
            output["performed"].append(event)
    return output


def harmonic_event(sequence: Mapping[str, Any]) -> dict[str, Any]:
    """One display event for the established harmony, with its full note timeline.

    Performed intervals remain evidence; they never create harmonic boundaries.
    """
    analysis = sequence["analysis"]
    naming = {key: analysis[key] for key in (
        "native_input", "result", "unrestricted_result", "name", "identity", "construction_choice")}
    proof = {
        "schema": SCHEMA, "analysis": analysis,
        "interval": {"offset": analysis["offset"], "duration": analysis["duration"]},
        "naming": naming, "observation_status": sequence["observation_status"],
        "observations": [{"interval": event["evidence"]["interval"],
                          "observation": event["evidence"]["observation"]}
                         for event in sequence["performed"]],
    }
    native = naming["native_input"]
    return {
        "id": analysis["id"], "analysis_id": analysis["id"],
        **proof["interval"], "observation_status": sequence["observation_status"],
        "name": naming["name"], "identity": naming["identity"], "result": naming["result"],
        "member_ngens": native["notes_ngen"], "bass_ngen": native["bass_ngen"],
        "analytical_root_ngen": native["analytical_root_ngen"], "evidence": proof,
    }


def _validate_harmonic_evidence(evidence, expected_name):
    analysis = evidence["analysis"]
    naming = evidence["naming"]
    if evidence["interval"] != {"offset": analysis["offset"], "duration": analysis["duration"]}:
        raise ValueError("harmonic display must cover the established analytical span")
    for key in ("native_input", "name", "identity", "result", "construction_choice"):
        if naming[key] != analysis[key]:
            raise ValueError("harmonic name differs from its analytical derivation")
    chord = input_from_record(naming["native_input"])
    named = name_input(chord, naming.get("construction_choice"))
    if named["name"] != naming["name"] or named["result"] != naming["result"]:
        raise ValueError("harmonic name cannot be regenerated from its analysis")
    if expected_name is not None and expected_name != naming["name"]:
        raise ValueError("displayed name disagrees with harmonic analysis")
    at = Fraction(analysis["offset"])
    end = at + Fraction(analysis["duration"])
    if evidence["observation_status"] == "unavailable":
        if evidence["observations"]:
            raise ValueError("unavailable observations cannot claim intervals")
        return
    if evidence["observation_status"] != "score_observed":
        raise ValueError("unknown harmonic observation status")
    for item in evidence["observations"]:
        interval, observed = item["interval"], item["observation"]
        if Fraction(interval["offset"]) != at or Fraction(interval["duration"]) <= 0:
            raise ValueError("harmonic observations must cover the span without gaps or overlaps")
        points = observed["notes"]
        if any(not math.isfinite(p["height"]) for p in points):
            raise ValueError("observed sounding order must be finite")
        if observed["status"] != ("score_observed" if points else "silent"):
            raise ValueError("observation status disagrees with notes")
        bass = min(points, key=lambda p: (p["height"], p["n_gen"], str(p["n_per"])))['n_gen'] if points else None
        if observed["bass_ngen"] != bass:
            raise ValueError("observation bass differs from lowest observed note")
        at += Fraction(interval["duration"])
    if at != end:
        raise ValueError("harmonic observations must cover the complete analytical span")


def validate_evidence(evidence: Mapping[str, Any], *, expected_name: str | None = None) -> None:
    """Reject internally inconsistent derivation, independently of transport."""
    if evidence.get("schema") != SCHEMA:
        raise ValueError("unknown chord evidence schema")
    interval = evidence["interval"]
    start, duration = Fraction(interval["offset"]), Fraction(interval["duration"])
    analysis = evidence["analysis"]
    analysis_start = Fraction(analysis["offset"])
    if duration <= 0 or start < analysis_start or start + duration > analysis_start + Fraction(analysis["duration"]):
        raise ValueError("performed interval falls outside its analytical span")
    declared = complete_members(analysis["declared_members"], analysis["declared_additions"])
    if set(declared) != set(analysis["native_input"]["notes_ngen"]):
        raise ValueError("analytical membership disagrees with its declarations")
    if "observations" in evidence:
        _validate_harmonic_evidence(evidence, expected_name)
        return
    observation = evidence["observation"]
    points = observation["notes"]
    if any(not math.isfinite(point["height"]) for point in points):
        raise ValueError("observed sounding order must be finite")
    if observation["status"] != ("score_observed" if points else "silent"):
        raise ValueError("observation status disagrees with its notes")
    chord = input_from_record(evidence["naming"]["native_input"])
    if chord.analytical_root_ngen is not None and chord.analytical_root_sounded != (
        chord.analytical_root_ngen in {point["n_gen"] for point in points}
    ):
        raise ValueError("sounded-root assertion disagrees with the observed notes")
    members = {point["n_gen"] for point in points}
    if members != set(chord.notes_ngen):
        raise ValueError("naming membership disagrees with observed notes")
    bass = min(points, key=lambda point: (point["height"], point["n_gen"], str(point["n_per"])))['n_gen'] if points else None
    if bass != observation["bass_ngen"] or bass != chord.bass_ngen:
        raise ValueError("naming bass disagrees with the lowest observed note")
    if not points:
        if observation["status"] != "silent" or evidence["naming"]["name"] is not None or expected_name is not None:
            raise ValueError("a silent interval cannot claim a performed chord name")
        return
    named = name_input(chord, evidence["naming"].get("construction_choice"))
    if named["name"] != evidence["naming"]["name"] or named["result"] != evidence["naming"]["result"]:
        raise ValueError("stored name or result cannot be regenerated from its evidence")
    if expected_name is not None and expected_name != named["name"]:
        raise ValueError("displayed name disagrees with its derivation")
    if named["name"] is not None:
        with tables.extended_field():
            realized = construct.realize(grammar.parse(named["name"]))
        if realized.sounded != frozenset(members) or realized.bass != bass:
            raise ValueError("name does not reconstruct the observed chord")


def evidence_json(evidence: Mapping[str, Any]) -> str:
    validate_evidence(evidence)
    return json.dumps(evidence, ensure_ascii=False, separators=(",", ":"), sort_keys=True)


def validate_sequence(sequence: Mapping[str, Any]) -> None:
    """Check complete interval coverage as well as every individual derivation."""
    if sequence.get("schema") != SCHEMA:
        raise ValueError("unknown chord evidence schema")
    analysis = sequence["analysis"]
    at = Fraction(analysis["offset"])
    end = at + Fraction(analysis["duration"])
    if sequence["observation_status"] == "unavailable":
        if sequence["performed"]:
            raise ValueError("unavailable observations cannot claim performed intervals")
        return
    if sequence["observation_status"] != "score_observed":
        raise ValueError("unknown observation status")
    for event in sequence["performed"]:
        evidence = event["evidence"]
        if Fraction(event["offset"]) != at or Fraction(event["duration"]) <= 0:
            raise ValueError("performed intervals leave a gap or overlap")
        if evidence["analysis"] != analysis or event["analysis_id"] != analysis["id"]:
            raise ValueError("performed interval points to a different analysis")
        if evidence["interval"] != {"offset": event["offset"], "duration": event["duration"]}:
            raise ValueError("interval carrier differs from event")
        if event["name"] != evidence["naming"]["name"] or event["result"] != evidence["naming"]["result"]:
            raise ValueError("event naming differs from its derivation")
        validate_evidence(evidence, expected_name=event["name"])
        at += Fraction(event["duration"])
    if at != end:
        raise ValueError("performed evidence does not cover the complete analytical span")
