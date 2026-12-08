# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Reuse Goudimel's published modern score or unchanged single-work converter."""
from collections import Counter
from fractions import Fraction as F
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from lxml import etree
from music21 import converter

from .midi_source import _score_attacks
from .preanalyzed_satb import _parse_source
from .ready_package import _require
from .ready_time import index_musicxml
from .romantext_ready import build_package as build_romantext


MODERN_ROLES = ('tenor', 'superius', 'contra', 'bassus')


def select_work(release, psalm_number):
    release = Path(release)
    raw = release.read_bytes()
    entries = json.loads(raw)
    selected = [(i, item) for i, item in enumerate(entries) if item.get('psalm_number') == psalm_number]
    _require(len(selected) == 1, 'Goudimel selection requires one unique exact psalm number')
    index, item = selected[0]
    _require(all(isinstance(item.get(p), str) and item[p].strip() for p in MODERN_ROLES),
             'selected Goudimel work lacks complete tinyNotation parts')
    _require(type(item.get('mod_trans')) is int and type(item.get('mod_sharps')) is int,
             'modern edition requires declared transposition and key signature')
    return item, dict(release_path=str(release.resolve()), release_sha256=hashlib.sha256(raw).hexdigest(),
        object_index=index, psalm_number=psalm_number)


def _merge(intervals):
    merged = []
    for start, end in sorted(intervals):
        if merged and start == merged[-1][1]:
            merged[-1] = merged[-1][0], end
        else:
            merged.append((start, end))
    return merged


def verify_modern(item, score):
    parts = list(dict.fromkeys(m.part for m in score.measures))
    _require(len(parts) == 4, 'Goudimel modern edition requires four distinct source parts')
    actual = _score_attacks(score)
    notes = {n.id: n for n in score.notes}
    expected, rests, summaries, ends = Counter(), {}, [], []
    for part, role in zip(parts, MODERN_ROLES, strict=True):
        source = converter.parse('tinyNotation: 2/2 ' + item[role])
        events = list(source.recurse().notesAndRests)
        shift = item['mod_trans'] + (12 if role == 'tenor' else 0)
        cursor, count, active = F(0), 0, None
        rests[part] = []
        for i, event in enumerate(events):
            duration = F(event.quarterLength) / 2
            if i == len(events)-1:
                duration *= 2
            end = cursor + duration
            if event.isRest:
                _require(active is None, 'source rest interrupts an unfinished tie')
                rests[part].append((cursor,end))
            else:
                written = event.pitch.transpose(shift)
                identity = (written.step, F(written.alter), written.octave)
                tie = event.tie.type if event.tie else None
                if tie in ('stop','continue'):
                    _require(active is not None and active[1] == identity, 'source has a broken tie')
                    start = active[0]
                else:
                    _require(active is None, 'new source attack interrupts an unfinished tie')
                    start = cursor
                if tie in ('start','continue'):
                    active = start, identity
                else:
                    expected[part,start,end,identity] += 1
                    active = None
                    count += 1
            cursor = end
        _require(active is None, 'source contains an unfinished tie')
        ends.append(cursor)
        summaries.append(dict(part=part, source_role=role, transposition_semitones=shift, matched_attacks=count))
    # music21's supplied writer pads the final modern 4/4 measure with rests.
    total = F(-(-max(ends)//4) * 4)
    _require(score.duration*4 == total, 'modern edition changes the declared padded duration')
    observed = Counter()
    for attack in actual:
        n = notes[attack['ids'][0]]
        identity = n.pitch['step'], F(n.pitch['alter']), int(n.pitch['octave'])
        observed[n.part,attack['at'],attack['end'],identity] += 1
    _require(observed == expected, 'modern edition changes source attacks, spelling, pitch, register or duration')
    for part, end in zip(parts,ends,strict=True):
        if end < total:
            rests[part].append((end,total))
        observed_rests = [(n.at*4,(n.at+n.duration)*4) for n in score.notes if n.part == part and n.kind == 'rest']
        _require(_merge(observed_rests) == _merge(rests[part]), 'modern edition changes source rests or final padding')
    return dict(matched_attacks=sum(expected.values()), normalized_pitched_segments=sum(n.kind=='pitch' for n in score.notes),
        parts=summaries, duration_quarters=str(total), note_scale='1/2', final_note_scale='1',
        final_measure_padding_quarters=[str(total-end) for end in ends],
        recipe='write_from_tiny.py::write_modern_from_tiny; original tenor becomes the top melody one octave higher')


def prepare_source(release, psalm_number, output, *, published_score=None, writer=None):
    output = Path(output)
    _require(not output.exists(), 'normalization output must be new')
    item, selection = select_work(release,psalm_number)
    with TemporaryDirectory(prefix='melo-goudimel-normalize-') as temporary:
        staging = Path(temporary)
        if published_score is not None:
            source = Path(published_score)
            route = 'reuse-published-modern-score'
        else:
            _require(writer is not None, 'tinyNotation without a published modern score requires the upstream writer')
            selected = staging/'selected.json'
            selected.write_text(json.dumps(item))
            folder = staging/'Pseaumes'/f'{psalm_number:03d}'
            folder.mkdir(parents=True)
            program = "import runpy,json,sys; module=runpy.run_path(sys.argv[1]); module['write_modern_from_tiny'](json.load(open(sys.argv[2])))"
            result = subprocess.run([sys.executable,'-c',program,str(Path(writer).resolve()),str(selected)],
                cwd=staging,capture_output=True,text=True,timeout=60)
            _require(result.returncode == 0, 'upstream single-work tinyNotation conversion failed: '+result.stderr.strip())
            source = folder/f'Goudimel_{psalm_number:03d}_modern.mxl'
            route = 'unchanged-upstream-single-work-writer'
        tree, _, _ = _parse_source(source)
        contents = etree.tostring(tree,encoding='utf-8',xml_declaration=True)
        verification = verify_modern(item,index_musicxml(contents))
        output.write_bytes(contents)
        return dict(route=route,selection=selection,verification=verification,
            input_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),
            upstream_writer_sha256=None if writer is None else hashlib.sha256(Path(writer).read_bytes()).hexdigest())


def build_package(release, analysis, directory, *, psalm_number, work_id, policy_version,
                  published_score=None, writer=None, extra_resources=()):
    release, analysis = Path(release), Path(analysis)
    with TemporaryDirectory(prefix='melo-goudimel-ready-') as temporary:
        staging = Path(temporary)
        normalized = staging/'score.musicxml'
        preparation = prepare_source(release,psalm_number,normalized,published_score=published_score,writer=writer)
        item, selection = select_work(release,psalm_number)
        selected, proof = staging/'selected.json', staging/'selection.json'
        selected.write_text(json.dumps(item,ensure_ascii=False,indent=2)+'\n')
        proof.write_text(json.dumps(selection,indent=2)+'\n')
        melody_part = preparation['verification']['parts'][0]['part']
        resources = [dict(id='original-tinynotation',role='source-evidence',path=selected),
            dict(id='release-selection',role='source-evidence',path=proof), *extra_resources]
        if writer is not None:
            resources.append(dict(id='upstream-tiny-writer',role='source-evidence',path=Path(writer)))
        if published_score is not None:
            resources.append(dict(id='published-modern-score',role='source-evidence',path=Path(published_score)))
        return build_romantext(normalized,analysis,directory,work_id=work_id,melody_part=melody_part,
            policy_version=policy_version,source_preparation=preparation,additional_resources=resources)
