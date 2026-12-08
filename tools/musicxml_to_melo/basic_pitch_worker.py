# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Isolated unchanged Basic Pitch inference; preserve arrays, bends and timing."""
import importlib.metadata
import json
import os
from pathlib import Path
import platform
import resource
import sys
import time


def main():
    started=time.monotonic()
    request=json.loads(Path(sys.argv[1]).read_text());output=Path(request['output'])
    import numpy as np
    from basic_pitch.inference import Model,predict
    model=Model(Path(request['model']))
    assert model.model_type==Model.MODEL_TYPES.ONNX,'selected model must use ONNX'
    arrays,midi,events=predict(Path(request['source']),model,**request['parameters'])
    assert all(np.isfinite(array).all() for array in arrays.values()),'model produced nonfinite arrays'
    np.savez_compressed(output/'model-output.npz',**arrays)
    midi.write(str(output/'prediction.mid'))
    notes=[dict(start_seconds=float(start),end_seconds=float(end),midi_pitch=int(pitch),amplitude=float(amplitude),
        pitch_bends=None if bends is None else [int(b) for b in bends]) for start,end,pitch,amplitude,bends in events]
    (output/'note-events.json').write_text(json.dumps(notes,indent=2,allow_nan=False)+'\n')
    receipt=dict(note_events=len(notes),model_arrays={k:list(v.shape) for k,v in arrays.items()},
        elapsed_seconds=time.monotonic()-started,peak_rss_bytes=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss*(1 if sys.platform=='darwin' else 1024),
        machine=platform.machine(),system=platform.system(),cpu_count=os.cpu_count(),python=platform.python_version(),
        providers=model.model.get_providers(),packages={name:importlib.metadata.version(name)
            for name in ('basic-pitch','onnxruntime','numpy','scipy','librosa','numba','pretty-midi','resampy','mir_eval')},
        tempo='MIDI encoding clock only; no tempo or meter inference',instrument='Basic Pitch does not infer source instrument labels')
    (output/'worker-receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')


if __name__=='__main__':main()
