#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Estimate the pitch shift, in cents, between two renders of a many-partial sound by sliding one
log-frequency spectrum over the other. Usage: spectrum_shift.py <out-dir> <reference-test> <test>..."""
import sys
import numpy as np
SR = 48000
d, ref, others = sys.argv[1], sys.argv[2], sys.argv[3:]
def logspec(name):
    x = np.fromfile(f'{d}/{name}.f32', dtype=np.float32).astype(np.float64)[int(0.15 * SR):int(0.75 * SR)]
    spec = np.abs(np.fft.rfft(x * np.hanning(len(x)), 1 << 20)); f = np.fft.rfftfreq(1 << 20, 1 / SR)
    cents = np.arange(-2400, 4800, 0.25)                       # quarter-cent grid around 440 Hz
    return np.interp(440.0 * 2 ** (cents / 1200), f, spec)
a = logspec(ref); a = a / np.linalg.norm(a)
for o in others:
    b = logspec(o); b = b / np.linalg.norm(b)
    best = max(range(-800, 801), key=lambda k: float(np.dot(a[800:-800], b[800 + k:len(b) - 800 + k])))
    score = float(np.dot(a[800:-800], b[800 + best:len(b) - 800 + best]))
    print(f'{o:36s} shift {best * 0.25:+7.2f} cents against {ref} (match {score:.3f})')
