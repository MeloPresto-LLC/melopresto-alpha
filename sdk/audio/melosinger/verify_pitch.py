# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Measure the sung pitch of the any-pitch probes with Praat.

Render the probes first with
`cargo run --release --offline --example pitch_probe -- /absolute/new-directory`,
then run `python verify_pitch.py /absolute/new-directory` with NumPy, SciPy and
Praat Parselmouth 0.4.7. Held notes must measure within 1 cent of the asked
pitch; glided notes must follow the asked pitch within 3 cents. The singer's
own cycle-to-cycle variation, kept from the recordings, moves single 5 ms
pitch frames by up to about 7 cents even on a prepared key that is never
retuned, so the glide is judged on a 50 ms running median of the frames; the
largest single-frame deviation is reported beside it. Writes
`pitch.csv` beside the probes and exits non-zero on any failure.
"""
import csv
import math
import pathlib
import sys

import numpy as np
import parselmouth
from scipy.io import wavfile
from scipy.ndimage import median_filter

HELD_LIMIT = 1.0
GLIDE_LIMIT = 3.0
SMOOTHING_FRAMES = 11  # 50 ms of 5 ms frames
directory = pathlib.Path(sys.argv[1]).resolve()
rows = list(csv.DictReader((directory / 'manifest.tsv').open(), delimiter='\t'))


def track(path):
    rate, x = wavfile.read(path)
    pitch = parselmouth.Sound(x.astype(float), rate).to_pitch_ac(
        time_step=0.005, pitch_floor=200.0, pitch_ceiling=1100.0, very_accurate=True)
    return pitch.xs(), pitch.selected_array['frequency']


def asked_glide(t):
    up = min(max((t - 0.3) / 0.4, 0.0), 1.0)
    down = min(max((t - 1.2) / 0.4, 0.0), 1.0)
    return 108.0 * (up - down)


results = []
failures = 0
for row in rows:
    times, f0 = track(directory / row['file'])
    asked = float(row['asked_hz'])
    if row['kind'] == 'held':
        keep = (times > 0.25) & (times < 1.10) & (f0 > 0)
        sung = float(np.median(f0[keep]))
        error = 1200 * math.log2(sung / asked)
        frames = float(np.max(np.abs(1200 * np.log2(f0[keep] / sung))))
        ok = abs(error) <= HELD_LIMIT
        results.append(dict(file=row['file'], kind='held', syllable=row['syllable'], key=row['key'],
                            offset_cents=row['offset_cents'], asked_hz=f'{asked:.4f}', sung_hz=f'{sung:.4f}',
                            error_cents=f'{error:+.4f}', worst_glide_cents='', worst_frame_cents=f'{frames:.2f}',
                            limit=HELD_LIMIT, pass_=ok))
    else:
        keep = (times > 0.25) & (times < 1.95) & (f0 > 0)
        want = np.array([asked * 2 ** (asked_glide(t) / 1200) for t in times[keep]])
        deviation = 1200 * np.log2(f0[keep] / want)
        worst = float(np.max(np.abs(median_filter(deviation, SMOOTHING_FRAMES))))
        frames = float(np.max(np.abs(deviation)))
        ok = worst <= GLIDE_LIMIT
        results.append(dict(file=row['file'], kind='glide', syllable=row['syllable'], key=row['key'],
                            offset_cents='0 to +108 to 0', asked_hz=f'{asked:.4f}', sung_hz='',
                            error_cents=f'{float(np.median(deviation)):+.3f}', worst_glide_cents=f'{worst:.3f}',
                            worst_frame_cents=f'{frames:.2f}', limit=GLIDE_LIMIT, pass_=ok))
    failures += not ok
    print(('PASS' if ok else 'FAIL'), row['file'], results[-1]['error_cents'], results[-1]['worst_glide_cents'])
# What the changed rate adds: each offset against the same syllable's
# unshifted prepared key, which carries the accepted preparation's own error.
prepared = {(r['syllable'], r['key']): float(r['error_cents']) for r in results
            if r['kind'] == 'held' and float(r['offset_cents']) == 0}
for r in results:
    base = prepared.get((r['syllable'], r['key'])) if r['kind'] == 'held' else None
    r['error_vs_prepared_key_cents'] = '' if base is None else f"{float(r['error_cents']) - base:+.3f}"
with (directory / 'pitch.csv').open('w', newline='') as f:
    writer = csv.DictWriter(f, fieldnames=list(results[0]))
    writer.writeheader()
    writer.writerows(results)
print(f'{len(results) - failures} of {len(results)} probes within limits')
sys.exit(1 if failures else 0)
