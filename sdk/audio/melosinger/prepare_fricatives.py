# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Extract unpitched human frication without time compression or vowel leakage."""
import argparse
import hashlib
import json
from pathlib import Path
import warnings

import numpy as np
from scipy.io import wavfile
from scipy.signal import resample_poly

HERE = Path(__file__).resolve().parent


def prepare(output):
    output.mkdir(parents=True, exist_ok=False)
    # Include the six-millisecond overlap. These source windows contain only
    # frication, before the donor's /a/ or /o/ starts. No voiced pitch shifting.
    specs = [('f', 'note065-fa.wav', .100, .066, .075),
             ('s', 'note067-so.wav', .120, .071, .100)]
    units = []
    provenance = []
    for consonant, filename, start, duration, rms in specs:
        source = HERE / 'assets/sources' / filename
        with warnings.catch_warnings():
            warnings.simplefilter('ignore')
            rate, raw = wavfile.read(source)
        assert rate == 44100 and raw.dtype == np.int16
        audio = resample_poly(raw.astype(float).mean(axis=1) / 32768, 160, 147)
        x = audio[round(start * 48000):round((start + duration) * 48000)].copy()
        x *= rms / np.sqrt(np.mean(x * x))
        units.append(x.astype('<f4'))
        provenance.append(dict(consonant=consonant, source=filename,
            source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),
            start_seconds=start, duration_seconds=duration, target_rms=rms,
            samples=len(x)))
    data = np.concatenate(units).tobytes()
    (output / 'fricatives.f32').write_bytes(data)
    (output / 'fricatives.json').write_text(json.dumps(dict(
        sample_rate=48000, units=provenance,
        sha256=hashlib.sha256(data).hexdigest(),
        method='Natural unvoiced segments, one RMS scalar; no pitch or duration processing'), indent=2) + '\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True, type=Path)
    prepare(parser.parse_args().output)
