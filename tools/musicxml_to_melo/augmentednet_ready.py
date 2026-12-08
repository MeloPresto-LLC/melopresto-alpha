# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Pinned contextual model predictions enter the existing complete boundary."""
from fractions import Fraction as F
import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from lxml import etree
from music21 import key, roman, harmony as conventional_harmony

from .analysis import _stock_pitch
from .analysis_ready import build_event_package
from .execution_identity import source_digest
from .mt_adjudication import TransitionDecision
from .preanalyzed_satb import _parse_source, roman_function_claim
from .ready_package import _require
from .ready_time import index_musicxml
from .symbolic_ready import _region, _identity


EXPECTED_RUNTIME={'tensorflow':'2.20.0','tf-keras':'2.20.1','pandas':'2.2.3',
    'numpy':'2.2.6','music21':'9.9.1','mlflow-skinny':'3.16.1','protobuf':'6.33.6'}


def runtime_identity(repository,model,runtime=None):
    repository,model=Path(repository).resolve(),Path(model).resolve()
    path=Path(runtime or os.environ.get('MELO_AUGMENTEDNET_RUNTIME',
        str(Path(sys.prefix)/'melo-tool-runtimes/augmentednet-tf-2.20'))).resolve()
    distributions=sorted((d.metadata['Name'].lower().replace('_','-'),d.version)
        for d in importlib.metadata.distributions(path=[str(path)]))
    _require(all((name,version) in distributions for name,version in EXPECTED_RUNTIME.items()),
        'AugmentedNet requires the isolated pinned inference runtime')
    return dict(repository=str(repository),runtime=str(path),versions=EXPECTED_RUNTIME,
        installed_distribution_metadata=distributions,
        runtime_sha256=source_digest(path,['tensorflow','tf_keras','numpy','pandas','music21','mlflow','google/protobuf']),
        source_sha256=source_digest(repository,['AugmentedNet']),
        model_path=str(model),model_sha256=hashlib.sha256(model.read_bytes()).hexdigest())


def infer(source,output,*,repository,model,runtime=None):
    source,output=Path(source).resolve(),Path(output).resolve()
    _require(not output.exists(),'inference output directory must be new')
    identity=runtime_identity(repository,model,runtime)
    output.parent.mkdir(parents=True,exist_ok=True)
    with TemporaryDirectory(prefix='.augmentednet-',dir=output.parent) as temporary:
        temporary=Path(temporary)
        pending=temporary/'inference.json'
        worker=Path(__file__).with_name('augmentednet_worker.py')
        env=dict(os.environ,PYTHONPATH=os.pathsep.join((identity['runtime'],identity['repository'])),
            PYTHONNOUSERSITE='1',TF_USE_LEGACY_KERAS='1',TF_CPP_MIN_LOG_LEVEL='2',MLFLOW_DISABLE_AGENT_HINT='1')
        process=subprocess.run([sys.executable,str(worker),'--source',str(source),
            '--model',identity['model_path'],'--output',str(pending)],env=env,capture_output=True,text=True,timeout=600)
        _require(process.returncode==0,'AugmentedNet inference failed: '+process.stderr[-6000:])
        result=json.loads(pending.read_text())
        _require(result['runtime_versions']==EXPECTED_RUNTIME,'imported runtime differs from pinned inference libraries')
        _require(result['source_sha256']==hashlib.sha256(source.read_bytes()).hexdigest(),'source changed during inference')
        _require(runtime_identity(repository,model,runtime)==identity,'model runtime changed during inference')
        result['execution']=identity
        pending.write_text(json.dumps(result,indent=2)+'\n')
        (temporary/'inference.log').write_text(process.stdout+process.stderr)
        output.mkdir()
        for member in temporary.iterdir():os.replace(member,output/member.name)
    return result


