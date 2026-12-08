#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Dispose one chord at a time through an explicit, ordered pipeline of stages.

Owner instruction of 2026-08-07: this tool is launched by, and runs inside, an
artificial intelligence that can supply judgement on particular sub-tasks. Its
job is therefore NOT to make musical judgements. Its job is to get the logical
flow of control right, so that the naming rules fire in the correct and proper
order, each gathering the evidence it needs and storing what it learns where
later rules can use it.

The order is the deliverable. It is written out here, it is the literal order
of `PIPELINE` below, and `tools/tests/test_tims_to_melo_dispose.py` tests it.

1. `gather_staff_facts`. What the score sounds inside the chord's annotated
   span and just beside it, the data-chain audit's verdict on the chord, and
   whether the sounding set yields a determinate vertical at all. Nothing
   downstream may proceed on an undetermined surface, because a name is a
   claim about notes (`data-chain-audit.md`; the staff-first principle of the
   residue walk of 2026-08-06).

2. `compare_expansion_to_staff`. Compare the label's machine expansion — the
   note classes a Roman-numeral label mechanically expands to — against those
   staff facts, so that a corrupt expansion is caught before it can poison
   everything after it. A note class is a position on the stack of fifths, so
   it has exactly two chromatic-semitone neighbours (a chromatic semitone is
   the augmented unison, written A1), at seven chain positions on each side,
   and no others. A PITCH class is a different thing and has different
   neighbours, so the two must never be interchanged here. The note-class
   comparison is implemented once, in `note_class_counterpart`, and every later
   stage uses that one implementation.

3. `detect_unencoded_evidence`. Engraving inspections and literature findings
   live in report files, while the conversion pipeline can only see
   adjudication records. This stage detects the state "evidence exists in the
   project's files but no record carries it" and surfaces it as an actionable
   finding rather than as a silence (owner instruction, 2026-08-07).

4. `apply_surface_repairs`. Apply the surface repairs in their established
   precedence: an adopted score surface first, then the staff-derived repairs
   — the member's own spelling where it sounds in the span, the unique
   spelling of its pitch class where it sounds enharmonically, its own
   spelling where it sounds only just beside the span (the alignment
   admission, owner decision 2a of 2026-08-05), and the unique
   chromatic-semitone neighbour class where its own class is absent (the
   Medtner substitution, owner decision 1a of 2026-08-05) — recording which
   authority supplied each member's membership. Where two repaired members
   land on one note class and every one of them got there by a
   pitch-preserving repair, the label has spelled one sounding note twice, the
   staff writes it once, and the surface is the set of distinct classes; where
   any of them got there by the neighbour substitution, which changes pitch,
   the surface is refused instead of silently merging two different pitches.

5. `attempt_functional_naming`. Try the functional namings in the order
   `convert_dcml.convert` applies them: the chord as it stands; then the frame
   an adopted score surface states for its own membership, which the owner
   adopted together with that membership; then re-centred on an established
   tonicization (owner decision 2a of 2026-08-05); then a re-notated reading
   (owner decision 1a of 2026-08-05); and last the 35-class chord-naming field
   (owner ruling of 2026-08-08), which is reached only where every route on the
   21-class inner field has already failed, so that a chord the inner field
   names keeps the name it has. A functional name, where available, always
   outranks the documented-unknown name, because canonical rule 17 makes `?@` a
   last resort that never competes with an available functional name.

6. `attempt_documented_unknown_name`. Only when no functional name is
   available, test the documented-unknown `?@` name against its own gates: a
   determinate surface with a known bass that is one of the members, every
   member inside the 35-class note field Fu to Tw (owner ruling, 2026-08-05),
   and recorded evidence of the looking. Per the owner ruling of 2026-08-07, a
   diligent recorded search that found silence warrants the name exactly as
   published testimony does, the primary meaning of the name being the
   analyst's own documented inability to assign a function.

7. `emit_honest_disposition`. If nothing has settled the chord, emit a
   disposition that names the failing condition — surface undetermined,
   evidence never gathered, evidence gathered but unencoded, no functional
   name and no recorded search, off-field member, unknown bass, or a pending
   owner design decision — never a bare refusal.

The artificial-intelligence seam. Some sub-tasks need judgement this tool
cannot supply: reading an engraving, judging whether a published passage
actually speaks to this chord, deciding whether two readings genuinely
conflict. The pipeline does not fake them. A stage that needs judgement emits
a structured judgement request naming the question, the evidence already
gathered, the specific artefact to consult, and what each possible answer
would imply for the disposition. The pipeline then either consults a supplied
answer file — so a run is reproducible and an answer given once is reused — or
halts that chord with the request attached. Answers are written back onto the
chord's evidence record, so later stages and later runs can use them.

