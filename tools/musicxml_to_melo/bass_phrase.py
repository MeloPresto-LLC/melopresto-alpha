# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Editable recording evidence and verified short-phrase import.

Musical positions are proposed by the Rust conversion workflow. This module
retains source evidence, journaled author edits and native notation transport.
"""
from copy import deepcopy
from datetime import datetime, timezone
from fractions import Fraction
from pathlib import Path
import argparse
import hashlib
import json
import os
import subprocess
import tempfile
import time
import uuid

ROOT=Path(__file__).resolve().parents[2]
SCHEMA='melopresto.bass-phrase-review.v1'

def canonical(value):
    return json.dumps(value,sort_keys=True,separators=(',',':'),allow_nan=False)

def digest(value):
    return hashlib.sha256(canonical(value).encode()).hexdigest()

def derive(draft):
    result=subprocess.run(['cargo','run','--quiet','--locked','--offline','--manifest-path',str(ROOT/'Libraries/melo/Cargo.toml'),'-p','melo-musicxml-conversion','--example','bass_phrase'],input=canonical(draft),capture_output=True,text=True,cwd=ROOT)
    if result.returncode:raise ValueError(result.stderr.strip())
    return json.loads(result.stdout)

def atomic_json(path, data):
    path=Path(path);path.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.NamedTemporaryFile(mode='w',dir=path.parent,delete=False,encoding='utf8') as stream:
        temporary=Path(stream.name);stream.write(json.dumps(data,indent=2,allow_nan=False)+'\n');stream.flush();os.fsync(stream.fileno())
    os.replace(temporary,path)

class Session:
    def __init__(self,path,document):self.path=Path(path);self.document=document
    @classmethod
    def create(cls,path,source,draft):
        path=Path(path)
        if path.exists():raise ValueError('Session already exists')
        derive(draft)
        s=cls(path,dict(schema=SCHEMA,source=deepcopy(source),source_sha256=digest(source),history=[deepcopy(draft)],cursor=0,revision=0,reviewed=None,journal=[],timing=[]))
        s.save();return s
    @classmethod
    def load(cls,path):
        s=cls(path,json.loads(Path(path).read_text()))
        if s.document['schema']!=SCHEMA or digest(s.document['source'])!=s.document['source_sha256']:raise ValueError('Source evidence changed')
        derive(s.current);return s
    @property
    def current(self):return deepcopy(self.document['history'][self.document['cursor']])
    def save(self):
        if digest(self.document['source'])!=self.document['source_sha256']:raise ValueError('Source evidence changed')
        atomic_json(self.path,self.document)
    def record(self,action,**fields):
        self.document['journal'].append(dict(at=datetime.now(timezone.utc).isoformat(),action=action,revision=self.document['revision'],**fields))
    def update(self,draft,*,expected_revision,action='edit'):
        if expected_revision!=self.document['revision']:raise ValueError('Stale revision: reload before editing')
        derive(draft)
        if draft==self.current:return self.current
        self.document['history']=self.document['history'][:self.document['cursor']+1]+[deepcopy(draft)]
        self.document['cursor']+=1;self.document['revision']+=1;self.document['reviewed']=None
        self.record(action);self.save();return self.current
    def change(self,action,operation):
        d=self.current;operation(d);return self.update(d,expected_revision=self.document['revision'],action=action)
    def _move(self,offset):
        cursor=self.document['cursor']+offset
        if not 0<=cursor<len(self.document['history']):raise ValueError('No history in that direction')
        self.document['cursor']=cursor;self.document['revision']+=1;self.document['reviewed']=None
        self.record('undo' if offset<0 else 'redo');self.save();return self.current
    def undo(self):return self._move(-1)
    def redo(self):return self._move(1)
    def replace_source(self,source):raise ValueError('New transcription requires a new session and explicit edit reconciliation')
    def split(self,identifier,seconds):
        def edit(d):
            i=next(i for i,n in enumerate(d['notes']) if n['id']==identifier);n=d['notes'][i]
            if not n['start']<seconds<n['end']:raise ValueError('Split must be inside the note')
            left,right=deepcopy(n),deepcopy(n);left['id']=uuid.uuid4().hex;right['id']=uuid.uuid4().hex;left['end']=seconds;right['start']=seconds
            # Retain the entire original gesture as evidence on both parts.
            d['notes'][i:i+1]=[left,right]
        return self.change('split',edit)
    def merge(self,identifiers):
        def edit(d):
            selected=[n for n in d['notes'] if n['id'] in identifiers]
            if len(selected)<2 or len(selected)!=len(set(identifiers)):raise ValueError('Select at least two existing notes')
            selected.sort(key=lambda n:n['start']);a,b=selected[0]['start'],max(n['end'] for n in selected)
            if any(n['id'] not in identifiers and n['start']<b and n['end']>a for n in d['notes']):raise ValueError('Merge would cross another attack')
            n=deepcopy(selected[0]);n.update(id=uuid.uuid4().hex,end=b,source_ids=sorted({s for x in selected for s in x['source_ids']}))
            curve={t:p for x in selected for t,p in x['pitch_curve']};n['pitch_curve']=[[t,p] for t,p in sorted(curve.items())]
            d['notes']=sorted([x for x in d['notes'] if x['id'] not in identifiers]+[n],key=lambda x:x['start'])
        return self.change('merge',edit)
    def review(self):
        d=self.current;r=derive(d)
        if r['conflicts'] or not d['key'] or d['grid'] is None or not r['notes']:raise ValueError('Resolve conflicts and select key and notation grid before review')
        self.document['reviewed']=digest(d);self.record('author-reviewed');self.save()
    def timer(self,action,*,condition=None,participant=None):
        rows=self.document['timing'];now=time.time();last=rows[-1] if rows else None
        if action=='start':
            if last and last['action']!='finish':raise ValueError('Finish the active trial first')
            if condition not in ('manual','assisted') or not participant:raise ValueError('Select condition and identify participant')
            row=dict(action=action,unix_seconds=now,condition=condition,participant=participant,active_seconds=0.,quality_accepted=False)
        else:
            allowed={'pause':('start','resume'),'resume':('pause',),'finish':('start','resume','pause')}
            if action not in allowed or not last or last['action'] not in allowed[action]:raise ValueError('Invalid timer transition')
            elapsed=now-last['unix_seconds'] if last['action'] in ('start','resume') else 0.
            if elapsed<0:raise ValueError('Clock moved backwards; trial is invalid')
            row=dict(last,action=action,unix_seconds=now,active_seconds=last['active_seconds']+elapsed)
        rows.append(row);self.save();return row

def _write_measure_cells(measure,span,notes,grid,downbeat):
    """Serialize a reviewed grid using complete, uniform triplet groups.

    music21's inferred tuplets can group unrelated ratios (e.g. 24:19 and
    3:2) under one bracket. Native Score then changes their duration. Build
    complete equal-cell groups explicitly; never change event boundaries.
    """
    from music21 import note,duration,tie
    g=Fraction(str(grid)).limit_denominator(9600)
    origin=Fraction(str(downbeat)).limit_denominator(9600)
    def cell(q):
        index=(Fraction(str(q)).limit_denominator(9600)-origin)/g
        if index.denominator!=1:raise ValueError('Align phrase boundaries with the selected notation grid')
        return int(index)
    left,right=cell(span['start']),cell(span['end'])
    # A three-cell group must correspond to an ordinary binary note value.
    triplet=g.denominator%3==0
    if triplet:
        base=duration.Duration(g*Fraction(3,2))
        if base.tuplets or len(base.components)!=1 or base.dots:raise ValueError('Select a binary or simple triplet notation grid')
    elif g.denominator & (g.denominator-1):raise ValueError('Select a binary or simple triplet notation grid')
    owners={}
    for n in notes:
        a,b=cell(n['start_quarter']),cell(n['end_quarter'])
        for i in range(max(a,left),min(b,right)):owners[i]=n
    fragments=[];i=left
    while i<right:
        n=owners.get(i);identifier=None if n is None else n['id']
        group=i-i%3
        group_owners=[None if owners.get(j) is None else owners[j]['id'] for j in range(group,group+3)]
        use_triplet=triplet and (group<left or group+3>right or len(set(group_owners))>1)
        if use_triplet:
            fragments.append((i,i+1,n,True));i+=1;continue
        stop=i+1
        while stop<right:
            other=owners.get(stop)
            if (None if other is None else other['id'])!=identifier:break
            if triplet:
                k=stop-stop%3;ids=[None if owners.get(j) is None else owners[j]['id'] for j in range(k,k+3)]
                if k<left or k+3>right or len(set(ids))>1:break
            stop+=1
        fragments.append((i,stop,n,False));i=stop
    for a,b,n,tuplet_cell in fragments:
        if tuplet_cell:
            dt=duration.Duration(base.type);t=duration.Tuplet(3,2,base.type)
            t.type='start' if a%3==0 else 'stop' if a%3==2 else None
            dt.appendTuplet(t);pieces=[dt]
        else:
            dt=duration.Duration((b-a)*g)
            pieces=[duration.Duration(component.quarterLength) for component in dt.components]
        at=origin+a*g
        for dt in pieces:
            item=note.Rest() if n is None else note.Note(n['pitch']);item.duration=dt
            finish=at+Fraction(dt.quarterLength)
            if n is not None:
                before=float(at)>n['start_quarter']+1e-9;after=float(finish)<n['end_quarter']-1e-9
                if before or after:item.tie=tie.Tie('continue' if before and after else 'stop' if before else 'start')
            measure.insert(at-Fraction(str(span['start'])).limit_denominator(9600),item);at=finish


def export(session,output):
    """Serialize the explicitly reviewed notation, verify all attacks, enrich via melo-api."""
    from music21 import stream, note, meter, key, clef, instrument, tempo, tie, metadata
    import mido
    from .midi_source import read_performance, verify_notation
    from .ready_time import index_musicxml
    from .analysis import convert_document
    d=session.current;r=derive(d);output=Path(output)
    if session.document['reviewed']!=digest(d) or not d['key'] or d['grid'] is None or r['conflicts']:raise ValueError('Current phrase has not passed author review')
    if output.exists():raise ValueError('Export directory already exists')
    if not r['notes']:raise ValueError('Phrase has no notes')
    tonic,mode=d['key'].rsplit(' ',1)
    if mode not in ('major','minor'):raise ValueError('Select an explicit tonic and major/minor source key')
    score=stream.Score();score.metadata=metadata.Metadata(title='Reviewed bass phrase');part=stream.Part(id='P1');inst=instrument.Instrument();inst.instrumentName='Bass'
    measures=[]
    for i,span in enumerate(r['measures']):
        measure=stream.Measure(number=span['number'])
        measure.paddingLeft=span['padding_left']
        measure.showNumber=stream.enums.ShowNumber.NEVER if span['partial'] else stream.enums.ShowNumber.DEFAULT
        if i==0:
            measure.insert(0,inst);measure.insert(0,clef.BassClef());measure.insert(0,meter.TimeSignature(f"{d['meter'][0]}/{d['meter'][1]}"));measure.insert(0,key.Key(tonic,mode))
        measures.append((span,measure))
    origin=d['phrase'][0];ticks=9600
    def exact(q):
        value=Fraction(str(q-origin)).limit_denominator(ticks)
        if abs(float(value)-(q-origin))>1e-8 or (value*ticks).denominator!=1:raise ValueError('Notation grid cannot be represented exactly in MIDI transport')
        return value
    midi=mido.MidiFile(ticks_per_beat=ticks);track=mido.MidiTrack();midi.tracks.append(track);events=[]
    track.append(mido.MetaMessage('track_name',name='Bass'))
    track.append(mido.MetaMessage('time_signature',numerator=d['meter'][0],denominator=d['meter'][1]))
    for seg in r['tempo_segments']:
        us=round(seg['microseconds_per_quarter'])
        if not 1<=us<=0xffffff:raise ValueError('Tempo is outside MIDI transport range')
        at=exact(seg['quarter']);events.append((int(at*ticks),0,mido.MetaMessage('set_tempo',tempo=us)))
        for span,measure in measures:
            if span['start']<=seg['quarter']<span['end']:
                mark=tempo.MetronomeMark(number=round(60000000/us),numberSounding=60000000/us)
                if seg is not r['tempo_segments'][0]:mark.style.hideObjectOnPrint=True
                measure.insert(exact(seg['quarter'])-exact(span['start']),mark);break
    for n in r['notes']:
        a,b=exact(n['start_quarter']),exact(n['end_quarter'])
        events.extend([(int(a*ticks),2,mido.Message('note_on',note=n['pitch'],velocity=80)),(int(b*ticks),1,mido.Message('note_off',note=n['pitch'],velocity=0))])
    for span,measure in measures:
        _write_measure_cells(measure,span,r['notes'],d['grid'],d['downbeat'])
        part.insert(exact(span['start']),measure)
    score.insert(0,part)
    output.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.bass-export-',dir=output.parent) as temporary:
        pending=Path(temporary);last=0
        for tick,_,event in sorted(events,key=lambda e:(e[0],e[1])):event.time=tick-last;track.append(event);last=tick
        midi.save(pending/'reviewed.mid');score.write('musicxml',fp=pending/'reviewed.musicxml',makeNotation=False)
        data=(pending/'reviewed.musicxml').read_bytes();indexed=index_musicxml(data);performance=read_performance(pending/'reviewed.mid')
        parts={n.part for n in indexed.notes};assert len(parts)==1
        comparison=verify_notation(performance,indexed,{0:next(iter(parts))},onset_tolerance=Fraction(0),end_tolerance=Fraction(0))
        conversion=convert_document(pending/'reviewed.musicxml',pending/'phrase.melo.musicxml',pending/'conversion.json')
        if conversion['status']!='converted':
            atomic_json(pending/'session.json',session.document);atomic_json(pending/'proposal.json',r)
            atomic_json(pending/'receipt.json',dict(status='refused',reason=conversion.get('refusal','unknown'),draft_sha256=digest(d)))
            os.rename(pending,output)
            raise ValueError('Existing MeloPresto converter refused: '+conversion.get('refusal','unknown')+'; diagnostic artifacts retained at '+str(output))
        final_comparison=verify_notation(performance,index_musicxml((pending/'phrase.melo.musicxml').read_bytes()),{0:next(iter(parts))},onset_tolerance=Fraction(0),end_tolerance=Fraction(0))
        receipt=dict(schema='melopresto.bass-phrase-import.v1',source_sha256=session.document['source_sha256'],draft_sha256=digest(d),revision=session.document['revision'],notation=comparison,enriched_notation=final_comparison,curves_preserved_in='session.json and proposal.json',curve_notation_status='continuous pitch curves remain recording evidence; conventional notation carries reviewed attacks and endings',human_quality_accepted=False)
        atomic_json(pending/'session.json',session.document);atomic_json(pending/'proposal.json',r);atomic_json(pending/'receipt.json',receipt)
        # Paths in the conversion receipt must identify the published files.
        conversion['source']['path']=str((output/'reviewed.musicxml').resolve());conversion['output']['path']=str((output/'phrase.melo.musicxml').resolve());atomic_json(pending/'conversion.json',conversion)
        os.rename(pending,output)
    return receipt
