# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Finite harmonic-only source evidence; never fabricate a complete Melo-Ready score."""
import argparse
from dataclasses import asdict
from fractions import Fraction as F
import hashlib
import json
import os
from pathlib import Path
import re
from tempfile import TemporaryDirectory

import music21
from music21.romanText.clercqTemperley import CTSong

from tools.tims_to_melo.rock import _STREAM_RE, _PITCH_MARKER_RE, interpret_expanded
from tools.tims_to_melo.jht import interpret_symbol, tree_leaves
from .ready_package import _require
from .source_manifest import validate_handoff


def rock_expanded(text):
    """Retain every source subdivision; timed lists collapse quality/inversion.

    Follow the corpus's Measures and Dots specification. Unlike music21's
    analytical chord stream, preserve within-measure key changes and every
    explicit token. Do not invent a regular meter for the source's [0] marker.
    """
    text = '\n'.join(line.split('%', 1)[0] for line in text.splitlines() if not line.startswith('Warning:'))
    rows, slots = [], []
    current_key, previous = None, None
    numerator, denominator = 4, 4
    cursor, measure = F(0), 0
    for token in _STREAM_RE.findall(text):
        if match := _PITCH_MARKER_RE.fullmatch(token):
            current_key = match[1]
        elif token.startswith('['):
            _require(token != '[0]', 'unmetered Rock source has no exact regular-beat mapping')
            match = re.fullmatch(r'\[(\d+)/(2|4|8|16)\]', token)
            _require(match is not None and not slots, 'invalid or mid-measure Rock meter')
            numerator, denominator = int(match[1]), int(match[2])
            _require(1 <= numerator <= 12, 'invalid Rock meter numerator')
        elif token == '|':
            _require(current_key is not None, 'Rock measure has no source key')
            if not slots:
                _require(previous is not None, 'Rock continuation has no previous harmony')
                slots = [(previous, current_key, True)]
            duration = F(numerator * 4, denominator) / len(slots)
            for slot, (label, key, continuation) in enumerate(slots):
                rows.append(dict(measure=measure, subdivision=slot, label=label, source_key=key,
                    at_quarters=str(cursor + slot * duration), duration_quarters=str(duration),
                    at_measures=str(F(measure) + F(slot, len(slots))),
                    meter=f'{numerator}/{denominator}', continuation=continuation))
            cursor += F(numerator * 4, denominator)
            measure += 1
            slots = []
        else:
            _require(current_key is not None, 'Rock harmony has no source key')
            _require(not token.startswith(('$', '*')), 'Rock expanded source still contains a recursive rule')
            continuation = token == '.'
            if continuation:
                _require(previous is not None, 'Rock continuation has no previous harmony')
            else:
                previous = token
            slots.append((previous, current_key, continuation))
    _require(not slots, 'Rock source lacks a final barline')
    _require(rows, 'Rock source contains no measures')
    return rows


def _interpretation(row):
    return dict(failure=row.failure,
        interpretation=None if row.interpretation is None else asdict(row.interpretation))


def treebank_evidence(item, *, source_index):
    _require(len(item['chords']) == len(item['measures']) == len(item['beats']),
             'Jazz Harmony Treebank chord-coordinate lengths differ')
    coordinates = list(zip(item['measures'], item['beats']))
    _require(all(x < y for x, y in zip(coordinates, coordinates[1:])), 'treebank coordinates are not increasing')
    trees = []
    for i, tree in enumerate(item['trees']):
        leaves = tree_leaves(tree['complete_constituent_tree'])
        trees.append(dict(index=i, leaves=leaves,
            interpreted_leaves=[dict(symbol=s, **_interpretation(interpret_symbol(s, item['key']))) for s in leaves]))
    return dict(source_index=source_index, original=item, trees=trees, full_score_available=False,
        coverage='harmonic-evidence', missing=['performed notes', 'melody', 'voices', 'complete matched notation'],
        timing='Preserve published measure/beat coordinates; do not assign tree leaves fabricated durations')


def _rock(pilot, artifact_bytes):
    analyses = []
    for analyst, label in [('dt', 'David Temperley'), ('tdc', 'Trevor de Clercq')]:
        def member(extension):
            matches = [data for name, data in artifact_bytes.items() if name.endswith('_' + analyst + extension)]
            _require(len(matches) == 1, f'Rock pilot needs one {analyst} {extension} artifact')
            return matches[0].decode('utf-8')
        raw, expanded, timed = member('.har'), member('.txt'), member('.clt')
        song = CTSong(raw)
        events = rock_expanded(expanded)
        interpreted = interpret_expanded(expanded)
        timed_rows = []
        for line in timed.splitlines():
            fields = line.split()
            if not fields:
                continue
            _require(len(fields) in (3, 7), 'invalid Rock timed source row')
            timed_rows.append(dict(seconds=fields[0], measure_position=fields[1], fields=fields[2:]))
        _require(timed_rows and timed_rows[-1]['fields'] == ['End'], 'Rock timed source lacks End marker')
        _require(F(timed_rows[-1]['measure_position']) == events[-1]['measure'] + 1,
                 'Rock timed and expanded source lengths disagree')
        analyses.append(dict(analyst_id=analyst, analyst=label, title=song.title, comments=song.comments,
            raw_rules={name: rule.text for name, rule in song.rules.items()}, exact_events=events,
            interpreted_explicit_tokens=[dict(token=asdict(r.token), mode=asdict(r.mode_decision), **_interpretation(r)) for r in interpreted],
            rounded_timed_source=timed_rows,
            timing='Expanded bars partition exactly; timed source coordinates are rounded measures, not quarter-note beats'))
    return dict(analyses=analyses, full_score_available=False, coverage='harmonic-evidence',
        missing=['performed notes', 'melody', 'voices', 'complete matched notation'],
        chosen_student_analysis=None)


