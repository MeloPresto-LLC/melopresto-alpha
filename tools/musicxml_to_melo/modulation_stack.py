# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Whole-work candidate history and endpoint-bound operational selections.

Opaque reference/collection/mode identities come from the analytical boundary.
This module tracks history; no distance, cadence or duration threshold is implied.
"""

from __future__ import annotations

from dataclasses import dataclass
from fractions import Fraction

from .ready_time import rational


class StaleDecisionError(ValueError):
    """An operational choice no longer describes the emitted transition."""


@dataclass(frozen=True)
class Context:
    id: str
    reference_id: str
    collection_id: str
    mode_id: str

    @property
    def excursion_identity(self):
        return self.reference_id, self.collection_id


@dataclass(frozen=True)
class Candidate:
    id: str
    at: Fraction
    context: Context
    evidence: tuple[str, ...]


@dataclass(frozen=True)
class Decision:
    candidate_id: str
    revision: int
    evaluated_source: str
    evaluated_destination: str
    at: Fraction
    adopt: bool
    policy_version: str
    reason: str
    dependencies: tuple[tuple[str, int], ...] = ()


class ModulationHistory:
    def __init__(self, opening: Context, *, complete_work: bool, home_context: Context | None = None):
        self.opening = opening
        self.complete_work = complete_work
        self.home_context = home_context
        self.contexts: dict[str, Context] = {}
        self._context(opening)
        if home_context is not None:
            self._context(home_context)
        self.candidates: list[Candidate] = []
        self.decisions: dict[str, Decision] = {}
        self.decision_history: list[Decision] = []
        self.invalidated: set[str] = set()

    def _context(self, context: Context):
        if any(not isinstance(value, str) or not value for value in (context.id, context.reference_id, context.collection_id, context.mode_id)):
            raise ValueError('context needs explicit identities')
        if context.id in self.contexts and self.contexts[context.id] != context:
            raise ValueError(f'context identity changed: {context.id}')
        self.contexts[context.id] = context

    def add_candidate(self, candidate: Candidate):
        if not candidate.id or candidate.id in {c.id for c in self.candidates}:
            raise ValueError('missing or duplicate candidate identity')
        if not isinstance(candidate.at, Fraction) or candidate.at < 0 or (self.candidates and candidate.at < self.candidates[-1].at):
            raise ValueError('candidate times must be exact, nonnegative and nondecreasing')
        if not candidate.evidence or any(not e for e in candidate.evidence):
            raise ValueError('candidate requires source evidence')
        self._context(candidate.context)
        self.candidates.append(candidate)

    def select(self, decision: Decision):
        candidate = next((c for c in self.candidates if c.id == decision.candidate_id), None)
        if candidate is None:
            raise ValueError('decision names an absent candidate')
        previous = self.decisions.get(candidate.id)
        expected_revision = 1 if previous is None else previous.revision + 1
        if type(decision.revision) is not int or decision.revision != expected_revision:
            raise ValueError(f'decision revision must be {expected_revision}')
        if type(decision.adopt) is not bool or not decision.policy_version or not decision.reason:
            raise ValueError('decision requires selected outcome, policy and reason')
        if decision.evaluated_source not in self.contexts or decision.evaluated_destination != candidate.context.id:
            raise ValueError('decision has unknown or inconsistent evaluated context')
        if not isinstance(decision.at, Fraction) or decision.at != candidate.at:
            raise StaleDecisionError('decision evaluated time differs from candidate time')
        position = self.candidates.index(candidate)
        earlier = {c.id for c in self.candidates[:position]}
        seen = set()
        for identifier, revision in decision.dependencies:
            source = self.decisions.get(identifier)
            if identifier in seen or identifier not in earlier or source is None or source.revision != revision or identifier in self.invalidated:
                raise StaleDecisionError(f'stale or invalid dependency {identifier}:{revision}')
            seen.add(identifier)
        if previous is not None:
            # A governing-context revision requires all later approvals to be
            # re-evaluated, even when the original producer omitted a dependency.
            self.invalidated.update(c.id for c in self.candidates[position + 1:] if c.id in self.decisions)
        self.decisions[candidate.id] = decision
        self.decision_history.append(decision)
        self.invalidated.discard(candidate.id)

    def selected_timeline(self):
        if self.invalidated:
            raise StaleDecisionError('invalidated decisions: ' + ', '.join(sorted(self.invalidated)))
        current = self.opening.id
        result = [{'at': rational(Fraction(0)), 'context_id': current, 'decision_id': None, 'revision': None}]
        for candidate in self.candidates:
            decision = self.decisions.get(candidate.id)
            if decision is None:
                raise StaleDecisionError(f'missing operational selection: {candidate.id}')
            if decision.evaluated_source != current:
                raise StaleDecisionError(f'{candidate.id}: evaluated source {decision.evaluated_source} differs from emitted source {current}')
            for identifier, revision in decision.dependencies:
                if self.decisions[identifier].revision != revision:
                    raise StaleDecisionError(f'{candidate.id}: stale dependency {identifier}')
            if decision.adopt and candidate.context.id != current:
                if rational(candidate.at) == result[-1]['at']:
                    raise StaleDecisionError('select only one governing state at a source time, including the opening')
                current = candidate.context.id
                result.append({'at': rational(candidate.at), 'context_id': current, 'decision_id': candidate.id, 'revision': decision.revision})
        return result

    def candidate_stack(self):
        frames = [('frame:opening', self.opening)]
        events = []
        for candidate in self.candidates:
            context = candidate.context
            target = next((i for i in range(len(frames) - 1, -1, -1) if frames[i][1].excursion_identity == context.excursion_identity), None)
            popped = []
            if target is None:
                frames.append(('frame:' + candidate.id, context))
                operation = 'push'
            elif target == len(frames) - 1:
                operation = 'mode-change' if frames[-1][1].mode_id != context.mode_id else 'retain'
                frames[-1] = (frames[-1][0], context)
            else:
                operation = 'return'
                popped = [f[0] for f in reversed(frames[target + 1:])]
                frames = frames[:target + 1]
                frames[-1] = (frames[-1][0], context)
            events.append({'candidate_id': candidate.id, 'at': rational(candidate.at), 'operation': operation, 'frame_id': frames[-1][0], 'context_id': context.id, 'popped_frames': popped, 'depth': len(frames)})
        return {'opening_context_id': self.opening.id, 'home_context_id': None if self.home_context is None else self.home_context.id, 'complete_work': self.complete_work, 'events': events, 'open_frames': [f[0] for f in frames[1:]], 'decision_revisions': [{'candidate_id': d.candidate_id, 'revision': d.revision, 'at': rational(d.at), 'adopt': d.adopt, 'evaluated_source': d.evaluated_source, 'evaluated_destination': d.evaluated_destination, 'policy_version': d.policy_version} for d in self.decision_history]}
