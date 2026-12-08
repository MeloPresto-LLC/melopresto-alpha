# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Typed modulation-versus-tonicization decisions for MusicXML conversion."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Iterable, Literal


ResearchOutcome = Literal[
    "modulation",
    "tonicization",
    "ambiguous",
    "insufficient-evidence",
]
_OUTCOMES = frozenset(
    {"modulation", "tonicization", "ambiguous", "insufficient-evidence"}
)
_UNRESOLVED = frozenset({"ambiguous", "insufficient-evidence"})


@dataclass(frozen=True)
class RivalReading:
    """One completed argument for a candidate's tonal interpretation."""

    claim: Literal["modulation", "tonicization"]
    evidence: tuple[str, ...]

    def __post_init__(self) -> None:
        if self.claim not in {"modulation", "tonicization"}:
            raise ValueError("a rival reading must claim modulation or tonicization")
        if not self.evidence or any(not item.strip() for item in self.evidence):
            raise ValueError("a rival reading requires nonempty musical evidence")


@dataclass(frozen=True)
class TransitionDecision:
    """Research result plus the conservative operational state decision."""

    candidate_id: str
    outcome: ResearchOutcome
    reason_codes: tuple[str, ...] = ()
    modulation_reading: RivalReading | None = None
    tonicization_reading: RivalReading | None = None
    confidence: float | None = None

    def __post_init__(self) -> None:
        if not self.candidate_id.strip():
            raise ValueError("a transition decision requires a candidate id")
        if self.outcome not in _OUTCOMES:
            raise ValueError(f"unknown M/T outcome {self.outcome!r}")
        if self.confidence is not None and not 0.0 <= self.confidence <= 1.0:
            raise ValueError("confidence must lie between zero and one")
        if self.outcome in _UNRESOLVED:
            if self.modulation_reading is None or self.tonicization_reading is None:
                raise ValueError("an unresolved decision requires both rival readings")
            if self.modulation_reading.claim != "modulation" or self.tonicization_reading.claim != "tonicization":
                raise ValueError("the rival readings are assigned to the wrong claims")
            if not self.reason_codes or any(not code.strip() for code in self.reason_codes):
                raise ValueError("an unresolved decision requires at least one reason code")

    @property
    def state_change(self) -> bool:
        return operational_state_change(self.outcome)

    @property
    def defaulted_to_tonicization(self) -> bool:
        return self.outcome in _UNRESOLVED


def operational_state_change(outcome: ResearchOutcome | str) -> bool:
    """Map a research outcome to MeloPresto's state-change decision."""
    if outcome not in _OUTCOMES:
        raise ValueError(f"unknown M/T outcome {outcome!r}")
    return outcome == "modulation"


def _event_identity(event: dict[str, Any]) -> tuple[str, int]:
    tonic = event["tonic"]
    return (f"{tonic.step}:{tonic.alter}", int(event["mode_rotation"]))


def _timeline_entry(event: dict[str, Any]) -> dict[str, Any]:
    return {
        "offset": event["offset"],
        "tonic": event["tonic"],
        "conventional_tonic": event["conventional_tonic"],
        "mode": event["mode"],
        "mode_rotation": event["mode_rotation"],
        "melo_mode": event["melo_mode"],
    }


def adjudicate_state_timeline(
    events: list[dict[str, Any]],
    decisions: Iterable[TransitionDecision] = (),
    *,
    mode: Literal["literal-source", "adjudicated"] = "literal-source",
    retain_repeated_candidates: bool = False,
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """Convert source tonal boundaries into accepted MeloPresto state changes."""
    if not events or events[0]["offset"] != 0:
        raise ValueError("analysis events must establish a tonal state at offset zero")
    if mode not in {"literal-source", "adjudicated"}:
        raise ValueError(f"unknown adjudication mode {mode!r}")
    supplied = list(decisions)
    accepted = [_timeline_entry(events[0])]
    diagnostics: list[dict[str, Any]] = []
    previous_source = _event_identity(events[0])
    accepted_identity = previous_source
    ordinal = 0
    for event in events[1:]:
        source_identity = _event_identity(event)
        if source_identity == previous_source and not retain_repeated_candidates:
            continue
        ordinal += 1
        if mode == "literal-source":
            outcome = "modulation"
            decision = None
        else:
            if ordinal > len(supplied):
                raise ValueError(f"missing adjudication decision for source transition {ordinal}")
            decision = supplied[ordinal - 1]
            expected_suffix = f":transition:{ordinal:03d}"
            if not decision.candidate_id.endswith(expected_suffix):
                raise ValueError(
                    f"adjudication decision {decision.candidate_id!r} does not identify source transition {ordinal}"
                )
            outcome = decision.outcome
        state_change = operational_state_change(outcome)
        emitted = state_change and source_identity != accepted_identity
        if emitted:
            accepted.append(_timeline_entry(event))
            accepted_identity = source_identity
        diagnostics.append(
            {
                "ordinal": ordinal,
                "offset": event["offset"],
                "source_candidate_tonic": event["conventional_tonic"],
                "source_candidate_mode": event["mode"],
                "research_outcome": outcome,
                "operational_state_change": state_change,
                "emitted_state_change": emitted,
                "candidate_id": None if decision is None else decision.candidate_id,
                "defaulted_to_tonicization": False if decision is None else decision.defaulted_to_tonicization,
            }
        )
        previous_source = source_identity
    if mode == "adjudicated" and len(supplied) != ordinal:
        raise ValueError(f"received {len(supplied)} decisions for {ordinal} source transitions")
    return accepted, diagnostics
