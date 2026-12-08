# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Independent MIDI performance facts and explicit notation-normalization checks.

Times use exact quarter notes. The tempo map applies across tracks. Note-off
times describe key release, not sustain-pedal acoustic decay; retain the MIDI
artifact alongside notation to preserve performance controllers and velocities.
No MeloPresto pitch, tuning, or notation decisions belong in this module.
"""
from collections import defaultdict, deque
from dataclasses import dataclass
from fractions import Fraction as F
from pathlib import Path

import mido

from .ready_package import _require


@dataclass(frozen=True)
class PerformanceNote:
    track: int
    ordinal: int
    channel: int
    pitch: int
    velocity: int
    at: F
    end: F


@dataclass(frozen=True)
class Performance:
    notes: tuple[PerformanceNote, ...]
    tempos: tuple[tuple[F, int], ...]
    track_names: dict[int, str]
    repeated_note_policy: str
    overlapping_attacks: int

    def seconds_to_quarters(self, seconds):
        seconds = F(seconds)
        _require(seconds >= 0, 'negative source seconds')
        elapsed = F(0)
        for i, (at, micros) in enumerate(self.tempos):
            stop = self.tempos[i + 1][0] if i + 1 < len(self.tempos) else None
            length = None if stop is None else (stop - at) * micros / 1000000
            if length is None or seconds <= elapsed + length:
                return at + (seconds - elapsed) * 1000000 / micros
            elapsed += length
        raise AssertionError('tempo map requires an opening tempo')


def read_performance(path, *, repeated_note_policy='refuse'):
    _require(repeated_note_policy in ('refuse', 'first-in-first-out'), 'unknown repeated-note pairing policy')
    midi = mido.MidiFile(Path(path))
    _require(midi.type in (0, 1) and midi.ticks_per_beat > 0,
             'MIDI requires simultaneous tracks with quarter-note tick timing')
    notes, names, tempos, overlapping = [], {}, {}, 0
    for track_index, track in enumerate(midi.tracks):
        tick, ordinal, active = 0, 0, {}
        names[track_index] = ''
        for event in track:
            tick += event.time
            at = F(tick, midi.ticks_per_beat)
            if event.type == 'set_tempo':
                _require(event.tempo > 0 and (at not in tempos or tempos[at] == event.tempo),
                         'conflicting simultaneous global tempo events')
                tempos[at] = event.tempo
            elif event.type == 'track_name':
                names[track_index] = event.name
            elif event.type == 'note_on' and event.velocity:
                key = event.channel, event.note
                if key in active:
                    _require(repeated_note_policy == 'first-in-first-out', 'overlapping repeated source note has ambiguous note-off identity')
                    overlapping += 1
                active.setdefault(key, deque()).append((ordinal, at, event.velocity))
                ordinal += 1
            elif event.type == 'note_off' or (event.type == 'note_on' and event.velocity == 0):
                key = event.channel, event.note
                _require(key in active, 'source note-off has no matching attack')
                number, start, velocity = active[key].popleft()
                if not active[key]:
                    del active[key]
                _require(at > start, 'source note must have positive duration')
                notes.append(PerformanceNote(track_index, number, event.channel, event.note, velocity, start, at))
        _require(not active, 'source track contains an unclosed note')
    _require(notes, 'MIDI contains no source notes')
    tempos.setdefault(F(0), 500000)
    return Performance(tuple(sorted(notes, key=lambda n: (n.track, n.ordinal))), tuple(sorted(tempos.items())), names, repeated_note_policy, overlapping)


def _score_attacks(score):
    from music21.pitch import Pitch
    active, result = {}, []
    for n in sorted(score.notes, key=lambda n: (n.part, n.at, n.order)):
        if n.kind != 'pitch':
            continue
        _require(not n.grace, 'MIDI normalization must not invent grace attacks')
        p = Pitch()
        p.step, p.octave, p.accidental = n.pitch['step'], int(n.pitch['octave']), float(F(n.pitch['alter']))
        _require(p.ps == int(p.ps) and 0 <= p.ps <= 127, 'normalized MIDI pitch must be an integer in range')
        key = n.part, n.voice, int(p.ps)
        start, end = n.at * 4, (n.at + n.duration) * 4
        _require(len(n.ties) == len(set(n.ties)) and set(n.ties).issubset({'start', 'stop'}), 'invalid tie types')
        if 'stop' in n.ties:
            _require(key in active and active[key]['end'] == start, 'broken or orphaned tie continuation')
            attack = active.pop(key)
            attack['end'] = end
            attack['ids'].append(n.id)
        else:
            _require(key not in active, 'new attack interrupts an unfinished tie')
            attack = dict(part=n.part, pitch=int(p.ps), at=start, end=end, ids=[n.id])
        if 'start' in n.ties:
            active[key] = attack
        else:
            result.append(attack)
    _require(not active, 'unclosed normalized tie')
    return result


def verify_notation(performance, score, track_parts, *, onset_tolerance, end_tolerance):
    """Check every pitch/attack and bounded timing error, without shifting time.

