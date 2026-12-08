# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""One source-preserving final writer from validated Melo-Ready analysis."""

from fractions import Fraction
import hashlib
import json
import math
import os
from pathlib import Path
import tempfile

from lxml import etree

from tools.tims_to_melo.chord_evidence import evidence_json
from .ready_package import _require
from .ready_time import index_musicxml, read_rational
from .ready_validate import validate_package

NS = 'urn:melopresto:musicxml:5'
M = '{' + NS + '}'


def _fragment(text):
    return etree.fromstring(('<wrapper xmlns:melo="' + NS + '">' + text + '</wrapper>').encode())[0]


def _fingerprint(element, inserted=frozenset()):
    if element in inserted:
        return None
    return (str(element.tag), tuple(sorted(element.attrib.items())), element.text,
            tuple(_fingerprint(child, inserted) for child in element if child not in inserted))


def _move(delta, divisions):
    units = abs(delta) * 4 * divisions
    _require(units.denominator == 1, 'selected time cannot use the source divisions exactly')
    element = etree.Element('forward' if delta > 0 else 'backup')
    etree.SubElement(element, 'duration').text = str(units.numerator)
    return element


def _position(measure, original, local_at, opening_divisions):
    """Find an original insertion boundary without splitting a chord group."""
    cursor = Fraction(0)
    divisions = opening_divisions
    candidate = None
    for element in original:
        if element.tag == 'attributes':
            value = element.findtext('divisions')
            if value is not None:
                divisions = int(value)
        if element.tag == 'note' and element.find('chord') is None and cursor >= local_at:
            return measure.index(element), cursor, divisions
        if element.tag == 'barline' and element.get('location') == 'right':
            candidate = (element, cursor, divisions)
        if element.tag in ('backup', 'forward'):
            cursor += Fraction(int(element.findtext('duration')), 4 * divisions) * (-1 if element.tag == 'backup' else 1)
        elif element.tag == 'note' and element.find('grace') is None and element.find('chord') is None:
            cursor += Fraction(int(element.findtext('duration')), 4 * divisions)
    if candidate is not None:
        element, cursor, divisions = candidate
        return measure.index(element), cursor, divisions
    return len(measure), cursor, divisions


def _insert_positioned(measure, original, local_at, divisions, element, inserted, duration_nodes=()):
    index, cursor, divisions = _position(measure, original, local_at, divisions)
    _require(divisions is not None and divisions > 0, 'missing source divisions at chosen notation boundary')
    delta = local_at - cursor
    factor = math.lcm((delta * 4 * divisions).denominator,
                      *((duration * 4 * divisions).denominator for _, duration in duration_nodes))
    for node, duration in duration_nodes:
        units = duration * 4 * divisions * factor
        node.set('duration-divisions', str(units.numerator))
    packet = [element] if not delta else [_move(delta, divisions * factor), element, _move(-delta, divisions * factor)]
    if factor != 1:
        # Increase resolution only inside this zero-duration insertion packet.
        # Every original note retains its exact duration and original divisions.
        higher = etree.Element('attributes')
        etree.SubElement(higher, 'divisions').text = str(divisions * factor)
        restore = etree.Element('attributes')
        etree.SubElement(restore, 'divisions').text = str(divisions)
        packet = [higher, *packet, restore]
    for offset, child in enumerate(packet):
        measure.insert(index + offset, child)
        inserted.add(child)


