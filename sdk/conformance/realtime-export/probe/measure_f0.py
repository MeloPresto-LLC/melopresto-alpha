#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Measure the sounding fundamental in each probe render.

Usage: measure_f0.py <probe-output-directory>
Reads probe.json and the *.f32 mono float32 renders at 48 kHz; writes
measured.json and prints one line per test: cents relative to the key's
standard frequency (A4 = 440 Hz) in two time windows.
"""
import json
import sys
from pathlib import Path

import numpy as np

SR = 48000
d = Path(sys.argv[1])
probe = json.loads((d / "probe.json").read_text())


def peaks_near(x, f_ref, span_cents=260, n=2):
    """Strongest spectral peaks within +-span_cents of f_ref (Hann, zero-padded)."""
    if len(x) < 1024 or np.max(np.abs(x)) < 1e-6:
        return []
    w = np.hanning(len(x))
    nfft = 1 << 20
    spec = np.abs(np.fft.rfft(x * w, nfft))
    freqs = np.fft.rfftfreq(nfft, 1 / SR)
    lo, hi = f_ref * 2 ** (-span_cents / 1200), f_ref * 2 ** (span_cents / 1200)
    idx = np.where((freqs >= lo) & (freqs <= hi))[0]
    seg = spec[idx]
    out = []
    for i in range(1, len(seg) - 1):
        if seg[i] > seg[i - 1] and seg[i] >= seg[i + 1]:
            a, b, c = np.log(seg[i - 1] + 1e-30), np.log(seg[i] + 1e-30), np.log(seg[i + 1] + 1e-30)
            p = 0.5 * (a - c) / (a - 2 * b + c)
            out.append((float(seg[i]), float(freqs[idx[i]] + p * (freqs[1] - freqs[0]))))
    out.sort(reverse=True)
    top = out[:1]
    for amp, f in out[1:]:
        # keep a second peak only if it is strong and clearly separate (>8 cents away)
        if len(top) < n and amp > 0.25 * top[0][0] and all(abs(1200 * np.log2(f / g)) > 8 for _, g in top):
            top.append((amp, f))
    return top


results = []
for t in probe["tests"]:
    x = np.fromfile(d / (t["name"] + ".f32"), dtype=np.float32).astype(np.float64)
    key = 60 if "key60" in t["name"] else 69
    f_ref = 440.0 * 2 ** ((key - 69) / 12)
    row = {"name": t["name"], "what": t["what"], "peak": t["peak"], "reference_hz": f_ref}
    for label, (a, b) in {"early_0.3_0.9s": (0.3, 0.9), "late_1.2_1.8s": (1.2, 1.8)}.items():
        pk = peaks_near(x[int(a * SR):int(b * SR)], f_ref)
        row[label] = [{"hz": round(f, 3), "cents_from_key": round(1200 * np.log2(f / f_ref), 2)} for _, f in pk]
    results.append(row)
    fmt = lambda v: ", ".join(f"{p['cents_from_key']:+.2f}c" for p in v) or "silent"
    print(f"{t['name']:36s} early: {fmt(row['early_0.3_0.9s']):22s} late: {fmt(row['late_1.2_1.8s'])}")

probe["measured"] = results
(d / "measured.json").write_text(json.dumps(probe, indent=1))
