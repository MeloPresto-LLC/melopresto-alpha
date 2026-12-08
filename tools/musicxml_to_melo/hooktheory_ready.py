# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Normalize one supplied Sheet Sage/Hooktheory excerpt, never invent backing parts."""
from fractions import Fraction as F
import gzip
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from music21 import clef, metadata, meter, note, pitch, stream

from tools.chord_normalizer.normalize import FunctionalStatement
from tools.tims_to_melo.hooktheory import _choose_spelling, interpret_harmony, mode_from_scale_intervals
from .analysis import MODE_ROTATIONS
from .analysis_ready import build_event_package
from .dcml_ready import _spelling
from .ready_package import _require
from .ready_time import index_musicxml


def select_excerpt(release, identifier, output):
    release = Path(release)
    raw = release.read_bytes()
    source = json.loads(gzip.decompress(raw) if release.suffix == '.gz' else raw)
    _require(identifier in source, 'requested Hooktheory excerpt is absent')
    item = source[identifier]
    _require(item.get('hooktheory', {}).get('id') == identifier, 'Hooktheory excerpt identity disagrees with release key')
    Path(output).write_text(json.dumps(item, indent=2) + '\n')
    return dict(release_path=str(release.resolve()), release_sha256=hashlib.sha256(raw).hexdigest(),
                object_key=identifier, selected_sha256=hashlib.sha256(Path(output).read_bytes()).hexdigest())


def _time(value):
    return F(str(value))


def _key(row):
    mode = mode_from_scale_intervals(row['scale_degree_intervals'])
    _require(mode is not None, 'Hooktheory source scale is not diatonic')
    name, (rotation, _) = next((n, v) for n, v in MODE_ROTATIONS.items() if v[1] == mode)
    tonic = _spelling(_choose_spelling(row['tonic_pitch_class']))
    return dict(offset=_time(row['beat']), tonic=tonic, conventional_tonic=tonic.step +
        ('#' * tonic.alter if tonic.alter >= 0 else 'b' * -tonic.alter), mode=name,
        mode_rotation=rotation, melo_mode=mode, source_key=row)


def _inputs(item):
    a = item['annotations']
    total = _time(a['num_beats'])
    _require(total > 0, 'Hooktheory excerpt needs positive duration')
    meters, keys = a['meters'], a['keys']
    for rows, name in ((meters, 'meter'), (keys, 'key')):
        _require(rows and _time(rows[0]['beat']) == 0, f'Hooktheory opening {name} is absent')
        times = [_time(r['beat']) for r in rows]
        _require(all(0 <= t < total for t in times) and all(x < y for x, y in zip(times, times[1:])),
                 f'Hooktheory {name} changes are outside the excerpt or unordered')
    # The finite route has a verified quarter-note pulse. Other pulse units
    # require a separately tested source-coordinate mapping before conversion.
    _require(all(r['beat_unit'] == 4 and int(r['beats_per_bar']) > 0 for r in meters),
             'Hooktheory normalizer currently requires a quarter-note beat unit')
    regions = [_key(row) for row in keys]
    _require(a['melody'], 'Hooktheory lead sheet has no melody')
    for field in ('melody', 'harmony'):
        cursor = F(0)
        for row in a[field]:
            start, end = _time(row['onset']), _time(row['offset'])
            _require(0 <= start < end <= total, f'Hooktheory {field} event lies outside the excerpt')
            _require(start >= cursor, f'Hooktheory {field} events overlap or are unordered')
            cursor = end
    return a, total, regions


def _active(regions, at):
    return next(r for r in reversed(regions) if r['offset'] <= at)


def verify_melody(item, score, *, base_octave=4):
    """Compare every source attack/pitch/duration with exact tied score segments."""
    a, total, _ = _inputs(item)
    _require(score.duration * 4 == total, 'normalized melody changes excerpt duration')
    actual = iter(n for n in score.notes if n.kind == 'pitch')
    count = 0
    for row in a['melody']:
        cursor, end = _time(row['onset']), _time(row['offset'])
        source_start = cursor
        midi = (1 + base_octave + int(row['octave'])) * 12 + int(row['pitch_class'])
        while cursor < end:
            n = next(actual, None)
            _require(n is not None, 'normalized melody lost a source note')
            value = pitch.Pitch()
            value.step, value.octave = n.pitch['step'], int(n.pitch['octave'])
            value.accidental = pitch.Accidental(float(F(n.pitch['alter'])))
            _require(not n.grace and n.at * 4 == cursor and n.duration > 0
                     and (n.at + n.duration) * 4 <= end and value.midi == midi,
                     'normalized melody changes source onset, duration or register')
            cursor = (n.at + n.duration) * 4
            expected = set()
            if n.at * 4 > source_start:
                expected.add('stop')
            if cursor < end:
                expected.add('start')
            _require(set(n.ties) == expected, 'normalized melody tie changes a source attack')
            count += 1
    _require(next(actual, None) is None, 'normalized melody invented extra pitched notes')
    return dict(matched_melody_events=len(a['melody']), normalized_pitched_segments=count)


