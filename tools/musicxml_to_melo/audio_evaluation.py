# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Independent finite transcription checks using SciPy's one-to-one assignment."""
import math

import numpy as np
from scipy.optimize import linear_sum_assignment

from .ready_package import _require


def compare_notes(reference,predictions,*,onset_tolerance,release_tolerance):
    """Measure discrete pitch/onset and release separately; never repair data.

Events carry MIDI pitch, seconds and explicit percussion status. Source voice,
instrument and meter accuracy need separate evidence and are not inferred here.
"""
    _require(all(type(t) in (int,float) and math.isfinite(t) and t>=0 for t in (onset_tolerance,release_tolerance)),
             'finite nonnegative timing tolerances required')
    for event in [*reference,*predictions]:
        _require(type(event['pitch']) is int and 0<=event['pitch']<=127,'MIDI pitch must be an integer from zero to 127')
        _require(type(event['is_drum']) is bool,'explicit percussion status required')
        _require(all(type(event[k]) in (int,float) and math.isfinite(event[k]) for k in ('start','end'))
                 and 0<=event['start']<event['end'],'note intervals must be finite, nonnegative and positive in duration')
    # Lexicographic assignment: maximize pitch/onset matches, then valid
    # releases, then minimize onset error. Simultaneous same-pitch notes may
    # have different releases; input list order must not create false failures.
    size=max(len(reference),len(predictions))+1
    release_penalty=size*(onset_tolerance+1)
    penalty=size*(release_penalty+onset_tolerance+1)
    _require(math.isfinite(penalty),'timing tolerance exceeds finite comparison range')
    costs=np.full((len(reference),len(predictions)),penalty)
    for i,expected in enumerate(reference):
        for j,predicted in enumerate(predictions):
            delta=abs(expected['start']-predicted['start'])
            if (expected['pitch'],expected['is_drum'])==(predicted['pitch'],predicted['is_drum']) and delta<=onset_tolerance:
                release_error=abs(expected['end']-predicted['end'])
                costs[i,j]=delta+(release_penalty if release_error>release_tolerance else 0)
    pairs=[(int(i),int(j)) for i,j in zip(*linear_sum_assignment(costs)) if costs[i,j]<penalty]
    matches=[dict(reference=i,prediction=j,onset_error_seconds=abs(reference[i]['start']-predictions[j]['start']),
                  release_error_seconds=abs(reference[i]['end']-predictions[j]['end'])) for i,j in pairs]
    missing=[i for i in range(len(reference)) if i not in {p[0] for p in pairs}]
    extra=[i for i in range(len(predictions)) if i not in {p[1] for p in pairs}]
    complete_ends=sum(m['release_error_seconds']<=release_tolerance for m in matches)
    precision=len(pairs)/len(predictions) if predictions else float(not reference)
    recall=len(pairs)/len(reference) if reference else float(not predictions)
    return dict(reference_notes=len(reference),predicted_notes=len(predictions),pitch_onset_matches=len(pairs),
        pitch_onset_release_matches=complete_ends,precision=precision,recall=recall,
        f1=2*precision*recall/(precision+recall) if precision+recall else 0.,
        matches=matches,missing_reference_indices=missing,extra_prediction_indices=extra,
        complete_note_coverage=not missing and not extra and complete_ends==len(reference),
        tolerances=dict(onset_seconds=onset_tolerance,release_seconds=release_tolerance,pitch='exact MIDI semitone and percussion class'))