def render_package(package, *, resource_prefix=''):
    """Build notation in memory, retaining every source XML element."""
    names = package.names
    root = etree.fromstring(package.source, etree.XMLParser(resolve_entities=False, no_network=True))
    _require(not any(isinstance(e.tag, str) and e.tag.startswith(('{urn:melopresto:', '{urn:melo:')) for e in root.iter()), 'final writer needs standard source without prior Melo extensions')
    before = _fingerprint(root)
    inserted = set()
    identification = root.find('identification')
    if identification is None:
        identification = etree.Element('identification')
        position = next((i for i, child in enumerate(root) if child.tag in
            ('defaults', 'credit', 'part-list', 'part')), len(root))
        root.insert(position, identification)
        inserted.add(identification)
    provenance = etree.Element(M + 'provenance', attrib={'fallback-profile': 'strict'})
    for resource in package.document['resources']:
        element = etree.SubElement(provenance, M + 'resource', role='master' if resource['role'] == 'standard-score' else 'source',
            uri=str(Path(resource_prefix) / resource['uri']), attrib={'media-type': 'application/xml' if resource['uri'].endswith(('.xml', '.musicxml', '.mei')) else 'application/octet-stream',
                'sha-256': resource['sha256']})
        element.text = resource['role']
    position = next((i for i, child in enumerate(identification) if child.tag == 'miscellaneous'), len(identification))
    identification.insert(position, provenance)
    inserted.add(provenance)
    melody_parts = {n.part for n in package.score.notes if n.id in package.document['roles']['melody_note_ids']}
    if len(melody_parts) == 1:
        part = next(p for p in root.findall('part-list/score-part') if p.get('id') in melody_parts)
        role = part.findtext('part-name', '').lower()
        if role in ('soprano', 'alto', 'tenor', 'bass'):
            melody = etree.Element(M + 'melody-part')
            melody.text = role
            identification.insert(position + 1, melody)
            inserted.add(melody)
    reference = _fragment(package.derived['reference_xml'])
    insertion = next((i for i, child in enumerate(root) if child.tag in ('defaults', 'credit', 'part-list', 'part')), len(root))
    root.insert(insertion, reference)
    inserted.add(reference)
    original = {}
    measures = {}
    opening_divisions = {}
    source_nodes = {}
    note_lookup = {(n.part, n.measure, n.order): n for n in package.score.notes}
    for part in root.findall('part'):
        divisions = None
        for ordinal, measure in enumerate(part.findall('measure'), 1):
            key = (part.get('id'), ordinal)
            measures[key] = measure
            original[key] = list(measure)
            opening_divisions[key] = divisions
            order = 0
            for element in measure:
                if element.tag == 'attributes' and element.findtext('divisions') is not None:
                    divisions = int(element.findtext('divisions'))
                if element.tag == 'note':
                    order += 1
                    source_nodes[note_lookup[*key, order].id] = element
    for note in package.derived['notes']:
        source = source_nodes[note['id']]
        pitch = source.find('pitch')
        point = note['projection']
        carrier = etree.Element(M + 'pitch', attrib={'n-per': str(point['nPer']), 'n-gen': str(point['nGen'])})
        source.insert(source.index(pitch) + 1, carrier)
        inserted.add(carrier)
    def place(part, at, element, duration_nodes=()):
        measure_map = next(m for m in package.score.measures if m.part == part and m.at <= at < m.at + m.duration)
        key = (part, measure_map.ordinal)
        _insert_positioned(measures[key], original[key], at - measure_map.at, opening_divisions[key], element, inserted, duration_nodes)
    configurations = {s['id']: s for s in package.document['configurations']}
    for curve in package.document['tuning_trajectories']:
        staff = configurations[curve['staff_id']]
        direction = etree.Element('direction', placement='above')
        kind = etree.SubElement(direction, 'direction-type')
        trajectory = etree.SubElement(kind, M + 'tuning-trajectory')
        segment = etree.SubElement(trajectory, M + 'segment', attrib={
            'start-cents': str(curve['generator_start_cents']),
            'end-cents': str(curve['generator_end_cents']), 'interpolation': curve['interpolation']})
        for control in curve['control_points']:
            etree.SubElement(segment, M + 'control', time=str(control['time']), attrib={'value-cents': str(control['value_cents'])})
        etree.SubElement(direction, 'staff').text = str(staff['staff'])
        start, end = read_rational(curve['start']), read_rational(curve['end'])
        place(staff['part'], start, direction, [(segment, end - start)])
    for staff in package.derived['staves']:
        selected = configurations[staff['id']]
        for state in staff['configurations']:
            attributes = etree.Element('attributes')
            attributes.append(_fragment(state['xml']))
            place(selected['part'], read_rational(state['at']), attributes)
    for harmony, named in zip(package.document['harmonies'], names, strict=True):
        if named['name'] is None:
            continue
        staff = configurations[harmony['staff_id']]
        element = etree.Element('harmony', placement='above')
        etree.SubElement(element, M + 'chord-name').text = named['name']
        etree.SubElement(element, M + 'chord-evidence', origin='generated').text = evidence_json(named['evidence'])
        etree.SubElement(element, 'staff').text = str(staff['staff'])
        place(staff['part'], read_rational(harmony['start']), element)
    _require(_fingerprint(root, inserted) == before, 'final writer changed source content')
    etree.cleanup_namespaces(root, top_nsmap={'melo': NS})
    result = etree.tostring(root, encoding='utf-8', xml_declaration=True)
    _require(index_musicxml(result).to_json() == package.score.to_json(), 'final writer changed source occurrence timing')
    return result, names


def convert_package(directory: Path, output: Path, *, musicxml_melo_root: Path | None = None, external_resources=None):
    """Validate, derive, and publish a score only after XML acceptance passes."""
    from .preanalyzed_satb import _validate, discover_musicxml_melo_root
    from .execution_identity import execution_identity, cache_key
    package = validate_package(directory, external_resources=external_resources)
    identity = execution_identity(discover_musicxml_melo_root(musicxml_melo_root))
    output = Path(output)
    contents, names = render_package(package, resource_prefix=os.path.relpath(directory, output.parent))
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.melo-final-', dir=output.parent) as temporary:
        pending = Path(temporary) / output.name
        pending.write_bytes(contents)
        validation = _validate(pending, musicxml_melo_root)
        _require(all(check['passed'] for check in validation.values()), 'final MusicXML validation failed: ' + json.dumps(validation))
        receipt = package.receipt | dict(source_preserved=True, validation=validation,
            execution=identity, cache_key=cache_key(package.receipt['package_sha256'], identity),
            output_sha256=hashlib.sha256(contents).hexdigest(), harmonies=[dict(id=n['id'], name=n['name']) for n in names])
        selected_staves = {s['id']: s for s in package.document['configurations']}
        receipt['extent_projections'] = [dict(part=selected_staves[s['id']]['part'], staff=s['number'],
            states=[dict(at=e['at'], extent=e['configuration']['extent'], pitches=e['extent_pitches'])
                    for e in s['configurations']]) for s in package.derived['staves']]
        os.replace(pending, output)
    return receipt
