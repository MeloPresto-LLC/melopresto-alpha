# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Pinned existing bass decoder and Beat This! inference; no decoder edits."""
import argparse
import hashlib
import importlib.util
import importlib.metadata
import json
import os
from pathlib import Path
import time

FROZEN_DECODER_SHA256='b92945547f3344dae21407e8d46acc90b62ad3d640be4fb6dceec0bd58f95622'

def sha(path):return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def run(audio,bass,decoder,checkpoint,output):
    from .bass_phrase import atomic_json,digest
    audio,bass,decoder,checkpoint,output=map(Path,(audio,bass,decoder,checkpoint,output))
    if sha(decoder)!=FROZEN_DECODER_SHA256:raise ValueError('Decoder differs from the owner-frozen version')
    for k in ('OMP_NUM_THREADS','OPENBLAS_NUM_THREADS','VECLIB_MAXIMUM_THREADS'):os.environ[k]='4'
    import torch
    import soundfile as sf
    from beat_this.inference import Audio2Beats
    torch.set_num_threads(4)
    identity=dict(audio=sha(audio),bass=sha(bass),decoder=sha(decoder),beat_checkpoint=sha(checkpoint),worker=sha(__file__),beat_decoder='Beat This! direct, CPU')
    identity['runtime']={name:importlib.metadata.version(name) for name in ('beat-this','torch','librosa','numpy','scipy','soundfile','soxr')}
    if output.exists():
        old=json.loads(output.read_text())
        if old['identity']!=identity:raise ValueError('Cached inference identity changed: use a new output')
        return old
    t=time.perf_counter();spec=importlib.util.spec_from_file_location('owner_frozen_bass_decoder',decoder);module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    notes=module.decode(module.features(bass));bass_seconds=time.perf_counter()-t
    y,sr=sf.read(audio,dtype='float32');y=y.mean(axis=1) if y.ndim==2 else y
    t=time.perf_counter();model=Audio2Beats(checkpoint_path=str(checkpoint),device='cpu',dbn=False);load=time.perf_counter()-t
    t=time.perf_counter();beats,downbeats=model(y,sr);beat_seconds=time.perf_counter()-t
    if any(sha(p)!=identity[k] for p,k in ((audio,'audio'),(bass,'bass'),(decoder,'decoder'),(checkpoint,'beat_checkpoint'))):raise ValueError('Source or model changed during inference')
    result=dict(identity=identity,cache_key=digest(identity),audio_path=str(audio.resolve()),bass_path=str(bass.resolve()),notes=notes,beats=beats.tolist(),downbeats=downbeats.tolist(),duration_seconds=len(y)/sr,runtime_seconds=dict(bass=bass_seconds,beat_model_load=load,beats=beat_seconds),status='unreviewed',beat_input='bass-only' if audio.resolve()==bass.resolve() else 'original-mix')
    atomic_json(output,result);return result

def main():
    p=argparse.ArgumentParser();p.add_argument('--audio',required=True);p.add_argument('--bass',required=True);p.add_argument('--decoder',required=True);p.add_argument('--checkpoint',required=True);p.add_argument('--output',required=True);a=p.parse_args();print(json.dumps(run(a.audio,a.bass,a.decoder,a.checkpoint,a.output)['runtime_seconds']))
if __name__=='__main__':main()