def normalize_excerpt(item, output, *, base_octave=4):
    """Use music21 for standard notation; retain source pulse and relative octaves."""
    a, total, regions = _inputs(item)
    score = stream.Score()
    score.metadata = metadata.Metadata(title=item.get('hooktheory', {}).get('song', 'Hooktheory excerpt'))
    part = stream.Part(id='melody')
    part.partName = 'Melody'
    part.insert(0, clef.TrebleClef())
    for row in a['meters']:
        part.insert(_time(row['beat']), meter.TimeSignature(f"{row['beats_per_bar']}/4"))
    cursor = F(0)
    spelling_evidence = []
    for ordinal, row in enumerate(a['melody']):
        start, end = _time(row['onset']), _time(row['offset'])
        if start > cursor:
            part.insert(cursor, note.Rest(quarterLength=start-cursor))
        source_key = _active(regions, start)['source_key']
        tonic = _choose_spelling(source_key['tonic_pitch_class'])
        written = _spelling(_choose_spelling(row['pitch_class'], near=tonic))
        value = pitch.Pitch()
        value.step, value.octave = written.step, written.octave
        value.accidental = pitch.Accidental(written.alter)
        # Sheet Sage data.py::iter_hooktheory uses this exact source convention.
        midi = (1 + base_octave + int(row['octave'])) * 12 + int(row['pitch_class'])
        value.octave += (midi - int(value.midi)) // 12
        _require(value.midi == midi, 'inferred source spelling changes melody pitch')
        part.insert(start, note.Note(value, quarterLength=end-start))
        spelling_evidence.append(dict(ordinal=ordinal, source=row, spelling=value.nameWithOctave))
        cursor = end
    if cursor < total:
        part.insert(cursor, note.Rest(quarterLength=total-cursor))
    score.insert(0, part)
    output = Path(output)
    with TemporaryDirectory(prefix='melo-hooktheory-normalize-') as staging:
        target = Path(staging) / 'score.musicxml'
        score.write('musicxml', fp=target)
        contents = target.read_bytes()
        exact = index_musicxml(contents)
        verification = verify_melody(item, exact, base_octave=base_octave)
        output.write_bytes(contents)
    return dict(source_melody_events=len(a['melody']), accompaniment_notes_generated=0,
        register=dict(base_octave=base_octave, basis='Sheet Sage iter_hooktheory default_octave=4'),
        spelling=dict(policy='existing Hooktheory adapter: closest fifth spelling to source tonic', notes=spelling_evidence),
        coverage='excerpt', profile='lead-sheet', notation_engine='music21', verification=verification)


def build_package(source, directory, *, work_id, policy_version, base_octave=4, source_selection=None):
    source = Path(source)
    item = json.loads(source.read_text())
    a, total, regions = _inputs(item)
    events = []
    cursor = F(0)
    def append(row, start, end):
        boundaries = sorted({start, end, *(r['offset'] for r in regions if start < r['offset'] < end)})
        for left, right in zip(boundaries, boundaries[1:]):
            region = _active(regions, left)
            event = dict(region, offset=left, duration=right-left, analysis_measure_start=left,
                source_row=row, selected_function=None, kind='no-chord', root=None, declared_bass=None,
                declared_pitches=(), figure='unspecified source harmony: select no chord label')
            if row is not None:
                key = region['source_key']
                interpreted = interpret_harmony(row, tonic_pitch_class=key['tonic_pitch_class'],
                    scale_degree_intervals=key['scale_degree_intervals'])
                _require(interpreted.failure is None, str(interpreted.failure))
                tonic = _choose_spelling(key['tonic_pitch_class'])
                root = _choose_spelling(row['root_pitch_class'], near=tonic)
                offsets = [0]
                for interval in row['root_position_intervals']:
                    offsets.append(offsets[-1] + interval)
                members = tuple(_spelling(_choose_spelling((row['root_pitch_class'] + d) % 12, near=root)) for d in offsets)
                selected = interpreted.interpretation
                function = (FunctionalStatement(selected.shape_root, selected.borrowed_from_mode)
                            if selected.shape_root is not None or selected.borrowed_from_mode is not None else None)
                event.update(kind='chord', root=_spelling(root), declared_bass=members[row['inversion']],
                    declared_pitches=tuple(dict.fromkeys(members)), selected_function=function,
                    figure='Hooktheory analytical harmony',
                    source_row=dict(annotation=row, spelling_alternatives=interpreted.spelling_alternatives,
                                    membership=interpreted.membership_status, function_status=selected.function_status))
            events.append(event)
    for row in a['harmony']:
        start, end = _time(row['onset']), _time(row['offset'])
        if start > cursor:
            append(None, cursor, start)
        append(row, start, end)
        cursor = end
    if cursor < total:
        append(None, cursor, total)
    with TemporaryDirectory(prefix='melo-hooktheory-ready-') as staging:
        normalized = Path(staging) / 'score.musicxml'
        preparation = normalize_excerpt(item, normalized, base_octave=base_octave)
        part = index_musicxml(normalized.read_bytes()).notes[0].part
        return build_event_package(normalized, source, Path(directory), events, work_id=work_id,
            melody_part=part, policy_version=policy_version, reader='Hooktheory-SheetSage', reader_version='1',
            state_events=regions, coverage='excerpt', profile='lead-sheet', source_preparation=preparation,
            additional_resources=[] if source_selection is None else [
                dict(id='release-selection', role='source-evidence', path=source_selection)],
            alignment=dict(source_coordinate='quarter-note beat', source_harmony_events=len(a['harmony'])))
