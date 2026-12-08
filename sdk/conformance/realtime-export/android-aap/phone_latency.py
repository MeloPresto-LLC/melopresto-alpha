# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Reads what a debug build of MeloPresto Jammer records for the latency measurement on a phone.

The time measured runs from a note event, as stamped by MeloPresto Jammer's
code, to the moment the note's first sounding sample is presented by the
phone's output, as the output stream's own timestamp states it. Nothing is
recorded from a microphone.

MeloPresto Jammer makes no synthesizer's sound itself. A note sounds in the
chosen synthesizer, an AAP (Audio Plugins For Android) plug-in that runs in
another process: MeloPresto Synth, which ships inside MeloPresto Jammer's
package, or a third-party one. Its audio leaves through MeloPresto Jammer's
one output stream. Two recordings are read together:

- The debug tap of the output stream (``engine/src/latency_tap.rs``) writes
  ``<stem>.events`` (records of eight little-endian 64-bit words) and
  ``<stem>.f32`` (the left channel, callback after callback). A Note On record
  names the callback the note was taken in and whether a hosted synthesizer
  played then. A stream frame is turned into a time by the stream's timestamp
  (a frame position and the time it was presented):
  ``presented = stamp_time + (frame - stamp_frame) / sample_rate``.
- The debug recorder of ``HostedSynthCapture.kt`` writes per plug-in instance
  the UMP (Universal MIDI Packet) words by block (``.words``) and, per block
  queued for the stream, where it starts in the stream's count of hosted
  frames (``.ring``); the tap records which of those frames each callback
  played. The k-th Note On word is the k-th Note On the engine took from its
  queue while the hosted synthesizer played, whose stamp the tap recorded. The
  onset is searched in the tap's samples from the first frame of the plug-in
  block that carried the note.

