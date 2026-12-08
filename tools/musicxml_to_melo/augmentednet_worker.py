# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Finite inference glue around unchanged AugmentedNet representations/model."""
import argparse
import json
import hashlib
from pathlib import Path
import time

import numpy as np
import pandas
import music21
import tensorflow
import tf_keras
import mlflow
import google.protobuf
from tensorflow import keras, nn
from AugmentedNet import __version__
from AugmentedNet.score_parser import parseScore
from AugmentedNet.input_representations import available_representations as inputs
from AugmentedNet.output_representations import available_representations as outputs
from AugmentedNet.utils import padToSequenceLength
from AugmentedNet.inference import resolveRomanNumeralCosine


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source',required=True,type=Path)
    parser.add_argument('--model',required=True,type=Path)
    parser.add_argument('--output',required=True,type=Path)
    args=parser.parse_args()
    if args.output.exists():raise ValueError('inference output must be new')
    started=time.monotonic()
    score=parseScore(str(args.source))
    model=keras.models.load_model(str(args.model),compile=False)
    names=[layer.name.rsplit('_',1)[1] for layer in model.inputs]
    arrays=[padToSequenceLength(inputs[name](score).array,model.inputs[0].shape[1],value=-1) for name in names]
    predicted=model.predict(arrays,verbose=0)
    raw_arrays={}
    columns={}
    confidence={}
    for layer,values in zip(model.outputs,predicted,strict=True):
        name=layer.name.split('/')[0]
        values=values.reshape(-1,values.shape[-1])[:len(score)]
        # The upstream Dense outputs are logits (unnormalized class scores).
        # Preserve logits and derive probabilities with the unchanged TensorFlow operation.
        probabilities=nn.softmax(values,axis=-1).numpy()
        raw_arrays["logits:"+name]=values
        raw_arrays["probabilities:"+name]=probabilities
        columns[name]=outputs[name].decode(np.argmax(values,axis=1).reshape(-1,1))
        confidence[name]=np.max(probabilities,axis=1).tolist()
    frames=[]
    for i,offset in enumerate(score.index):
        row={name:values[i] for name,values in columns.items()}
        row.update(offset_quarters=str(offset),source_measure=int(score.iloc[i].s_measure),
            confidence={name:values[i] for name,values in confidence.items()})
        frames.append(row)
    selected=[]
    for ordinal,row in enumerate(frames):
        if ordinal and row['HarmonicRhythm7']!=0 and row['LocalKey38']==frames[ordinal-1]['LocalKey38'] and row['TonicizedKey38']==frames[ordinal-1]['TonicizedKey38']:continue
        figure,label=resolveRomanNumeralCosine(row['Bass35'],row['Tenor35'],row['Alto35'],row['Soprano35'],
            row['PitchClassSet121'],row['LocalKey38'],row['RomanNumeral31'],row['TonicizedKey38'])
        selected.append(dict(frame=ordinal,offset_quarters=row['offset_quarters'],governing_key=row['LocalKey38'],
            tonicized_key=row['TonicizedKey38'],roman_figure=figure,chord_label=label,
            confidence=row['confidence']))
    def encode(value):
        if isinstance(value,np.generic):return value.item()
        raise TypeError(type(value).__name__)
    probabilities=args.output.with_suffix('.npz')
    if probabilities.exists():raise ValueError('probability output must be new')
    np.savez_compressed(probabilities,**raw_arrays)
    args.output.write_text(json.dumps(dict(source_sha256=hashlib.sha256(args.source.read_bytes()).hexdigest(),
        model_sha256=hashlib.sha256(args.model.read_bytes()).hexdigest(),
        probabilities_sha256=hashlib.sha256(probabilities.read_bytes()).hexdigest(),
        runtime_versions={'tensorflow':tensorflow.__version__,'tf-keras':tf_keras.__version__,
            'numpy':np.__version__,'pandas':pandas.__version__,'music21':music21.__version__,
            'mlflow-skinny':mlflow.__version__,'protobuf':google.protobuf.__version__},
        schema='melopresto.augmentednet-inference.v1',
        upstream_version=__version__,runtime_seconds=time.monotonic()-started,input_representations=names,
        frame_count=len(frames),frames=frames,selected=selected,
        policies=dict(segmentation='First source frame, model HarmonicRhythm7 == 0 and every governing/tonicized key change',
            decoding='Unchanged upstream resolveRomanNumeralCosine',
            padding='Unchanged upstream sequence padding; remove model padding from retained frames')),indent=2,default=encode)+'\n')


if __name__=='__main__':main()
