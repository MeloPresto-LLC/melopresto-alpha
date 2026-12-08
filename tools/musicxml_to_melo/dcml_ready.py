# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Join published DCML tables to a complete score without flattening notation."""
from collections import Counter
import csv
from fractions import Fraction as F
from functools import lru_cache
from pathlib import Path
from tempfile import TemporaryDirectory

from music21 import interval, pitch
from lxml import etree

from tools.tims_to_melo.dcml import declared_tones, interpret_tonal_region, _analytical_root_offset
from tools.tims_to_melo.published_harmony import optional_int
from .analysis import MODE_ROTATIONS, _stock_pitch
from .analysis_ready import build_event_package
from .ready_package import _require
from .ready_time import index_musicxml


def _rows(path):
    with Path(path).open(newline='', encoding='utf-8') as stream:
        return list(csv.DictReader(stream, delimiter='\t'))


@lru_cache(maxsize=256)
def _spelling(fifths):
    """Decode the source's C-based fifth coordinate with music21 TiMS spelling."""
    value = pitch.Pitch('C4')
    step = interval.Interval('P5' if fifths >= 0 else '-P5')
    for _ in range(abs(fifths)):
        value = step.transposePitch(value)
        value.octave = 4
    return _stock_pitch(value, octave=4)


def _measure_join(rows, score):
    first_part = score.measures[0].part
    measures = [m for m in score.measures if m.part == first_part]
    _require(len(rows) == len(measures), 'DCML measure count differs from normalized score')
    result = {}
    for row, measure in zip(rows, measures, strict=True):
        mc = int(row['mc'])
        _require(mc not in result, 'duplicate DCML written measure identity')
        _require(F(row['act_dur']) == measure.duration, f'DCML measure {mc} duration differs from normalized score')
        result[mc] = measure
    return result


def read_events(harmonies_path, measures_path, score):
    measures = _measure_join(_rows(measures_path), score)
    rows = _rows(harmonies_path)
    _require(rows, 'DCML source has no harmonic rows')
    events, non_harmonic = [], []
    for ordinal, row in enumerate(rows):
        mc = int(row['mc'])
        _require(mc in measures, f'DCML harmony {ordinal} names an absent measure')
        measure = measures[mc]
        onset = F(row['mc_onset'])
        _require(0 <= onset < measure.duration, 'DCML onset lies outside the written measure')
        start = (measure.at + onset) * 4
        written = row.get('quarterbeats_all_endings')
        if written:
            _require(F(written) == start, 'DCML written time disagrees with measure/onset coordinates')
        duration = F(row['duration_qb'])
        if duration == 0 and row.get('phraseend') and not row.get('chord_tones') and not row.get('numeral'):
            non_harmonic.append(dict(ordinal=ordinal, offset_quarter_notes=str(start), row=dict(row)))
            continue
        _require(duration > 0 and start + duration <= score.duration * 4,
                 'DCML harmonic duration lies outside the complete score')
        tonic, mode = interpret_tonal_region(row['globalkey'], row['localkey'])
        mode_name, (rotation, _) = next((name, value) for name, value in MODE_ROTATIONS.items() if value[1] == mode)
        root, bass = _analytical_root_offset(row), optional_int(row.get('bass_note'))
        offsets = declared_tones(row)
        no_chord = row.get('chord') == '@none' or row['label'].strip() == '@none'
        _require(no_chord or (offsets and root is not None and bass is not None),
                 f'DCML row {ordinal} needs an explicit chord-membership/root/bass decision')
        tonic_pitch = _spelling(tonic)
        events.append(dict(offset=start, duration=duration, analysis_measure_start=measure.at * 4,
            figure=row['label'], function_claim=row, tonic=tonic_pitch,
            conventional_tonic=tonic_pitch.step + ('#' * tonic_pitch.alter if tonic_pitch.alter >= 0 else 'b' * -tonic_pitch.alter),
            mode=mode_name, mode_rotation=rotation, melo_mode=mode,
            kind='no-chord' if no_chord else 'chord',
            root=None if no_chord else _spelling(tonic + root),
            declared_bass=None if no_chord else _spelling(tonic + bass),
            declared_pitches=() if no_chord else tuple(_spelling(tonic + n) for n in offsets),
            source_row=dict(row)))
    _require(all(a['offset'] < b['offset'] for a, b in zip(events, events[1:])),
             'DCML harmonic rows must retain distinct increasing written onsets')
    return events, dict(measure_count=len(measures), harmonic_rows=len(rows),
                       non_harmonic_rows=non_harmonic,
                       coordinate='written measure count plus exact whole-note onset',
                       repeated_performance='retain notation and every written ending')


