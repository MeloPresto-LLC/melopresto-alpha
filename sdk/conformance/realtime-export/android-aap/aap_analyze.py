# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Analysis of what the AAP (Audio Plugins For Android) measuring host recorded.

Pitch is read from the recording by an estimator that knows nothing of what
was sent (the method of ../probe/measure_f0.py and run_e2e.py: the strongest
spectral peaks near the key's standard frequency, Hann window, zero padding,
parabolic interpolation). Timing is read from the host's block stamps and the
first sounding sample.
"""
import numpy as np

NFFT = 1 << 20
SILENCE = 1e-4  # absolute sample value, 80 decibels below full scale


def key_hz(key):
    return 440.0 * 2 ** ((key - 69) / 12)


def peaks_near(x, f_ref, sample_rate, span_cents=260, n=1, floor=0.25):
    """The n strongest spectral peaks within span_cents of f_ref, in cents from
    f_ref, ascending. A second peak counts only if it reaches `floor` of the
    strongest and stands more than 8 cents from it. Silence gives []."""
    x = np.asarray(x, dtype=np.float64)
    if len(x) < 1024 or np.max(np.abs(x)) < 1e-6:
        return []
    spectrum = np.abs(np.fft.rfft(x * np.hanning(len(x)), NFFT))
    freqs = np.fft.rfftfreq(NFFT, 1 / sample_rate)
    index = np.where((freqs >= f_ref * 2 ** (-span_cents / 1200)) & (freqs <= f_ref * 2 ** (span_cents / 1200)))[0]
    segment = spectrum[index]
    found = []
    for i in range(1, len(segment) - 1):
        if segment[i] > segment[i - 1] and segment[i] >= segment[i + 1]:
            a, b, c = (np.log(segment[j] + 1e-30) for j in (i - 1, i, i + 1))
            found.append((float(segment[i]), float(freqs[index[i]] + 0.5 * (a - c) / (a - 2 * b + c) * (freqs[1] - freqs[0]))))
    found.sort(reverse=True)
    top = found[:1]
    for amplitude, hz in found[1:]:
        if len(top) < n and amplitude > floor * top[0][0] and all(abs(1200 * np.log2(hz / g)) > 8 for _, g in top):
            top.append((amplitude, hz))
    return sorted(round(1200 * float(np.log2(hz / f_ref)), 3) for _, hz in top)


def first_sounding_sample(x, start=0, threshold=SILENCE):
    """Index of the first sample at or after `start` whose magnitude exceeds the threshold, or None."""
    above = np.flatnonzero(np.abs(np.asarray(x)[start:]) > threshold)
    return int(start + above[0]) if len(above) else None


def rms(x):
    x = np.asarray(x, dtype=np.float64)
    return float(np.sqrt(np.mean(x * x))) if len(x) else 0.0


def release_db(x, sustain, tail):
    """Level of the `tail` span against the `sustain` span, in decibels (both are (start, end) samples)."""
    held, after = rms(x[sustain[0]:sustain[1]]), rms(x[tail[0]:tail[1]])
    if held <= 0.0:
        return 0.0
    return max(-200.0, 20 * float(np.log10(max(after, 1e-30) / held)))


def submit_to_sound_ms(submit_ns, event_block, onset_frames, block_frames, block_end_ns):
    """Milliseconds from the host submitting an event to the host holding the
    block that contains the first sounding sample. The event entered
    `event_block`; the sound starts `onset_frames` after that block's first frame."""
    block = event_block + onset_frames // block_frames
    return (int(block_end_ns[block]) - int(submit_ns)) / 1e6


def timing_stats(values, seed=1):
    """Median, 95th and 99th percentiles, worst case, and 95 percent bootstrap intervals."""
    values = np.asarray(values, dtype=np.float64)
    if len(values) == 0:
        return {"count": 0}
    generator = np.random.default_rng(seed)
    resamples = generator.choice(values, size=(1000, len(values)), replace=True)

    def interval(q):
        low, high = np.percentile(np.percentile(resamples, q, axis=1), [2.5, 97.5])
        return [round(float(low), 4), round(float(high), 4)]

    return {"count": int(len(values)), "median": float(np.median(values)), "p95": float(np.percentile(values, 95)),
            "p99": float(np.percentile(values, 99)), "worst": float(np.max(values)),
            "median_ci95": interval(50), "p95_ci95": interval(95)}


def tone_level(x, hz, sample_rate):
    """Amplitude of the component at `hz` in x (Hann-weighted single-frequency projection)."""
    x = np.asarray(x, dtype=np.float64)
    if len(x) == 0:
        return 0.0
    window = np.hanning(len(x))
    phase = np.exp(-2j * np.pi * hz * np.arange(len(x)) / sample_rate)
    return float(2 * abs(np.sum(x * window * phase)) / (np.sum(window) + 1e-30))


def notes_present(x, sample_rate, starts, keys, length, floor=0.2):
    """For notes that alternate between keys: is each note's own frequency in
    its own span? A note counts as present when its level reaches `floor` of
    the median level of the notes on its key."""
    levels = [tone_level(x[start:start + length], key_hz(key), sample_rate) for start, key in zip(starts, keys)]
    medians = {key: float(np.median([l for l, k in zip(levels, keys) if k == key])) for key in set(keys)}
    return [bool(medians[key] > 0 and level >= floor * medians[key]) for level, key in zip(levels, keys)]
