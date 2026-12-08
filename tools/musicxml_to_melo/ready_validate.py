# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Validate complete selected analysis before the common final writer runs."""

from dataclasses import dataclass
from fractions import Fraction
import hashlib
import json
from pathlib import Path

from jsonschema import Draft202012Validator
from referencing import Registry, Resource

from . import ready_kernel
from .modulation_stack import Candidate, Context, Decision, ModulationHistory
from .ready_package import PackageError, _canonical, _require, verify_score_package
from .ready_time import ScoreMap, index_musicxml, rational, read_rational

ROOT = Path(__file__).resolve().parents[2]


@dataclass(frozen=True)
class ValidatedPackage:
    document: dict
    source: bytes
    score: ScoreMap
    derived: dict
    receipt: dict
    names: list


def _schema(document):
    root = ROOT / 'Specs/schemas'
    kernel = json.loads((root / 'melosong-v4.schema.json').read_text())
    kernel['$id'] = 'urn:melopresto:kernel-song-v4'
    registry = Registry().with_resource(kernel['$id'], Resource.from_contents(kernel))
    schema = json.loads((root / 'melo-ready-v1.schema.json').read_text())
    validator = Draft202012Validator(schema, registry=registry)
    errors = sorted(validator.iter_errors(document), key=lambda e: str(list(e.path)))
    _require(not errors, 'Melo-Ready schema: ' + '; '.join(f'{list(e.path)}: {e.message}' for e in errors[:8]))


def _at(value, duration, *, end=False):
    at = read_rational(value)
    _require(0 <= at <= duration if end else 0 <= at < duration, 'time lies outside source score')
    return at


def _ordered(values, duration, label, *, opening=False):
    times = [_at(value['at'], duration) for value in values]
    if opening:
        _require(times and times[0] == 0, label + ' needs an opening state at zero')
    _require(all(a < b for a, b in zip(times, times[1:])), label + ' times must be strictly increasing')
    return times


def _evidence(values, resources):
    _require(len(values) == len(set(values)) and set(values).issubset(resources), 'missing or duplicate source evidence identity')


def _history(document, duration, resources):
    stack = document['candidate_stack']
    history = ModulationHistory(Context(**stack['opening']),
        complete_work=document['work']['coverage'] == 'complete-work',
        home_context=None if stack['home'] is None else Context(**stack['home']))
    for candidate in document['tonal_candidates']:
        _evidence(candidate['evidence'], resources)
        history.add_candidate(Candidate(candidate['id'], _at(candidate['at'], duration),
            Context(**candidate['context']), tuple(candidate['evidence'])))
    decisions = {}
    for record in document['decisions']:
        _evidence(record['evidence_ids'], resources)
        at = _at(record['at'], duration)
        previous = decisions.get(record['id'])
        _require(record['revision'] == (1 if previous is None else previous['revision'] + 1), 'decision revision must increment')
        _require(previous is None or previous['dimension'] == record['dimension'], 'decision changed dimension')
        if record['dimension'] == 'tonal':
            _require(all(key in record for key in ('evaluated_source', 'evaluated_destination', 'adopt', 'dependencies')), 'tonal decision lacks evaluated endpoints or selected outcome')
            history.select(Decision(record['id'], record['revision'], record['evaluated_source'],
                record['evaluated_destination'], at, record['adopt'], record['policy_version'],
                record['reason'], tuple((d['id'], d['revision']) for d in record['dependencies'])))
        else:
            _require('selected_id' in record, 'decision requires selected outcome')
        decisions[record['id']] = record
    for record in decisions.values():
        for dep in record.get('dependencies', []):
            parent = decisions.get(dep['id'])
            _require(parent is not None and parent['revision'] == dep['revision'] and
                read_rational(parent['at']) <= read_rational(record['at']), 'stale dependent decision')
    timeline = history.selected_timeline()
    _require(_canonical(stack['history']) == _canonical(history.candidate_stack()), 'stored candidate history differs from replay')
    return history, timeline, decisions


def _decision(decisions, identifier, dimension, at, selected=None):
    record = decisions.get(identifier)
    _require(record is not None and record['dimension'] in dimension, 'missing or wrong selected decision dimension')
    _require(read_rational(record['at']) == at, 'selected decision time differs from output')
    if selected is not None:
        chosen = record.get('evaluated_destination') if record['dimension'] == 'tonal' else record.get('selected_id')
        _require(chosen == selected and record.get('adopt', True), 'selected outcome differs from output')


def _selected_at(timeline, at):
    return next(entry['context_id'] for entry in reversed(timeline) if read_rational(entry['at']) <= at)


