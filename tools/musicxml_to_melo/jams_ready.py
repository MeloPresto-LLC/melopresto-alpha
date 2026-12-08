# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Keep ChoCo annotation evidence while adapting the explicit score profile."""
from copy import deepcopy
from fractions import Fraction as F
import importlib.metadata
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import jams
from lxml import etree
from music21 import converter

from .analysis_ready import build_event_package
from .dez_ready import read_events, PROFILE as DEZ_PROFILE
from .preanalyzed_satb import _parse_source
from .ready_package import _require
from .ready_time import index_musicxml


NAMESPACES = {
    'melo_choco_roman_string': dict(value=dict(type='string',minLength=1),dense=False,
        description='ChoCo legacy local-key:complete-Roman-figure string; music21 validates selected musical content'),
    'melo_choco_key_string': dict(value=dict(type='string',minLength=1),dense=False,
        description='ChoCo legacy key string, with explicit major/minor mode'),
    'melo_choco_timesig': dict(value=dict(type='object',properties={
        'numerator':dict(type='integer',minimum=1),'denominator':dict(type='integer',minimum=1)},
        required=['numerator','denominator']),dense=False,description='ChoCo time signature object'),
}


def load_source(path):
    payload=json.loads(Path(path).read_text())
    normalized=deepcopy(payload)
    aliases=[]
    for i,ann in enumerate(normalized.get('annotations',[])):
        source=ann.get('namespace')
        target=None
        if source=='chord_roman' and all(isinstance(x.get('value'),str) for x in ann.get('data',[])):
            target='melo_choco_roman_string'
        elif source=='key_mode' and all(isinstance(x.get('value'),str) and x['value'].endswith((' major',' minor')) for x in ann.get('data',[])):
            target='melo_choco_key_string'
        elif source=='timesig': target='melo_choco_timesig'
        elif source=='chord_harte': target='chord'
        if target:
            ann['namespace']=target
            aliases.append(dict(index=i,original=source,validation_namespace=target))
    with TemporaryDirectory(prefix='melo-jams-schema-') as temporary:
        namespace=Path(temporary)/'namespaces.json'
        namespace.write_text(json.dumps(NAMESPACES))
        jams.schema.add_namespace(str(namespace))
        try:
            document=jams.JAMS(**normalized)
            document.validate(strict=True)
        except Exception as exc:
            raise ValueError(f'JAMS validation failed: {exc}') from exc
    return payload,dict(validation='JAMS 0.3.5 with explicit ChoCo namespace aliases',
        version=importlib.metadata.version('jams'),namespace_aliases=aliases,
        source_unchanged=True)


def normalize_score_annotations(payload, score, *, chord_annotation, key_annotation):
    _require(payload.get('sandbox',{}).get('type')=='score',
        'audio annotations require an independently established audio-to-score alignment')
    annotations=payload['annotations']
    _require(type(chord_annotation) is int and type(key_annotation) is int and
        0 <= chord_annotation < len(annotations) and 0 <= key_annotation < len(annotations),
        'explicit chord and key annotation indices are required')
    chord=annotations[chord_annotation];tonal=annotations[key_annotation]
    _require(chord['namespace']=='chord_roman' and tonal['namespace']=='key_mode',
        'score profile requires Roman analysis and explicit key annotations')
    measures=list(score.parts[0].getElementsByClass('Measure'))
    meters=[]
    current=None
    for measure in measures:
        current=measure.timeSignature or current or measure.getContextByClass('TimeSignature')
        meters.append(current)
    def at(value):
        encoded=F(str(value)).limit_denominator(1000000)
        ordinal=int(encoded)
        beat=(encoded-ordinal)*10
        _require(1 <= ordinal <= len(measures), 'ChoCo measure ordinal lies outside the supplied score')
        m=measures[ordinal-1]
        ts=meters[ordinal-1]
        _require(ts is not None and ts.beatCount < 10, 'ChoCo scalar onset cannot unambiguously encode this meter')
        _require(1 <= beat < ts.beatCount+1, 'ChoCo beat lies outside the declared source meter')
        offset=F(ts.getOffsetFromBeat(beat)).limit_denominator(1000000)-F(m.paddingLeft)
        _require(0 <= offset < F(m.duration.quarterLength), 'ChoCo onset does not fit the supplied measure, including pickup padding')
        return F(m.getOffsetInHierarchy(score)).limit_denominator(1000000)+offset
    labels=[]
    for ann,index,kind in [(chord,chord_annotation,'Harmony'),(tonal,key_annotation,'Tonality')]:
        for ordinal,obs in enumerate(ann['data']):
            value=obs['value']
            _require(isinstance(value,str), 'ChoCo score profile expects complete legacy string labels')
            source_key=None
            if kind=='Harmony':
                _require(':' in value, 'Roman observation requires its embedded tonal context')
                source_key,value=value.split(':',1)
            else:
                value=value.replace(':',' ')
            labels.append(dict(type=kind,start=str(at(obs['time'])),duration=str(F(str(obs['duration']))),
                tag=value,source_key=source_key,annotation_index=index,observation_index=ordinal,
                source_observation=obs,annotation_metadata=ann.get('annotation_metadata',{})))
    return dict(labels=labels),dict(coordinate='ChoCo measure + music21 beat / 10; durations in quarter notes',
        chord_annotation=chord_annotation,key_annotation=key_annotation,
        unselected_annotations=[i for i in range(len(annotations)) if i not in (chord_annotation,key_annotation)],
        source_profile='choco-when-in-rome-score-v1',score_measures=len(measures))


