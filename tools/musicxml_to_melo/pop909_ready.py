# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Join an original POP909 performance and timed labels to complete notation.

Score supplies conventional notation; harte-library supplies spelled source
chords; music21 supplies conventional functional interpretation. The shared
builder and public Kernel alone derive MeloPresto notation and selected states.
"""
from fractions import Fraction as F
import importlib.metadata
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory

from harte.harte import Harte
from lxml import etree
from music21 import key, pitch, roman

from .analysis import MODE_ROTATIONS, _stock_pitch
from .analysis_ready import build_event_package
from .midi_source import read_performance, verify_notation
from .native_source import normalize
from .preanalyzed_satb import roman_function_claim
from .ready_package import _require
from .ready_time import index_musicxml


MIDI_OPTIONS = b'''<MidiOptions><HumanPerformance>false</HumanPerformance><QuantValue>3</QuantValue><VoiceCount>3</VoiceCount><RecognizePickupBar>false</RecognizePickupBar><SimplifyDurations>false</SimplifyDurations><ShowStaccato>false</ShowStaccato></MidiOptions>'''


def source_track_parts(performance, source):
    root = etree.fromstring(source, etree.XMLParser(resolve_entities=False, no_network=True))
    parts = root.findall('part-list/score-part')
    result = {}
    for track in sorted({n.track for n in performance.notes}):
        name = performance.track_names[track]
        matches = [p.get('id') for p in parts if name and p.findtext('part-name', '').split(', ')[-1] == name]
        _require(len(matches) == 1 and matches[0] not in result.values(), 'source track name must identify one unique normalized part')
        result[track] = matches[0]
    return result


def normalize_performance(source, output, executable):
    output = Path(output)
    _require(not output.exists(), 'normalization output must be new')
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix='.midi-normalize-', dir=output.parent) as temporary:
        pending = Path(temporary) / 'score.musicxml'
        receipt = normalize(source, pending, executable, midi_options=MIDI_OPTIONS)
        performance = read_performance(source, repeated_note_policy='first-in-first-out')
        contents = pending.read_bytes()
        receipt['verification'] = verify_notation(performance, index_musicxml(contents),
            source_track_parts(performance, contents), onset_tolerance=F(1, 8), end_tolerance=F(1, 4))
        os.replace(pending, output)
    receipt['midi_options'] = MIDI_OPTIONS.decode()
    receipt['normalizer'] = 'MeloPresto Score MIDI-to-MusicXML with explicit quarter-note clock'
    return receipt


def _rows(path):
    rows = []
    cursor = F(0)
    for ordinal, line in enumerate(Path(path).read_text().splitlines()):
        fields = line.split()
        _require(len(fields) == 3, 'timed label requires start, end and label')
        start, end = F(fields[0]), F(fields[1])
        # Published decimal renderings can differ below one microsecond.
        _require(start >= 0 and start < end and start + F(1, 1000000) >= cursor, 'unordered or overlapping timed labels')
        rows.append(dict(ordinal=ordinal, start_seconds=fields[0], end_seconds=fields[1], label=fields[2]))
        cursor = end
    _require(rows, 'source timed labels are empty')
    return rows


def _grid(quarters):
    # Sixteenth-note analysis boundaries; performed note quantization remains a
    # separate, independently checked Score operation with retained deviations.
    return F(round(quarters * 4), 4)


def _region(row, at):
    tonic, suffix = row['label'].split(':')
    _require(suffix in ('maj', 'min'), 'source key requires major or minor')
    mode = 'major' if suffix == 'maj' else 'minor'
    value = pitch.Pitch(tonic.replace('b', '-'))
    return dict(offset=at, tonic=_stock_pitch(value, octave=4), conventional_tonic=value.name,
        mode=mode, mode_rotation=MODE_ROTATIONS[mode][0], melo_mode=MODE_ROTATIONS[mode][1])


def read_events(performance, chord_path, key_path, score):
    chord_rows, key_rows = _rows(chord_path), _rows(key_path)
    total = score.duration * 4
    timed, final_clip = [], None
    for row in chord_rows:
        start, end = (performance.seconds_to_quarters(F(row[f])) for f in ('start_seconds', 'end_seconds'))
        left, right = _grid(start), _grid(end)
        if row is chord_rows[-1] and left < total < right:
            final_clip = dict(source_end_quarters=str(end), score_end_quarters=str(total))
            right = total
        _require(0 <= left < right <= total, 'MIDI chord interval cannot align to the normalized score')
        timed.append((left, right, row, start, end))
    regions, key_alignment = [], []
    for i, row in enumerate(key_rows):
        raw = performance.seconds_to_quarters(F(row['start_seconds']))
        # Audio key boundaries are candidates, not exact MIDI facts. Select the
        # nearest MIDI harmonic onset within one quarter note. Record the clock
        # assumption and the adopted anchor, never claim precise audio alignment.
        at = F(0) if i == 0 else min((r[0] for r in timed), key=lambda x: abs(x-raw))
        _require(i == 0 or (abs(at-raw) <= 1 and at > regions[-1]['offset']),
                 'audio key boundary cannot align to a distinct nearby MIDI harmonic onset')
        regions.append(_region(row, at))
        key_alignment.append(dict(source=row, candidate_quarters=str(raw), selected_quarters=str(at),
            difference_quarters=str(at-raw), policy='extend first published key to opening' if i == 0 else
            'adopt nearest MIDI harmonic onset within one quarter note; approximate shared recording clock'))
    events = []
    def append(left, right, row, raw_start=None, raw_end=None):
        boundaries = sorted({left, right, *(r['offset'] for r in regions if left < r['offset'] < right)})
        for start, end in zip(boundaries, boundaries[1:]):
            region = next(r for r in reversed(regions) if r['offset'] <= start)
            label = 'N' if row is None else row['label']
            evidence = dict(label=label, annotation=row, source_start_quarters=None if raw_start is None else str(raw_start),
                source_end_quarters=None if raw_end is None else str(raw_end), selected_start_quarters=str(start), selected_end_quarters=str(end))
            event = dict(region, offset=start, duration=end-start, analysis_measure_start=start, figure=label,
                kind='no-chord', root=None, declared_bass=None, declared_pitches=(), selected_function=None,
                source_row=evidence)
            if label != 'N':
                _require(label != 'X', 'unknown chord requires an explicit harmonic choice')
                harmony = Harte(label)
                root = pitch.Pitch(harmony.get_root().replace('b', '-'))
                harmony.root(root)
                numeral = roman.romanNumeralFromChord(harmony, key.Key(region['conventional_tonic'], region['mode']))
                event.pop('selected_function')
                event.update(kind='chord', root=_stock_pitch(root, octave=4),
                    declared_bass=_stock_pitch(harmony.bass(), octave=4),
                    declared_pitches=tuple(_stock_pitch(p, octave=4) for p in harmony.pitches),
                    function_claim=roman_function_claim(numeral))
                evidence['functional_interpretation'] = dict(engine='music21', figure=numeral.figure,
                    policy='infer conventional function from spelled source harmony and selected published key')
            elif row is None:
                event['figure'] = 'unspecified source harmony: select no chord label'
            events.append(event)
    cursor = F(0)
    for left, right, row, start, end in timed:
        _require(left >= cursor, 'quantized harmonic intervals overlap')
        if left > cursor:
            append(cursor, left, None)
        append(left, right, row, start, end)
        cursor = right
    if cursor < total:
        append(cursor, total, None)
    return events, regions, dict(source_clock='global MIDI tempo map, seconds to quarter notes',
        harmonic_grid_quarters='1/4', chord_rows=len(chord_rows), key_alignment=key_alignment,
        final_annotation_clip=final_clip,
        key_tail_policy='retain last selected key through the score end',
        gap_policy='select no chord label in unannotated intervals; preserve all sounding notes')


def build_package(source, midi, chord_path, key_path, directory, *, work_id, policy_version, normalization=None, beat_path=None):
    source, midi, chord_path, key_path = map(Path, (source, midi, chord_path, key_path))
    contents = source.read_bytes()
    score = index_musicxml(contents)
    performance = read_performance(midi, repeated_note_policy='first-in-first-out')
    tracks = source_track_parts(performance, contents)
    proof = verify_notation(performance, score, tracks, onset_tolerance=F(1, 8), end_tolerance=F(1, 4))
    melody = [tracks[t] for t in tracks if performance.track_names[t] == 'MELODY']
    _require(len(melody) == 1, 'original POP909 requires the explicit MELODY source track')
    events, regions, alignment = read_events(performance, chord_path, key_path, score)
    with TemporaryDirectory(prefix='melo-pop909-evidence-') as temporary:
        proof_path = Path(temporary) / 'verification.json'
        proof_path.write_text(json.dumps(proof, indent=2) + '\n')
        resources = [dict(id='source-performance', role='source-evidence', path=midi),
            dict(id='source-keys', role='source-analysis', path=key_path),
            dict(id='midi-verification', role='source-evidence', path=proof_path)]
        if beat_path is not None:
            resources.append(dict(id='source-beats', role='source-analysis', path=Path(beat_path)))
        return build_event_package(source, chord_path, directory, events, work_id=work_id,
            melody_part=melody[0], policy_version=policy_version, reader='POP909-Harte',
            reader_version=importlib.metadata.version('harte-library'), state_events=regions,
            additional_resources=resources, alignment=alignment,
            source_preparation=dict(normalization=normalization, verification=proof,
                performance_controls='Retained in source-performance; notation durations describe key release'))
