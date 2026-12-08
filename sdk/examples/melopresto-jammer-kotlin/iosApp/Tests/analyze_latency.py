# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Measure isolated, repeated touches against the mixer host clock."""
import argparse
import json
from pathlib import Path

import numpy as np


def require(condition, message):
    if not condition:
        raise ValueError(message)


def stats(values):
    return dict(zip(("min", "median", "p95", "max"),
                    np.round(np.percentile(values, [0, 50, 95, 100]), 3).tolist()))


def analyze(path, count, warmup):
    events = {}
    for row in path.read_text().splitlines():
        name, ns, *fields = row.split("\t")
        events.setdefault(name, []).append((int(ns), fields))
    require(count > 0 and warmup >= 0, "invalid counts")
    require(len(events.get("route", [])) == 1, "expected one stable route")
    require(not events.get("render_gap"), "instrument render timeline skipped frames")
    pcm = np.memmap(path.with_suffix(".f32"), dtype="<f4", mode="r").reshape(-1, 2)
    times, offsets, lengths, rates = zip(*[(t, int(i), int(n), float(r))
                                          for t, (i, n, r) in events["buffer"]])
    require(len(set(rates)) == 1 and rates[0] > 0, "sample rate changed or invalid")
    period = 1e9 / rates[0]
    require(offsets[0] == 0 and all(a + n == b for a, n, b in
            zip(offsets, lengths, offsets[1:])), "missing mixer frames")
    require(offsets[-1] + lengths[-1] <= len(pcm), "truncated PCM")
    gaps = np.diff(times) - np.asarray(lengths[:-1]) * period
    require(all(np.diff(times) > 0), "nonmonotonic mixer clock")
    require(not any(abs(gaps) > period), "discontinuous mixer clock")

    def window(start, stop):
        blocks = []
        for i in range(max(0, np.searchsorted(times, start) - 1), np.searchsorted(times, stop)):
            t = times[i] + np.arange(lengths[i]) * period
            sel = (t >= start) & (t < stop)
            samples = pcm[offsets[i]:offsets[i]+lengths[i]][sel]
            require(np.isfinite(samples).all(), "nonfinite audio")
            blocks.extend(zip(t[sel], np.max(np.abs(samples), axis=1)))
        require(blocks, "missing mixer window")
        return blocks

    names = ("uikit_on", "delivered", "on", "note_entry", "enqueued", "schedule", "off")
    for key in (*names, "render"):
        require(len(events.get(key, [])) == count + warmup, f"wrong {key} count")
    renders = {int(s): (t, int(h), int(n)) for t, (s, h, n) in events["render"]}
    rows, quiet, sizes = [], [], set()
    previous = -1
    for i in range(count + warmup):
        touch, delivered, field, note, queued, sent, off = [events[k][i][0] for k in names]
        require(previous < touch <= delivered <= field <= note <= queued <= sent < off,
                f"unmatched or out-of-order press {i+1}")
        require(events["on"][i][1][0] == events["off"][i][1][0], "wrong release")
        previous = off
        callback, host, frames = renders[sent]
        sizes.add(frames)
        require(sent <= callback < off and sent <= host < off, "unmatched render")
        floor = max(v for _, v in window(field - 25e6, field))
        onset = next((t for t, v in window(host - period / 2, off)
                      if v >= max(0.0001, 3 * floor)), None)
        require(onset is not None, f"no attributable signal on press {i+1}")
        row = {k: (b-a)/1e6 for k, a, b in [
            ("touch_to_delivery", touch, delivered), ("delivery_to_field", delivered, field),
            ("field_to_note", field, note), ("note_to_queue", note, queued),
            ("queue_to_schedule", queued, sent), ("schedule_to_callback", sent, callback),
            ("callback_to_host", callback, host), ("host_to_signal", host, onset),
            ("field_to_signal", field, onset), ("delivery_to_signal", delivered, onset),
            ("touch_to_signal", touch, onset)]}
        rows.append(row)
        if i >= warmup and floor < 0.0001:
            quiet.append(row["touch_to_signal"])
    return dict(route=events["route"], presentation=events.get("presentation"), rate=rates[0], frames=sorted(sizes),
                buffer_discontinuities_over_one_frame=int(sum(abs(gaps) > period)),
                measured=count, warmup=warmup, first_ms=round(rows[0]["touch_to_signal"], 3),
                quiet_count=len(quiet), quiet_ms=stats(quiet) if quiet else None,
                milliseconds={k: stats([row[k] for row in rows[warmup:]]) for k in rows[0]})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    parser.add_argument("--count", type=int, default=110)
    parser.add_argument("--warmup", type=int, required=True)
    args = parser.parse_args()
    print(json.dumps(analyze(args.trace, args.count, args.warmup), indent=2))