def build_package(source, analysis, directory, *, work_id, melody_part, policy_version,
                  chord_annotation, key_annotation, allow_terminal_continuation=False,
                  additional_resources=()):
    source,analysis=Path(source),Path(analysis)
    payload,validation=load_source(analysis)
    parsed=converter.parse(source,forceSource=True)
    normalized,alignment=normalize_score_annotations(payload,parsed,
        chord_annotation=chord_annotation,key_annotation=key_annotation)
    tree,_,_=_parse_source(source)
    exact=index_musicxml(etree.tostring(tree))
    events,regions,timing=read_events(normalized,exact,profile=DEZ_PROFILE,
        allow_terminal_continuation=allow_terminal_continuation)
    for event in events:
        embedded=event['source_row']['source_key'].replace(':',' ')
        adopted=event['conventional_tonic'].replace('-','b')+' '+event['mode']
        _require(embedded==adopted, 'selected Roman and key annotations disagree; an explicit analytical adjudication is required')
    return build_event_package(source,analysis,directory,events,work_id=work_id,
        melody_part=melody_part,policy_version=policy_version,reader='ChoCo-JAMS-Roman',reader_version=validation['version'],
        state_events=regions,alignment=alignment | dict(validation=validation,exact_anchor_normalization=timing),
        additional_resources=additional_resources)


def write_evidence(source, directory):
    """Validate a finite original annotation file without claiming a matched score."""
    import hashlib
    source,directory=Path(source),Path(directory)
    _require(not directory.exists(), 'JAMS evidence destination must be new')
    payload,validation=load_source(source)
    kind=payload.get('sandbox',{}).get('type')
    _require(kind in ('audio','score'), 'JAMS evidence needs an explicit source coordinate type')
    receipt=dict(schema='melopresto.jams-evidence.v1',coverage='annotation-evidence',
        full_score_available=False,source=dict(name=source.name,sha256=hashlib.sha256(source.read_bytes()).hexdigest()),
        coordinate='seconds' if kind=='audio' else 'ChoCo measure/beat; profile-specific score mapping required',
        validation=validation,annotations=[dict(index=i,namespace=a['namespace'],observations=len(a['data']),
            metadata=a.get('annotation_metadata',{})) for i,a in enumerate(payload['annotations'])],
        missing=['independently matched score','explicit source-to-score alignment','selected complete analysis'],
        chosen_student_analysis=None)
    directory.mkdir(parents=True)
    (directory/source.name).write_bytes(source.read_bytes())
    (directory/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
    return receipt


def main():
    import argparse
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--evidence-source',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True)
    args=p.parse_args()
    print(json.dumps(write_evidence(args.evidence_source,args.output),indent=2))


if __name__=='__main__':
    main()
