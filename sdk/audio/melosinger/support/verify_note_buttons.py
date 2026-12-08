# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Measure what MeloSinger sings under MeloPresto Support.

Render the probes first with
`cargo run --release --offline -p melosinger-support --example note_button_probe -- /absolute/new-directory`,
then run `python verify_note_buttons.py /absolute/new-directory` with NumPy,
SciPy and Praat Parselmouth 0.4.7. Writes `pitch.csv` beside the probes and
exits non-zero on any failure.

A held note-button is measured three ways against the Kernel's pitch, from
0.35 s after its start: the mean frequency, by following the phase of the
fundamental from window to window across the note (after checking that the
note sounds and that its pitch, measured without regard to the pitch asked,
lies within 100 cents of it); the mean of Praat's 5 ms pitch frames;
and their median, as `verify_pitch.py` measures a held note. It passes when
both means lie within 1 cent of the Kernel's pitch. The median is reported
and not judged: the recordings keep the singer's own variation, and on the
upper keys the frames spread over about 18 cents (5th to 95th percentile)
and lean to one side, so their median lies up to 2.6 cents from their mean. The prepared key the note is read
from, sung at its own pitch on the same syllable and measured over the
stretch of the recording the note reads, shows the same (`bank_cents`, a
median; `beyond_bank_cents` is the note's median less it).

A held note across a key change, and a held Blue Note while the Blue Axis
moves, are judged on a 50 ms running median of the frames against the
Kernel's pitch at each frame, as `verify_pitch.py` judges a glide: within
1 cent of the bank's own before and after (the mean frequency), and during
the move no more than 3 cents beyond what the same note shows held still.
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
MOVING_LIMIT = 3.0
SMOOTHING_FRAMES = 11  # 50 ms of 5 ms frames
RATE = 48000
# The least level a sung note may have (as `tests/common/mod.rs`).
LEVEL_FLOOR = 0.006
AMPLITUDE_FLOOR = 0.003
BELOW_SHARE = 0.25
# The recorded length of each natural's consonant, seconds (README, Pronunciation joins).
CONSONANT = {'Do': 0.028, 'Re': 0.030, 'Mi': 0.036, 'Fa': 0.060, 'So': 0.065, 'La': 0.032, 'Ti': 0.028}
directory = pathlib.Path(sys.argv[1]).resolve()
rows = list(csv.DictReader((directory / 'manifest.tsv').open(), delimiter='\t'))


def load(path):
    rate, x = wavfile.read(path)
    assert rate == RATE
    return x.astype(float)


def track(x, low, high, step=0.005):
    pitch = parselmouth.Sound(x, RATE).to_pitch_ac(
        time_step=step, pitch_floor=max(15.0, low * 0.6), pitch_ceiling=min(high * 1.6, 4000.0), very_accurate=True)
    return pitch.xs(), pitch.selected_array['frequency']


def cents(a, b):
    return 1200 * math.log2(a / b)


def component(x, at, n, hz):
    """The amplitude and phase of `x` at `hz` over `n` samples from `at`, under a raised-cosine taper."""
    t = np.arange(at, at + n)
    taper = 0.5 - 0.5 * np.cos(2 * np.pi * (np.arange(n) + 0.5) / n)
    z = np.sum(taper * x[at:at + n] * np.exp(-2j * np.pi * hz * t / RATE))
    return 2 * abs(z) / taper.sum(), np.angle(z)


def coarse_pitch(x, near, start):
    """A coarse measure of pitch that does not depend on the pitch asked: the lowest peak of the
    spectrum between near / 2.5 and near * 2.5 that is at least a tenth of the strongest there,
    on a grid of 10 cents over 16 periods of `near` (at least 0.2 s). None when there is none."""
    at, n = int(start * RATE), max(int(16 * RATE / near), int(0.2 * RATE))
    span = math.ceil(1200 * math.log2(2.5) / 10)
    grid = [near * 2 ** (i * 10 / 1200) for i in range(-span, span + 1)]
    amplitude = [component(x, at, n, hz)[0] for hz in grid]
    for i in range(1, len(grid) - 1):
        if amplitude[i] >= amplitude[i - 1] and amplitude[i] > amplitude[i + 1] and amplitude[i] >= 0.1 * max(amplitude):
            return grid[i]
    return None


def mean_frequency(x, near, start, end):
    """The mean frequency of the fundamental between `start` and `end` seconds, starting from `near`.
    The phase of the fundamental is followed from window to window, each of 12 periods and two
    periods after the last, so that no whole turn can be missed however long the note."""
    n, hop = int(12 * RATE / near), max(int(2 * RATE / near), 1)
    first, last_at = int(start * RATE), int(end * RATE)

    def window(at):
        # The note must sound in every window, with nothing an octave or more below it (as `tests/common/mod.rs`).
        amplitude, phase = component(x, at, n, near)
        if amplitude < AMPLITUDE_FLOOR:
            raise ValueError(f'falls silent at {near:.3f} Hz {at / RATE:.3f} s after its start')
        if max(component(x, at, n, near / 2)[0], component(x, at, n, near / 3)[0]) > BELOW_SHARE * amplitude:
            raise ValueError(f'drops below {near:.3f} Hz {at / RATE:.3f} s after its start')
        return phase
    at, last, turned = first, window(first), 0.0
    while at + hop + n <= last_at:
        at += hop
        phase = window(at)
        step = phase - last
        turned += step - round(step / (2 * np.pi)) * 2 * np.pi
        last = phase
    return near + turned / (2 * np.pi * (at - first) / RATE)


def sung_cents(x, kernel_hz, start, end):
    """The mean frequency of `x` against `kernel_hz`, in cents, after checking that the note sounds
    and that its coarse pitch lies within 100 cents of `kernel_hz`; raises ValueError otherwise."""
    level = float(np.sqrt(np.mean(x[int(start * RATE):int(end * RATE)] ** 2)))
    if level < LEVEL_FLOOR:
        raise ValueError(f'silent: level {level:.5f}')
    coarse = coarse_pitch(x, kernel_hz, start)
    if coarse is None or abs(cents(coarse, kernel_hz)) > 100:
        raise ValueError(f'sung near {coarse} Hz, not {kernel_hz:.3f} Hz')
    return cents(mean_frequency(x, coarse, start, end), kernel_hz)


results, failures = [], 0
FIELDS = ['file', 'kind', 'state', 'note', 'kernel_hz', 'praat_median_cents', 'praat_mean_cents', 'mean_frequency_cents',
          'bank_cents', 'beyond_bank_cents', 'after_cents', 'worst_moving_cents', 'worst_still_cents', 'pass_', 'why']
for row in rows:
    result = dict.fromkeys(FIELDS, '')
    result.update(file=row['file'], kind=row['kind'], state=row['state'], note=row['note'], pass_=True)
    if row['kind'] == 'refused':
        result['why'] = row['kernel_hz']
        results.append(result)
        continue
    start, end = float(row['kernel_hz']), float(row['end_hz'] or row['kernel_hz'])
    x = load(directory / row['file'])
    times, f0 = track(x, min(start, end), max(start, end))
    result['kernel_hz'] = f'{start:.4f}'
    last = len(x) / RATE - 0.10
    if row['kind'] == 'held':
        keep = (times > 0.35) & (times < last) & (f0 > 0)
        median, mean = cents(float(np.median(f0[keep])), start), cents(float(np.mean(f0[keep])), start)
        whole = sung_cents(x, start, 0.35, last)
        # The stretch of the recording the note reads, in the key's own time:
        # inside the recorded range the whole syllable runs at the read's
        # rate; outside it the consonant keeps its length and the vowel runs.
        key_hz = 440 * 2 ** ((float(row['key']) - 69) / 12)
        r = start / key_hz
        pre = CONSONANT[row['note'][:2]]
        # The plain reading reaches 50 cents outside keys 60 and 79.
        inside = 261.6255 * 2 ** (-50 / 1200) <= start <= 783.9909 * 2 ** (50 / 1200)
        place = (lambda t: t * r) if inside else (lambda t: pre + (t - pre) * r)
        y = load(directory / row['key_file'])
        kt, kf = track(y, key_hz, key_hz, step=0.005 * r)
        kk = (kt > place(0.35)) & (kt < place(last)) & (kf > 0)
        bank = cents(float(np.median(kf[kk])), key_hz)
        result.update(praat_median_cents=f'{median:+.3f}', praat_mean_cents=f'{mean:+.3f}', mean_frequency_cents=f'{whole:+.3f}',
                      bank_cents=f'{bank:+.3f}', beyond_bank_cents=f'{median - bank:+.3f}')
        ok = abs(whole) <= HELD_LIMIT and abs(mean) <= HELD_LIMIT
    elif row['kind'] == 'key_change':
        # The change comes 1.2 s after the start.
        b = sung_cents(x, start, 0.35, 1.19)
        a = sung_cents(x, end, 1.35, last)
        just = (times > 1.21) & (times < 1.35) & (f0 > 0)
        j = float(np.max(np.abs(median_filter(1200 * np.log2(f0[just] / end), SMOOTHING_FRAMES))))
        result.update(mean_frequency_cents=f'{b:+.3f}', after_cents=f'{a:+.3f}', worst_moving_cents=f'{j:.3f}')
        ok = abs(b) <= HELD_LIMIT and abs(a) <= HELD_LIMIT and j <= MOVING_LIMIT
    else:
        asked = np.loadtxt(directory / (row['file'] + '.asked.tsv'), skiprows=1)
        keep = (times > 0.35) & (times < last) & (f0 > 0)
        t = times[keep]
        smooth = median_filter(1200 * np.log2(f0[keep] / np.interp(t, asked[:, 0], asked[:, 1])), SMOOTHING_FRAMES)
        moving = float(np.max(np.abs(smooth[(t > 0.55) & (t < 1.05)])))
        # The same note held still, by the same measure over the same time.
        st, sf = track(load(directory / row['key_file']), start, start)
        sk = (st > 0.35) & (st < last) & (sf > 0)
        still_smooth = median_filter(1200 * np.log2(sf[sk] / start), SMOOTHING_FRAMES)
        still = float(np.max(np.abs(still_smooth[(st[sk] > 0.55) & (st[sk] < 1.05)])))
        b = sung_cents(x, start, 0.30, 0.60)
        a = sung_cents(x, end, 1.15, last)
        result.update(mean_frequency_cents=f'{b:+.3f}', after_cents=f'{a:+.3f}', worst_moving_cents=f'{moving:.3f}', worst_still_cents=f'{still:.3f}')
        ok = abs(a) <= HELD_LIMIT and moving - still <= MOVING_LIMIT
    result['pass_'] = ok
    failures += not ok
    results.append(result)
    print('PASS' if ok else 'FAIL', *[f'{k}={result[k]}' for k in FIELDS[:4] + FIELDS[5:13] if result[k] != ''])
with (directory / 'pitch.csv').open('w', newline='') as f:
    writer = csv.DictWriter(f, fieldnames=FIELDS)
    writer.writeheader()
    writer.writerows(results)
for label in sorted({r['state'] for r in results if r['kind'] == 'held'}):
    held = [r for r in results if r['kind'] == 'held' and r['state'] == label]
    refused = [r['note'] for r in results if r['kind'] == 'refused' and r['state'] == label]
    print(f"{label}: {len(held)} sung, {len(refused)} refused {refused}")
    for column in ['mean_frequency_cents', 'praat_mean_cents', 'praat_median_cents', 'bank_cents', 'beyond_bank_cents']:
        worst = sorted(held, key=lambda r: -abs(float(r[column])))[:3]
        beyond = sum(abs(float(r[column])) > 1.0 for r in held)
        print(f"  {column}: worst " + ', '.join(f"{r['note']} {r[column]}" for r in worst) + f"; beyond 1 cent: {beyond} of {len(held)}")
print(f'{len(results) - failures} of {len(results)} rows within limits')
sys.exit(1 if failures else 0)
