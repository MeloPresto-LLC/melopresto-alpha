# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Unchanged upstream components; import initialization in every spawned process."""
import json
from pathlib import Path
import platform
import resource
import sys
import time

# Upstream supplies the collections/NumPy aliases needed by madmom. Child
# processes must initialize Omnizart before unpickling a madmom processor.
import omnizart


def main():
    import numpy as np
    from omnizart.drum.app import DrumTranscription
    from omnizart.feature.wrapper_func import extract_patch_cqt
    from omnizart.drum.prediction import predict
    from omnizart.drum.inference import inference
    from omnizart.constants.feature import NOTE_PRIORITY_ARRAY
    request=json.loads(Path(sys.argv[1]).read_text());output=Path(request['output']);start=time.monotonic()
    features,beats=extract_patch_cqt(request['source'])
    assert np.isfinite(features).all() and np.isfinite(beats).all()
    np.savez_compressed(output/'features.npz',patch_cqt=features,mini_beats=beats)
    engine=DrumTranscription()
    model,settings=engine._load_model(request['model'],custom_objects=engine.custom_objects)
    predictions=predict(features,model,settings.feature.mini_beat_per_segment)
    assert np.isfinite(predictions).all()
    np.savez_compressed(output/'predictions.npz',drum_classes=predictions,mini_beats=beats)
    thresholds=dict(bass_drum_th=settings.inference.bass_drum_th,snare_th=settings.inference.snare_th,hihat_th=settings.inference.hihat_th)
    midi=inference(predictions,beats,**thresholds);midi.write(str(output/'prediction.mid'))
    events=[dict(pitch=n.pitch,start=n.start,end=n.end,is_drum=i.is_drum,velocity=n.velocity) for i in midi.instruments for n in i.notes]
    (output/'note-events.json').write_text(json.dumps(events,indent=2,allow_nan=False)+'\n')
    receipt=dict(source_version=omnizart.__version__,feature_shape=list(features.shape),prediction_shape=list(predictions.shape),
        note_events=len(events),thresholds=thresholds,model_priority_weights=list(map(float,NOTE_PRIORITY_ARRAY)),
        class_mapping_authority='omnizart/drum/labels.py:extract_label_13_inst; source digest retained by parent adapter',
        midi_mapping_authority='omnizart/drum/inference.py:inference; source digest retained by parent adapter',
        elapsed_seconds=time.monotonic()-start,peak_rss_bytes=resource.getrusage(resource.RUSAGE_SELF).ru_maxrss*(1 if sys.platform=='darwin' else 1024),
        python=platform.python_version(),machine=platform.machine(),system=platform.system())
    (output/'worker-receipt.json').write_text(json.dumps(receipt,indent=2,allow_nan=False)+'\n')


if __name__=='__main__':main()