def validate_evidence(path):
    path = Path(path)
    packet = json.loads(path.read_text())
    _require(packet.get('schema') == 'melopresto.harmonic-source-evidence.v1'
             and packet.get('full_conversion') is False, 'harmonic evidence cannot claim full conversion')
    data = {}
    for resource in packet['resources']:
        name = resource['uri']
        _require(Path(name).name == name and name not in data, 'invalid harmonic evidence resource path')
        member = path.parent / name
        _require(member.is_file() and not member.is_symlink(), 'harmonic evidence source is absent or indirect')
        content = member.read_bytes()
        _require(hashlib.sha256(content).hexdigest() == resource['sha256'], 'harmonic evidence source changed')
        data[name] = content
    if packet['family'] == 'rock':
        expected = _rock({}, data)
    else:
        _require(packet['family'] == 'jht' and len(data) == 1, 'unsupported harmonic evidence source family')
        index = packet['evidence']['source_index']
        _require(type(index) is int and index >= 0, 'invalid treebank source index')
        release = json.loads(next(iter(data.values())))
        _require(index < len(release), 'treebank source index is absent')
        expected = treebank_evidence(release[index], source_index=index)
    # JSON normalizes tuples in reader results to arrays.
    _require(packet['evidence'] == json.loads(json.dumps(expected)), 'harmonic evidence differs from preserved source')
    return dict(source_verified=True, full_conversion=False, resources=len(data))


def run(manifest_path, output, work_ids):
    manifest_path, output = Path(manifest_path), Path(output)
    validate_handoff(manifest_path.parent, check_local=True)
    manifest = json.loads(manifest_path.read_text())
    selected = {p['id']: p for p in manifest['pilots'] if p['family'] in ('rock', 'jht')}
    _require(work_ids and len(set(work_ids)) == len(work_ids) and set(work_ids).issubset(selected),
             'harmonic evidence runner requires explicit distinct finite source IDs')
    output.mkdir(parents=True, exist_ok=True)
    receipts = []
    for identifier in work_ids:
        pilot = selected[identifier]
        destination = output / identifier
        _require(not destination.exists(), 'harmonic evidence destination already exists')
        with TemporaryDirectory(prefix='.harmonic-evidence-', dir=output) as staging:
            folder = Path(staging) / identifier
            folder.mkdir()
            resources, artifact_bytes = [], {}
            for artifact in pilot['artifacts']:
                path = Path(artifact['path'])
                data = path.read_bytes()
                _require(hashlib.sha256(data).hexdigest() == artifact['sha256'], 'source changed during evidence extraction')
                _require(path.name not in artifact_bytes, 'duplicate source evidence filename')
                artifact_bytes[path.name] = data
                (folder / path.name).write_bytes(data)
                resources.append(dict(uri=path.name, sha256=artifact['sha256'], original_path=str(path)))
            if pilot['family'] == 'rock':
                evidence = _rock(pilot, artifact_bytes)
            else:
                release = json.loads(next(iter(artifact_bytes.values())))
                index = pilot['selection']['array_index']
                item = release[index]
                _require(item['title'] == pilot['selection']['title'], 'treebank source selection changed')
                evidence = treebank_evidence(item, source_index=index)
            packet = dict(schema='melopresto.harmonic-source-evidence.v1', work_id=identifier,
                family=pilot['family'], full_conversion=False, resources=resources, evidence=evidence,
                tools=dict(music21=music21.__version__, reader='existing MeloPresto Rock/JHT interpretation'))
            (folder / 'evidence.json').write_text(json.dumps(packet, indent=2) + '\n')
            verification = validate_evidence(folder / 'evidence.json')
            receipts.append(dict(work_id=identifier, full_conversion=False, verification=verification,
                evidence_sha256=hashlib.sha256((folder / 'evidence.json').read_bytes()).hexdigest()))
            os.replace(folder, destination)
    (output / 'run-receipt.json').write_text(json.dumps(dict(works=receipts, bulk_conversion=False), indent=2) + '\n')
    return receipts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--work', required=True, action='append')
    args = parser.parse_args()
    print(json.dumps(run(args.manifest, args.output, args.work), indent=2))


if __name__ == '__main__':
    main()