Explicit one-to-one track/part mapping avoids matching a correct note to the
wrong instrument. Same-pitch notes match in source onset order. Preserve all
per-note deviations, including tied segment identities, in the receipt.
"""
    onset_tolerance, end_tolerance = F(onset_tolerance), F(end_tolerance)
    _require(onset_tolerance >= 0 and end_tolerance >= 0, 'negative timing tolerance')
    tracks = {n.track for n in performance.notes}
    _require(set(track_parts) == tracks and len(set(track_parts.values())) == len(tracks),
             'explicit track-to-part map must cover every source track once')
    expected, actual = defaultdict(list), defaultdict(list)
    for n in performance.notes:
        _require(n.channel != 9, 'percussion requires an explicit unpitched-note mapping')
        expected[track_parts[n.track], n.pitch].append(n)
    for n in _score_attacks(score):
        actual[n['part'], n['pitch']].append(n)
    _require(set(expected) == set(actual), 'normalized part/pitch inventory differs from MIDI')
    mapping = []
    maximum_onset, maximum_end = F(0), F(0)
    for key in sorted(expected):
        source = sorted(expected[key], key=lambda n: (n.at, n.end))
        target = sorted(actual[key], key=lambda n: (n['at'], n['end']))
        _require(len(source) == len(target), f'normalized attack count differs for {key}: {len(source)} source, {len(target)} score')
        for a, b in zip(source, target, strict=True):
            onset, end = b['at'] - a.at, b['end'] - a.end
            _require(abs(onset) <= onset_tolerance and abs(end) <= end_tolerance,
                     f'normalization timing exceeds explicit tolerance at track {a.track} note {a.ordinal}: onset {onset}, end {end}')
            maximum_onset, maximum_end = max(maximum_onset, abs(onset)), max(maximum_end, abs(end))
            mapping.append(dict(track=a.track, source_note=a.ordinal, pitch=a.pitch, channel=a.channel,
                velocity=a.velocity, source_at_quarters=str(a.at), source_end_quarters=str(a.end),
                score_note_ids=b['ids'], score_at_quarters=str(b['at']), score_end_quarters=str(b['end']),
                onset_error_quarters=str(onset), end_error_quarters=str(end)))
    return dict(schema='melopresto.midi-notation-verification.v1', matched_attacks=len(mapping),
        track_parts={str(k): v for k, v in track_parts.items()}, note_mapping=mapping,
        onset_tolerance_quarters=str(onset_tolerance), end_tolerance_quarters=str(end_tolerance),
        maximum_onset_error_quarters=str(maximum_onset), maximum_end_error_quarters=str(maximum_end),
        repeated_note_policy=performance.repeated_note_policy, overlapping_source_attacks=performance.overlapping_attacks,
        inferred_time_shift=False, duration_semantics='MIDI key release; performance controllers remain in the source artifact')
