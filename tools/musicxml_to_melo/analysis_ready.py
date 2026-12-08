# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Shared selected-analysis construction for already aligned source assertions."""

from collections import Counter
from dataclasses import asdict
from fractions import Fraction
import hashlib
import json
from pathlib import Path

from lxml import etree

from . import ready_kernel
from .modulation_stack import Candidate, Context, Decision, ModulationHistory
from .ready_package import _canonical, _require
from .ready_time import SoundingNotes, index_musicxml, rational, read_rational
from .ready_validate import validate_package


def _identity(value):
    return hashlib.sha256(_canonical(value).encode()).hexdigest()


def _regions(events, generator, period):
    return ready_kernel.derive(dict(schema='melopresto.melo-ready-diatonic-regions.v1',
        reference_register_policy='preserve-opening-reference-octave', generator_cents=generator, period_cents=period,
        regions=[dict(id=str(i), at=rational(e['offset'] / 4), tonic=asdict(e['tonic']), mode_rotation=e['mode_rotation']) for i, e in enumerate(events)]))


def _context(event, region):
    config = region['configuration']
    return Context(f"{event['tonic'].step}:{event['tonic'].alter}:{event['mode_rotation']}",
        'reference:' + _identity(region['reference_pitch']),
        'collection:' + _identity({k: config[k] for k in ('scale', 'collection_rotation', 'embedding')}),
        region['mode_name'])


