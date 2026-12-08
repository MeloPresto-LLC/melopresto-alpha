# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Normalize embedded textbook analysis without losing changing spine anchors."""
from collections import Counter
from fractions import Fraction as F
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from music21 import chord, converter, instrument, key, pitch, roman

from .analysis import MODE_ROTATIONS, StandardPitch, _stock_pitch
from .analysis_ready import build_event_package
from .harmalysis_source import interpret
from .preanalyzed_satb import roman_function_claim
from .ready_package import _require
from .ready_time import index_musicxml


def _fraction(value):
    return F(value).limit_denominator(1048576)


def _ties(value):
    if value is None:
        return ()
    return ('start', 'stop') if value.type == 'continue' else (value.type,)


def _pitch(value):
    p = pitch.Pitch()
    p.step, p.octave = value['step'], value['octave']
    p.accidental = pitch.Accidental(value['alter'])
    return p


def normalize_source(source, output):
    source, output = Path(source), Path(output)
    _require(not output.exists(), 'normalization output must be new')
    original = source.read_text()
    headers = next((l.split('\t') for l in original.splitlines() if l.startswith('**')), [])
    _require(headers and set(headers) <= {'**kern', '**text'}, 'embedded analysis requires kern notes and text analysis spines')
    staffs = next((l.split('\t') for l in original.splitlines() if l.startswith('*staff')), [])
    melodic_spines = [f'spine_{i}' for i, (h, s) in enumerate(zip(headers, staffs, strict=True))
                      if h == '**kern' and s == '*staff1']
    _require(len(melodic_spines) == 1, 'source must explicitly identify one top melody staff')
    score = converter.parse(source, format='humdrum', forceSource=True)
    rows, expected, mapping = [], Counter(), {}
    for number, part in enumerate(score.parts, 1):
        source_part = str(part.id)
        target_part = f'P{number}'
        mapping[source_part] = target_part
        part.id = target_part
        source_instrument = part.getInstrument(returnDefault=False)
        if source_instrument is None:
            source_instrument = instrument.Instrument()
            part.insert(0, source_instrument)
        source_instrument.partId = target_part
        for event in part.recurse().notesAndRests:
            at, duration = _fraction(event.getOffsetInHierarchy(score)), _fraction(event.duration.quarterLength)
            if event.lyrics:
                _require(len(event.lyrics) == 1 and event.lyric, 'simultaneous analytical lyrics need an explicit selection')
                rows.append(dict(at=at, source_label=event.lyric, source_part=source_part,
                    normalized_part=target_part, source_measure=event.measureNumber))
                # **text holds analytical labels, not sung lyrics. Preserve all
                # labels as separate analysis evidence, never print as syllables.
                event.lyrics = []
            members = event.notes if event.isChord else [event]
            for n in members:
                identity = None if n.isRest else (n.pitch.step, F(n.pitch.alter), n.pitch.octave)
                expected[target_part, at, duration, identity, tuple(sorted(_ties(n.tie))), event.duration.isGrace] += 1
    rows.sort(key=lambda r: r['at'])
    _require(rows and rows[0]['at'] == 0, 'source requires an opening analytical annotation')
    _require(all(a['at'] < b['at'] for a, b in zip(rows, rows[1:])), 'simultaneous analytical labels require an explicit selection')
    _require(melodic_spines[0] in mapping, 'source melody spine did not survive Humdrum parsing')
    with TemporaryDirectory(prefix='melo-humdrum-normalize-') as temporary:
        pending = Path(temporary) / 'score.musicxml'
        score.write('musicxml', fp=pending)
        contents = pending.read_bytes()
        exact = index_musicxml(contents)
        actual = Counter()
        for n in exact.notes:
            _require(n.kind in ('pitch', 'rest'), 'unexpected unpitched source normalization')
            identity = None if n.kind == 'rest' else (n.pitch['step'], F(n.pitch['alter']), int(n.pitch['octave']))
            actual[n.part, n.at*4, n.duration*4, identity, tuple(sorted(n.ties)), n.grace] += 1
        _require(actual == expected, 'Humdrum normalization changes source note/rest pitch, duration, tie or part identity')
        _require(exact.duration*4 == _fraction(score.duration.quarterLength), 'Humdrum normalization changes source duration')
        output.write_bytes(contents)
    return rows, dict(engine='music21 Humdrum parser and MusicXML writer', part_mapping=mapping,
        melody_source_part=melodic_spines[0], melody_part=mapping[melodic_spines[0]],
        matched_pitched_segments=sum(n.kind == 'pitch' for n in exact.notes), matched_rest_segments=sum(n.kind == 'rest' for n in exact.notes),
        duration_quarters=str(exact.duration*4), analysis_source='text spines associated with source staff attacks')