def _bind_identity(table, name, value, label):
    value = _canonical(value)
    _require(name not in table or table[name] == value, f'{label} identity contradicts Kernel configuration')
    _require(all(other == name or old != value for other, old in table.items()), f'{label} assigns different identities to the same Kernel state')
    table[name] = value


def _source_pitch(value):
    alter = Fraction(value['alter'])
    _require(alter.denominator == 1, 'source microtonal spelling needs explicit Kernel pitch support')
    return dict(step=value['step'], alter=int(alter), octave=int(value['octave']))


def query_id(harmony_id, field, item=0):
    return _canonical([harmony_id, field, item])


def _queries(document, notes):
    queries = []
    for harmony in document['harmonies']:
        queries.append(dict(id=query_id(harmony['id'], 'reference'), staff_id=harmony['staff_id'],
                            at=harmony['start'], pitch=document['reference_timeline']['initial_pitch']))
        for field in ('root', 'bass', 'application_base', 'members', 'additions', 'omissions'):
            values = harmony[field]
            values = values if isinstance(values, list) else ([] if values is None else [values])
            for index, pitch in enumerate(values):
                queries.append(dict(id=query_id(harmony['id'], field, index), staff_id=harmony['staff_id'], at=harmony['start'], pitch=pitch))
        for identifier in harmony['observed_note_ids']:
            queries.append(dict(id=query_id(harmony['id'], 'observed', identifier), staff_id=harmony['staff_id'], at=harmony['start'], pitch=_source_pitch(notes[identifier].pitch)))
    return queries


def projection_times(score):
    """Use the principal note's frame for after-graces written at a barline.

    Score attaches these to the preceding chord. The next bar may already
    have a different tonic. Preserve the exact written anchors for evidence,
    harmonic timing and serialization.
    """
    ends = {(m.part, m.ordinal): m.at + m.duration for m in score.measures}
    owners, times = {}, {}
    for n in score.notes:
        key = n.part, n.measure, n.voice
        times[n.id] = n.at
        if not n.grace:
            owners[key] = n
        elif n.at == ends[n.part, n.measure]:
            owner = owners.get(key)
            if owner and owner.kind == 'pitch' and owner.at + owner.duration == n.at:
                times[n.id] = owner.at
    return times


