# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Regenerate annotations through the one shared final converter."""
from __future__ import annotations

from collections import Counter
from fractions import Fraction as F
import hashlib
import json
from pathlib import Path

from lxml import etree as E



def refresh(source: Path, receipt: Path, output: Path, *, choices=None):
    """Regenerate selected labels through the complete retained Melo-Ready boundary.

    An edited score needs updated analytical evidence before regeneration. Refuse
    stale score/receipt pairs rather than discarding an editor's changes.
    """
    from .ready_validate import validate_package
    from .ready_writer import convert_package
    from .ready_time import read_rational
    old_report = json.loads(receipt.read_text())
    if hashlib.sha256(source.read_bytes()).hexdigest() != old_report['output']['sha256']:
        raise ValueError('score changed after the receipt; update Melo-Ready evidence before regeneration')
    if choices:
        raise ValueError('record naming choices in Melo-Ready selected decisions before regeneration')
    boundary = old_report.get('melo_ready')
    if not boundary:
        raise ValueError('regeneration requires a complete Melo-Ready package; rerun the source converter')
    directory = Path(boundary['path'])
    if hashlib.sha256((directory / 'melo-ready.json').read_bytes()).hexdigest() != boundary['manifest_sha256']:
        raise ValueError('Melo-Ready decisions changed after the receipt')
    package = validate_package(directory)
    result = convert_package(directory, output)
    events = [dict(offset=str(read_rational(h['start']) * 4),
        duration=str((read_rational(h['end']) - read_rational(h['start'])) * 4),
        source_figure=h['source']['label'], source_tonic=h['source']['tonic'],
        source_mode=h['source']['mode'], melo_result=n['evidence']['naming']['result']['kind'],
        melo_full=n['name'], evidence=n['evidence'], analysis_id=h['id'])
        for h, n in zip(package.document['harmonies'], package.names, strict=True) if n['evidence'] is not None]
    report = {**old_report, 'chords': {'emitted_count': len(events), 'events': events,
        'result_counts': dict(Counter(e['melo_result'] for e in events))},
        'output': {**old_report['output'], 'path': str(output.resolve()), 'sha256': result['output_sha256']},
        'validation': result['validation']}
    part = package.score.measures[0].part
    spans = [(m.at * 4, (m.at + m.duration) * 4, m.number) for m in package.score.measures if m.part == part]
    return report, spans


def patch_native_xml(raw: bytes, events, spans) -> bytes:
    """Replace generated annotations, preserving the native score's other objects.

    Paired relative locations place new labels without consuming voice time.
    A final Score round trip is required to validate every resulting interval.
    """
    from copy import deepcopy
    from .preanalyzed_satb import _locate
    from tools.tims_to_melo.chord_evidence import evidence_json
    tree = E.fromstring(raw)
    score = tree.find('Score')
    staff = score.find('Staff')
    measures = staff.findall('Measure')
    if len(measures) != len(spans):
        raise ValueError('native and observation scores disagree on measure structure')
    harmonies = [h for h in score.iter('Harmony') if h.findtext('harmonyType') == '3']
    template = deepcopy(harmonies[0]) if harmonies else E.fromstring(b'<Harmony><harmonyType>3</harmonyType><harmonyInfo><name/></harmonyInfo></Harmony>')
    for h in harmonies:
        h.getparent().remove(h)
    grouped = {}
    for event in events:
        if event['melo_result'] in {'Named', 'DocumentedUnknown'}:
            mi, off = _locate(F(event['offset']), spans)
            grouped.setdefault(mi, []).append((off / 4, event))
    for mi, group in grouped.items():
        voice = measures[mi].find('voice')
        if voice is None:
            voice = E.SubElement(measures[mi], 'voice')
        insertion = 0
        for off, event in group:
            h = deepcopy(template)
            for child in list(h.iter('eid')) + list(h.iter('meloChordEvidence')):
                child.getparent().remove(child)
            name = h.find('harmonyInfo/name')
            if name is None:
                name = h.find('name')
            if name is None:
                raise ValueError('native harmony has no name carrier')
            name.text = event['melo_full']
            E.SubElement(h, 'meloChordEvidence', origin='generated').text = evidence_json(event['evidence'])
            for item in (off, h, -off):
                if isinstance(item, F):
                    if item == 0:
                        continue
                    location = E.Element('location')
                    E.SubElement(location, 'fractions').text = f'{item.numerator}/{item.denominator}'
                    voice.insert(insertion, location)
                else:
                    voice.insert(insertion, item)
                insertion += 1
    return E.tostring(tree, encoding='utf-8', xml_declaration=True)