def build_event_package(source: Path, analysis_path: Path, directory: Path, events, *,
                        work_id: str, melody_part: str, policy_version: str,
                        reader: str, reader_version: str, state_events=None,
                        alignment=None, diagnostics=None, frozen=None,
                        generator_cents=700.0, period_cents=1200.0,
                        adjudication_decisions=(), adjudication_mode='literal-source',
                        additional_resources=(), source_preparation=None,
                        melody_staff=None, melody_voice=None, empty_span_ranges=None,
                        coverage='complete-work', profile='complete-score', retain_repeated_candidates=False,
                        candidate_observations=()):
    """Apply explicit source claims through one shared complete analysis path."""
    import music21
    from .preanalyzed_satb import _parse_source, _state_timeline, published_function
    source, analysis_path, directory = Path(source), Path(analysis_path), Path(directory)
    _require(not directory.exists() or not any(directory.iterdir()), 'Melo-Ready package destination must be empty')
    tree, member, _ = _parse_source(source)
    source_bytes = etree.tostring(tree, encoding='utf-8', xml_declaration=True)
    exact = index_musicxml(source_bytes)
    melody = [n.id for n in exact.notes if n.part == melody_part and n.kind == 'pitch'
              and (melody_staff is None or n.staff == melody_staff)
              and (melody_voice is None or n.voice == str(melody_voice))]
    _require(melody, 'explicit melody selector has no pitched source notes')
    state_events = events if state_events is None else state_events
    alignment, diagnostics = alignment or {}, diagnostics or {}
    timing = diagnostics.get('timing')
    pitch_alignment = diagnostics.get('pitch_alignment')
    harmonic_alignment = diagnostics.get('harmonic_alignment')
    prelude = diagnostics.get('prelude')
    from .mt_adjudication import adjudicate_state_timeline
    supplied = tuple(adjudication_decisions)
    _require(frozen is None or not supplied, 'choose frozen endpoint records or supplied decisions, not both')
    _, adjudication = adjudicate_state_timeline(state_events, supplied, mode=adjudication_mode,
        retain_repeated_candidates=retain_repeated_candidates)
    tonal = _state_timeline(state_events, retain_repeated=retain_repeated_candidates)
    canonical = _regions(tonal, generator_cents, period_cents)
    contexts = [_context(e, r) for e, r in zip(tonal, canonical['regions'], strict=True)]
    history = ModulationHistory(contexts[0], complete_work=coverage == 'complete-work')
    candidates, decisions = [], []
    def record(identifier, dimension, at, reason, **extra):
        return dict(id=identifier, dimension=dimension, at=rational(at), revision=1,
            policy_version=policy_version, reason=reason, evidence_ids=['analysis', 'policy'], confidence=1.0, **extra)
    decisions.append(record('opening', 'configuration', Fraction(0), 'Adopt the analyzed opening context', selected_id=contexts[0].id))
    chosen = [] if frozen is None else frozen['frozen_decision_records']
    _require(frozen is None or len(chosen) == len(tonal) - 1, 'frozen decision count differs from source tonal boundaries')
    for i, (event, context) in enumerate(zip(tonal[1:], contexts[1:], strict=True), 1):
        identifier = f'{work_id}:transition:{i:03d}'
        at = event['offset'] / 4
        history.add_candidate(Candidate(identifier, at, context, ('analysis', 'policy')))
        candidates.append(dict(id=identifier, at=rational(at), context=asdict(context), evidence=['analysis', 'policy']))
    current = contexts[0].id
    for i, candidate in enumerate(candidates):
        choice = None if frozen is None else chosen[i]
        if frozen is None and adjudication_mode == 'adjudicated':
            decision = supplied[i]
            _require(decision.candidate_id == candidate['id'], 'supplied decision belongs to another work')
            choice = dict(candidate_id=decision.candidate_id,
                timing=dict(offset_quarter_notes=str(read_rational(candidate['at']) * 4)),
                operational_state_change=decision.state_change,
                reason='Apply supplied ' + decision.outcome + ' outcome; ' + '; '.join(decision.reason_codes),
                confidence=decision.confidence if decision.confidence is not None else 1.0)
        if choice is not None:
            _require(choice['candidate_id'] == candidate['id'] and Fraction(choice['timing']['offset_quarter_notes']) / 4 == read_rational(candidate['at']), 'frozen decision identity or time differs from source')
        adopt = True if choice is None else choice['operational_state_change']
        reason = f'Explicitly adopt the published {reader} tonal region' if choice is None else choice['reason']
        source_context = current
        if frozen is not None:
            # Preserve the evaluated source from the original record even when
            # the source became stale; the correction below must repair it.
            source_context = contexts[i].id
        d = record(candidate['id'], 'tonal', read_rational(candidate['at']), reason,
            evaluated_source=source_context, evaluated_destination=contexts[i + 1].id,
            adopt=adopt, dependencies=[])
        if choice is not None: d['confidence'] = choice['confidence']
        decisions.append(d)
        history.select(Decision(d['id'], 1, d['evaluated_source'], d['evaluated_destination'],
            read_rational(d['at']), adopt, policy_version, reason))
        if adopt: current = d['evaluated_destination']
    if frozen is not None and frozen.get('reevaluated_operational_alternative'):
        correction = frozen['reevaluated_operational_alternative']
        target = correction['transition_to_reevaluate']['candidate_id']
        start = next(i for i, c in enumerate(candidates) if c['id'] == target)
        current = contexts[0].id
        for candidate in candidates[:start]:
            old = history.decisions[candidate['id']]
            if old.adopt: current = old.evaluated_destination
        for candidate in candidates[start:]:
            old = history.decisions[candidate['id']]
            reason = ('; '.join(correction['supporting_observations']) if candidate['id'] == target
                else 'Revalidate the frozen return after correcting the preceding evaluated departure')
            d = record(candidate['id'], 'tonal', old.at, reason, evaluated_source=current,
                evaluated_destination=old.evaluated_destination, adopt=old.adopt, dependencies=[])
            d['revision'] = 2
            decisions.append(d)
            history.select(Decision(d['id'], 2, current, old.evaluated_destination, old.at,
                old.adopt, policy_version, reason))
            if old.adopt: current = old.evaluated_destination
    timeline = history.selected_timeline()
    if candidate_observations:
        # These source interpretations do not select governing changes. Derive
        # context identities through the same Kernel register policy, then
        # retain actual source times (including simultaneous nested readings).
        supplemental = []
        context_cache = {}
        for number, observation in enumerate(candidate_observations, 1):
            at = observation['offset'] / 4
            _require(0 <= at < exact.duration and observation.get('reason'), 'candidate observation needs source time and selected reason')
            key = _canonical(dict(tonic=asdict(observation['tonic']), mode=observation['mode_rotation']))
            if key not in context_cache:
                # The second probe time is a context-derivation coordinate,
                # never a source event or an emitted transition. Its only
                # purpose is to apply the opening reference-register policy.
                probe = observation | {'offset': Fraction(1)}
                region = _regions([tonal[0], probe], generator_cents, period_cents)['regions'][1]
                context_cache[key] = _context(observation, region)
            context = context_cache[key]
            identifier = f'{work_id}:observation:{number:03d}'
            candidate = Candidate(identifier, at, context, ('analysis', 'policy'))
            source_context = next(t['context_id'] for t in reversed(timeline) if read_rational(t['at']) <= at)
            selected = record(identifier, 'tonal', at, observation['reason'],
                evaluated_source=source_context, evaluated_destination=context.id, adopt=False, dependencies=[])
            supplemental.append((candidate, selected))
        combined = sorted([*history.candidates, *(c for c, _ in supplemental)], key=lambda c: c.at)
        replay = ModulationHistory(history.opening, complete_work=history.complete_work, home_context=history.home_context)
        for candidate in combined:
            replay.add_candidate(candidate)
        for selected in history.decision_history:
            replay.select(selected)
        for candidate, selected in supplemental:
            replay.select(Decision(candidate.id, 1, selected['evaluated_source'], candidate.context.id,
                candidate.at, False, policy_version, selected['reason']))
            decisions.append(selected)
        _require(replay.selected_timeline() == timeline, 'candidate evidence changed the selected governing timeline')
        history = replay
        candidates = [dict(id=c.id, at=rational(c.at), context=asdict(c.context), evidence=list(c.evidence)) for c in combined]
    selected_events = [next(e for e, c in zip(tonal, contexts) if c.id == t['context_id']) | {'offset': read_rational(t['at']) * 4} for t in timeline]
    selected = _regions(selected_events, generator_cents, period_cents)
    states = [dict(at=r['at'], context_id=t['context_id'], decision_id=t['decision_id'] or 'opening', configuration=r['configuration']) for t, r in zip(timeline, selected['regions'], strict=True)]
    reference = selected['reference_timeline']
    changes = [dict(at=e['at'], n_per=e['interval']['nPer'], n_gen=e['interval']['nGen'],
        decision_id=next(t['decision_id'] for t in timeline if t['at'] == e['at'])) for e in reference['events']]
    staff_keys = sorted({(n.part, n.staff) for n in exact.notes})
    staff_ids = {key: f'{key[0]}:staff:{key[1]}' for key in staff_keys}
    empty_span_ranges = empty_span_ranges or {}
    _require(set(empty_span_ranges).issubset(staff_ids), 'empty-span range names an absent source staff')
    harmonic_staff = staff_ids[next(key for key in staff_keys if key[0] == melody_part)]
    harmonies = []
    sounding=SoundingNotes(exact.notes)
    def silence(start, end):
        _require(not sounding(start, end),
            'unanalysed sounding gap requires a selected harmonic decision')
        identifier = f'silence:{start}:{end}'
        selected_id = 'select:' + identifier
        harmonies.append(dict(id=identifier, start=rational(start), end=rational(end), decision_id=selected_id,
            kind='no-chord', root=None, bass=None, members=[], additions=[], omissions=[], application_base=None,
            function=None, source=dict(resource_id='score', label='silent source interval'),
            observed_note_ids=[], staff_id=harmonic_staff))
        decisions.append(record(selected_id, 'harmony', start,
            'The source interval contains no sounding pitched notes; select no chord', selected_id=identifier))
    cursor = Fraction(0)
    for i, event in enumerate(events):
        start = event['offset'] / 4
        end = min((event['offset'] + event['duration']) / 4, exact.duration)
        if start > cursor:
            silence(cursor, start)
        _require(start >= cursor and end > start, f'{reader} harmonic intervals overlap or lie beyond the source')
        boundaries = sorted({start, end, *(read_rational(t['at']) for t in timeline if start < read_rational(t['at']) < end)})
        for j, (left, right) in enumerate(zip(boundaries, boundaries[1:])):
            identifier = f'harmony:{i}:{j}'
            decision_id = 'select:' + identifier
            region = next(r for r in reversed(selected['regions']) if read_rational(r['at']) <= left)
            function = (event['selected_function'] if 'selected_function' in event
                        else published_function(event['function_claim'], region['mode_name'] + '-mode'))
            harmonies.append(dict(id=identifier, start=rational(left), end=rational(right), decision_id=decision_id,
                kind=event.get('kind', 'chord'), root=None if event['root'] is None else asdict(event['root']),
                bass=None if event['declared_bass'] is None else asdict(event['declared_bass']),
                members=[asdict(p) for p in event['declared_pitches']], additions=[], omissions=[], application_base=None,
                function=None if function is None else asdict(function),
                source=dict(label=event['figure'], tonic=event['conventional_tonic'], mode=event['mode'],
                    resource_id='analysis', ordinal=i, offset_quarter_notes=str(event['offset']), reader=reader, original_row=event.get('source_row')),
                observed_note_ids=[n.id for n in sounding(left, right)], staff_id=harmonic_staff))
            decisions.append(record(decision_id, 'harmony', left, event.get('decision_reason', 'Adopt the published analysis with exact performed-note evidence'), selected_id=identifier))
        cursor = end
    if cursor < exact.duration:
        silence(cursor, exact.duration)
    weights = Counter()
    for i, state in enumerate(states):
        end = read_rational(states[i + 1]['at']) if i + 1 < len(states) else exact.duration
        weights[state['context_id']] += end - read_rational(state['at'])
    ambit_state = max(states, key=lambda state: weights[state['context_id']])
    policy_bytes = json.dumps(dict(policy_version=policy_version, frozen=frozen,
        adjudication_mode=adjudication_mode, supplied_decisions=[asdict(d) for d in supplied],
        source_adoption='literal-source' if frozen is None else 'frozen-with-endpoint-revalidation',
        reference_register_policy='preserve-opening-reference-octave'), indent=2).encode()
    analysis_filename = 'analysis' + analysis_path.suffix
    files = {'score.musicxml': source_bytes, analysis_filename: analysis_path.read_bytes(), 'policy.json': policy_bytes}
    resources = [dict(id=identifier, role=role, uri=filename, sha256=hashlib.sha256(files[filename]).hexdigest(),
        producer=dict(name=name, version=version)) for identifier, role, filename, name, version in [
            ('score', 'standard-score', 'score.musicxml', 'source-score-XML', '1'),
            ('analysis', 'source-analysis', analysis_filename, reader, reader_version),
            ('policy', 'selected-analysis', 'policy.json', 'MeloPresto-analysis-policy', policy_version)]]
    for item in additional_resources:
        filename = item['id'] + Path(item['path']).suffix
        _require(filename not in files and item['id'] not in {r['id'] for r in resources}, 'duplicate additional source resource')
        files[filename] = Path(item['path']).read_bytes()
        resources.append(dict(id=item['id'], role=item['role'], uri=filename,
            sha256=hashlib.sha256(files[filename]).hexdigest(), producer=dict(name='preserved-source-artifact', version='1')))
    document = dict(schema='melopresto.melo-ready.v1',
        work=dict(id=work_id, movement_id=work_id, edition_id=hashlib.sha256(source_bytes).hexdigest(),
            title=tree.getroot().findtext('movement-title') or work_id, coverage=coverage, profile=profile),
        resources=resources,
        anchors=dict(score_resource_id='score', score_map=exact.to_json(), source_maps=[dict(resource_id='analysis', reader=reader, alignment=alignment)], occurrence_map=[]),
        reference_timeline=dict(initial_pitch=reference['initial'], relative_key_changes=changes),
        configurations=[dict(id=staff_ids[p, s], part=p, staff=s, states=states,
            **({'empty_span_range': empty_span_ranges[p, s]} if (p, s) in empty_span_ranges else {})) for p, s in staff_keys],
        roles=dict(melody_note_ids=melody, unpitched='preserve', staves=[dict(part=p, staff=s, target_instrument='jammer') for p, s in staff_keys]),
        harmonies=harmonies, candidate_stack=dict(opening=asdict(contexts[0]), home=None, history=history.candidate_stack()),
        decisions=decisions, tonal_candidates=candidates, tuning_trajectories=[],
        derivation_policy=dict(kernel_contract='melopresto.melo-ready-derivation.v1', naming_contract='melo.chord-evidence.v1',
            melody_scope='explicit source part/staff/voice selector; complete melody under duration-dominant selected context',
            ambit_reference=dict(staff_id=harmonic_staff, at=ambit_state['at']), extent='kernel-fit-source-notes',
            spelling='preserve-source', source_pitch_treatment='written-pitch-evidence'),
        provenance=dict(producer=reader + '-to-Melo-Ready', policy_version=policy_version,
            tools=[dict(name='music21', version=music21.__version__), dict(name='MeloPresto-' + reader + '-reader', version=reader_version)],
            parameters=dict(source_path=str(source), source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(), package_member=member,
                timing=timing, pitch_alignment=pitch_alignment, harmonic_alignment=harmonic_alignment, prelude=prelude,
                adjudication=adjudication, selected_regions=[dict(offset=str(e['offset']),
                    conventional_tonic=e['conventional_tonic'], mode=e['mode'], melo_mode=e['melo_mode']) for e in selected_events],
                source_preparation=source_preparation, melody_selector=dict(part=melody_part, staff=melody_staff, voice=melody_voice),
                harmonic_coverage_policy='Clip final analytical duration to exact source end; choose no chord only for verified silent gaps',
                reference_register_policy='preserve-opening-reference-octave'),
            evidence_ids=[r['id'] for r in resources], associated_mei_id=None))
    directory.mkdir(parents=True, exist_ok=True)
    for filename, contents in files.items(): (directory / filename).write_bytes(contents)
    # Reader diagnostics contain exact Fractions; metadata represents those as
    # strings, while all normative score times use reduced numerator pairs.
    (directory / 'melo-ready.json').write_text(json.dumps(document, indent=2, default=str))
    validate_package(directory)
    return json.loads((directory / 'melo-ready.json').read_text())