Every stage is a small pure function of the chord's accumulated evidence
record and a read-only context. It returns that record enriched, plus a
disposition when it can settle the chord, plus any judgement requests it
raised. The record is JSON throughout, so a run is fully auditable.
"""

from __future__ import annotations

import argparse
import copy
import dataclasses
import hashlib
import json
import sys
from pathlib import Path
from typing import Any, Callable, Iterable, Mapping, Sequence

from tools.chord_normalizer import tables
from tools.tims_to_melo.naming_pipeline import (
    FUNCTIONAL_ROUTES,
    ROUTE_ADJUDICATED_FRAME_SHIFT,
    ROUTE_AS_WRITTEN,
    ROUTE_EXTENDED_FIELD,
    ROUTE_RECENTRED_TONICIZATION,
    ROUTE_RENOTATED_READING,
)

SCHEMA_VERSION = "melo-chord-disposition/v1"
REQUESTS_SCHEMA_VERSION = "melo-chord-disposition-judgement/v1"

# --------------------------------------------------------------------------
# The note-class comparison, implemented once
# --------------------------------------------------------------------------

#: A chromatic semitone (the augmented unison, A1) is seven perfect fifths.
CHROMATIC_SEMITONE_FIFTHS = 7
#: Two note classes are the same pitch class exactly when their positions on
#: the stack of fifths differ by a multiple of twelve (the enharmonic comma).
ENHARMONIC_COMMA_FIFTHS = 12

SOUNDS_EXACTLY = "sounds_exactly"
SOUNDS_ENHARMONICALLY = "sounds_enharmonically"
SOUNDS_BESIDE_SPAN = "sounds_beside_span"
SOUNDS_IN_ARPEGGIATION = "sounds_in_arpeggiation"
NEIGHBOUR_SUBSTITUTION = "chromatic_semitone_neighbour_substitution"
NEIGHBOUR_AMBIGUOUS = "chromatic_semitone_neighbour_ambiguous"
ENHARMONIC_AMBIGUOUS = "enharmonic_spelling_ambiguous"
NO_COUNTERPART = "no_staff_counterpart"

#: The membership authority a repaired member carries.
ADOPTED_SCORE_SURFACE = "adopted_score_surface"
STAFF_EXACT = "staff_exact"
STAFF_ENHARMONIC_RESPELLING = "staff_enharmonic_respelling"
ALIGNMENT_ADMISSION = "alignment_admission"
ARPEGGIATION_ADMISSION = "arpeggiation_admission"
STAFF_NEIGHBOUR_SUBSTITUTION = "staff_chromatic_semitone_neighbour_substitution"
LABEL_EXPANSION = "label_expansion"

#: How interpretive each membership authority is, least first. The surface as
#: a whole reports the most interpretive authority any of its members used.
_AUTHORITY_RANK = (
    ADOPTED_SCORE_SURFACE,
    STAFF_EXACT,
    STAFF_ENHARMONIC_RESPELLING,
    ALIGNMENT_ADMISSION,
    ARPEGGIATION_ADMISSION,
    STAFF_NEIGHBOUR_SUBSTITUTION,
)

_STATUS_TO_AUTHORITY = {
    SOUNDS_EXACTLY: STAFF_EXACT,
    SOUNDS_ENHARMONICALLY: STAFF_ENHARMONIC_RESPELLING,
    SOUNDS_BESIDE_SPAN: ALIGNMENT_ADMISSION,
    SOUNDS_IN_ARPEGGIATION: ARPEGGIATION_ADMISSION,
    NEIGHBOUR_SUBSTITUTION: STAFF_NEIGHBOUR_SUBSTITUTION,
}

#: The repairs that keep a member's own pitch. Sounding exactly keeps both the
#: pitch and the spelling; the enharmonic respelling, the alignment admission
#: and the arpeggiation admission keep the pitch and take the staff's spelling
#: of it. The chromatic-semitone neighbour substitution is absent from this set
#: on purpose, because it replaces a member with a different pitch.
PITCH_PRESERVING_AUTHORITIES = frozenset(
    {
        ADOPTED_SCORE_SURFACE,
        STAFF_EXACT,
        STAFF_ENHARMONIC_RESPELLING,
        ALIGNMENT_ADMISSION,
        ARPEGGIATION_ADMISSION,
    }
)


def collapse_pitch_preserving_duplicates(
    authorities: Sequence[Mapping[str, Any]]
) -> list[int] | None:
    """The distinct classes of a repaired surface, or None if it cannot have any.

    Two of a label's expanded members can land on one note class. That happens
    when the label spells one sounding note twice — two classes twelve
    stack-of-fifths positions apart are one pitch class respelled — while the
    staff writes that pitch once and spells it once. A surface is a set of note
    classes, so it cannot hold the class twice, and the question is what the
    collision means.

    Where every member that landed on the shared class did so by a
    pitch-preserving repair, the two labelled members are one sounding note:
    nothing is asserted that the score does not write, and nothing sounding is
    asserted absent, so the surface is the set of distinct classes. Where any
    of them arrived by the chromatic-semitone neighbour substitution, which
    replaces a member with a different pitch, collapsing would silently merge
    two different pitches into one, and the surface is refused instead.
    """
    adopted = [int(entry["adopted_ngen"]) for entry in authorities]
    distinct: list[int] = []
    for value in adopted:
        if value not in distinct:
            distinct.append(value)
    if len(distinct) == len(adopted):
        return distinct
    for entry in authorities:
        if adopted.count(int(entry["adopted_ngen"])) < 2:
            continue
        if entry["authority"] not in PITCH_PRESERVING_AUTHORITIES:
            return None
    return distinct


def chromatic_semitone_neighbours(ngen: int) -> tuple[int, int]:
    """The two note classes exactly one chromatic semitone from this one.

    A note class is a position on the stack of fifths, so its chromatic
    semitone (augmented unison) neighbours are the positions seven fifths
    below and seven fifths above it, and nothing else. The positions five
    fifths away are the diatonic-semitone (minor-second) neighbours, and the
    positions twelve fifths away are the same pitch class respelled; neither
    is a chromatic-semitone neighbour, and treating them as one is the defect
    corrected on 2026-08-06.
    """
    return (ngen - CHROMATIC_SEMITONE_FIFTHS, ngen + CHROMATIC_SEMITONE_FIFTHS)


def same_pitch_class(first: int, second: int) -> bool:
    """True when two note classes sound the same pitch under equal temperament."""
    return (first - second) % ENHARMONIC_COMMA_FIFTHS == 0


def note_class_name(ngen: int) -> str:
    """The 35-class chord-naming syllable at this stack-of-fifths position."""
    return tables.extended_class_name(ngen)


def note_class_counterpart(
    member: int,
    in_span: Iterable[int],
    beside_span: Iterable[int],
    in_arpeggiation: Iterable[int] = (),
) -> tuple[int | None, str]:
    """What the staff offers for one expanded member, and under what authority.

    The precedence is the one the corpus already uses (`residue-walk.md`):
    keep the member's own spelling where it sounds in the annotated span;
    substitute the unique spelling of its pitch class where it sounds
    enharmonically; keep its own spelling where it sounds only within one
    quarterbeat beside the span; keep it where it sounds only elsewhere inside
    one unbroken arpeggiation figure (`arpeggiation_admission.py`), because an
    arpeggio states a harmony across time rather than at an instant; and
    substitute the unique chromatic-semitone neighbour CLASS where its own
    class is absent. Every comparison here is a note-class comparison; none is
    a pitch-class comparison.

    The arpeggiation admission sits below the span and its one-quarterbeat
    margin deliberately: it reaches furthest, so it is the last of the
    pitch-preserving repairs to be consulted and the first to be given up.
    """
    span = set(in_span)
    beside = set(beside_span)
    arpeggiated = set(in_arpeggiation)
    if member in span:
        return member, SOUNDS_EXACTLY
    enharmonic_in_span = {value for value in span if same_pitch_class(value, member)}
    if len(enharmonic_in_span) == 1:
        return next(iter(enharmonic_in_span)), SOUNDS_ENHARMONICALLY
    if enharmonic_in_span:
        return None, ENHARMONIC_AMBIGUOUS
    if member in beside:
        return member, SOUNDS_BESIDE_SPAN
    enharmonic_beside = {value for value in beside if same_pitch_class(value, member)}
    if len(enharmonic_beside) == 1:
        return next(iter(enharmonic_beside)), SOUNDS_BESIDE_SPAN
    if enharmonic_beside:
        return None, ENHARMONIC_AMBIGUOUS
    if member in arpeggiated:
        return member, SOUNDS_IN_ARPEGGIATION
    enharmonic_arpeggiated = {
        value for value in arpeggiated if same_pitch_class(value, member)
    }
    if len(enharmonic_arpeggiated) == 1:
        return next(iter(enharmonic_arpeggiated)), SOUNDS_IN_ARPEGGIATION
    if enharmonic_arpeggiated:
        return None, ENHARMONIC_AMBIGUOUS
    # The neighbour substitution reads the annotated span and nothing else. The
    # alignment admission (owner decision 2a of 2026-08-05) admits a member's
    # OWN class, or the unique respelling of its own pitch class, from just
    # beside the span; the Medtner substitution (owner decision 1a of the same
    # day) replaces a member's class with a DIFFERENT class sounding in the
    # span. Applying both to one member would invent a note that neither rule
    # authorises, so the two repairs never compose.
    neighbours = chromatic_semitone_neighbours(member)
    sounding = [value for value in neighbours if value in span]
    if len(sounding) == 1:
        return sounding[0], NEIGHBOUR_SUBSTITUTION
    if sounding:
        return None, NEIGHBOUR_AMBIGUOUS
    return None, NO_COUNTERPART


# --------------------------------------------------------------------------
# The failing conditions an honest disposition may name
# --------------------------------------------------------------------------

SURFACE_UNDETERMINED = "surface_undetermined"
EVIDENCE_NEVER_GATHERED = "evidence_never_gathered"
EVIDENCE_GATHERED_BUT_UNENCODED = "evidence_gathered_but_unencoded"
NO_FUNCTIONAL_NAME_AND_NO_RECORDED_SEARCH = "no_functional_name_and_no_recorded_search"
OFF_FIELD_MEMBER = "off_field_member"
UNKNOWN_BASS = "unknown_bass"

FAILING_CONDITIONS = (
    SURFACE_UNDETERMINED,
    EVIDENCE_GATHERED_BUT_UNENCODED,
    EVIDENCE_NEVER_GATHERED,
    OFF_FIELD_MEMBER,
    UNKNOWN_BASS,
    NO_FUNCTIONAL_NAME_AND_NO_RECORDED_SEARCH,
)

#: Reporting priority, most informative first. An undetermined surface outranks
#: every evidence question, because a name is a claim about notes and there is
#: no point asking what the sources say about a chord whose notes are not known.
_CONDITION_PRIORITY = {name: index for index, name in enumerate(FAILING_CONDITIONS)}

FUNCTIONAL_NAME = "functional_name"
DOCUMENTED_UNKNOWN_NAME = "documented_unknown_name"

#: The adjudication source kinds whose presence at a chord's own location
#: satisfies rule 17's evidence gate. Recorded expert silence after a diligent
#: search gates the name exactly as positive published testimony does (owner
#: rulings of 2026-08-05 and 2026-08-07).
GATING_LITERATURE_SOURCE_KINDS = frozenset({"published_literature", "literature_silence"})
#: Source kinds that mean the evidence at this location has been encoded.
ENCODED_EVIDENCE_SOURCE_KINDS = GATING_LITERATURE_SOURCE_KINDS | {
    "authoritative_engraving"
}
HALT = "halt"
CONTINUE = "continue"

QUESTION_PASSAGE_SPEAKS_TO_CHORD = "passage_speaks_to_chord"
QUESTION_READINGS_GENUINELY_CONFLICT = "readings_genuinely_conflict"
QUESTION_SEARCH_WAS_DILIGENT = "search_was_diligent_and_recorded"


# --------------------------------------------------------------------------
# The accumulated evidence record and the read-only context
# --------------------------------------------------------------------------


def new_evidence(*, chord_id: str, source_location: str, label: str = "") -> dict:
    """A blank accumulated evidence record for one chord."""
    return {
        "schema_version": SCHEMA_VERSION,
        "chord_id": chord_id,
        "source_location": source_location,
        "label": label,
        "stages_run": [],
        "findings": [],
        "staff": {
            "in_span_ngen": [],
            "beside_span_ngen": [],
            "in_arpeggiation_ngen": [],
            "expansion_ngen": [],
            "published_root_ngen": None,
            "published_bass_ngen": None,
            "mode_tonic_ngen": 0,
            "audit_verdict": None,
            "determinate_vertical": False,
        },
        "expansion_comparison": {
            "members": [],
            "expansion_is_corrupt": False,
            "uniform_displacement_fifths": None,
        },
        "unencoded_evidence": {"artefacts": [], "encoded_source_kinds": [], "finding": None},
        "surface": {
            "established": False,
            "members_ngen": [],
            "bass_ngen": None,
            "authority": None,
            "member_authorities": [],
            "reason": None,
        },
        "naming": {"attempts": [], "would_name": None, "would_name_route": None},
        "documented_unknown": {"gates": {}, "name": None},
        "blocking_conditions": [],
        "judgement_requests": [],
        "judgement_answers": [],
        "disposition": None,
    }


@dataclasses.dataclass(frozen=True)
class DispositionContext:
    """Read-only lookups every stage may consult, and the judgement seams.

    `namer` and `nonfunctional_namer` are seams onto the existing converter, so
    that this tool orders the rules and never becomes a second naming
    authority. `judgement_answers` maps a request identifier to the answer an
    artificial intelligence or the owner supplied for it.
    """

    adjudications_by_location: Mapping[str, Sequence[Mapping[str, Any]]]
    artefact_mentions_by_location: Mapping[str, Sequence[Mapping[str, Any]]]
    judgement_answers: Mapping[str, Mapping[str, Any]]
    namer: Callable[[Mapping[str, Any], str], Mapping[str, Any] | None]
    nonfunctional_namer: Callable[[Mapping[str, Any]], str | None]

    def records_at(self, location: str) -> tuple[Mapping[str, Any], ...]:
        return tuple(self.adjudications_by_location.get(location, ()))

    def mentions_at(self, location: str) -> tuple[Mapping[str, Any], ...]:
        return tuple(self.artefact_mentions_by_location.get(location, ()))


@dataclasses.dataclass(frozen=True)
class StageOutcome:
    """What one stage returns: the enriched record, maybe a disposition."""

    evidence: dict
    disposition: dict | None = None
    requests: tuple[dict, ...] = ()


@dataclasses.dataclass(frozen=True)
class Stage:
    """One named step of the pipeline, with the ruling that justifies it."""

    name: str
    ruling: str
    run: Callable[[Mapping[str, Any], DispositionContext], StageOutcome]


def _enriched(evidence: Mapping[str, Any]) -> dict:
    """A deep copy a stage may write on without touching its input."""
    return copy.deepcopy(dict(evidence))


def _record_finding(evidence: dict, stage: str, finding: str, **detail: Any) -> None:
    evidence["findings"].append({"stage": stage, "finding": finding, **detail})


def _block(evidence: dict, stage: str, condition: str, detail: str) -> None:
    already = {entry["condition"] for entry in evidence["blocking_conditions"]}
    if condition not in already:
        evidence["blocking_conditions"].append(
            {"condition": condition, "stage": stage, "detail": detail}
        )


# --------------------------------------------------------------------------
# The judgement seam
# --------------------------------------------------------------------------


def judgement_request(
    *,
    evidence: Mapping[str, Any],
    stage: str,
    question_kind: str,
    question: str,
    artefact: Mapping[str, Any],
    implications: Mapping[str, str],
) -> dict:
    """A structured request for judgement this tool cannot supply itself.

    The request names the question, the evidence already gathered, the
    specific artefact to consult, and what each possible answer would imply
    for the chord's disposition. Its identifier is a stable digest of the
    chord, the stage, and the question, so an answer given once is reused on
    every later run.
    """
    digest_source = "|".join(
        [str(evidence.get("source_location", "")), stage, question_kind, question]
    )
    digest = hashlib.sha256(digest_source.encode("utf-8")).hexdigest()[:16]
    return {
        "request_id": f"jr:{digest}",
        "chord_id": evidence.get("chord_id"),
        "source_location": evidence.get("source_location"),
        "stage": stage,
        "question_kind": question_kind,
        "question": question,
        "artefact": dict(artefact),
        "implications": dict(implications),
        "evidence_so_far": {
            "source_location": evidence.get("source_location"),
            "label": evidence.get("label"),
            "staff": copy.deepcopy(dict(evidence.get("staff", {}))),
            "expansion_comparison": copy.deepcopy(
                dict(evidence.get("expansion_comparison", {}))
            ),
            "findings": copy.deepcopy(list(evidence.get("findings", []))),
        },
    }


def _ask(
    evidence: Mapping[str, Any],
    context: DispositionContext,
    **kwargs: Any,
) -> tuple[dict, dict | None]:
    """Raise a judgement request and consult the supplied answers for it."""
    request = judgement_request(evidence=evidence, **kwargs)
    answer = context.judgement_answers.get(request["request_id"])
    if answer is None:
        return request, None
    return request, {**dict(answer), "request_id": request["request_id"]}


def write_judgement_requests(path: Path, requests: Sequence[Mapping[str, Any]]) -> None:
    """Write pending requests in the same shape the answer file is read from."""
    payload = {
        "schema_version": REQUESTS_SCHEMA_VERSION,
        "requests": [dict(request) for request in requests],
        "answers": {},
    }
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=1) + "\n",
        encoding="utf-8",
    )


def load_judgement_answers(path: Path | None) -> dict[str, dict]:
    """Load answers by request identifier; a missing file supplies none."""
    if path is None or not Path(path).is_file():
        return {}
    payload = json.loads(Path(path).read_text(encoding="utf-8"))
    answers = payload.get("answers") or {}
    return {str(key): dict(value) for key, value in answers.items() if value}


# --------------------------------------------------------------------------
# Stage 1 — gather the staff facts
# --------------------------------------------------------------------------


def stage_gather_staff_facts(
    evidence: Mapping[str, Any], context: DispositionContext
) -> StageOutcome:
    """Assess what the score sounds, and whether it yields a determinate vertical."""
    enriched = _enriched(evidence)
    staff = enriched["staff"]
    in_span = sorted(set(staff.get("in_span_ngen") or []))
    beside = sorted(set(staff.get("beside_span_ngen") or []) | set(in_span))
    arpeggiated = sorted(set(staff.get("in_arpeggiation_ngen") or []) | set(beside))
    staff["in_span_ngen"] = in_span
    staff["beside_span_ngen"] = beside
    staff["in_arpeggiation_ngen"] = arpeggiated
    determinate = bool(in_span) or bool(beside)
    staff["determinate_vertical"] = determinate
    _record_finding(
        enriched,
        "gather_staff_facts",
        "staff_facts_gathered",
        sounding_in_span=len(in_span),
        sounding_beside_span=len(beside),
        sounding_in_arpeggiation=len(arpeggiated),
        audit_verdict=staff.get("audit_verdict"),
        determinate_vertical=determinate,
    )
    if not determinate:
        _block(
            enriched,
            "gather_staff_facts",
            SURFACE_UNDETERMINED,
            "the score sounds nothing in the annotated span or beside it, so there "
            "is no vertical for a name to be a claim about",
        )
    return StageOutcome(evidence=enriched)


# --------------------------------------------------------------------------
# Stage 2 — compare the label's expansion against the staff facts
# --------------------------------------------------------------------------


def stage_compare_expansion_to_staff(
    evidence: Mapping[str, Any], context: DispositionContext
) -> StageOutcome:
    """Catch a corrupt expansion before it can poison everything after it."""
    enriched = _enriched(evidence)
    staff = enriched["staff"]
    if not staff.get("determinate_vertical"):
        _record_finding(
            enriched,
            "compare_expansion_to_staff",
            "abstained_on_undetermined_surface",
        )
        return StageOutcome(evidence=enriched)
    in_span = set(staff.get("in_span_ngen") or [])
    beside = set(staff.get("beside_span_ngen") or []) | in_span
    arpeggiated = set(staff.get("in_arpeggiation_ngen") or []) | beside
    members: list[dict[str, Any]] = []
    displacements: list[int] = []
    for published in staff.get("expansion_ngen") or []:
        resolved, status = note_class_counterpart(
            published, in_span, beside, arpeggiated
        )
        members.append(
            {
                "published_ngen": published,
                "status": status,
                "staff_ngen": resolved,
                "chromatic_semitone_neighbours": list(
                    chromatic_semitone_neighbours(published)
                ),
            }
        )
        if resolved is not None:
            displacements.append(published - resolved)
    corrupt = any(
        member["status"]
        in {NEIGHBOUR_SUBSTITUTION, NEIGHBOUR_AMBIGUOUS, NO_COUNTERPART}
        for member in members
    )
    uniform = (
        displacements[0]
        if displacements and len(set(displacements)) == 1
        else None
    )
    enriched["expansion_comparison"] = {
        "members": members,
        "expansion_is_corrupt": corrupt,
        "uniform_displacement_fifths": uniform,
    }
    _record_finding(
        enriched,
        "compare_expansion_to_staff",
        "expansion_compared_by_note_class",
        expansion_is_corrupt=corrupt,
        uniform_displacement_fifths=uniform,
    )
    return StageOutcome(evidence=enriched)


# --------------------------------------------------------------------------
# Stage 3 — evidence gathered but never encoded
# --------------------------------------------------------------------------


def stage_detect_unencoded_evidence(
    evidence: Mapping[str, Any], context: DispositionContext
) -> StageOutcome:
    """Surface "the files hold evidence no record carries" as a finding."""
    enriched = _enriched(evidence)
    location = str(enriched["source_location"])
    records = context.records_at(location)
    encoded_kinds = sorted(
        {
            str(record.get("source_kind"))
            for record in records
            if record.get("source_kind") in ENCODED_EVIDENCE_SOURCE_KINDS
        }
    )
    mentions = [dict(mention) for mention in context.mentions_at(location)]
    enriched["unencoded_evidence"] = {
        "artefacts": mentions,
        "encoded_source_kinds": encoded_kinds,
        "finding": None,
    }
    if encoded_kinds:
        _record_finding(
            enriched,
            "detect_unencoded_evidence",
            "evidence_already_encoded",
            encoded_source_kinds=encoded_kinds,
        )
        return StageOutcome(evidence=enriched)
    if not mentions:
        enriched["unencoded_evidence"]["finding"] = EVIDENCE_NEVER_GATHERED
        _record_finding(
            enriched, "detect_unencoded_evidence", EVIDENCE_NEVER_GATHERED
        )
        _block(
            enriched,
            "detect_unencoded_evidence",
            EVIDENCE_NEVER_GATHERED,
            "no adjudication record and no report file speaks to this chord's "
            "location, so its silence is unexamined rather than verified",
        )
        return StageOutcome(evidence=enriched)
    # The state itself is the finding, and it is recorded before any judgement
    # is asked for: the pipeline has detected that the project's files hold
    # evidence at this location which no adjudication record carries.
    enriched["unencoded_evidence"]["finding"] = EVIDENCE_GATHERED_BUT_UNENCODED
    _record_finding(
        enriched,
        "detect_unencoded_evidence",
        EVIDENCE_GATHERED_BUT_UNENCODED,
        artefacts=len(mentions),
    )
    _block(
        enriched,
        "detect_unencoded_evidence",
        EVIDENCE_GATHERED_BUT_UNENCODED,
        "report files mention this chord's piece and measure while no "
        "adjudication record at this location carries what they found",
    )
    request, answer = _ask(
        enriched,
        context,
        stage="detect_unencoded_evidence",
        question_kind=QUESTION_PASSAGE_SPEAKS_TO_CHORD,
        question=(
            "Report files mention this chord's piece and measure, but no "
            "adjudication record at this location carries what they found. Read "
            "the named artefacts: do they actually state a finding about THIS "
            "chord — an engraving reading of its notes, or a published passage "
            "or recorded silence about its harmony?"
        ),
        artefact={"mentions": mentions},
        implications={
            "yes": (
                "the finding is real and unencoded; the chord's failing condition "
                "becomes evidence gathered but unencoded, and an adjudication "
                "record of the appropriate source kind should be authored so the "
                "conversion pipeline can see it"
            ),
            "no": (
                "the mentions do not speak to this chord; the chord's failing "
                "condition stays evidence never gathered"
            ),
        },
    )
    if answer is None:
        return StageOutcome(evidence=enriched, requests=(request,))
    enriched["judgement_answers"].append(answer)
    if str(answer.get("answer", "")).strip().lower() in {"yes", "true", "y"}:
        _record_finding(
            enriched,
            "detect_unencoded_evidence",
            "unencoded_evidence_confirmed_by_judgement",
            artefacts=len(mentions),
        )
        return StageOutcome(evidence=enriched)
    # The answer says the mentions do not speak to this chord, so the state is
    # downgraded: the looking has not, in fact, been done at this location.
    enriched["unencoded_evidence"]["finding"] = EVIDENCE_NEVER_GATHERED
    enriched["blocking_conditions"] = [
        entry
        for entry in enriched["blocking_conditions"]
        if entry["condition"] != EVIDENCE_GATHERED_BUT_UNENCODED
    ]
    _record_finding(enriched, "detect_unencoded_evidence", EVIDENCE_NEVER_GATHERED)
    _block(
        enriched,
        "detect_unencoded_evidence",
        EVIDENCE_NEVER_GATHERED,
        "a judgement answer states that the mentioning artefacts do not speak "
        "to this chord",
    )
    return StageOutcome(evidence=enriched)


# --------------------------------------------------------------------------
# Stage 4 — the surface repairs, in their established precedence
# --------------------------------------------------------------------------


def _adopted_score_surface(
    records: Sequence[Mapping[str, Any]]
) -> Mapping[str, Any] | None:
    for record in records:
        adopts = record.get("adopts") or {}
        if record.get("status") == "adopted" and adopts.get("kind") == "score_surface":
            return adopts
    return None


def stage_apply_surface_repairs(
    evidence: Mapping[str, Any], context: DispositionContext
) -> StageOutcome:
    """Establish the chord's membership, recording each member's authority."""
    enriched = _enriched(evidence)
    staff = enriched["staff"]
    if not staff.get("determinate_vertical"):
        enriched["surface"]["reason"] = SURFACE_UNDETERMINED
        _record_finding(
            enriched, "apply_surface_repairs", "abstained_on_undetermined_surface"
        )
        return StageOutcome(evidence=enriched)
    location = str(enriched["source_location"])
    mode_tonic = int(staff.get("mode_tonic_ngen") or 0)
    adopts = _adopted_score_surface(context.records_at(location))
    if adopts is not None:
        members = [int(value) + mode_tonic for value in adopts["members_relative"]]
        bass = (
            int(adopts["bass_relative"]) + mode_tonic
            if adopts.get("bass_relative") is not None
            else staff.get("published_bass_ngen")
        )
        # An adopted score surface is one owner-adopted record and may state its
        # own analytical root alongside its members and bass. The converter
        # reads all three (`adjudicated_surface_row`); so must this, or the root
        # is silently re-derived from the label and the chord names differently.
        root = (
            int(adopts["root_relative"]) + mode_tonic
            if adopts.get("root_relative") is not None
            else None
        )
        enriched["surface"] = {
            "established": True,
            "members_ngen": members,
            "bass_ngen": bass,
            "root_ngen": root,
            "authority": ADOPTED_SCORE_SURFACE,
            "member_authorities": [
                {"published_ngen": value, "adopted_ngen": value, "authority": ADOPTED_SCORE_SURFACE}
                for value in members
            ],
            "reason": None,
        }
        _record_finding(
            enriched,
            "apply_surface_repairs",
            "adopted_score_surface_applied",
            members=members,
        )
        return StageOutcome(evidence=enriched)

    in_span = set(staff.get("in_span_ngen") or [])
    beside = set(staff.get("beside_span_ngen") or []) | in_span
    arpeggiated = set(staff.get("in_arpeggiation_ngen") or []) | beside
    members: list[int] = []
    authorities: list[dict[str, Any]] = []
    failed: list[dict[str, Any]] = []
    for member in enriched["expansion_comparison"]["members"]:
        resolved = member["staff_ngen"]
        if resolved is None:
            failed.append(member)
            continue
        members.append(int(resolved))
        authorities.append(
            {
                "published_ngen": member["published_ngen"],
                "adopted_ngen": int(resolved),
                "authority": _STATUS_TO_AUTHORITY[member["status"]],
            }
        )
    if failed:
        reason = failed[0]["status"]
        enriched["surface"]["reason"] = reason
        _record_finding(
            enriched,
            "apply_surface_repairs",
            "surface_not_established",
            reason=reason,
            members_without_counterpart=[
                member["published_ngen"] for member in failed
            ],
        )
        if reason == NEIGHBOUR_AMBIGUOUS:
            request, answer = _ask(
                enriched,
                context,
                stage="apply_surface_repairs",
                question_kind=QUESTION_READINGS_GENUINELY_CONFLICT,
                question=(
                    "Both chromatic-semitone neighbours of an expanded member "
                    "sound, so the staff offers two candidate surfaces that are "
                    "different chords. Read the engraving for this measure: do "
                    "the two readings genuinely conflict, or does the printed "
                    "page select one of them?"
                ),
                artefact={
                    "measure_location": location,
                    "ambiguous_members": [
                        member["published_ngen"] for member in failed
                    ],
                },
                implications={
                    "conflict": (
                        "the surface stays unestablished and the chord refuses "
                        "for want of a determinate surface"
                    ),
                    "engraving_selects_one": (
                        "an authoritative-engraving adjudication should be "
                        "authored naming the selected class, after which the "
                        "surface establishes and naming may proceed"
                    ),
                },
            )
            if answer is None:
                _block(
                    enriched,
                    "apply_surface_repairs",
                    SURFACE_UNDETERMINED,
                    "two chromatic-semitone neighbour classes sound, so the two "
                    "candidate surfaces are different chords",
                )
                return StageOutcome(evidence=enriched, requests=(request,))
            enriched["judgement_answers"].append(answer)
        _block(
            enriched,
            "apply_surface_repairs",
            SURFACE_UNDETERMINED,
            f"no unique staff counterpart for every expanded member ({reason})",
        )
        return StageOutcome(evidence=enriched)
    if not members:
        enriched["surface"]["reason"] = "no_expansion"
        _block(
            enriched,
            "apply_surface_repairs",
            SURFACE_UNDETERMINED,
            "the label expands to no members at all",
        )
        return StageOutcome(evidence=enriched)
    if len(set(members)) != len(members):
        collapsed = collapse_pitch_preserving_duplicates(authorities)
        if collapsed is None:
            enriched["surface"]["reason"] = "duplicate_after_repair"
            _block(
                enriched,
                "apply_surface_repairs",
                SURFACE_UNDETERMINED,
                "two expanded members repair to the same note class, and at "
                "least one of them got there by the chromatic-semitone "
                "neighbour substitution, which changes pitch",
            )
            return StageOutcome(evidence=enriched)
        _record_finding(
            enriched,
            "apply_surface_repairs",
            "pitch_preserving_duplicate_collapsed",
            published_members=[entry["published_ngen"] for entry in authorities],
            distinct_members=collapsed,
        )
        members = collapsed
    published_bass = staff.get("published_bass_ngen")
    bass: int | None = None
    if published_bass is not None:
        for authority in authorities:
            if authority["published_ngen"] == published_bass:
                bass = authority["adopted_ngen"]
                break
        if bass is None:
            resolved, _status = note_class_counterpart(
                int(published_bass), in_span, beside, arpeggiated
            )
            bass = resolved
    enriched["surface"] = {
        "established": True,
        "members_ngen": members,
        "bass_ngen": bass,
        "authority": max(
            (entry["authority"] for entry in authorities),
            key=_AUTHORITY_RANK.index,
        ),
        "member_authorities": authorities,
        "reason": None,
    }
    _record_finding(
        enriched,
        "apply_surface_repairs",
        "staff_surface_rebuilt",
        members=members,
        authority=enriched["surface"]["authority"],
    )
    return StageOutcome(evidence=enriched)


# --------------------------------------------------------------------------
# Stage 5 — the functional namings, in order
# --------------------------------------------------------------------------


PUBLISHED_EXPANSION = "published_expansion"
REPAIRED_SURFACE = "repaired_surface"


#: Membership authorities that OUTRANK the published label rather than falling
#: back to it. An adopted score surface is an owner-adopted adjudication: it
#: replaces what the label states, so the label is not tried ahead of it. Every
#: other authority is a staff-derived repair, which is last-resort by nature.
AUTHORITIES_OUTRANKING_THE_LABEL = frozenset({ADOPTED_SCORE_SURFACE})


def _published_surface_view(enriched: dict) -> dict | None:
    """The chord as the label states it, before any staff-derived repair.

    Returns None when there is nothing to try separately: when the repair
    changed nothing, or when the surface rests on an authority that outranks
    the label instead of falling back to it.
    """
    published = sorted(set(enriched["staff"].get("expansion_ngen") or []))
    if not published:
        return None
    if enriched["surface"].get("authority") in AUTHORITIES_OUTRANKING_THE_LABEL:
        return None
    if sorted(set(enriched["surface"].get("members_ngen") or [])) == published:
        return None
    published_bass = enriched["staff"].get("published_bass_ngen")
    view = dict(enriched)
    view["surface"] = {
        **enriched["surface"],
        "members_ngen": published,
        "bass_ngen": (
            published_bass
            if published_bass is not None
            else enriched["surface"].get("bass_ngen")
        ),
    }
    return view


def stage_attempt_functional_naming(
    evidence: Mapping[str, Any], context: DispositionContext
) -> StageOutcome:
    """Name the chord, published surface first and repaired surface second.

    The routes are tried in order on the surface the label states. Only if none
    of them names it are they tried again on the surface the staff repairs
    produced.

    That order is part of the rules, not a preference about ordering. The staff
    repairs — the alignment admission and the chromatic-semitone neighbour
    substitution — are last-resort rules whose correctness depends on being
    reached only after ordinary naming has failed. Applied to a chord that
    already names, they fire wherever the annotated span happens to contain the
    other third, which suspensions, passing tones and a neighbouring chord
    bleeding into the one-quarterbeat margin make common. Monteverdi's Madrigal
    5-04a m. 74 is the plain case: the label states Do, So and Mi, the span
    sounds Me but not Mi, and substituting turns the major triad minor.
    """
    enriched = _enriched(evidence)
    published_view = _published_surface_view(enriched)
    candidates = [(PUBLISHED_EXPANSION, published_view)] if published_view else []
    candidates.append((REPAIRED_SURFACE, enriched))
    for surface_used, view in candidates:
        for route in FUNCTIONAL_ROUTES:
            result = context.namer(view, route)
            if result and result.get("name"):
                route = result.get("route") or route
                if result.get("kind") == "DocumentedUnknown":
                    enriched["naming"]["attempts"].append(dict(route=route, surface=surface_used,
                        result="named_note_list", name=result["name"]))
                    _record_finding(enriched, "attempt_functional_naming", "named_note_list",
                                    route=route, name=result["name"], surface=surface_used)
                    return StageOutcome(evidence=enriched, disposition=dict(
                        outcome="named", kind=DOCUMENTED_UNKNOWN_NAME, name=result["name"],
                        route=result.get("route"), surface_used=surface_used, failing_condition=None,
                        detail="The Kernel gives an exact note-list name; no shape root is established.",
                        stage="attempt_functional_naming",
                        warranted_records=_warranted_records(enriched, DOCUMENTED_UNKNOWN_NAME, None)))
                enriched["naming"]["attempts"].append(
                    {
                        "route": route,
                        "surface": surface_used,
                        "result": "named",
                        "name": result["name"],
                    }
                )
                _record_finding(
                    enriched,
                    "attempt_functional_naming",
                    "named_functionally",
                    route=route,
                    name=result["name"],
                    surface=surface_used,
                )
                disposition = {
                    "outcome": "named",
                    "kind": FUNCTIONAL_NAME,
                    "name": result["name"],
                    "route": route,
                    "surface_used": surface_used,
                    "failing_condition": None,
                    "detail": (
                        f"the chord names functionally by the {route} route on "
                        f"the {surface_used}, and a functional name always "
                        "outranks the documented-unknown name"
                    ),
                    "stage": "attempt_functional_naming",
                    "warranted_records": _warranted_records(
                        enriched, FUNCTIONAL_NAME, None
                    ),
                }
                return StageOutcome(evidence=enriched, disposition=disposition)
            enriched["naming"]["attempts"].append(
                {
                    "route": route,
                    "surface": surface_used,
                    "result": "no_name",
                    "name": None,
                    "reason": (result or {}).get("reason"),
                }
            )
    _record_finding(
        enriched, "attempt_functional_naming", "no_functional_name_available"
    )
    return StageOutcome(evidence=enriched)


# --------------------------------------------------------------------------
# Stage 6 — the documented-unknown name and its own gates
# --------------------------------------------------------------------------


def stage_attempt_documented_unknown_name(
    evidence: Mapping[str, Any], context: DispositionContext
) -> StageOutcome:
    """Test the `?@` name against a determinate surface, the field, and the looking."""
    enriched = _enriched(evidence)
    surface = enriched["surface"]
    location = str(enriched["source_location"])
    gates: dict[str, Any] = {}
    gates["determinate_surface"] = bool(surface.get("established"))
    if not gates["determinate_surface"]:
        enriched["documented_unknown"]["gates"] = gates
        _record_finding(
            enriched,
            "attempt_documented_unknown_name",
            "abstained_on_unestablished_surface",
        )
        return StageOutcome(evidence=enriched)
    members = [int(value) for value in surface.get("members_ngen") or []]
    bass = surface.get("bass_ngen")
    gates["all_members_inside_35_class_field"] = all(
        tables.in_extended_scope(value) for value in members
    )
    gates["known_bass"] = bass is not None and int(bass) in members
    gating_records = [
        record
        for record in context.records_at(location)
        if record.get("source_kind") in GATING_LITERATURE_SOURCE_KINDS
    ]
    gates["recorded_evidence_of_the_looking"] = bool(gating_records)
    gates["gating_source_kinds"] = sorted(
        {str(record.get("source_kind")) for record in gating_records}
    )
    enriched["documented_unknown"]["gates"] = gates
    if not gates["all_members_inside_35_class_field"]:
        _block(
            enriched,
            "attempt_documented_unknown_name",
            OFF_FIELD_MEMBER,
            "a member of the established surface lies outside the 35-class "
            "chord-naming note field, so no syllable exists for it",
        )
        return StageOutcome(evidence=enriched)
    if not gates["known_bass"]:
        _block(
            enriched,
            "attempt_documented_unknown_name",
            UNKNOWN_BASS,
            "rule 17 requires the sounding bass to head the note list, and the "
            "bass is unknown or is not one of the established members",
        )
        return StageOutcome(evidence=enriched)
    if not gates["recorded_evidence_of_the_looking"]:
        _block(
            enriched,
            "attempt_documented_unknown_name",
            NO_FUNCTIONAL_NAME_AND_NO_RECORDED_SEARCH,
            "no published testimony and no recorded diligent search stands at "
            "this location, so rule 17's evidence gate is not satisfied",
        )
        return StageOutcome(evidence=enriched)
    name = context.nonfunctional_namer(enriched)
    if not name:
        _block(
            enriched,
            "attempt_documented_unknown_name",
            SURFACE_UNDETERMINED,
            "the established surface cannot carry a rule-17 note list",
        )
        return StageOutcome(evidence=enriched)
    enriched["documented_unknown"]["name"] = name
    _record_finding(
        enriched,
        "attempt_documented_unknown_name",
        "named_documented_unknown",
        name=name,
        gating_source_kinds=gates["gating_source_kinds"],
    )
    disposition = {
        "outcome": "named",
        "kind": DOCUMENTED_UNKNOWN_NAME,
        "name": name,
        "route": None,
        "failing_condition": None,
        "detail": (
            "no functional name is available, the surface is determinate with a "
            "known bass inside the 35-class field, and the looking is recorded"
        ),
        "stage": "attempt_documented_unknown_name",
        "warranted_records": _warranted_records(
            enriched, DOCUMENTED_UNKNOWN_NAME, name
        ),
    }
    return StageOutcome(evidence=enriched, disposition=disposition)


# --------------------------------------------------------------------------
# Stage 7 — the honest disposition
# --------------------------------------------------------------------------


def stage_emit_honest_disposition(
    evidence: Mapping[str, Any], context: DispositionContext
) -> StageOutcome:
    """Name the failing condition. A bare refusal is never an acceptable answer."""
    enriched = _enriched(evidence)
    blocking = list(enriched["blocking_conditions"])
    if not blocking:
        blocking = [
            {
                "condition": NO_FUNCTIONAL_NAME_AND_NO_RECORDED_SEARCH,
                "stage": "emit_honest_disposition",
                "detail": (
                    "every stage ran and none settled the chord, and no earlier "
                    "stage recorded a blocking condition"
                ),
            }
        ]
        enriched["blocking_conditions"] = blocking
    chosen = min(
        blocking,
        key=lambda entry: _CONDITION_PRIORITY.get(entry["condition"], len(FAILING_CONDITIONS)),
    )
    disposition = {
        "outcome": "refused",
        "kind": None,
        "name": None,
        "route": None,
        "failing_condition": chosen["condition"],
        "detail": chosen["detail"],
        "stage": chosen["stage"],
        "all_blocking_conditions": [entry["condition"] for entry in blocking],
        "warranted_records": _warranted_records(enriched, None, None),
    }
    _record_finding(
        enriched,
        "emit_honest_disposition",
        "refused_with_named_condition",
        failing_condition=chosen["condition"],
    )
    return StageOutcome(evidence=enriched, disposition=disposition)


# --------------------------------------------------------------------------
# The records a disposition warrants
# --------------------------------------------------------------------------

LEDGER_EVENT_ID = "TiMS_to_JiMS-20260807-disposition-pipeline"


def _warranted_records(
    evidence: Mapping[str, Any], kind: str | None, name: str | None
) -> list[dict]:
    """The adjudication records this disposition would warrant, if emitted.

    A surface rebuilt from the corpus note table warrants a `score_surface`
    record so the conversion pipeline can see it; a documented-unknown name
    warrants a `documented_nonfunctional` record. A refusal warrants nothing:
    a refusal is a statement about the evidence, and the reasons already
    travel in the evidence record.
    """
    if kind is None:
        return []
    records: list[dict] = []
    surface = evidence.get("surface") or {}
    location = str(evidence.get("source_location"))
    mode_tonic = int((evidence.get("staff") or {}).get("mode_tonic_ngen") or 0)
    slug = hashlib.sha256(location.encode("utf-8")).hexdigest()[:10]
    if surface.get("established") and surface.get("authority") not in {
        None,
        ADOPTED_SCORE_SURFACE,
    }:
        adopts: dict[str, Any] = {
            "kind": "score_surface",
            "members_relative": [
                int(value) - mode_tonic for value in surface["members_ngen"]
            ],
        }
        if surface.get("bass_ngen") is not None:
            adopts["bass_relative"] = int(surface["bass_ngen"]) - mode_tonic
        records.append(
            {
                "adjudication_id": f"adj:{slug}:disposition-pipeline-surface",
                "source_kind": "corpus_note_table",
                "status": "adopted",
                "claim": (
                    "The corpus note table sounds these note classes in the "
                    "chord's annotated span; the surface is rebuilt member by "
                    "member under the established repair precedence, with each "
                    "member's authority recorded: "
                    + ", ".join(
                        f"{entry['published_ngen']} to {entry['adopted_ngen']} "
                        f"by {entry['authority']}"
                        for entry in surface.get("member_authorities") or []
                    )
                    + "."
                ),
                "identifier": {"ledger_event_id": LEDGER_EVENT_ID},
                "adopts": adopts,
                "attach": {"source_location": location},
            }
        )
    if kind == DOCUMENTED_UNKNOWN_NAME:
        gates = (evidence.get("documented_unknown") or {}).get("gates") or {}
        records.append(
            {
                "adjudication_id": f"adj:{slug}:disposition-pipeline-nonfunctional",
                "source_kind": "owner_decision",
                "status": "adopted",
                "claim": (
                    "No functional MeloPresto name is available for this chord, its "
                    "established surface lies wholly inside the 35-class note "
                    "field with a known bass, and the looking is recorded at "
                    "this location by "
                    + ", ".join(gates.get("gating_source_kinds") or ["no source"])
                    + f". Canonical rule 17 therefore names it {name}."
                ),
                "identifier": {"ledger_event_id": LEDGER_EVENT_ID},
                "adopts": {"kind": "documented_nonfunctional"},
                "attach": {"source_location": location},
            }
        )
    return records


def emit_warranted_records(
    path: Path, records: Sequence[Mapping[str, Any]], *, dry_run: bool
) -> int:
    """Append warranted records to an adjudications file, unless this is a dry run.

    The file is written back with its keys in the order they were read, so the
    records already in it come out exactly as they went in and the difference
    a reader has to review is the records this run added and nothing else.
    """
    if dry_run or not records:
        return 0
    payload = json.loads(Path(path).read_text(encoding="utf-8"))
    entries = list(payload.get("entries") or [])
    known = {str(entry.get("adjudication_id")) for entry in entries}
    added = 0
    for record in records:
        if str(record.get("adjudication_id")) in known:
            continue
        entries.append(dict(record))
        known.add(str(record.get("adjudication_id")))
        added += 1
    payload["entries"] = entries
    Path(path).write_text(
        json.dumps(payload, ensure_ascii=False, indent=1) + "\n",
        encoding="utf-8",
    )
    return added


# --------------------------------------------------------------------------
# The pipeline
# --------------------------------------------------------------------------

PIPELINE: tuple[Stage, ...] = (
    Stage(
        name="gather_staff_facts",
        ruling=(
            "The staff-first principle of the residue walk of 2026-08-06: a name "
            "is a claim about notes, so nothing may proceed on an undetermined "
            "surface. The verdict vocabulary is the data-chain audit's."
        ),
        run=stage_gather_staff_facts,
    ),
    Stage(
        name="compare_expansion_to_staff",
        ruling=(
            "The rebuild rule substitutes the unique chromatic-semitone "
            "neighbour CLASS. A class has exactly two such neighbours, seven "
            "stack-of-fifths positions away on each side; a pitch class is a "
            "different thing with different neighbours, and the two are never "
            "interchanged here."
        ),
        run=stage_compare_expansion_to_staff,
    ),
    Stage(
        name="detect_unencoded_evidence",
        ruling=(
            "Owner instruction of 2026-08-07: engraving inspections and "
            "literature findings live in report files while the pipeline sees "
            "only adjudication records. Evidence that exists but is unencoded "
            "must be an actionable finding, not a silence."
        ),
        run=stage_detect_unencoded_evidence,
    ),
    Stage(
        name="apply_surface_repairs",
        ruling=(
            "Owner decisions 1a and 2a of 2026-08-05 and the rebuild rule of the "
            "residue walk: an adopted score surface first, then the staff-derived "
            "repairs, each recording which authority supplied the membership."
        ),
        run=stage_apply_surface_repairs,
    ),
    Stage(
        name="attempt_functional_naming",
        ruling=(
            "Canonical rule 17: the documented-unknown name is a last resort and "
            "never competes with an available functional name. The routes are the "
            "ones `convert_dcml.convert` already applies, in its own order."
        ),
        run=stage_attempt_functional_naming,
    ),
    Stage(
        name="attempt_documented_unknown_name",
        ruling=(
            "Canonical rule 17 with the owner rulings of 2026-08-05 and "
            "2026-08-07: a determinate surface with a known bass, every member "
            "inside the 35-class field, and recorded evidence of the looking, "
            "where a diligent recorded search that found silence warrants the "
            "name exactly as published testimony does."
        ),
        run=stage_attempt_documented_unknown_name,
    ),
    Stage(
        name="emit_honest_disposition",
        ruling=(
            "Owner instruction of 2026-08-07: never a bare refusal. The "
            "disposition names the failing condition so a later session inherits "
            "the finding instead of re-deriving it."
        ),
        run=stage_emit_honest_disposition,
    ),
)


def dispose_chord(
    evidence: Mapping[str, Any],
    context: DispositionContext,
    *,
    on_judgement: str = HALT,
) -> dict:
    """Run one chord through the pipeline, in order, and return its record."""
    current = _enriched(evidence)
    for stage in PIPELINE:
        outcome = stage.run(current, context)
        current = outcome.evidence
        current["stages_run"].append(stage.name)
        if outcome.requests:
            current["judgement_requests"].extend(
                dict(request) for request in outcome.requests
            )
            if on_judgement == HALT:
                current["disposition"] = {
                    "outcome": "halted",
                    "kind": None,
                    "name": None,
                    "route": None,
                    "failing_condition": None,
                    "detail": (
                        "a stage needs judgement this tool cannot supply; the "
                        "request travels with the chord and an answer file will "
                        "let the run continue from here"
                    ),
                    "stage": stage.name,
                    "pending_request_ids": [
                        request["request_id"] for request in outcome.requests
                    ],
                    "warranted_records": [],
                }
                return current
        if outcome.disposition is not None:
            current["disposition"] = outcome.disposition
            return current
    return current


# --------------------------------------------------------------------------
# Building the run from the corpus (the impure front end)
# --------------------------------------------------------------------------


def index_adjudications(entries: Iterable[Mapping[str, Any]]) -> dict[str, list[dict]]:
    """Group adjudication records by the source location they attach to."""
    grouped: dict[str, list[dict]] = {}
    for entry in entries:
        location = (entry.get("attach") or {}).get("source_location")
        if location:
            grouped.setdefault(str(location), []).append(dict(entry))
    return grouped


#: At most this many mentioning lines travel with one chord's request; a
#: reader needs somewhere to start, not an exhaustive concordance.
MAX_MENTIONS_PER_LOCATION = 5


def scan_artefacts_for_mentions(
    roots: Sequence[Path], locations: Mapping[str, Mapping[str, str]]
) -> dict[str, list[dict]]:
    """Find report files that mention a chord's piece and measure.

    This is a mechanical text scan and nothing more: it establishes that an
    artefact names the piece and the measure, never that the artefact says
    anything about the chord. Whether the passage actually speaks to the chord
    is a judgement, and the pipeline raises it as one.
    """
    mentions: dict[str, list[dict]] = {}
    for root in roots:
        root = Path(root)
        if not root.exists():
            continue
        paths = [root] if root.is_file() else sorted(root.rglob("*.md"))
        for path in paths:
            try:
                if path.stat().st_size > 4_000_000:
                    continue
                text = path.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
            lowered = text.lower()
            for location, keys in locations.items():
                piece = keys["piece"].lower()
                if piece not in lowered:
                    continue
                measure = keys["measure"]
                for number, line in enumerate(text.splitlines(), start=1):
                    stripped = line.strip()
                    if stripped[:1] in {"{", "["}:
                        # A machine transcript payload rather than prose a
                        # reader could consult; skip it rather than send an
                        # artificial intelligence to read a JSON blob.
                        continue
                    lowered_line = stripped.lower()
                    if piece not in lowered_line and f"m. {measure}" not in lowered_line:
                        continue
                    if measure not in lowered_line:
                        continue
                    found = mentions.setdefault(location, [])
                    if len(found) >= MAX_MENTIONS_PER_LOCATION:
                        break
                    found.append(
                        {"artefact": str(path), "line": number, "excerpt": stripped[:240]}
                    )
                    break
    return mentions


def _location_keys(source_location: str) -> dict[str, str]:
    """The piece stem and the printed measure number of a source location."""
    file_part, _, locus = source_location.partition(".harmonies.tsv:")
    piece = file_part.rsplit("/", 1)[-1]
    measure = ""
    for field in locus.split(";"):
        name, _, value = field.partition("=")
        if name == "mn":
            measure = value
    return {"piece": piece, "measure": measure}


class _SurfaceInterpretation:
    """The minimum an established surface must present to the converter's namer."""

    def __init__(self, members: Sequence[int], bass: int | None) -> None:
        self.native_input = {
            "notes_ngen": [int(value) for value in members],
            "bass_ngen": None if bass is None else int(bass),
        }


