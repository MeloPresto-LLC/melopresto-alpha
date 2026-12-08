# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Adapt the explicit When-in-Rome quarter-coordinate Dezrann profile."""
from fractions import Fraction as F
import json
from pathlib import Path

from music21 import key, roman

from .analysis import MODE_ROTATIONS, _stock_pitch
from .analysis_ready import build_event_package
from .preanalyzed_satb import _parse_source, roman_function_claim
from .ready_package import _require
from .ready_time import index_musicxml

PROFILE = 'when-in-rome-quarter-offsets-v1'


def read_events(payload, exact, *, profile, layer=None, allow_terminal_continuation=False):
    _require(profile == PROFILE, 'Dezrann requires the explicit When-in-Rome quarter-offset profile; generic seconds are not interchangeable')
    _require(isinstance(payload, dict) and isinstance(payload.get('labels'), list), 'Dezrann requires a labels array')
    anchors = {F(0), exact.duration*4}
    for n in exact.notes:
        anchors.update((n.at*4, (n.at+n.duration)*4))
    for m in exact.measures:
        anchors.update((m.at*4, (m.at+m.duration)*4))
    def align(value, tolerance):
        matches = [a for a in anchors if abs(a-value) <= tolerance]
        _require(matches, f'Dezrann time {value} has no exact score anchor within source rounding precision')
        _require(len(matches) == 1, f'Dezrann time {value} has ambiguous exact score anchors')
        return matches[0]
    selected, proof_rows, skipped, other = [], [], 0, 0
    for ordinal, row in enumerate(payload['labels']):
        _require(isinstance(row, dict), 'Dezrann label must be an object')
        if row.get('type') not in ('Harmony','Tonality'):
            other += 1
            continue
        _require('layer' not in row, 'legacy singular layer requires an explicit source profile')
        layers = row.get('layers', [])
        _require(isinstance(layers,list) and all(isinstance(v,str) for v in layers), 'Dezrann layers must be named strings')
        _require(not layers or layer is not None, 'named analytical layers require an explicit layer selection')
        if layers and layer not in layers:
            skipped += 1
            continue
        _require(isinstance(row.get('tag'),str) and row['tag'].strip(), 'analytical label requires its full source tag')
        try:
            start, duration = F(str(row['start'])), F(str(row['duration']))
        except (KeyError, ValueError, ZeroDivisionError) as exc:
            raise ValueError('Dezrann start and duration require finite numeric quarter offsets') from exc
        _require(start >= 0 and duration > 0, 'analytical interval requires nonnegative start and positive duration')
        at, end = align(start,F(1,2000)), align(start+duration,F(1,1000))
        _require(at < end <= exact.duration*4, 'aligned analysis interval lies outside the score')
        selected.append(dict(at=at,end=end,row=row,ordinal=ordinal))
        proof_rows.append(dict(ordinal=ordinal,raw_start_quarters=str(start),raw_end_quarters=str(start+duration),
            selected_start_quarters=str(at),selected_end_quarters=str(end)))
    harmonies = sorted((s for s in selected if s['row']['type']=='Harmony'),key=lambda s:s['at'])
    tonal = sorted((s for s in selected if s['row']['type']=='Tonality'),key=lambda s:s['at'])
    _require(harmonies and tonal and tonal[0]['at']==0, 'selected layer needs harmonies and an opening tonal region')
    for sequence in (harmonies,tonal):
        _require(all(a['end'] <= b['at'] for a,b in zip(sequence,sequence[1:])), 'selected analytical intervals overlap; select one source layer')
    _require(all(a['end']==b['at'] for a,b in zip(tonal,tonal[1:])), 'selected tonal coverage contains a gap')
    _require(tonal[-1]['end'] >= harmonies[-1]['end'], 'selected tonal coverage ends before the final harmony')
    regions=[]
    for region in tonal:
        try:
            name, mode=region['row']['tag'].rsplit(' ',1)
            k=key.Key(name.replace('b','-'),mode)
        except Exception as exc:
            raise ValueError(f"unsupported tonal label {region['row']['tag']!r}") from exc
        _require(mode in MODE_ROTATIONS, 'tonal mode needs an explicit diatonic selection')
        region['key']=k
        region['state']=dict(offset=region['at'],tonic=_stock_pitch(k.tonic,octave=4),
            conventional_tonic=k.tonic.name,mode=mode,mode_rotation=MODE_ROTATIONS[mode][0],melo_mode=MODE_ROTATIONS[mode][1])
        regions.append(region['state'])
    events=[]
    for h in harmonies:
        covered=F(0)
        for region in tonal:
            at,end=max(h['at'],region['at']),min(h['end'],region['end'])
            if at>=end: continue
            numeral=roman.RomanNumeral(h['row']['tag'],region['key'])
            events.append(dict(region['state'],offset=at,duration=end-at,analysis_measure_start=at,
                figure=h['row']['tag'],source_row=h['row'],root=_stock_pitch(numeral.root(),octave=4),
                declared_bass=_stock_pitch(numeral.bass(),octave=4),
                declared_pitches=tuple(_stock_pitch(p,octave=4) for p in numeral.pitches),
                function_claim=roman_function_claim(numeral)))
            covered+=end-at
        _require(covered==h['end']-h['at'], 'harmony lacks complete selected tonal coverage')
    terminal=None
    source_end=harmonies[-1]['end']
    if source_end < exact.duration*4:
        _require(allow_terminal_continuation, 'Dezrann analysis ends before the score; terminal continuation needs an explicit policy')
        _require(tonal[-1]['end']==source_end, 'terminal continuation requires matching final harmony and tonal coverage')
        tail=[n for n in exact.notes if n.kind=='pitch' and (n.at+n.duration)*4>source_end]
        declared={(p.step,F(p.alter)) for p in events[-1]['declared_pitches']}
        _require(tail and all((n.pitch['step'],F(n.pitch['alter'])) in declared for n in tail),
                 'source terminal notes do not match the final declared written chord spellings')
        events[-1]['duration']=exact.duration*4-events[-1]['offset']
        terminal=dict(policy='continue-final-declaration-through-matching-terminal-notes',
            source_analysis_end_quarters=str(source_end),score_end_quarters=str(exact.duration*4),
            observed_tail_segments=len(tail),matching_written_spelling=True)
    _require(terminal is not None or tonal[-1]['end']==exact.duration*4, 'selected tonal coverage does not reach the score end')
    proof=dict(profile=profile,selected_layer=layer,rounding_alignment=proof_rows,
        start_tolerance_quarters='1/2000',end_tolerance_quarters='1/1000',scale='1',
        unselected_analytical_labels=skipped,retained_nonharmonic_labels=other,terminal_continuation=terminal,
        boundary_policy='reinterpret unchanged Roman label in each explicitly selected tonal region')
    return events,regions,proof


def build_package(source, analysis, directory, *, work_id, melody_part, policy_version,
                  profile, layer=None, allow_terminal_continuation=False, producer_source=None):
    source,analysis=Path(source),Path(analysis)
    from lxml import etree
    tree,_,_=_parse_source(source)
    exact=index_musicxml(etree.tostring(tree))
    payload=json.loads(analysis.read_text())
    events,states,alignment=read_events(payload,exact,profile=profile,layer=layer,
        allow_terminal_continuation=allow_terminal_continuation)
    additional=[] if producer_source is None else [dict(id='dez-source-writer',role='source-evidence',path=Path(producer_source))]
    return build_event_package(source,analysis,directory,events,work_id=work_id,melody_part=melody_part,
        policy_version=policy_version,reader='When-in-Rome-Dezrann',reader_version='1',
        state_events=states,alignment=alignment,additional_resources=additional)
