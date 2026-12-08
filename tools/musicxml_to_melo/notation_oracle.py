# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Source-derived expectations for inspection of an actual laid-out Score.

The source package supplies occurrences and selected analysis. The public Kernel
supplies musical coordinates, shape classes, staff extents and sounding pitch.
The Score verifier must compare real note geometry and paint output with these
expectations; comparing two Score exports is a separate preservation check.
"""
import argparse
from collections import defaultdict
import json
from pathlib import Path
from lxml import etree
from .ready_validate import validate_package
from .ready_time import read_rational



def voice_groups(score):
    """Keep source voice identity, splitting only genuinely simultaneous staves.

    MusicXML voice labels are opaque identifiers. Score may renumber voices and
    place a cross-staff voice on a different owning staff. The verifier checks a
    bijection of logical voices to native tracks and checks displayed staff for
    every occurrence, without depending on the importer's allocation algorithm.
    """
    by_voice = defaultdict(list)
    for note in score.notes:
        by_voice[note.part, note.voice].append(note)
    result = {}
    for (part, voice), notes in by_voice.items():
        heads = [n for n in notes if not n.chord and not n.grace]
        overlapping = any(a.staff != b.staff and a.at < b.at + b.duration and b.at < a.at + a.duration
                          for i, a in enumerate(heads) for b in heads[i + 1:])
        for note in notes:
            result[note.id] = json.dumps([part, voice, note.staff if overlapping else None], separators=(',', ':'))
    return result


def build_oracle(directory):
    package = validate_package(directory)
    part_order = list(dict.fromkeys(m.part for m in package.score.measures))
    staff_keys = sorted({(n.part, n.staff) for n in package.score.notes}, key=lambda k: (part_order.index(k[0]), k[1]))
    staff_index = {key: i for i, key in enumerate(staff_keys)}
    groups = voice_groups(package.score)
    pitches = {n['id']: n for n in package.derived['notes']}
    notes = []
    for source in package.score.notes:
        if source.kind != 'pitch':
            continue
        key = (source.part, source.staff)
        derived = pitches[source.id]
        notes.append(dict(id=source.id, staff=staff_index[key], voice_group=groups[source.id],
            at=str(source.at), duration=str(source.duration), grace=source.grace,
            n_per=derived['projection']['nPer'], n_gen=derived['projection']['nGen'],
            frequency_hz=derived['sounding']['frequency_hz'], **derived['notation']))
    definitions = {s['id']: s for s in package.document['configurations']}
    staves = []
    for derived in package.derived['staves']:
        definition = definitions[derived['id']]
        staves.append(dict(staff=staff_index[definition['part'], definition['staff']], states=[
            dict(at=str(read_rational(state['at'])), configuration=state['configuration'], indicator=state['indicator']) for state in derived['configurations']]))
    harmonies = []
    for source, derived in zip(package.document['harmonies'], package.names, strict=True):
        if derived['name'] is None:
            continue
        definition = definitions[source['staff_id']]
        harmonies.append(dict(staff=staff_index[definition['part'], definition['staff']],
            at=str(read_rational(source['start'])), name=derived['name']))
    reference = package.document['reference_timeline']
    return dict(schema='melopresto.score-notation-oracle.v1', package_sha256=package.receipt['package_sha256'],
        source_sha256=package.receipt['score_sha256'], work_id=package.document['work']['id'],
        reference_timeline=dict(schema='melostaff-reference-v1', initial=reference['initial_pitch'], events=[
            dict(at=e['at'], interval=dict(nPer=e['n_per'], nGen=e['n_gen'])) for e in reference['relative_key_changes']]),
        notes=notes, staves=staves, harmonies=harmonies,
        source_lyric_texts=etree.fromstring(package.source).xpath('//lyric/text/text()'))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--package', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    result = build_oracle(args.package)
    args.output.write_text(json.dumps(result, indent=2, ensure_ascii=False) + '\n')
    print(json.dumps(dict(work_id=result['work_id'], notes=len(result['notes']), harmonies=len(result['harmonies']))))


if __name__ == '__main__':
    main()
