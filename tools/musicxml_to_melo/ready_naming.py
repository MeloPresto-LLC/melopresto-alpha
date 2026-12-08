# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Derive final selected labels through the existing shared naming cascade."""
from dataclasses import asdict, replace
from tools.chord_normalizer import tables
from tools.chord_normalizer.normalize import ChordInput, FunctionalStatement, normalize
from tools.tims_to_melo.naming_seam import ChordInterpretation, next_chord_contexts
from tools.tims_to_melo.chord_evidence import AnalysisSpan, ObservedNote, harmonic_event, validate_evidence
from tools.tims_to_melo.naming_pipeline import name_evidence
from .ready_package import _require
from .ready_time import read_rational
from .ready_validate import query_id


def derive_names(package):
    queries = {q['id']: q for q in package.derived['queries']}
    notes = {n.id: n for n in package.score.notes}
    sounding_notes = {n['id']: n['sounding'] for n in package.derived['notes']}
    staves = {s['id']: s for s in package.derived['staves']}
    prepared, interpretations = {}, []
    for harmony in package.document['harmonies']:
        if harmony['kind'] == 'no-chord':
            interpretations.append(None)
            continue
        def point(field, index=0):
            return queries[query_id(harmony['id'], field, index)]
        def coordinate(field):
            return None if harmony[field] is None else point(field)['projection']['nGen']
        members = tuple(point('members', i)['projection']['nGen'] for i in range(len(harmony['members'])))
        additions = tuple(point('additions', i)['projection']['nGen'] for i in range(len(harmony['additions'])))
        omitted = {point('omissions', i)['projection']['nGen'] for i in range(len(harmony['omissions']))}
        members = tuple(n for n in members if n not in omitted)
        root, bass, application = (coordinate(field) for field in ('root', 'bass', 'application_base'))
        start, end = read_rational(harmony['start']), read_rational(harmony['end'])
        config = next(s for s in reversed(staves[harmony['staff_id']]['configurations']) if read_rational(s['at']) <= start)
        function = None if harmony['function'] is None else FunctionalStatement(**harmony['function'])
        native = ChordInput(members, config['mode_name'] + '-mode', bass, root,
            root in set(members) | set(additions), application, function)
        # Project the same initial reference in each selected configuration.
        # The Kernel supplies this frame offset, including key changes.
        anchor = point('reference')['projection']['nGen']
        frame_offset = -anchor
        prepared[harmony['id']] = (native, start, end, frame_offset)
        interpretations.append(ChordInterpretation(
            source_global_key_claim='', source_local_key_claim='', source_function_label=harmony['source'].get('label', ''),
            source_local_tonic_ngen=frame_offset + tables.class_ngen(tables.mode_tonic(native.mode)),
            mode=native.mode, shape_root=None if function is None else function.shape_root,
            borrowed_from_mode=None if function is None else function.borrowed_from_mode,
            function_status='source_declared' if function else 'shape_root_not_stated',
            native_notes_ngen=members, native_input=asdict(native), normalizer_result=asdict(normalize(native)),
            transposition_ngen=0, transposition_equivalent=True, naming_field='extended'))
    following = next_chord_contexts(interpretations)
    results = []
    for harmony, (next_base, next_bass) in zip(package.document['harmonies'], following, strict=True):
        if harmony['kind'] == 'no-chord':
            results.append(dict(id=harmony['id'], name=None, evidence=None))
            continue
        def point(field, index=0):
            return queries[query_id(harmony['id'], field, index)]
        native, start, end, frame_offset = prepared[harmony['id']]
        native = replace(native,
            next_application_base_ngen=None if next_base is None else next_base - frame_offset,
            next_bass_ngen=None if next_bass is None else next_bass - frame_offset)
        additions = tuple(point('additions', i)['projection']['nGen'] for i in range(len(harmony['additions'])))
        # The shared chord-evidence contract and Score use quarter notes.
        # Keep Melo-Ready's exact whole-note times inside Melo-Ready only.
        span = AnalysisSpan(harmony['id'], start * 4, end * 4, native, harmony['source'], additions)
        observations = []
        for identifier in harmony['observed_note_ids']:
            note = notes[identifier]
            query = point('observed', identifier)
            projection = query['projection']
            observations.append(ObservedNote(identifier, note.at * 4, (note.at + note.duration) * 4,
                projection['nGen'], projection['nPer'], sounding_notes[identifier]['frequency_hz']))
        evidence, _ = name_evidence(span, observations)
        event = harmonic_event(evidence)
        _require(event['result']['kind'] in {'Named', 'DocumentedUnknown'} and event['name'], f"harmony {harmony['id']} has no selected final name")
        validate_evidence(event['evidence'], expected_name=event['name'])
        results.append(dict(id=harmony['id'], name=event['name'], evidence=event['evidence']))
    return results