def selected_naming_result(interpretation, choice):
    """Carry an explicit construction through the same evidence naming boundary."""
    result = interpretation.normalizer_result
    shape_root_open = result.get("kind") == "DocumentedUnknown" or result.get("shape_root_from") not in (None, "notes", "stated")
    if choice is not None and shape_root_open:
        from tools.tims_to_melo.chord_evidence import input_from_record, name_input
        selected = name_input(input_from_record(interpretation.native_input), choice)["result"]
        if selected["kind"] == "Named":
            return selected
    return result


def build_run(args: argparse.Namespace) -> list[dict]:
    """Read the corpus, build one evidence record per chord, and dispose each.

    This is the impure front end. It reads files, wires the naming seams onto
    the existing converter, and then hands each chord to the pure pipeline.
    """
    import csv
    from fractions import Fraction

    from tools.tims_to_melo.alignment_repair import NEARBY_QUARTERBEATS
    from tools.tims_to_melo.arpeggiation_admission import arpeggiation_figures
    from tools.tims_to_melo import naming_pipeline
    from tools.tims_to_melo.convert_dcml import DcmlScoreEvidence
    from tools.tims_to_melo.dcml import interpret_harmony_row
    from tools.tims_to_melo.naming_seam import (
        ChordNeighbourhood,
        NamingChord,
        NamingEvidence,
    )
    from tools.tims_to_melo.source_structure import recover_missing_chord_structures
    from tools.tims_to_melo.symmetric_evidence import fraction
    from tools.tims_to_melo.tonal_events import analyze_piece_rows

    def read_tsv(path: Path) -> list[dict[str, str]]:
        with path.open(newline="", encoding="utf-8") as handle:
            return list(csv.DictReader(handle, delimiter="\t"))

    choices_path = getattr(args, "construction_choices", None)
    choices = {} if choices_path is None else json.loads(Path(choices_path).read_text(encoding="utf-8"))["choices"]
    detail = json.loads(Path(args.chain_detail).read_text(encoding="utf-8"))
    residue = list(detail.get("rows") or [])
    if args.chord:
        residue = [
            row
            for row in residue
            if any(
                needle in str(row.get("token_id", ""))
                or needle in str(row.get("source_location", ""))
                for needle in args.chord
            )
        ]
    adjudication_entries: list[dict] = []
    if args.adjudications is not None:
        adjudication_entries = list(
            json.loads(Path(args.adjudications).read_text(encoding="utf-8")).get(
                "entries"
            )
            or []
        )
    by_location = index_adjudications(adjudication_entries)
    adopted_evidence = naming_pipeline.build_adopted_evidence(
        {"entries": adjudication_entries} if adjudication_entries else None
    )
    locations = {
        str(row["source_location"]): _location_keys(str(row["source_location"]))
        for row in residue
    }
    mentions = scan_artefacts_for_mentions(list(args.evidence_scan or []), locations)
    answers = load_judgement_answers(args.judgement_answers)

    source_root = Path(args.source_root)
    rows_cache: dict[str, list[dict[str, str]]] = {}
    notes_cache: dict[str, list[dict[str, str]]] = {}
    figures_cache: dict[str, list] = {}
    events_cache: dict[str, dict] = {}
    runtimes: dict[str, dict] = {}
    evidences: list[dict] = []

    for entry in residue:
        token_id = str(entry["token_id"])
        location = str(entry["source_location"])
        _, subcorpus, piece, *_rest = token_id.split(":")
        work_key = f"{subcorpus}:{piece}"
        if work_key not in rows_cache:
            harmony_path = (
                source_root / subcorpus / "harmonies" / f"{piece}.harmonies.tsv"
            )
            rows_cache[work_key] = recover_missing_chord_structures(
                source_root, harmony_path, read_tsv(harmony_path)
            )
            note_path = source_root / subcorpus / "notes" / f"{piece}.notes.tsv"
            notes_cache[work_key] = read_tsv(note_path) if note_path.is_file() else []
            figures_cache[work_key] = arpeggiation_figures(notes_cache[work_key])
            events_cache[work_key] = analyze_piece_rows(
                rows_cache[work_key], piece_id=f"dcml:{subcorpus}:{piece}:published"
            )
        rows = rows_cache[work_key]
        ordinal = int(token_id.rsplit(":", 1)[1])
        row = rows[ordinal]
        try:
            interpretation = interpret_harmony_row(row)
        except Exception:  # pragma: no cover - a malformed row cannot be interpreted
            interpretation = None
        evidence = new_evidence(
            chord_id=token_id,
            source_location=location,
            label=str(entry.get("label") or ""),
        )
        evidence["staff"]["audit_verdict"] = entry.get("chain_verdict")
        if interpretation is None:
            evidences.append(evidence)
            continue
        native = interpretation.native_input
        mode_tonic = tables.class_ngen(tables.mode_tonic(interpretation.mode))
        frame_offset = interpretation.source_local_tonic_ngen - mode_tonic
        start = fraction(row.get("quarterbeats"))
        end = start + fraction(row.get("duration_qb"))
        low, high = start - NEARBY_QUARTERBEATS, end + NEARBY_QUARTERBEATS
        in_span: set[int] = set()
        beside: set[int] = set()
        for note in notes_cache[work_key]:
            raw = str(note.get("tpc", "") or "")
            if not raw:
                continue
            onset = fraction(note.get("quarterbeats"))
            offset = onset + fraction(note.get("duration_qb"))
            value = int(raw) - frame_offset
            if min(end, offset) > max(start, onset):
                in_span.add(value)
            elif min(high, offset) > max(low, onset):
                beside.add(value)
        # The arpeggiation admission: an arpeggio states a harmony across time,
        # so where this chord's span lies inside one unbroken single-note run,
        # every note of that run counts as sounding. A run is bounded by a rest
        # or a chordal attack, which is what stops this reaching arbitrarily
        # far (`arpeggiation_admission.py`).
        arpeggiated: set[int] = set()
        for figure_start, figure_end, figure_notes in figures_cache[work_key]:
            if figure_start <= start and end <= figure_end:
                for note in figure_notes:
                    raw = str(note.get("tpc", "") or "")
                    if raw:
                        arpeggiated.add(int(raw) - frame_offset)
        evidence["staff"].update(
            {
                "in_span_ngen": sorted(in_span),
                "beside_span_ngen": sorted(beside | in_span),
                "in_arpeggiation_ngen": sorted(arpeggiated | beside | in_span),
                "expansion_ngen": sorted(set(native.get("notes_ngen") or [])),
                "published_root_ngen": native.get("analytical_root_ngen"),
                "published_bass_ngen": native.get("bass_ngen"),
                "mode_tonic_ngen": mode_tonic,
            }
        )
        runtimes[token_id] = {
            "row": row,
            "work_key": work_key,
            "ordinal": ordinal,
            "interpretation": interpretation,
            "mode": interpretation.mode,
            "mode_tonic": mode_tonic,
        }
        evidences.append(evidence)

    def corrected_row(evidence: Mapping[str, Any], runtime: Mapping[str, Any]) -> dict:
        row = dict(runtime["row"])
        mode_tonic = int(runtime["mode_tonic"])
        surface = evidence["surface"]
        row["_melo_published_chord_tones"] = str(row.get("chord_tones") or "")
        row["_melo_published_added_tones"] = str(row.get("added_tones") or "")
        row["added_tones"] = ""
        row["chord_tones"] = ",".join(
            str(int(value) - mode_tonic) for value in surface["members_ngen"]
        )
        row["_melo_membership_evidence"] = str(surface.get("authority"))
        if surface.get("bass_ngen") is not None:
            row["_melo_published_bass_note"] = str(row.get("bass_note") or "")
            row["bass_note"] = str(int(surface["bass_ngen"]) - mode_tonic)
        if surface.get("root_ngen") is not None:
            row["_melo_published_root"] = str(row.get("root") or "")
            row["root"] = str(int(surface["root_ngen"]) - mode_tonic)
        return row

    def namer(evidence: Mapping[str, Any], route: str) -> dict | None:
        """Name one chord by running the pipeline that writes the corpus.

        Every route lives inside `name_chord`, so this asks once and reports
        which rule answered. The tool no longer re-derives a name and then
        compares: there is one implementation, and this is a front end onto it.
        """
        if route != ROUTE_AS_WRITTEN:
            return None  # the single call above already tried every route
        runtime = runtimes.get(str(evidence.get("chord_id")))
        if runtime is None:
            return None
        work_key = runtime["work_key"]
        events = events_cache[work_key]
        applied = {event["event_id"]: event for event in events["applied_events"]}
        try:
            naming_chords: list[NamingChord] = []
            for ordinal, row in enumerate(rows_cache[work_key]):
                try:
                    row_interpretation = interpret_harmony_row(row)
                except (KeyError, ValueError):
                    row_interpretation = None
                naming_chords.append(
                    NamingChord(
                        location=(
                            str(evidence["source_location"])
                            if ordinal == runtime["ordinal"]
                            else f"{work_key}:row:{ordinal}"
                        ),
                        ordinal=ordinal,
                        interpretation=row_interpretation,
                        reinterpret=None,
                        tonal_context=events["row_contexts"][ordinal],
                    )
                )
            from dataclasses import replace
            from tools.tims_to_melo.naming_seam import next_chord_contexts
            following = next_chord_contexts([chord.interpretation for chord in naming_chords])
            for index, (next_base, next_bass) in enumerate(following):
                if next_base is not None:
                    naming_chords[index] = replace(naming_chords[index], interpretation=interpret_harmony_row(
                        rows_cache[work_key][index], next_application_base_ngen=next_base, next_bass_ngen=next_bass))
            score_evidence = DcmlScoreEvidence(
                row=runtime["row"],
                rows=rows_cache[work_key],
                row_index=runtime["ordinal"],
                contexts=events["row_contexts"],
                applied_events=applied,
                adopted=adopted_evidence,
                notes_loader=lambda key=work_key: notes_cache[key],
            )
            outcome = naming_pipeline.name_chord(
                ChordNeighbourhood(tuple(naming_chords), runtime["ordinal"]),
                NamingEvidence(
                    adjudications=adopted_evidence,
                    score=score_evidence,
                ),
            )
            interpretation = outcome.interpretation
        except Exception as error:  # pragma: no cover - a malformed row
            return {"reason": f"uninterpretable: {error}"}
        if interpretation is None:
            return {"reason": "no chord membership to interpret"}
        result = selected_naming_result(interpretation, choices.get(str(evidence.get("chord_id"))))
        if result.get("kind") not in {"Named", "DocumentedUnknown"}:
            return {"reason": str(result.get("detail") or result.get("kind"))}
        fired = ROUTE_AS_WRITTEN
        for attempted in reversed(outcome.attempted_routes):
            if attempted in FUNCTIONAL_ROUTES and (
                attempted != ROUTE_EXTENDED_FIELD
                or "extended_field:Named" in outcome.counter_bumps
            ):
                fired = attempted
                break
        selected_route = ("explicit_construction" if result is not interpretation.normalizer_result
                          else outcome.selected_route or fired)
        return {"name": result.get("name"), "kind": result.get("kind"), "route": selected_route}

    def nonfunctional_namer(evidence: Mapping[str, Any]) -> str | None:
        surface = evidence["surface"]
        shim = _SurfaceInterpretation(surface["members_ngen"], surface.get("bass_ngen"))
        result = naming_pipeline.documented_nonfunctional_result(shim)
        return None if result is None else str(result.get("name"))

    context = DispositionContext(
        adjudications_by_location=by_location,
        artefact_mentions_by_location=mentions,
        judgement_answers=answers,
        namer=namer,
        nonfunctional_namer=nonfunctional_namer,
    )
    return [
        dispose_chord(evidence, context, on_judgement=args.on_judgement)
        for evidence in evidences
    ]