def verify_notes(notes_path, measures_path, score):
    """Independently bind the native export to the corpus's complete note table."""
    measures = _measure_join(_rows(measures_path), score)
    staff_keys = list(dict.fromkeys((n.part, n.staff) for n in score.notes))
    staff_numbers = {key: i + 1 for i, key in enumerate(staff_keys)}
    expected = Counter()
    for row in _rows(notes_path):
        measure = measures[int(row['mc'])]
        spelling = _spelling(int(row['tpc']))
        # Compare octave-sensitive source MIDI against music21's TiMS pitch;
        # no MeloPresto pitch or interval arithmetic belongs in this reader.
        _require(1 <= int(row['staff']) <= len(staff_keys), 'DCML note names an absent staff')
        expected[(int(row['staff']),
                  measure.at + F(row['mc_onset']), F(row['duration_qb']) / 4,
                  spelling.step, spelling.alter, F(row['midi']))] += 1
    actual = Counter()
    for note in score.notes:
        if note.kind != 'pitch':
            continue
        value = pitch.Pitch()
        value.step, value.octave = note.pitch['step'], note.pitch['octave']
        value.accidental = pitch.Accidental(float(note.pitch['alter']))
        actual[(staff_numbers[note.part, note.staff], note.at, note.duration,
                note.pitch['step'], F(note.pitch['alter']), F(str(value.midi)))] += 1
    _require(actual == expected, 'DCML note table differs from normalized score: '
             + str(dict(missing=sum((expected - actual).values()), unexpected=sum((actual - expected).values()))))
    return dict(pitched_notes=sum(actual.values()), exact_note_table_match=True)


def build_package(source, harmonies, measures, directory, *, work_id, melody_part,
                  melody_staff=None, melody_voice=None, policy_version, notes=None,
                  native_source=None, instrument_catalog=None, generator_cents=700.0, period_cents=1200.0):
    source = Path(source)
    score = index_musicxml(source.read_bytes())
    events, alignment = read_events(harmonies, measures, score)
    resources = [dict(id='measure-table', role='source-evidence', path=measures)]
    if notes is not None:
        alignment['notes'] = verify_notes(notes, measures, score)
        resources.append(dict(id='note-table', role='source-evidence', path=notes))
    if native_source is not None:
        resources.append(dict(id='native-score', role='source-evidence', path=native_source))
    empty_ranges = None
    if instrument_catalog is not None:
        _require(native_source is not None, 'native source required to resolve source range metadata')
        empty_ranges = native_empty_ranges(native_source, instrument_catalog, score)
        resources.append(dict(id='source-range-catalog', role='normalizer-configuration', path=instrument_catalog))
    resources.append(dict(id='unmodified-normalized-score', role='source-evidence', path=source))
    prepared = etree.parse(str(source), etree.XMLParser(resolve_entities=False, no_network=True))
    source_labels = prepared.findall('.//harmony')
    for label in source_labels:
        label.set('print-object', 'no')
    prepared_bytes = etree.tostring(prepared, encoding='utf-8', xml_declaration=True)
    _require(index_musicxml(prepared_bytes).to_json() == score.to_json(),
             'hiding source analytical labels changed musical content')
    with TemporaryDirectory(prefix='melo-dcml-prepared-') as staging:
        prepared_source = Path(staging) / source.name
        prepared_source.write_bytes(prepared_bytes)
        return build_event_package(prepared_source, Path(harmonies), Path(directory), events,
            work_id=work_id, melody_part=melody_part, melody_staff=melody_staff, melody_voice=melody_voice,
            policy_version=policy_version, reader='DCML', reader_version='1', alignment=alignment,
            additional_resources=resources, generator_cents=generator_cents, period_cents=period_cents,
            empty_span_ranges=empty_ranges,
            source_preparation=dict(normalization='MeloPresto Score native-to-MusicXML export',
                source_notes='DCML note-table checked' if notes else 'no independent note table supplied',
                source_analytical_labels=dict(count=len(source_labels), print_object='no',
                    original_resource='unmodified-normalized-score')))


def native_empty_ranges(native_source, catalog, score):
    """Preserve Score's explicit source-range metadata for silent spans only.

    The target notation remains jammer notation. The Kernel derives the
    empty-span centre from these transport values through its existing API.
    """
    native = etree.parse(str(native_source))
    definitions = etree.parse(str(catalog))
    parts = native.findall('.//Score/Part')
    part_ids = list(dict.fromkeys(m.part for m in score.measures))
    _require(len(parts) == len(part_ids), 'native source part count differs from MusicXML')
    result = {}
    for part_id, part in zip(part_ids, parts, strict=True):
        instrument = part.find('Instrument')
        _require(instrument is not None, 'native part lacks source instrument metadata')
        identifier = instrument.findtext('instrumentId')
        matches = definitions.xpath('//Instrument[@id=$native_id]', native_id=instrument.get('id', ''))
        if not matches:
            matches = definitions.xpath('//Instrument[musicXMLid=$identifier]', identifier=identifier)
        _require(len(matches) == 1, f'source range catalog has no unique instrument: {identifier}')
        # Score's native writer omits only the absolute defaults (0 and 127).
        # A catalogue template does not override those serialized defaults.
        low = int(instrument.findtext('minPitchA') or '0')
        high = int(instrument.findtext('maxPitchA') or '127')
        _require(0 <= low <= high <= 127, 'invalid source instrument range')
        role = identifier.removeprefix('voice.') if identifier in {
            'voice.soprano', 'voice.alto', 'voice.tenor', 'voice.bass'} else None
        for staff in sorted({n.staff for n in score.notes if n.part == part_id}):
            result[part_id, staff] = dict(low_key=low, high_key=high, vocal_role=role)
    return result