With no hosted synthesizer open the stream is silent: a note taken then is
still recorded by the tap, and has no onset.
"""
import json
from pathlib import Path

import numpy as np

import aap_ump

import aap_analyze

KIND_CALLBACK, KIND_NOTE_ON, KIND_NOTE_OFF, KIND_STREAM, KIND_HOSTED_FRAMES = 1, 2, 3, 4, 5
# The sound counts as begun where it first rises above this, or above twice what was sounding just before.
ONSET_FLOOR = aap_analyze.SILENCE
ONSET_RISE = 2.0
BASELINE_FRAMES = 480  # 10 ms at 48 kHz
# Oboe's numbering of what the stream was granted.
PERFORMANCE_MODES = {10: "None", 11: "PowerSaving", 12: "LowLatency"}
SHARING_MODES = {0: "Exclusive", 1: "Shared"}
AUDIO_APIS = {0: "Unspecified", 1: "OpenSLES", 2: "AAudio"}


def read_tap(stem):
    """The Oboe tap's records and samples: callbacks as an (n, 8) array, notes, stream facts, left channel."""
    stem = str(stem)
    raw = Path(f"{stem}.events").read_bytes()
    records = np.frombuffer(raw[:len(raw) // 64 * 64], dtype="<i8").reshape(-1, 8)
    samples_path = Path(f"{stem}.f32")
    samples = np.fromfile(samples_path, dtype="<f4") if samples_path.exists() else np.zeros(0, dtype="<f4")
    stream = None
    for record in records[records[:, 0] == KIND_STREAM]:
        stream = {"performance_mode": PERFORMANCE_MODES.get(int(record[1]), int(record[1])),
                  "sharing_mode": SHARING_MODES.get(int(record[2]), int(record[2])), "sample_rate": int(record[3]),
                  "buffer_size_frames": int(record[4]), "buffer_capacity_frames": int(record[5]), "burst_frames": int(record[6]),
                  "audio_api": AUDIO_APIS.get(int(record[7]), int(record[7]))}
    callbacks = records[records[:, 0] == KIND_CALLBACK]
    # Where each recorded callback's samples begin in the .f32 file (a callback that did not fit has a negated length).
    lengths = np.where(callbacks[:, 2] > 0, callbacks[:, 2], 0) if len(callbacks) else np.zeros(0, dtype=np.int64)
    starts = np.concatenate([[0], np.cumsum(lengths)[:-1]]) if len(callbacks) else np.zeros(0, dtype=np.int64)
    return {"records": records, "stream": stream, "callbacks": callbacks, "sample_starts": starts, "samples": samples,
            "ons": records[records[:, 0] == KIND_NOTE_ON], "offs": records[records[:, 0] == KIND_NOTE_OFF],
            "hosted": records[records[:, 0] == KIND_HOSTED_FRAMES],
            "skipped_callbacks": int(np.sum(callbacks[:, 2] < 0)) if len(callbacks) else 0}


def onset_after(x, start, span, floor=ONSET_FLOOR, rise=ONSET_RISE, baseline=BASELINE_FRAMES):
    """The first sample at or after `start`, within `span` samples, whose magnitude exceeds both `floor` and
    `rise` times the largest magnitude of the `baseline` samples before `start`; None if there is none."""
    x = np.asarray(x)
    if start >= len(x):
        return None
    before = np.abs(x[max(0, start - baseline):start])
    threshold = max(floor, rise * float(before.max()) if len(before) else 0.0)
    above = np.flatnonzero(np.abs(x[start:start + span]) > threshold)
    return int(start + above[0]) if len(above) else None


def _presented_ns(frame, position, stamp_ns, rate):
    return stamp_ns + (frame - position) * 1e9 / rate


def _read_onset(tap, start, span, row, taken_ns):
    """Fill `row`'s onset fields from the output stream. `start` is the tap sample of the first frame of the block that
    sounds the note (the hosted synthesizer's render block, found through the ring): the onset is searched from there,
    against the 10 ms before it."""
    callbacks, starts, samples = tap["callbacks"], tap["sample_starts"], tap["samples"]
    rate = tap["stream"]["sample_rate"]
    valid = np.flatnonzero(callbacks[:, 4] >= 0)
    onset = onset_after(samples, start, span)
    if onset is None:
        row["onset_frame"] = None
        # Exact zeros throughout: the stream played nothing (the audio focus was taken, so the synthesizer was
        # muted), which is no miss of the detector.
        window = np.asarray(samples[start:start + span])
        row["stream_silent"] = bool(len(window)) and not bool(np.any(window))
        return row
    index = int(np.searchsorted(starts, onset, side="right") - 1)
    frame = int(callbacks[index, 1]) + onset - int(starts[index])
    # The stream's timestamp from the callback that holds the onset, or the nearest one that has a timestamp.
    stamped = index if callbacks[index, 4] >= 0 else int(valid[np.argmin(np.abs(valid - index))])
    presented = _presented_ns(frame, int(callbacks[stamped, 4]), int(callbacks[stamped, 5]), rate)
    row.update({"onset_frame": frame, "onset_after_block_frames": onset - start,
                "presented_ns": presented, "latency_ms": (presented - row["stamp_ns"]) / 1e6,
                "take_to_presented_ms": (presented - taken_ns) / 1e6,
                # The frames still to be presented when the callback holding the onset ran: the stream's buffer.
                "frames_ahead_of_presentation": int(callbacks[index, 1]) - int(callbacks[stamped, 4])
                - round((int(callbacks[index, 3]) - int(callbacks[stamped, 5])) * rate / 1e9)})
    return row


def _tap_sample(tap, frame):
    """The tap sample that holds stream frame `frame`, or None if no recorded callback holds it."""
    callbacks, starts = tap["callbacks"], tap["sample_starts"]
    index = int(np.searchsorted(callbacks[:, 1], frame, side="right") - 1)
    if index < 0 or callbacks[index, 2] <= 0 or frame - int(callbacks[index, 1]) >= int(callbacks[index, 2]):
        return None
    return int(starts[index]) + frame - int(callbacks[index, 1])


def notes_taken(tap, hosted=True):
    """One row per Note On the stream took while a hosted synthesizer played (`hosted`), or, with `hosted` false,
    while none was open: the note, its stamp and the time it waited in the queue. No onset is read here. A note
    taken while a hosted synthesizer played has its onset read by hosted_stream_onsets, from the plug-in block that
    sounds it; a note taken while none was open sounds nowhere, because MeloPresto Jammer makes no synthesizer's
    sound itself. A note taken in a callback the tap did not record has `onset_frame` None."""
    callbacks = tap["callbacks"]
    by_frame = {int(written): index for index, written in enumerate(callbacks[:, 1])}
    rows = []
    for record in tap["ons"]:
        if bool(record[5]) != hosted:  # whether a hosted synthesizer played this one
            continue
        row = {"note": int(record[1]), "stamp_ns": int(record[2]), "queue_ms": (int(record[3]) - int(record[2])) / 1e6}
        taken = by_frame.get(int(record[4]))
        if taken is None or callbacks[taken, 2] <= 0:
            row["onset_frame"] = None
        rows.append(row)
    return rows


def read_hosted(stem):
    """One recorded hosted instance with its timing files."""
    stem = Path(stem)
    facts = json.loads(stem.with_suffix(".json").read_text())
    handed = []
    for line in stem.with_suffix(".words").read_text().splitlines():
        block, *words = line.split()
        if words and words != ["ENDED"]:
            handed.append((int(block), [int(word, 16) for word in words]))

    def longs(suffix, width):
        path = Path(f"{stem}{suffix}")
        raw = path.read_bytes() if path.exists() else b""
        return np.frombuffer(raw[:len(raw) // (8 * width) * 8 * width], dtype="<i8").reshape(-1, width)

    audio_path = stem.with_suffix(".f32")
    return {"facts": facts, "handed": handed, "audio": np.fromfile(audio_path, dtype="<f4") if audio_path.exists() else np.zeros(0),
            "blocks": longs(".blocks", 3), "handover": longs(".handover", 3), "ring": longs(".ring", 4)}


def _voice(word):
    if word >> 28 != 2:
        return None
    return (word >> 20) & 0xF, (word >> 16) & 0xF, (word >> 8) & 0x7F, word & 0x7F


def hosted_note_words(instance, tap=None):
    """(block, key, channel, is_on) for each channel-voice Note On / Note Off word handed over, in order.

    With `tap`, only the words handed over during that tap's run: from the first
    note the engine took for the hosted synthesizer in it to two seconds after
    its last. The instance may have played before and after the run.
    """
    found = []
    handover = instance["handover"]
    times = handover[:, 1] if len(handover) == len(instance["handed"]) and len(handover) else None
    window = None
    if tap is not None and times is not None:
        taken = [int(record[3]) for record in (*tap["ons"], *tap["offs"]) if record[5]]
        if taken:
            window = (min(taken) - 1_000_000, max(taken) + 2_000_000_000)
    for line, (block, words) in enumerate(instance["handed"]):
        if window is not None and not window[0] <= int(times[line]) <= window[1]:
            continue
        at = 0
        while at < len(words):
            word = words[at]
            # Whole packets: a word inside a SysEx8 packet is never read as a note.
            size = aap_ump.packet_words(word)
            packet = words[at:at + size]
            at += size
            voice = _voice(word)
            if voice is None and word >> 28 == 4 and len(packet) == 2:
                # A MIDI 2.0 Note On or Note Off (MeloPresto Support): its velocity is the second word's high 16 bits.
                voice = ((word >> 20) & 0xF, (word >> 16) & 0xF, (word >> 8) & 0x7F, packet[1] >> 16)
            if voice is None or voice[0] not in (0x8, 0x9):
                continue
            status, channel, key, velocity = voice
            if status == 0x9 and velocity > 0:
                found.append((block, key, channel, True))
            elif status == 0x8 or status == 0x9:
                found.append((block, key, channel, False))
    return found


def hosted_stream_onsets(instance, tap, span_ms=120.0):
    """One row per Note On handed to the hosted synthesizer, matched in order to the notes the stream took while it
    played. The path measure runs to the presentation of the first frame of the plug-in block that carried the note,
    found through the ring; the onset measure is read in the output stream from that same frame, so the onset's
    baseline is taken in the 10 ms before the block that sounds the note."""
    rate = tap["stream"]["sample_rate"]
    callbacks = tap["callbacks"]
    by_frame = {int(written): index for index, written in enumerate(callbacks[:, 1])}
    valid = np.flatnonzero(callbacks[:, 4] >= 0)
    heard = notes_taken(tap)
    ons = [word for word in hosted_note_words(instance, tap) if word[3]]
    ring, played = instance["ring"], tap["hosted"]
    process = {int(row[0]): (int(row[1]), int(row[2])) for row in instance["blocks"]}
    taken = [record for record in tap["ons"] if record[5]]
    rows = []
    for (block, key, channel, _), row, record in zip(ons, heard, taken):
        row = dict(row, block=block, key=key, channel=channel)
        row.pop("block_start_latency_ms", None)
        if block in process:
            row["take_to_render_end_ms"] = (process[block][1] - int(record[3])) / 1e6
            row["render_ms"] = (process[block][1] - process[block][0]) / 1e6
        at = int(ring[block, 1]) if block < len(ring) else -1
        holding = np.flatnonzero((played[:, 1] <= at) & (at < played[:, 1] + played[:, 2])) if at >= 0 and len(played) else []
        if len(holding) == 0:
            rows.append(row)
            continue
        hit = played[int(holding[0])]
        callback = by_frame.get(int(hit[5]))
        if callback is None or len(valid) == 0:
            rows.append(row)
            continue
        frame = int(hit[5]) + at - int(hit[1])
        stamped = callback if callbacks[callback, 4] >= 0 else int(valid[np.argmin(np.abs(valid - callback))])
        presented = _presented_ns(frame, int(callbacks[stamped, 4]), int(callbacks[stamped, 5]), rate)
        row.update({"stream_frame": frame, "ring_frames_ahead": at - int(hit[1]),
                    "block_start_latency_ms": (presented - row["stamp_ns"]) / 1e6,
                    "take_to_block_presented_ms": (presented - int(record[3])) / 1e6})
        sample = _tap_sample(tap, frame)
        if sample is None:
            row["onset_frame"] = None
            rows.append(row)
            continue
        rows.append(_read_onset(tap, sample, int(span_ms * rate / 1000), row, int(record[3])))
    return rows


def hosted_starved(tap):
    """Callbacks that found fewer hosted frames than they played, between the first and the last that found any."""
    played = tap["hosted"]
    if not len(played):
        return {"callbacks_short": 0, "frames_short": 0}
    found = np.flatnonzero(played[:, 2] > 0)
    if not len(found):
        return {"callbacks_short": 0, "frames_short": 0}
    span = played[found[0]:found[-1] + 1]
    return {"callbacks_short": int(np.sum(span[:, 3] > 0)), "frames_short": int(np.sum(span[:, 3]))}


def lost_and_stuck_hosted(instance, tap):
    """Note Ons the engine took for the hosted synthesizer against the words handed over; Note Ons with no Note Off."""
    taken = int(np.sum(tap["ons"][:, 5] != 0)) if len(tap["ons"]) else 0
    words = hosted_note_words(instance, tap)
    held = {}
    for _, key, channel, is_on in words:
        held[(key, channel)] = held.get((key, channel), 0) + (1 if is_on else -1)
    ons = sum(1 for word in words if word[3])
    return {"note_ons_taken": taken, "note_on_words": ons, "note_off_words": len(words) - ons,
            "lost": max(0, taken - ons), "unreleased": sum(count for count in held.values() if count > 0)}


# --- the latency rule -----------------------------------------------------------------------
#
# The plan's ruling 3 limited the delay a hosted synthesizer added to the 95th percentile of the
# synthesizer MeloPresto Jammer then had inside its own engine ("Built-in" in the records): at most
# 10 ms added was go, over 10 ms and at most 20 ms was reported to the owner, over 20 ms or any lost
# or stuck note was no-go. MeloPresto Jammer now makes no synthesizer's sound itself, so there is
# nothing to measure a hosted synthesizer against. The same three steps are therefore an absolute
# bound on the path measure (`block_start_latency_ms`: from the note's stamp to the presentation of
# the first frame of the plug-in block that carried it), fixed once from the last recorded figure
# of that synthesizer. The bound holds for the device the figure was measured on, and for no
# other: a phone's own audio path sets most of this time. On any other device the time is reported
# and not judged; a lost or stuck note is a fault on any device.
PATH_BOUND = {
    # The 95th percentile of the path measure of the synthesizer inside the engine, three runs of 200 notes pooled.
    "reference_p95_ms": 17.11,
    "source_file": "results/phone-support.json",
    "source_field": "latency.built_in.path_measure_runs_of_200_pooled_ms.p95",
    "measured_on": "2026-11-24",
    # The device, by the model Android states (`ro.product.model`), never by a serial number.
    "device_model": "SM-F966B",
    "device": "Samsung Galaxy Z Fold 7 (model SM-F966B)",
    "measure": "block_start_latency_ms at the 95th percentile",
    # At or under go_ms: go. Over it and at or under report_ms: report to the owner. Over report_ms: no-go.
    "go_ms": 27.11,
    "report_ms": 37.11,
}


def gate(path_p95_ms, lost, stuck, device_model):
    """The verdict on a hosted synthesizer's path measure at the 95th percentile; see PATH_BOUND.

    `device_model` is the model the measured device states. On another device than the bound's, or
    with no model known, the time is not judged.
    """
    if lost or stuck:
        return "no-go"
    if device_model != PATH_BOUND["device_model"]:
        return f"not judged: the bound holds for {PATH_BOUND['device']}"
    if path_p95_ms > PATH_BOUND["report_ms"]:
        return "no-go"
    if path_p95_ms > PATH_BOUND["go_ms"]:
        return "report to the owner"
    return "go"


def stats(values):
    return aap_analyze.timing_stats([value for value in values if value is not None])