# --------------------------------------------------------------------------
# The command-line interface
# --------------------------------------------------------------------------


def _explain_order() -> str:
    lines = ["The chord disposition pipeline, in order:", ""]
    for number, stage in enumerate(PIPELINE, start=1):
        lines.append(f"{number}. {stage.name}")
        lines.append(f"   {stage.ruling}")
        lines.append("")
    return "\n".join(lines)


def _summarise(records: Sequence[Mapping[str, Any]]) -> dict:
    from collections import Counter

    outcomes = Counter(
        str((record.get("disposition") or {}).get("outcome")) for record in records
    )
    conditions = Counter(
        str((record.get("disposition") or {}).get("failing_condition"))
        for record in records
        if (record.get("disposition") or {}).get("failing_condition")
    )
    names = Counter(
        str((record.get("disposition") or {}).get("kind"))
        for record in records
        if (record.get("disposition") or {}).get("kind")
    )
    verdicts = Counter(
        str((record.get("staff") or {}).get("audit_verdict")) for record in records
    )
    corrupt = sum(
        1
        for record in records
        if (record.get("expansion_comparison") or {}).get("expansion_is_corrupt")
    )
    return {
        "schema_version": "melo-chord-disposition-summary/v1",
        "chord_count": len(records),
        "outcomes": dict(sorted(outcomes.items())),
        "failing_conditions": dict(sorted(conditions.items())),
        "names_by_kind": dict(sorted(names.items())),
        "staff_verdicts": dict(sorted(verdicts.items())),
        "corrupt_expansions": corrupt,
        "surfaces_established": sum(
            1 for record in records if (record.get("surface") or {}).get("established")
        ),
        "pending_judgement_requests": sum(
            len(record.get("judgement_requests") or []) for record in records
        ),
        "warranted_records": sum(
            len((record.get("disposition") or {}).get("warranted_records") or [])
            for record in records
        ),
    }


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--source-root", type=Path, help="root of the corpus source files")
    parser.add_argument(
        "--chain-detail",
        type=Path,
        help="data-chain audit detail JSON naming the residue population",
    )
    parser.add_argument("--adjudications", type=Path, help="adjudications.json")
    parser.add_argument("--construction-choices", type=Path, help="explicit construction choices used by the corpus conversion")
    parser.add_argument(
        "--evidence-scan",
        type=Path,
        action="append",
        default=[],
        help="directory of report files to scan for unencoded evidence (repeatable)",
    )
    parser.add_argument("--judgement-answers", type=Path)
    parser.add_argument("--requests-out", type=Path)
    parser.add_argument("--records-out", type=Path)
    parser.add_argument("--summary", type=Path)
    parser.add_argument(
        "--chord",
        action="append",
        default=[],
        help="restrict the run to chords whose token id or source location contains this text",
    )
    parser.add_argument(
        "--on-judgement", choices=(HALT, CONTINUE), default=HALT
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--dry-run",
        action="store_true",
        default=True,
        help="report dispositions and write no adjudication records (the default)",
    )
    mode.add_argument(
        "--emit",
        action="store_true",
        help="write the adjudication records the dispositions warrant",
    )
    parser.add_argument("--explain-order", action="store_true")
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.explain_order:
        print(_explain_order())
        return 0
    if args.emit and args.adjudications is None:
        parser.error("--emit requires --adjudications to write into")
    if args.chain_detail is None or args.source_root is None:
        parser.error("--chain-detail and --source-root are required for a run")

    records = build_run(args)
    summary = _summarise(records)
    if args.records_out:
        args.records_out.parent.mkdir(parents=True, exist_ok=True)
        args.records_out.write_text(
            json.dumps(
                {"schema_version": SCHEMA_VERSION, "rows": records},
                ensure_ascii=False,
                indent=1,
                sort_keys=True,
            )
            + "\n",
            encoding="utf-8",
        )
    pending = [
        request
        for record in records
        for request in record.get("judgement_requests") or []
    ]
    if args.requests_out:
        write_judgement_requests(args.requests_out, pending)
    if args.emit:
        warranted = [
            record
            for row in records
            for record in (row.get("disposition") or {}).get("warranted_records") or []
        ]
        added = emit_warranted_records(
            args.adjudications, warranted, dry_run=not args.emit
        )
        summary["records_emitted"] = added
    if args.summary:
        args.summary.parent.mkdir(parents=True, exist_ok=True)
        args.summary.write_text(
            json.dumps(summary, ensure_ascii=False, indent=1, sort_keys=True) + "\n",
            encoding="utf-8",
        )
    json.dump(summary, sys.stdout, indent=2, sort_keys=True)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":  # pragma: no cover - script entry point
    # Invoked as a module rather than through the single command line.
    # Still supported, because the reports and the progress ledger cite
    # this form by name and the record has to stay reproducible.
    from tools.tims_to_melo.__main__ import deprecated_entry_point

    deprecated_entry_point("dispose", "dispose")
    raise SystemExit(main())