def read_events(prediction,score,*,work_id):
    _require(prediction.get('schema')=='melopresto.augmentednet-inference.v1','incorrect contextual prediction schema')
    rows=prediction['selected']
    times=[F(row['offset_quarters']) for row in rows]
    _require(times and times[0]==0,'model analysis must cover the opening')
    _require(all(a<b for a,b in zip(times,times[1:])) and all(0<=t<score.duration*4 for t in times),
        'model event lies outside the source or repeats an earlier time')
    candidates=[]
    decisions=[]
    events=[]
    governing=None
    for i,(at,row) in enumerate(zip(times,rows,strict=True)):
        stop=times[i+1] if i+1<len(times) else score.duration*4
        local=_region(key.Key(row['governing_key']),at/4)
        harmony=roman.RomanNumeral(row['roman_figure'],key.Key(row['governing_key']),
            sixthMinor=roman.Minor67Default.CAUTIONARY,seventhMinor=roman.Minor67Default.CAUTIONARY)
        # Upstream emits cautionary flat-VII in minor and can replace the raw
        # tonicized-key prediction while resolving the final chord vocabulary.
        # Verify the decoded Roman claim against the separately emitted symbol.
        symbol=conventional_harmony.ChordSymbol(row['chord_label'].replace('hdim7','m7b5'))
        _require((harmony.root().name,harmony.bass().name)==(symbol.root().name,symbol.bass().name),
            'resolved model Roman/root/bass claims disagree under the producer profile')
        resolved_key=harmony.secondaryRomanNumeralKey or key.Key(row['governing_key'])
        tonicized=_region(resolved_key,at/4)
        evidence=row | dict(roman_profile='music21 Minor67Default.CAUTIONARY',
            resolved_tonicized_key=resolved_key.tonicPitchNameWithCase,
            original_tonicized_key_prediction=row['tonicized_key'])
        changed=governing is not None and _identity(governing)!=_identity(local)
        candidate=local if governing is None or changed else tonicized
        if not candidates:candidates.append(local)
        elif changed or _identity(candidates[-1])!=_identity(candidate):
            candidates.append(candidate)
            confidence=row.get('confidence',{}).get('LocalKey38' if changed else 'TonicizedKey38')
            decisions.append(TransitionDecision(f'{work_id}:transition:{len(candidates)-1:03d}',
                'modulation' if changed else 'tonicization',confidence=confidence,
                reason_codes=('Adopt the model governing-key change' if changed else
                    'Retain the model tonicized-key candidate without changing the governing key',)))
        governing=local
        boundaries=sorted({at,stop,*(n.at*4 for n in score.notes if at<n.at*4<stop),
            *((n.at+n.duration)*4 for n in score.notes if at<(n.at+n.duration)*4<stop)})
        # Split only where a wholly silent interval starts or ends. Keep the
        # model's harmonic segmentation across ordinary non-chord note motion.
        spans=[]
        for left,right in zip(boundaries,boundaries[1:]):
            sounding=any(n.kind=='pitch' and n.duration>0 and n.at*4<right and (n.at+n.duration)*4>left for n in score.notes)
            if spans and spans[-1][2]==sounding:spans[-1]=(spans[-1][0],right,sounding)
            else:spans.append((left,right,sounding))
        for left,right,sounding in spans:
            event=dict(local,offset=left,duration=right-left,analysis_measure_start=left,
                figure=row['roman_figure'],source_row=evidence,kind='chord',
                root=_stock_pitch(harmony.root(),octave=4),declared_bass=_stock_pitch(harmony.bass(),octave=4),
                declared_pitches=tuple(_stock_pitch(p,octave=4) for p in harmony.pitches),
                function_claim=roman_function_claim(harmony),
                decision_reason='Adopt pinned AugmentedNet decoded harmony and retain complete prediction evidence')
            if not sounding:
                event.update(kind='no-chord',figure='silent source interval',root=None,declared_bass=None,
                    declared_pitches=(),selected_function=None)
            events.append(event)
    return events,candidates,decisions,dict(clock='Exact model frame quarter-note offsets; no transposition or time rescaling',
        operational_key_policy='Adopt model governing keys; retain predicted tonicizations as non-governing stack candidates',
        predictions=len(rows),harmonic_intervals=len(events),
        training_overlap='Training overlap has not been excluded; finite Bach agreement is integration evidence, not an unseen-data benchmark')


def build_package(source,prediction_path,directory,*,work_id,melody_part,policy_version,additional_resources=()):
    source,prediction_path=Path(source),Path(prediction_path)
    prediction=json.loads(prediction_path.read_text())
    _require(prediction['source_sha256']==hashlib.sha256(source.read_bytes()).hexdigest(),'prediction belongs to a different source score')
    probabilities=prediction_path.with_suffix('.npz')
    _require(probabilities.is_file() and prediction['probabilities_sha256']==hashlib.sha256(probabilities.read_bytes()).hexdigest(),
        'model probability evidence is absent or changed')
    _require(prediction.get('execution') and prediction['execution']['model_sha256']==prediction['model_sha256'],
        'model identity differs from recorded inference execution')
    tree,_,_=_parse_source(source)
    events,regions,decisions,proof=read_events(prediction,index_musicxml(etree.tostring(tree)),work_id=work_id)
    return build_event_package(source,prediction_path,directory,events,work_id=work_id,
        melody_part=melody_part,policy_version=policy_version,reader='AugmentedNet',reader_version=prediction['upstream_version'],
        state_events=regions,adjudication_decisions=decisions,adjudication_mode='adjudicated',retain_repeated_candidates=True,
        source_preparation=prediction['execution'],alignment=proof,
        additional_resources=[dict(id='model-probabilities',role='source-evidence',path=probabilities),
            dict(id='original-standard-score',role='source-evidence',path=source)]+list(additional_resources))
