# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Corrected POP909: retain curated clocks and independently recover source roles.

Analytical chord notes never enter the sounding score. Original MIDI supplies
role identity only; corrected MIDI supplies every adopted pitch and note time.
"""
from collections import defaultdict
from fractions import Fraction as F
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import mido
from music21 import chord, key, roman

from .analysis import _stock_pitch
from .analysis_ready import build_event_package
from .midi_source import read_performance, verify_notation
from .pop909_ready import _region, source_track_parts
from .preanalyzed_satb import roman_function_claim
from .ready_package import _require
from .ready_time import index_musicxml


def _tracks(performance):
    result = {}
    for name, channel in [('piano', 0), ('chords', 1)]:
        matches = [t for t, label in performance.track_names.items() if label == name]
        _require(len(matches) == 1, 'corrected release requires one piano and one chords track')
        result[name] = matches[0]
        _require(all(n.channel == channel for n in performance.notes if n.track == matches[0]),
                 'corrected source channel differs from the documented musical/annotation role')
    _require({n.track for n in performance.notes} == set(result.values()), 'unclassified corrected source note track')
    return result


def recover_roles(corrected, original, output, *, shift_quarters, onset_tolerance, end_tolerance):
    """Use a declared alignment only for joining roles, never move curated notes.

Every corrected attack needs one unique original pitch/velocity/onset/release
match. No greedy tie-breaking or guessed skyline supplies melody identity.
"""
    output = Path(output)
    _require(not output.exists(), 'role recovery output must be new')
    shift, onset, end = map(F, (shift_quarters, onset_tolerance, end_tolerance))
    _require(onset >= 0 and end >= 0, 'negative role matching tolerance')
    source = read_performance(corrected, repeated_note_policy='first-in-first-out')
    roles = read_performance(original, repeated_note_policy='first-in-first-out')
    tracks = _tracks(source)
    musical = [n for n in source.notes if n.track == tracks['piano']]
    _require(len(musical) == len(roles.notes), 'musical source count differs before role matching')
    candidates = defaultdict(list)
    for n in roles.notes:
        candidates[n.pitch, n.velocity].append(n)
    assigned, used, mapping = defaultdict(list), set(), []
    for n in musical:
        choices = [a for a in candidates[n.pitch, n.velocity]
                   if abs(n.at-a.at-shift) <= onset and abs(n.end-a.end-shift) <= end]
        _require(len(choices) == 1, f'role match is missing or ambiguous for corrected attack {n.ordinal}')
        a = choices[0]
        identity = (a.track, a.ordinal)
        _require(identity not in used, 'role match reuses an original attack')
        used.add(identity)
        assigned[a.track].append(n)
        mapping.append(dict(corrected_attack=n.ordinal, original_track=a.track, original_attack=a.ordinal,
            role=roles.track_names[a.track], onset_residual_quarters=str(n.at-a.at-shift),
            end_residual_quarters=str(n.end-a.end-shift)))
    _require(len(used) == len(roles.notes), 'role match omits an original attack')
    names = [roles.track_names[t] for t in assigned]
    _require('MELODY' in names and all(names) and len(names) == len(set(names)), 'source role names must be distinct and include MELODY')
    source_midi = mido.MidiFile(corrected)
    result = mido.MidiFile(type=1, ticks_per_beat=source_midi.ticks_per_beat)
    # Preserve all global meta-events at their corrected absolute time. Source
    # controllers remain in the retained original artifact; do not guess which
    # recovered role a combined-channel pedal or expression event belongs to.
    meta = []
    for track in source_midi.tracks:
        at = 0
        for event in track:
            at += event.time
            if event.is_meta and event.type not in ('track_name', 'end_of_track'):
                meta.append((at, event))
    meta.sort(key=lambda x: x[0])
    result.tracks.append(mido.MidiTrack())
    previous = 0
    for at, event in meta:
        result.tracks[0].append(event.copy(time=at-previous))
        previous = at
    for channel, track in enumerate(sorted(assigned)):
        _require(channel < 9, 'recovered source exceeds supported pitched MIDI channels')
        events = []
        for n in assigned[track]:
            for at, on in [(n.at, True), (n.end, False)]:
                tick = at * result.ticks_per_beat
                _require(tick.denominator == 1, 'corrected event is outside the source tick clock')
                events.append((int(tick), on, n))
        events.sort(key=lambda x: (x[0], x[1], x[2].ordinal))
        target = mido.MidiTrack([mido.MetaMessage('track_name', name=roles.track_names[track]),
                                 mido.Message('program_change', channel=channel, program=0)])
        previous = 0
        for at, on, n in events:
            target.append(mido.Message('note_on' if on else 'note_off', channel=channel,
                note=n.pitch, velocity=n.velocity if on else 0, time=at-previous))
            previous = at
        result.tracks.append(target)
    output.parent.mkdir(parents=True, exist_ok=True)
    result.save(output)
    return dict(schema='melopresto.pop909-cl-roles.v1', matched_attacks=len(mapping),
        annotation_attacks_excluded=len(source.notes)-len(musical), note_mapping=mapping,
        declared_join_shift_quarters=str(shift), onset_tolerance_quarters=str(onset),
        end_tolerance_quarters=str(end), corrected_note_times_changed=False,
        controllers='Preserved in corrected source artifact; not reassigned across recovered roles')


def read_events(corrected, score):
    performance = read_performance(corrected, repeated_note_policy='first-in-first-out')
    tracks = _tracks(performance)
    metadata = {}
    midi = mido.MidiFile(corrected)
    for track in midi.tracks:
        tick = 0
        for message in track:
            tick += message.time
            if message.type == 'key_signature':
                at = F(tick, midi.ticks_per_beat)
                _require(at not in metadata or metadata[at] == message.key, 'conflicting corrected key metadata')
                metadata[at] = message.key
    _require(0 in metadata, 'corrected source requires explicit opening key metadata')
    regions = []
    for at, name in sorted(metadata.items()):
        minor = name.endswith('m')
        tonic = name[:-1] if minor else name
        _require(at < score.duration*4, 'key metadata lies outside the score')
        regions.append(_region(dict(label=tonic + (':min' if minor else ':maj')), at))
    grouped = defaultdict(list)
    for n in performance.notes:
        if n.track == tracks['chords']:
            grouped[n.at].append(n)
    _require(grouped, 'corrected source chord annotation track is empty')
    intervals, cursor, total = [], F(0), score.duration*4
    for at, notes in sorted(grouped.items()):
        ends = {n.end for n in notes}
        _require(len(ends) == 1, 'annotation chord members require the same release')
        stop = next(iter(ends))
        _require(cursor <= at < stop <= total, 'annotation intervals overlap or exceed normalized score')
        if at > cursor: intervals.append((cursor, at, []))
        intervals.append((at, stop, notes))
        cursor = stop
    if cursor < total: intervals.append((cursor, total, []))
    events = []
    for left, right, notes in intervals:
        boundaries = sorted({left, right, *(r['offset'] for r in regions if left < r['offset'] < right)})
        for at, stop in zip(boundaries, boundaries[1:]):
            region = next(r for r in reversed(regions) if r['offset'] <= at)
            evidence = dict(source_midi_pitches=sorted(n.pitch for n in notes),
                source_attack_ordinals=[n.ordinal for n in notes], source_start_quarters=str(left),
                source_end_quarters=str(right), selected_start_quarters=str(at), selected_end_quarters=str(stop))
            event = dict(region, offset=at, duration=stop-at, analysis_measure_start=at,
                figure='unspecified source harmony: select no chord label', kind='no-chord',
                root=None, declared_bass=None, declared_pitches=(), selected_function=None, source_row=evidence)
            if notes:
                selected_key = key.Key(region['conventional_tonic'], region['mode'])
                harmony = chord.Chord(sorted(n.pitch for n in notes)).simplifyEnharmonics(keyContext=selected_key)
                root = harmony.root()
                numeral = roman.romanNumeralFromChord(harmony, selected_key)
                event.pop('selected_function')
                event.update(kind='chord', figure=numeral.figure, root=_stock_pitch(root, octave=4),
                    declared_bass=_stock_pitch(harmony.bass(), octave=4),
                    declared_pitches=tuple(_stock_pitch(p, octave=4) for p in harmony.pitches),
                    function_claim=roman_function_claim(numeral))
                evidence.update(selected_root=root.name, selected_bass=harmony.bass().name,
                    selected_spelling=[p.name for p in harmony.pitches], selected_roman=numeral.figure,
                    source_supplies_root_or_spelling=False,
                    root_policy='Adopt music21 inferred root; retain original chord-note evidence')
            events.append(event)
    return events, regions, dict(source_clock='corrected MIDI ticks divided by ticks_per_beat; no inferred shift',
        chord_intervals=len(grouped), annotation_attacks=sum(len(ns) for ns in grouped.values()),
        chord_spelling_and_root_policy='music21 key-context enharmonic simplification and chord root inference',
        governing_key_policy='Adopt explicit corrected MIDI key-signature events',
        gap_policy='Select no chord label in unannotated intervals; retain every musical note')


def build_package(source, corrected, original, recovered, operations, directory, *, work_id,
                  policy_version, normalization, role_proof, additional_resources=()):
    source, corrected, original, recovered, operations = map(Path, (source, corrected, original, recovered, operations))
    # Recompute the role join from preserved inputs before trusting a caller's
    # prepared MIDI or receipt. A stale proof must never authorize altered roles.
    with TemporaryDirectory(prefix='melo-pop909-role-recheck-') as tmp:
        recomputed = Path(tmp)/'musical.mid'
        checked = recover_roles(corrected, original, recomputed,
            shift_quarters=role_proof['declared_join_shift_quarters'],
            onset_tolerance=role_proof['onset_tolerance_quarters'],
            end_tolerance=role_proof['end_tolerance_quarters'])
        _require(checked == role_proof and recomputed.read_bytes() == recovered.read_bytes(),
                 'recovered MIDI or role proof differs from independently recomputed source facts')
    contents = source.read_bytes()
    score = index_musicxml(contents)
    performance = read_performance(recovered, repeated_note_policy='first-in-first-out')
    tracks = source_track_parts(performance, contents)
    proof = verify_notation(performance, score, tracks, onset_tolerance=F(1,8), end_tolerance=F(1,4))
    melody = [tracks[t] for t in tracks if performance.track_names[t] == 'MELODY']
    _require(len(melody) == 1, 'recovered source requires one explicit MELODY role')
    events, regions, alignment = read_events(corrected, score)
    with TemporaryDirectory(prefix='melo-corrected-pop909-') as tmp:
        evidence = Path(tmp)/'verification.json'
        evidence.write_text(json.dumps(dict(roles=role_proof, notation=proof), indent=2)+'\n')
        return build_event_package(source, corrected, directory, events, work_id=work_id,
            melody_part=melody[0], policy_version=policy_version, reader='POP909-CL-chord-track',
            reader_version='1', state_events=regions, alignment=alignment,
            additional_resources=[dict(id=name, role='source-evidence', path=path) for name,path in [
                ('original-role-source',original),('recovered-musical-source',recovered),
                ('curation-operations',operations),('source-verification',evidence)]] + list(additional_resources),
            source_preparation=dict(normalization=normalization, verification=proof, role_recovery=role_proof))