def build_package(source, directory, *, work_id, policy_version, corrections=(), runtime=None):
    source = Path(source)
    with TemporaryDirectory(prefix='melo-humdrum-ready-') as temporary:
        normalized = Path(temporary) / 'score.musicxml'
        rows, preparation = normalize_source(source, normalized)
        _require(len({F(c['at']) for c in corrections}) == len(corrections), 'duplicate correction at one source time')
        corrections = {F(c['at']): c for c in corrections}
        _require(all(at in {r['at'] for r in rows} for at in corrections), 'annotation correction does not match an existing source time')
        for row in rows:
            correction = corrections.get(row['at'])
            if correction:
                _require(correction['expected'] == row['source_label'] and correction.get('reason'),
                         'annotation correction must match the original label and explain the decision')
            row['selected_label'] = correction['selected'] if correction else row['source_label']
            row['correction'] = correction
        parsed, parser = interpret([r['selected_label'] for r in rows], runtime=runtime)
        total = index_musicxml(normalized.read_bytes()).duration * 4
        events, regions, observations = [], [], []
        for i, (row, value) in enumerate(zip(rows, parsed, strict=True)):
            row['interpretation'] = value
            _require(value['alternative'] is None, 'alternative source analyses require an explicit final selection')
            governing = value['governing_key']
            mode, tonic = governing['mode'], StandardPitch(**governing['tonic'])
            _require(mode in MODE_ROTATIONS, 'source governing mode requires an explicit diatonic selection')
            tonic_pitch = _pitch(governing['tonic'])
            region = dict(offset=row['at'], tonic=tonic, conventional_tonic=tonic_pitch.name, mode=mode,
                mode_rotation=MODE_ROTATIONS[mode][0], melo_mode=MODE_ROTATIONS[mode][1])
            changed = not regions or (regions[-1]['tonic'], regions[-1]['mode']) != (tonic, mode)
            if changed:
                regions.append(region)
            elif i and parsed[i-1]['tonicized_keys']:
                observations.append(region | dict(reason='The next source annotation returns to the established key; retain the already selected governing state'))
            # Harmalysis lists inner targets first. The excursion stack visits
            # the outer target before each successively nested target.
            for target in reversed(value['tonicized_keys']):
                target_mode = target['mode']
                _require(target_mode in MODE_ROTATIONS, 'nested tonicization requires a supported source mode')
                observations.append(dict(offset=row['at'], tonic=StandardPitch(**target['tonic']),
                    mode_rotation=MODE_ROTATIONS[target_mode][0],
                    reason='Retain the source nested tonicization as a candidate; the source keeps its explicitly established governing key'))
            harmony = chord.Chord([_pitch(p) for p in value['members']])
            root = _pitch(value['root'])
            harmony.root(root)
            inversion = value['inversion']
            _require(isinstance(inversion, int) and 0 <= inversion < len(value['members']), 'unsupported source chord inversion')
            bass = StandardPitch(**value['members'][inversion])
            numeral = roman.romanNumeralFromChord(harmony, key.Key(tonic_pitch.name, mode))
            events.append(dict(region, duration=(rows[i+1]['at'] if i+1 < len(rows) else total)-row['at'],
                analysis_measure_start=row['at'], figure=row['selected_label'], source_row=row, kind='chord',
                root=_stock_pitch(root, octave=4), declared_bass=bass,
                declared_pitches=tuple(StandardPitch(**p) for p in value['members']),
                function_claim=roman_function_claim(numeral)))
        evidence = Path(temporary) / 'analysis.json'
        evidence.write_text(json.dumps(dict(events=rows, parser=parser), indent=2, default=str)+'\n')
        return build_event_package(normalized, evidence, directory, events, work_id=work_id,
            melody_part=preparation['melody_part'], policy_version=policy_version,
            reader='Humdrum-Harmalysis', reader_version='0.9.1', state_events=regions, coverage='excerpt',
            candidate_observations=observations,
            source_preparation=preparation | dict(parser=parser),
            additional_resources=[dict(id='original-humdrum', role='source-evidence', path=source)],
            alignment=dict(source_coordinate='exact parsed quarter-note offsets',
                tonal_policy='adopt established keys; retain nested tonicizations without automatically changing governing state',
                corrections=list(corrections.values())))
