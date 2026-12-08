# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Author finite non-toroidal excursion specimens through the ordinary adapter.

These explicit synthetic selections test transport, stack replay and rendering;
the selections do not define a policy for analyzing an unknown composition.
"""
import argparse
import json
from pathlib import Path
from lxml import etree

from .romantext_ready import build_package
from .ready_writer import convert_package
from .notation_oracle import build_oracle

PATH = ('C', 'G', 'D', 'A', 'E', 'B', 'F#', 'C#', 'G#', 'D#', 'A#', 'E#', 'B#')
CASES = {
    'deep-return': (*PATH, 'C#', 'G', 'C'),
    'open-excursion': PATH,
    'excerpt-open': ('E', 'B', 'F#', 'C#'),
}


def author_case(directory, case):
    from music21 import meter, note, chord, stream, key, roman
    directory = Path(directory)
    directory.mkdir(parents=True, exist_ok=False)
    tonics = CASES[case]
    score = stream.Score()
    part = stream.Part(id='melody')
    accompaniment = stream.Part(id='harmony')
    for number, tonic in enumerate(tonics, 1):
        measure = stream.Measure(number=number)
        if number == 1:
            measure.append(meter.TimeSignature('4/4'))
        triad = roman.RomanNumeral('I', key.Key(tonic)).pitches
        harmonic_measure = stream.Measure(number=number)
        if number == 1:
            harmonic_measure.append(meter.TimeSignature('4/4'))
        harmonic_measure.append(chord.Chord(triad, quarterLength=4))
        measure.append(note.Note(tonic + '4', quarterLength=4))
        part.append(measure)
        accompaniment.append(harmonic_measure)
    score.append(part)
    score.append(accompaniment)
    source = directory / 'source.musicxml'
    score.write('musicxml', fp=source)
    tree = etree.parse(source)
    root = tree.getroot()
    root.find('movement-title').text = case
    root.find('identification/creator').text = 'MeloPresto synthetic fixture'
    date = root.find('identification/encoding/encoding-date')
    if date is not None:
        date.getparent().remove(date)
    for identifier, declaration, body in zip(('melody', 'harmony'), root.findall('part-list/score-part'), root.findall('part'), strict=True):
        declaration.set('id', identifier)
        declaration.find('part-name').text = identifier
        body.set('id', identifier)
    tree.write(source, encoding='utf-8', xml_declaration=True)
    source_part = 'melody'
    analysis = directory / 'analysis.txt'
    analysis.write_text('Time Signature: 4/4\n' + '\n'.join(f'm{i} {tonic}: I' for i, tonic in enumerate(tonics, 1)) + '\n')
    package = directory / 'melo-ready'
    document = build_package(source, analysis, package, work_id=case, melody_part=source_part,
        policy_version='explicit-stack-render-fixtures-v1')
    if case == 'excerpt-open':
        from .modulation_stack import Context, Candidate, Decision, ModulationHistory
        from .ready_time import read_rational
        history = ModulationHistory(Context(**document['candidate_stack']['opening']), complete_work=False)
        for item in document['tonal_candidates']:
            history.add_candidate(Candidate(item['id'], read_rational(item['at']), Context(**item['context']), tuple(item['evidence'])))
        for item in document['decisions']:
            if item['dimension'] == 'tonal':
                history.select(Decision(item['id'], item['revision'], item['evaluated_source'], item['evaluated_destination'],
                    read_rational(item['at']), item['adopt'], item['policy_version'], item['reason']))
        document['work']['coverage'] = 'excerpt'
        document['candidate_stack']['history'] = history.candidate_stack()
        (package / 'melo-ready.json').write_text(json.dumps(document, indent=2) + '\n')
    receipt = convert_package(package, directory / (case + '.musicxml'))
    (directory / 'conversion-receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
    (directory / 'notation-oracle.json').write_text(json.dumps(build_oracle(package), indent=2) + '\n')
    return document, receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--case', choices=tuple(CASES), action='append', required=True)
    args = parser.parse_args()
    for case in args.case:
        document, receipt = author_case(args.output / case, case)
        history = document['candidate_stack']['history']
        print(json.dumps(dict(case=case, ready=receipt['ready'], max_depth=max(e['depth'] for e in history['events']),
            open_frames=history['open_frames'], home=history['home_context_id'])), flush=True)


if __name__ == '__main__':
    main()
