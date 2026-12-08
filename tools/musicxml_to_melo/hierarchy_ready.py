# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Preserve a hierarchical POP909 melody/analysis release as a complete lead sheet.

This release supplies a quantized melody, not the original piano arrangement.
The two source clocks differ: melody durations count sixteenths, chords count
quarters. Never join the manually shifted release to an original MIDI clock.
"""
from fractions import Fraction as F
import importlib.metadata
from pathlib import Path
import re
from tempfile import TemporaryDirectory

from harte.harte import Harte
from music21 import clef, key, metadata, meter, note, pitch, roman, stream, tempo

from tools.tims_to_melo.hooktheory import _choose_spelling
from .analysis import _stock_pitch
from .analysis_ready import build_event_package
from .dcml_ready import _spelling
from .midi_source import _score_attacks
from .pop909_ready import _region
from .preanalyzed_satb import roman_function_claim
from .ready_package import _require
from .ready_time import index_musicxml


def read_source(directory, *, time_signature='4/4'):
    directory = Path(directory)
    signature = meter.TimeSignature(time_signature)
    bar = F(signature.barDuration.quarterLength)
    melody, chords = [], []
    cursor = F(0)
    for ordinal, line in enumerate((directory / 'melody.txt').read_text().splitlines()):
        fields = line.split()
        _require(len(fields) == 2, 'melody row requires pitch and sixteenth duration')
        midi, duration = map(int, fields)
        _require(0 <= midi <= 127 and duration > 0, 'melody requires MIDI pitch or zero rest and positive duration')
        end = cursor + F(duration, 4)
        melody.append(dict(ordinal=ordinal, pitch=midi, at=cursor, end=end, raw=line))
        cursor = end
    _require(any(r['pitch'] for r in melody), 'source melody contains no pitched notes')
    melody_end = cursor
    cursor = F(0)
    for ordinal, line in enumerate((directory / 'finalized_chord.txt').read_text().splitlines()):
        match = re.fullmatch(r'\s*(\S+)\s+\[([^]]*)\]\s+(?:(-?\d+)\s+)?(\d+)\s*', line)
        _require(match is not None, 'chord row requires label, members, bass and quarter duration')
        label, members, bass, duration = match.groups()
        members = tuple(int(p.strip()) for p in members.split(',') if p.strip())
        bass, duration = None if bass is None else int(bass), int(duration)
        _require(duration > 0, 'chord requires positive duration')
        decision = None
        if label == 'N':
            _require(not members and bass in (None, -1), 'no-chord row must have empty members and no bass')
        else:
            harmony = Harte(label)
            selected = {p.pitchClass for p in harmony.pitches}
            _require(len(members) == len(set(members)), 'duplicate source chord members')
            if set(members) != selected:
                root, quality = label.split(':', 1)
                # Upstream chord_processing.py explicitly maps maj7 -> 7 and
                # maj9 -> 9 before deriving the redundant member column. Keep
                # both claims, but adopt the original standard Harte label.
                replacement = {'maj7': '7', 'maj9': '9'}.get(quality)
                _require(replacement is not None and set(members) == {
                    p.pitchClass for p in Harte(root + ':' + replacement).pitches},
                    'source chord members disagree with the published label without a documented parser correction')
                decision = dict(selected=sorted(selected), retained_source=list(members),
                    policy='prefer published Harte label over documented lossy derived member column',
                    evidence='preprocessing/chord_processing.py symbols: maj7 -> 7; maj9 -> 9')
            _require(bass == harmony.bass().pitchClass, 'source chord bass disagrees with the published label')
        end = cursor + duration
        chords.append(dict(ordinal=ordinal, label=label, members=members, bass=bass, member_decision=decision,
                           at=cursor, end=end, raw=line))
        cursor = end
    _require(chords, 'source chord sequence is empty')
    total = max(cursor, melody_end)
    keys = (directory / 'analyzed_key.txt').read_text().split()
    _require(len(keys) == 1, 'multiple unlocated source keys require explicit boundary decisions')
    region = _region(dict(label=keys[0]), F(0))
    bpm = F((directory / 'tempo.txt').read_text().strip())
    _require(bpm > 0, 'source tempo must be positive')
    phrases = []
    for number in (1, 2):
        path = directory / f'human_label{number}.txt'
        if not path.exists():
            continue
        raw = path.read_text().strip()
        tokens = re.findall(r'([A-Za-z])(\d+)', raw)
        _require(tokens and ''.join(a+b for a, b in tokens) == raw, 'invalid structural phrase sequence')
        at, segments = F(0), []
        for label, count in tokens:
            end = at + int(count) * bar
            _require(at < end <= total, 'structural phrase lies outside the source duration')
            segments.append(dict(label=label, at=at, end=end))
            at = end
        phrases.append(dict(analyst=number, raw=raw, segments=segments))
    return dict(melody=melody, chords=chords, duration=total, melody_end=melody_end,
                region=region, bpm=bpm, time_signature=time_signature, phrases=phrases)


def verify_melody(data, score):
    expected = [(r['pitch'], r['at'], r['end']) for r in data['melody'] if r['pitch']]
    actual = [(r['pitch'], r['at'], r['end']) for r in _score_attacks(score)]
    _require(actual == expected, 'normalized melody changes source attacks, pitches or durations')
    _require(score.duration * 4 == data['duration'], 'normalized melody changes complete source duration')
    return dict(matched_attacks=len(expected), normalized_pitched_segments=sum(n.kind == 'pitch' for n in score.notes))


def normalize_melody(data, output):
    output = Path(output)
    _require(not output.exists(), 'normalization output must be new')
    score = stream.Score()
    score.metadata = metadata.Metadata(title='Hierarchical POP909 melody and analysis')
    part = stream.Part(id='melody')
    part.partName = 'Melody'
    part.insert(0, clef.TrebleClef())
    part.insert(0, meter.TimeSignature(data['time_signature']))
    part.insert(0, key.Key(data['region']['conventional_tonic'], data['region']['mode']))
    part.insert(0, tempo.MetronomeMark(number=float(data['bpm'])))
    spellings = []
    for row in data['melody']:
        duration = row['end'] - row['at']
        if row['pitch'] == 0:
            value = note.Rest(quarterLength=duration)
        else:
            fifths = key.Key(data['region']['conventional_tonic'], 'major').sharps
            spelling = _spelling(_choose_spelling(row['pitch'] % 12, near=fifths))
            written = pitch.Pitch()
            written.step, written.octave = spelling.step, spelling.octave
            written.accidental = pitch.Accidental(spelling.alter)
            written.octave += (row['pitch'] - written.midi) // 12
            _require(written.midi == row['pitch'], 'source spelling changes melody register')
            value = note.Note(written, quarterLength=duration)
            spellings.append(dict(ordinal=row['ordinal'], spelling=written.nameWithOctave))
        part.insert(row['at'], value)
    trailing = data['duration'] - data['melody_end']
    if trailing:
        part.insert(data['melody_end'], note.Rest(quarterLength=trailing))
    score.insert(0, part)
    with TemporaryDirectory(prefix='melo-hierarchy-normalize-') as temporary:
        pending = Path(temporary) / 'score.musicxml'
        score.write('musicxml', fp=pending)
        contents = pending.read_bytes()
        proof = verify_melody(data, index_musicxml(contents))
        output.write_bytes(contents)
    return dict(verification=proof, melody_clock='sixteenth-note units', chord_clock='quarter-note units',
        meter=data['time_signature'], meter_basis='explicit adapter argument; released pattern analyzer uses 16 sixteenths per bar',
        spelling=dict(policy='existing closest-fifth source spelling near the published key', notes=spellings),
        trailing_rest_quarters=str(trailing), trailing_rest_basis='melody ends before the released harmonic timeline',
        accompaniment_notes_generated=0, tempo_policy='retain only the first tempo supplied by the preprocessed release')


def build_package(source, directory, *, work_id, policy_version, time_signature='4/4'):
    source = Path(source)
    data = read_source(source, time_signature=time_signature)
    region, events = data['region'], []
    for row in data['chords']:
        event = dict(region, offset=row['at'], duration=row['end']-row['at'], analysis_measure_start=row['at'],
            figure=row['label'], source_row=row, kind='no-chord', root=None, declared_bass=None,
            declared_pitches=(), selected_function=None)
        if row['label'] != 'N':
            harmony = Harte(row['label'])
            root = pitch.Pitch(harmony.get_root().replace('b', '-'))
            harmony.root(root)
            numeral = roman.romanNumeralFromChord(harmony, key.Key(region['conventional_tonic'], region['mode']))
            event.pop('selected_function')
            event.update(kind='chord', root=_stock_pitch(root, octave=4), declared_bass=_stock_pitch(harmony.bass(), octave=4),
                declared_pitches=tuple(_stock_pitch(p, octave=4) for p in harmony.pitches),
                function_claim=roman_function_claim(numeral))
            event['source_row'] = row | dict(functional_interpretation=numeral.figure,
                function_engine='music21', bass_policy='source preprocessing writes the analytical bass, including labeled inversion')
        events.append(event)
    if data['chords'][-1]['end'] < data['duration']:
        at = data['chords'][-1]['end']
        events.append(dict(region, offset=at, duration=data['duration']-at, analysis_measure_start=at,
            figure='unspecified source harmony: select no chord label', source_row=dict(gap=True),
            kind='no-chord', root=None, declared_bass=None, declared_pitches=(), selected_function=None))
    resources = [dict(id=identifier, role='source-analysis', path=source/name) for identifier, name in [
        ('source-melody', 'melody.txt'), ('source-keys', 'analyzed_key.txt'), ('source-tempo', 'tempo.txt'),
        ('source-human-label-1', 'human_label1.txt'), ('source-human-label-2', 'human_label2.txt')]
        if (source/name).exists()]
    for identifier, name in [('source-parser', 'preprocessing/chord_processing.py'),
                             ('source-format-writer', 'preprocessing/finalize_chord.py'),
                             ('source-structure-reader', 'pattern_analyzer/main.cpp'),
                             ('source-format-description', 'README.txt')]:
        evidence = source.parent.parent / name
        if evidence.exists():
            resources.append(dict(id=identifier, role='source-evidence', path=evidence))
    with TemporaryDirectory(prefix='melo-hierarchy-ready-') as temporary:
        normalized = Path(temporary) / 'score.musicxml'
        preparation = normalize_melody(data, normalized)
        part = index_musicxml(normalized.read_bytes()).notes[0].part
        return build_event_package(normalized, source/'finalized_chord.txt', directory, events,
            work_id=work_id, melody_part=part, policy_version=policy_version,
            reader='POP909-hierarchy', reader_version='1', state_events=[region], profile='lead-sheet',
            additional_resources=resources, source_preparation=preparation,
            alignment=dict(source_coordinate='manually shifted source quarters', structural_analysts=data['phrases'],
                harmony_parser=dict(name='harte-library', version=importlib.metadata.version('harte-library'))))
