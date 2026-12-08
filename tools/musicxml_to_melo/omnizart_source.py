# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Retain unchanged Omnizart drum predictions in an isolated Python runtime."""
import argparse
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import time

from .audio_source import _hash
from .execution_identity import source_digest
from .ready_package import _require


def identity(python,project,model):
    version=subprocess.run([str(python),'-c','import sys; print(sys.version)'],capture_output=True,text=True,check=True).stdout.strip()
    _require(version.startswith('3.10.'),'Omnizart requires the selected Python 3.10 runtime')
    runtime=python.parent.parent
    packages={d.name.rsplit('.dist-info',1)[0] for d in (runtime/'lib/python3.10/site-packages').glob('*.dist-info')}
    _require({'tensorflow-2.15.1','tf_keras-2.15.1','numpy-1.26.4','madmom-0.16.1'}<=packages,'Omnizart requires the selected isolated model dependencies')
    commit=subprocess.run(['git','-C',str(project),'rev-parse','HEAD'],capture_output=True,text=True,check=True).stdout.strip()
    _require(commit=='bcd8cb44d4da66ce87df10b6abee5c35a8cc2886','Omnizart source revision differs from the selected trial')
    return dict(python=version,python_sha256=_hash(python),runtime_sha256=source_digest(runtime,['lib','pyvenv.cfg']),
        source_commit=commit,source_sha256=source_digest(project,['omnizart']),model_sha256=source_digest(model,['.']),
        packages=sorted(packages))


def _execute(command,env,timeout):
    # Omnizart creates nested beat-estimation processes. Bound the whole group.
    process=subprocess.Popen(command,env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,start_new_session=True)
    try:
        log,_=process.communicate(timeout=timeout)
        return process.returncode,log
    except subprocess.TimeoutExpired:
        os.killpg(process.pid,signal.SIGKILL)
        log,_=process.communicate()
        return -1,log+'\nOmnizart exceeded the finite ten-minute bound; the worker process group stopped.\n'


def transcribe_drums(source,directory,*,python,project,model):
    source,directory,project,model=[Path(p).resolve() for p in (source,directory,project,model)]
    python=Path(os.path.abspath(python))  # Keep the venv path, not the managed interpreter symlink target.
    _require(source.is_file(),'audio source is missing')
    _require(not directory.exists(),'transcription output directory must be new')
    execution=identity(python,project,model);source_hash=_hash(source)
    worker=Path(__file__).with_name('omnizart_worker.py');worker_hash=_hash(worker)
    directory.mkdir(parents=True)
    frozen=directory/('source'+source.suffix.lower());shutil.copyfile(source,frozen)
    request=directory/'request.json'
    request.write_text(json.dumps(dict(source=str(frozen),output=str(directory),model=str(model)),indent=2)+'\n')
    started=time.monotonic()
    code,log=_execute([str(python),str(worker),str(request)],env=dict(os.environ,PYTHONPATH=str(project),PYTHONNOUSERSITE='1'),timeout=600)
    (directory/'model.log').write_text(log)
    names=('prediction.mid','features.npz','predictions.npz','note-events.json','worker-receipt.json')
    complete=code==0 and all((directory/name).is_file() for name in names)
    stable=(_hash(source)==source_hash and _hash(frozen)==source_hash and _hash(worker)==worker_hash
            and identity(python,project,model)==execution)
    receipt=dict(schema='melopresto.omnizart-transcription.v1',source=str(source),source_sha256=source_hash,
        execution=execution,worker_sha256=worker_hash,elapsed_seconds=time.monotonic()-started,returncode=code,
        dependencies_unchanged=stable,status='unverified-transcription' if complete else 'transcription-failed',
        ready_for_analysis=False,midi_instruments=[35,38,42],model_classes=13,
        absent_capabilities=['pitched notes','full drum instrument identities','source note lengths','source velocities','meter','harmony'],
        duration_policy='Original inference assigns 50 milliseconds to every event',velocity_policy='Original inference assigns velocity 100',
        artifacts=[dict(path=name,sha256=_hash(directory/name)) for name in names if (directory/name).is_file()])
    (directory/'transcription-receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
    _require(stable,'audio or Omnizart dependencies changed; retained outputs remain unverified')
    return receipt


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('source','output','python','project','model'):parser.add_argument('--'+name,type=Path,required=True)
    args=parser.parse_args()
    print(json.dumps(transcribe_drums(args.source,args.output,python=args.python,project=args.project,model=args.model),indent=2))


if __name__=='__main__':main()
