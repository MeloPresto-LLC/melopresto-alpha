# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Run pinned audio transcription as retained evidence, before notation analysis."""
import argparse
import hashlib
import importlib.metadata
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

from .execution_identity import source_digest
from .ready_package import _require

DEFAULT_PARAMETERS=dict(onset_threshold=.5,frame_threshold=.3,minimum_note_length=127.70,
    minimum_frequency=None,maximum_frequency=None,multiple_pitch_bends=False,melodia_trick=True,midi_tempo=120)


def _hash(path):return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def runtime_identity(runtime):
    runtime=Path(runtime).resolve()
    versions={d.metadata['Name'].lower().replace('_','-'):d.version
              for d in importlib.metadata.distributions(path=[str(runtime)])}
    pinned={'basic-pitch':'0.4.0','onnxruntime':'1.23.2','librosa':'0.11.0',
            'mir-eval':'0.8.2','pretty-midi':'0.2.11','resampy':'0.4.2'}
    _require(all(versions.get(k)==v for k,v in pinned.items()),'Basic Pitch requires the pinned isolated ONNX runtime')
    model=runtime/'basic_pitch/saved_models/icassp_2022/nmp.onnx'
    return dict(path=str(runtime),versions=versions,runtime_sha256=source_digest(runtime,['.']),
                model_path=str(model),model_sha256=_hash(model),backend='ONNX CPU')


def transcribe_basic_pitch(source,directory,*,runtime,parameters=None):
    source,directory,runtime=map(lambda p:Path(p).resolve(),(source,directory,runtime))
    _require(source.is_file(),'audio source is missing')
    _require(not directory.exists(),'transcription output directory must be new')
    parameters=DEFAULT_PARAMETERS | (parameters or {})
    _require(set(parameters)==set(DEFAULT_PARAMETERS),'unknown Basic Pitch parameter')
    _require(all(type(parameters[k]) in (int,float) and 0<=parameters[k]<=1 for k in ('onset_threshold','frame_threshold')),
             'model thresholds must lie between zero and one')
    _require(type(parameters['minimum_note_length']) in (int,float) and math.isfinite(parameters['minimum_note_length']) and parameters['minimum_note_length']>0,
             'minimum note length must be finite and positive')
    _require(type(parameters['midi_tempo']) in (int,float) and math.isfinite(parameters['midi_tempo']) and parameters['midi_tempo']>0,'MIDI encoding tempo must be finite and positive')
    _require(all(type(parameters[k]) is bool for k in ('multiple_pitch_bends','melodia_trick')),'model switches must be Boolean')
    for key in ('minimum_frequency','maximum_frequency'):
        _require(parameters[key] is None or (type(parameters[key]) in (int,float) and math.isfinite(parameters[key]) and parameters[key]>0),'frequency bounds must be finite and positive or absent')
    if parameters['minimum_frequency'] is not None and parameters['maximum_frequency'] is not None:
        _require(parameters['minimum_frequency']<parameters['maximum_frequency'],'frequency bounds are reversed')
    identity=runtime_identity(runtime);original_hash=_hash(source)
    worker=Path(__file__).with_name('basic_pitch_worker.py')
    worker_hash=_hash(worker)
    directory.mkdir(parents=True)
    frozen=directory/('source'+source.suffix.lower());shutil.copyfile(source,frozen)
    request=dict(source=str(frozen),output=str(directory),parameters=parameters,
                 model=str(runtime/'basic_pitch/saved_models/icassp_2022/nmp.onnx'))
    request_path=directory/'request.json';request_path.write_text(json.dumps(request,indent=2,allow_nan=False)+'\n')
    started=time.monotonic()
    try:
        process=subprocess.run([sys.executable,str(worker),str(request_path)],
            env=dict(os.environ,PYTHONPATH=str(runtime),PYTHONNOUSERSITE='1'),
            stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,timeout=600)
        code,log=process.returncode,process.stdout
    except subprocess.TimeoutExpired as error:
        code=-1;log=(error.stdout or b'')
        if isinstance(log,bytes):log=log.decode(errors='replace')
        log+='\nTranscription exceeded the finite ten-minute bound.\n'
    (directory/'model.log').write_text(log)
    names=('prediction.mid','model-output.npz','note-events.json','worker-receipt.json')
    complete=code==0 and all((directory/name).is_file() for name in names)
    stable=(_hash(source)==original_hash and _hash(frozen)==original_hash
            and runtime_identity(runtime)==identity and _hash(worker)==worker_hash)
    receipt=dict(schema='melopresto.audio-transcription.v1',source=str(source),source_sha256=original_hash,
        execution=identity,worker_sha256=worker_hash,parameters=parameters,midi_tempo_is_estimate=False,
        elapsed_seconds=time.monotonic()-started,returncode=code,dependencies_unchanged=stable,
        status='unverified-transcription' if complete else 'transcription-failed',ready_for_analysis=False,
        predicted_capabilities=['pitched notes','pitch bends'],
        absent_capabilities=['verified instrument identity','voice assignment','percussion classes','meter','harmonic analysis'],
        artifacts=[dict(path=name,sha256=_hash(directory/name)) for name in names if (directory/name).is_file()],
        next_step='Independently verify the selected coverage, reconstruct notation and provide complete Layer 2 analysis')
    (directory/'transcription-receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
    _require(stable,'audio or transcription dependencies changed; retained outputs remain unverified')
    return receipt


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--runtime',type=Path,required=True)
    parser.add_argument('--parameters',type=Path,help='Frozen optional JSON parameter overrides')
    args=parser.parse_args()
    result=transcribe_basic_pitch(args.source,args.output,runtime=args.runtime,
        parameters=None if args.parameters is None else json.loads(args.parameters.read_text()))
    print(json.dumps(result,indent=2))


if __name__=='__main__':main()