def validate_package(directory: Path, *, external_resources=None) -> ValidatedPackage:
    """Return in-memory verified source and Kernel results; never publish files."""
    directory = Path(directory)
    receipt = verify_score_package(directory, external_resources=external_resources)
    raw = (directory / 'melo-ready.json').read_bytes()
    source = (directory / 'score.musicxml').read_bytes()
    _require(hashlib.sha256(raw).hexdigest() == receipt['package_sha256'] and
        hashlib.sha256(source).hexdigest() == receipt['score_sha256'], 'package changed during validation')
    document = json.loads(raw)
    _schema(document)
    score = index_musicxml(source)
    duration = score.duration
    resources = {r['id'] for r in document['resources']}
    _evidence(document['provenance']['evidence_ids'], resources)
    mei = document['provenance']['associated_mei_id']
    _require(mei is None or mei in resources, 'associated MEI needs source resource evidence')
    history, timeline, decisions = _history(document, duration, resources)
    staves, by_part_staff = {}, {}
    for staff in document['configurations']:
        key = (staff['part'], staff['staff'])
        _require(staff['id'] not in staves and key not in by_part_staff, 'duplicate configuration staff')
        staves[staff['id']] = staff
        by_part_staff[key] = staff['id']
        times = _ordered(staff['states'], duration, 'configuration', opening=True)
        _require({read_rational(t['at']) for t in timeline}.issubset(times), 'configuration omits a selected context change')
        for state, at in zip(staff['states'], times):
            _require(state['context_id'] == _selected_at(timeline, at), 'configuration context differs from selected tonal context')
            _decision(decisions, state['decision_id'], {'configuration', 'tonal'}, at, state['context_id'])
    _require(set(by_part_staff) == {(s['part'], s['staff']) for s in document['roles']['staves']}, 'configuration staff coverage differs from source')
    reference = document['reference_timeline']
    reference_times = _ordered(reference['relative_key_changes'], duration, 'reference')
    for event, at in zip(reference['relative_key_changes'], reference_times):
        record = decisions.get(event['decision_id'])
        _require(record is not None and record['dimension'] == 'tonal' and record.get('adopt') is True and read_rational(record['at']) == at, 'reference change lacks selected tonal decision')
        _require(event['n_per'] != 0 or event['n_gen'] != 0, 'reference change has zero interval')
        _require(all(at in [read_rational(s['at']) for s in staff['states']] for staff in staves.values()), 'reference change lacks staff configuration boundary')
    notes = {n.id: n for n in score.notes}
    cursor = Fraction(0)
    harmony_ids = set()
    for harmony in document['harmonies']:
        start, end = _at(harmony['start'], duration), _at(harmony['end'], duration, end=True)
        _require(start == cursor and end > start, 'harmonic coverage has gap, overlap or empty span')
        cursor = end
        _require(harmony['id'] not in harmony_ids, 'duplicate harmonic identity')
        harmony_ids.add(harmony['id'])
        _decision(decisions, harmony['decision_id'], {'harmony'}, start, harmony['id'])
        _require(harmony['staff_id'] in staves, 'harmony names an absent staff')
        _require(not any(start < read_rational(s['at']) < end for s in staves[harmony['staff_id']]['states']), 'harmony must split at selected configuration changes')
        observed = harmony['observed_note_ids']
        _require(len(observed) == len(set(observed)), 'duplicate harmonic observation')
        for identifier in observed:
            note = notes.get(identifier)
            _require(note is not None and note.kind == 'pitch' and
                note.at < end and note.at + note.duration > start, 'harmonic observation does not overlap the selected span')
        if harmony['kind'] == 'chord':
            _require(harmony['members'], 'chord requires declared members')
        else:
            _require(all(harmony[k] is None for k in ('root', 'bass', 'application_base', 'function')) and
                all(not harmony[k] for k in ('members', 'additions', 'omissions')), 'no-chord carries contradictory selected chord content')
    _require(cursor == duration, 'harmonic coverage does not reach source ending')
    curves = {identifier: [] for identifier in staves}
    curve_ids = set()
    for curve in document['tuning_trajectories']:
        start, end = _at(curve['start'], duration), _at(curve['end'], duration, end=True)
        _require(end > start, 'tuning curve needs positive duration')
        _require(curve['id'] not in curve_ids, 'duplicate tuning curve identity')
        curve_ids.add(curve['id'])
        _require(curve['staff_id'] in staves, 'tuning curve names an absent staff')
        _decision(decisions, curve['decision_id'], {'tuning'}, start, curve['id'])
        interpolation = curve['interpolation']
        if interpolation == 'linear':
            _require(not curve['control_points'], 'linear tuning curve carries unexpected controls')
        else:
            _require(interpolation == 'cubic-bezier' and len(curve['control_points']) == 2,
                     'cubic tuning curve requires exactly two controls')
            interpolation = {'cubic-bezier': {'controls': curve['control_points']}}
        curves[curve['staff_id']].append({k: curve[k] for k in
            ('start', 'end', 'generator_start_cents', 'generator_end_cents')} | {'interpolation': interpolation})
    ambit = document['derivation_policy']['ambit_reference']
    _at(ambit['at'], duration)
    times = projection_times(score)
    request = dict(schema='melopresto.melo-ready-derivation.v1',
        reference_timeline=dict(schema='melostaff-reference-v1', initial=reference['initial_pitch'],
            events=[dict(at=e['at'], interval=dict(nPer=e['n_per'], nGen=e['n_gen'])) for e in reference['relative_key_changes']]),
        staves=[dict(id=s['id'], number=s['staff'], configurations=[dict(at=e['at'], configuration=e['configuration']) for e in s['states']],
            generator_trajectories=curves[s['id']], empty_span_range=s.get('empty_span_range')) for s in staves.values()],
        notes=[dict(id=n.id, staff_id=by_part_staff[n.part, n.staff], at=rational(times[n.id]), duration=rational(n.duration), pitch=_source_pitch(n.pitch)) for n in score.notes if n.kind == 'pitch'],
        melody_note_ids=document['roles']['melody_note_ids'], ambit_reference=ambit,
        queries=_queries(document, notes))
    derived = ready_kernel.derive(request)
    identities = {'reference': {}, 'collection': {}, 'mode': {}}
    for staff in derived['staves']:
        for output, selected in zip(staff['configurations'], staves[staff['id']]['states']):
            context = history.contexts[selected['context_id']]
            config = output['configuration']
            _bind_identity(identities['reference'], context.reference_id, output['reference_identity'], 'reference')
            _bind_identity(identities['collection'], context.collection_id, {k: config[k] for k in ('scale', 'collection_rotation', 'embedding')}, 'collection')
            _bind_identity(identities['mode'], context.mode_id, config['mode_rotation'], 'mode')
    from .ready_naming import derive_names
    package = ValidatedPackage(document, source, score, derived, receipt, [])
    names = derive_names(package)
    return ValidatedPackage(document, source, score, derived, receipt | {
        'schema': 'melopresto.melo-ready-validation.v1', 'ready': True,
        'checks': receipt['checks'] + ['complete-schema', 'decision-evidence', 'candidate-history-replay',
            'selected-contexts', 'harmonic-coverage', 'kernel-derivation', 'structural-context-identities', 'selected-chord-names']}, names)
