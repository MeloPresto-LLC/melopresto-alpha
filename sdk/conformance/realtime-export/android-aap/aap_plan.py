# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Measurement plans for the AAP (Audio Plugins For Android) measuring host.

A plan is a JSON document the host app replays without understanding it: for
each case, UMP (Universal MIDI Packet) words to hand to one plug-in at stated
audio blocks. This module also records, beside each case, what the words were
meant to sound like, so the analysis can compare the recording with the intent.

Pitch carriers probed (the receiver either follows a carrier or does not; the
recording decides):
  midi1_notes                 MIDI 1.0 notes alone (cannot carry an offset)
  midi1_channel_bend_range2   one channel per note, pitch bend sized for the MIDI 1.0 default range of 2 semitones
  mpe_mcm_bend_before/after   MPE (MIDI Polyphonic Expression) with its configuration message; bend before or after the note-on
  mpe_nomcm_bend_before/after the same without the configuration message
  mpe_mcm_rpn0_bend_before/after  with the configuration message and the bend range also stated per channel
                              (RPN, Registered Parameter Number, 0 set to 48 semitones)
  channel_bend_range12/24_before/after  one channel per note, bend sized for a range of 12 or 24 semitones,
                              nothing configured: shows a receiver whose own range is 12 or 24
  midi2_mpe_mcm_bend_before   MPE written as MIDI 2.0 channel voice messages
  midi2_note_pitch_attribute  MIDI 2.0 note-on with the Pitch 7.9 attribute
  midi2_per_note_bend_before/after  MIDI 2.0 per-note pitch bend before or after the note-on
  midi2_per_note_pitch_7_25   MIDI 2.0 registered per-note controller 3 (Pitch 7.25)
"""
import random

import aap_ump as ump

SAMPLE_RATE = 48000
BLOCK_FRAMES = 256
KEYS = (57, 69, 81)  # three octaves of A
OFFSET_CENTS = 31.0
PAIR_CENTS = (-31.0, 50.0)
HELD_CHANGE_CENTS = 40.0
NOTE_SECONDS = 2.0
GAP_SECONDS = 1.5
SETTLE_SECONDS = 4.0  # real time given to a new instance before the first block is recorded
HELD_CHANGE_AT_SECONDS = 1.0
REPEATS = 5
VELOCITY7 = 100
VELOCITY16 = 0xC000
MPE_RANGE = 48


def blocks(seconds):
    return round(seconds * SAMPLE_RATE / BLOCK_FRAMES)


class Carrier:
    """How one carrier writes a note. `slot` tells two notes of one segment apart."""
    name = ""
    can_offset = True
    can_change = True

    def setup(self):
        return []

    def on(self, slot, key, cents):
        raise NotImplementedError

    def off(self, slot, key):
        raise NotImplementedError

    def change(self, slot, key, cents):
        return []

    def sent_cents(self, cents):
        return cents


class Midi1Notes(Carrier):
    name = "midi1_notes"
    can_offset = False
    can_change = False

    def on(self, slot, key, cents):
        return ump.midi1_note_on(0, key, VELOCITY7)

    def off(self, slot, key):
        return ump.midi1_note_off(0, key)

    def sent_cents(self, cents):
        return 0.0


class Midi1ChannelBend(Carrier):
    """One MIDI channel per note with channel pitch bend, in MIDI 1.0 messages."""

    def __init__(self, name, bend_range, configuration, bend_first, state_range=False):
        self.name, self.bend_range, self.configuration, self.bend_first = name, bend_range, configuration, bend_first
        self.state_range = state_range

    def setup(self):
        words = ump.mpe_configuration(15) if self.configuration else []
        if self.state_range:
            for channel in (1, 2):
                words += ump.midi1_rpn(channel, 0, 0, self.bend_range)
        return words

    def _bend(self, slot, cents):
        return ump.midi1_pitch_bend(1 + slot, ump.bend14_for_cents(cents, self.bend_range))

    def on(self, slot, key, cents):
        note = ump.midi1_note_on(1 + slot, key, VELOCITY7)
        return self._bend(slot, cents) + note if self.bend_first else note + self._bend(slot, cents)

    def off(self, slot, key):
        return ump.midi1_note_off(1 + slot, key) + self._bend(slot, 0.0)

    def change(self, slot, key, cents):
        return self._bend(slot, cents)

    def sent_cents(self, cents):
        return ump.cents_of_bend14(ump.bend14_for_cents(cents, self.bend_range), self.bend_range)


class Midi2Mpe(Carrier):
    """MPE written as MIDI 2.0 channel voice messages."""
    name = "midi2_mpe_mcm_bend_before"

    def setup(self):
        return ump.midi2_rpn(0, 0, 6, 15 << 25)

    def on(self, slot, key, cents):
        return ump.midi2_pitch_bend(1 + slot, cents, MPE_RANGE) + ump.midi2_note_on(1 + slot, key, VELOCITY16)

    def off(self, slot, key):
        return ump.midi2_note_off(1 + slot, key) + ump.midi2_pitch_bend(1 + slot, 0.0, MPE_RANGE)

    def change(self, slot, key, cents):
        return ump.midi2_pitch_bend(1 + slot, cents, MPE_RANGE)


class Midi2NotePitchAttribute(Carrier):
    """The note number is only an index; the Pitch 7.9 attribute carries the pitch."""
    name = "midi2_note_pitch_attribute"
    can_change = False

    def on(self, slot, key, cents):
        return ump.midi2_note_on(0, key + slot, VELOCITY16, pitch_semitones=key + cents / 100.0)

    def off(self, slot, key):
        return ump.midi2_note_off(0, key + slot)

    def sent_cents(self, cents):
        return round(cents / 100.0 * 512) / 512 * 100.0


class Midi2PerNoteBend(Carrier):
    def __init__(self, name, bend_first):
        self.name, self.bend_first = name, bend_first

    def on(self, slot, key, cents):
        note = ump.midi2_note_on(slot, key, VELOCITY16)
        bend = ump.midi2_per_note_pitch_bend(slot, key, cents)
        return bend + note if self.bend_first else note + bend

    def off(self, slot, key):
        return ump.midi2_note_off(slot, key)

    def change(self, slot, key, cents):
        return ump.midi2_per_note_pitch_bend(slot, key, cents)


class Midi2PerNotePitch(Carrier):
    name = "midi2_per_note_pitch_7_25"

    def on(self, slot, key, cents):
        return ump.midi2_per_note_pitch_7_25(slot, key, key + cents / 100.0) + ump.midi2_note_on(slot, key, VELOCITY16)

    def off(self, slot, key):
        return ump.midi2_note_off(slot, key)

    def change(self, slot, key, cents):
        return ump.midi2_per_note_pitch_7_25(slot, key, key + cents / 100.0)


def carriers():
    return [
        Midi1Notes(),
        Midi1ChannelBend("midi1_channel_bend_range2", 2, False, True),
        Midi1ChannelBend("mpe_mcm_bend_before", MPE_RANGE, True, True),
        Midi1ChannelBend("mpe_mcm_bend_after", MPE_RANGE, True, False),
        Midi1ChannelBend("mpe_nomcm_bend_before", MPE_RANGE, False, True),
        Midi1ChannelBend("mpe_nomcm_bend_after", MPE_RANGE, False, False),
        Midi1ChannelBend("mpe_mcm_rpn0_bend_before", MPE_RANGE, True, True, state_range=True),
        Midi1ChannelBend("mpe_mcm_rpn0_bend_after", MPE_RANGE, True, False, state_range=True),
        Midi1ChannelBend("channel_bend_range12_before", 12, False, True),
        Midi1ChannelBend("channel_bend_range12_after", 12, False, False),
        Midi1ChannelBend("channel_bend_range24_before", 24, False, True),
        Midi1ChannelBend("channel_bend_range24_after", 24, False, False),
        Midi2Mpe(),
        Midi2NotePitchAttribute(),
        Midi2PerNoteBend("midi2_per_note_bend_before", True),
        Midi2PerNoteBend("midi2_per_note_bend_after", False),
        Midi2PerNotePitch(),
    ]


def _merge(events):
    """One entry per block, words in the order they were written."""
    merged = {}
    for block, words in events:
        merged.setdefault(block, []).extend(words)
    return [{"block": block, "words": merged[block]} for block in sorted(merged) if merged[block]]


def _pitch_case(package, carrier):
    events, segments = [(0, carrier.setup())], []
    at = blocks(0.5)
    layout = [(kind, key) for kind in ("plain", "offset", "pair", "held_change") for key in KEYS]
    if carrier.name == "midi1_notes":
        layout += [("repeat", 69)] * REPEATS  # the patch's own variation, measured first
    for kind, key in layout:
        cents = {"plain": [0.0], "repeat": [0.0], "offset": [OFFSET_CENTS], "pair": list(PAIR_CENTS), "held_change": [0.0]}[kind]
        off_at = at + blocks(NOTE_SECONDS)
        segment = {"kind": kind, "key": key, "on_block": at, "off_block": off_at, "intended_cents": cents,
                   "sent_cents": [round(carrier.sent_cents(c), 4) for c in cents],
                   "expressible": carrier.can_offset or all(c == 0.0 for c in cents)}
        for slot, value in enumerate(cents):
            events.append((at, carrier.on(slot, key, value)))
            events.append((off_at, carrier.off(slot, key)))
        if kind == "held_change":
            change_at = at + blocks(HELD_CHANGE_AT_SECONDS)
            events.append((change_at, carrier.change(0, key, HELD_CHANGE_CENTS)))
            segment.update({"change_block": change_at, "intended_cents_late": [HELD_CHANGE_CENTS],
                            "sent_cents_late": [round(carrier.sent_cents(HELD_CHANGE_CENTS), 4)],
                            "expressible": carrier.can_change})
        segments.append(segment)
        at = off_at + blocks(GAP_SECONDS)
    return {"name": f"pitch_{carrier.name}", "carrier": carrier.name, "package": package, "mode": "offline",
            "settle_blocks": blocks(SETTLE_SECONDS), "duration_blocks": at + blocks(1.0), "events": _merge(events), "segments": segments}


def pitch_plan(package, preset_index=None):
    """Every carrier against one plug-in, with the sound it loads by itself or with a chosen preset."""
    cases = [_pitch_case(package, carrier) for carrier in carriers()]
    if preset_index is not None:
        for case in cases:
            case["preset_index"] = preset_index
    return {"sample_rate": SAMPLE_RATE, "block_frames": BLOCK_FRAMES, "cases": cases}


def presets_plan(package):
    """Ask the plug-in for the names of its presets; nothing is played."""
    return {"sample_rate": SAMPLE_RATE, "block_frames": BLOCK_FRAMES, "cases": [
        {"name": "presets", "package": package, "mode": "offline", "duration_blocks": 4, "events": [], "list_presets": True}]}


def count_note_ons_and_offs(events):
    ons = offs = 0
    for event in events:
        words, position = event["words"], 0
        while position < len(words):
            word = words[position]
            if word >> 28 in (0x2, 0x4):
                status = (word >> 20) & 0xF
                ons += status == 0x9
                offs += status == 0x8
            position += ump.packet_words(word)
    return ons, offs


# --- readiness --------------------------------------------------------------

def readiness_plan(package):
    """One note rendered as fast as the plug-in allows, then a held note during
    which the plug-in app is stopped from outside, then a fresh connection."""
    note = _merge([(blocks(0.5), ump.midi1_note_on(0, 69, VELOCITY7)), (blocks(2.5), ump.midi1_note_off(0, 69))])
    held = _merge([(blocks(0.5), ump.midi1_note_on(0, 69, VELOCITY7))])
    return {"sample_rate": SAMPLE_RATE, "block_frames": BLOCK_FRAMES, "cases": [
        {"name": "ready_note", "package": package, "mode": "offline", "duration_blocks": blocks(4.5), "events": note},
        {"name": "ready_kill", "package": package, "mode": "realtime", "duration_blocks": blocks(8.0), "events": held,
         "marker_block": blocks(1.5)},
        {"name": "ready_after_kill", "package": package, "mode": "offline", "duration_blocks": blocks(4.5), "events": note},
    ]}


# --- timing -----------------------------------------------------------------

FAST_KEYS = (62, 69)  # neither is a harmonic of the other
FAST_NOTE_BLOCKS = blocks(0.060)
WARM_UP_ONSETS = 16


def _timing_case(name, package, onset_blocks, keys, note_blocks, warm_up, generator):
    events, onsets = [], []
    for index, block in enumerate(onset_blocks):
        key = keys[index % len(keys)]
        phase = generator.random()
        events.append({"block": block, "phase": round(phase, 6), "words": ump.midi1_note_on(0, key, VELOCITY7), "onset": index})
        events.append({"block": block + note_blocks, "phase": 0.5, "words": ump.midi1_note_off(0, key)})
        onsets.append({"index": index, "block": block, "off_block": block + note_blocks, "key": key,
                       "phase": round(phase, 6), "warm_up": index < warm_up})
    events.sort(key=lambda event: event["block"])
    return {"name": name, "package": package, "mode": "realtime", "settle_blocks": blocks(SETTLE_SECONDS),
            "duration_blocks": onset_blocks[-1] + note_blocks + blocks(1.0), "events": events, "onsets": onsets}


def timing_plan(package, long_seconds=600, seed=20261123):
    """Isolated notes, three runs of 200 onsets at eight a second after a warm-up, and one long run."""
    generator = random.Random(seed)
    start = blocks(0.5)
    per_onset = 0.125 * SAMPLE_RATE / BLOCK_FRAMES
    cases = [_timing_case("timing_isolated", package, [start + i * blocks(1.0) for i in range(50)], (69,),
                          blocks(0.25), 0, generator)]
    for run in (1, 2, 3):
        fast = [start + round(i * per_onset) for i in range(WARM_UP_ONSETS + 200)]
        cases.append(_timing_case(f"timing_fast_{run}", package, fast, FAST_KEYS, FAST_NOTE_BLOCKS, WARM_UP_ONSETS, generator))
    long_run = [start + round(i * per_onset) for i in range(WARM_UP_ONSETS + int(long_seconds * 8))]
    cases.append(_timing_case("timing_long", package, long_run, FAST_KEYS, FAST_NOTE_BLOCKS, WARM_UP_ONSETS, generator))
    return {"sample_rate": SAMPLE_RATE, "block_frames": BLOCK_FRAMES, "cases": cases}


# --- MeloPresto Support -------------------------------------------------------
#
# MeloPresto Support sends each note's lattice position (whole periods and
# whole generators from Re0), the stated tuning state and the motion values;
# the receiver sounds each note at its pitch under that state. The words and
# the pitch each held note is meant to sound come from the shared code (the
# session crate's example program `melo_support_words`), never from here.

# The stated state the notes are played in: the Kernel's syntonic definition
# at its 11-limit, a generator (the major fifth) of 696.578 cents, the
# Reference Pitch (the pitch Re0 sounds) D4 at A4 = 440 Hz.
NATIVE_TUNING = {"period_cents": 1200.0, "generator_cents": 696.578, "reference_tone_hz": 440.0 * 2 ** (-7 / 12),
                 "tone_diamond_x": 50.0, "tone_diamond_y": 40.0}
NATIVE_PRIME_LIMIT = 11
NATIVE_STRENGTH = 0.9
# Note-buttons at three octaves: Re, La, Ti, Fa, Do and Me (a Blue Note).
NATIVE_NOTES = [(0, 0), (0, 1), (-1, 3), (2, -3), (2, -2), (3, -5)]
NATIVE_OCTAVES = (-1, 0, 1)
BLUE_NOTE = (3, -5)
NEUTRAL_MOTION = {"arousal": 0.5, "blue_axis": 0.0, "motion_vibrato_intensity": 0.0, "tremolo_intensity": 0.0}


def native_script():
    """The performance as requests to the shared code, each with the block it
    belongs to, and the segments the analysis reads. Kinds: `lattice` (one
    note held), `blue_axis` (a held Blue Note, the Blue Axis moved to its top
    after one second), `blue_axis_other` (a held note that is not a Blue
    Note, the same move: it must not bend), and `key_change` (a held note,
    the Reference Pitch moved up one generator after one second). The key
    change comes last: the tuning stays changed."""
    script, segments, voice = [(0, {"op": "state"}), (0, {"op": "motion", **NEUTRAL_MOTION})], [], 0
    at = blocks(0.5)
    layout = [("lattice", (n_per + octave, n_gen)) for octave in NATIVE_OCTAVES for n_per, n_gen in NATIVE_NOTES]
    layout += [("blue_axis", BLUE_NOTE), ("blue_axis_other", (0, 1)), ("key_change", (0, 0))]
    for kind, (n_per, n_gen) in layout:
        voice += 1
        off_at = at + blocks(NOTE_SECONDS)
        segment = {"kind": kind, "n_per": n_per, "n_gen": n_gen, "voice": voice, "on_block": at, "off_block": off_at}
        script.append((at, {"op": "note_start", "voice": voice, "n_per": n_per, "n_gen": n_gen, "strength": NATIVE_STRENGTH}))
        if kind != "lattice":
            change_at = at + blocks(HELD_CHANGE_AT_SECONDS)
            change = ({"op": "key_change", "n_per": 0, "n_gen": 1} if kind == "key_change"
                      else {"op": "motion", **NEUTRAL_MOTION, "blue_axis": 1.0})
            script.append((change_at, change))
            segment["change_block"] = change_at
        script.append((off_at, {"op": "note_end", "voice": voice}))
        if kind.startswith("blue_axis"):
            script.append((off_at, {"op": "motion", **NEUTRAL_MOTION}))
        segments.append(segment)
        at = off_at + blocks(GAP_SECONDS)
    return script, segments


def native_request(library, script, sound="Pipes", group=0):
    """The request `melo_support_words` answers for `script`."""
    return {"mode": "send", "library": str(library), "sound": sound, "group": group, "tuning": NATIVE_TUNING,
            "prime_limit": NATIVE_PRIME_LIMIT, "events": [op for _, op in script]}


def native_plan(package, script, segments, printed, preset_index=None):
    """The plan from the shared code's answer: each event's packets in the
    block the script names, in order, and each segment's pitch before and
    after its change as the Kernel's sound-production component sounds it."""
    if len(printed["events"]) != len(script):
        raise SystemExit("the shared code answered other requests than were asked")
    events = []
    expected = {}
    for (block, op), answer in zip(script, printed["events"]):
        events.append((block, [word for packet in answer["packets"] for word in packet["words"]]))
        for held in answer["sounding"]:
            expected.setdefault(held["voice"], []).append((block, held["hz"]))
    for segment in segments:
        sounding = expected[segment["voice"]]
        segment["expected_hz_early"] = sounding[0][1]
        late = [hz for block, hz in sounding if block <= segment.get("change_block", segment["on_block"])]
        segment["expected_hz_late"] = late[-1]
    case = {"name": "native_melo", "carrier": "melo_native", "package": package, "mode": "offline",
            "settle_blocks": blocks(SETTLE_SECONDS), "duration_blocks": segments[-1]["off_block"] + blocks(GAP_SECONDS + 1.0),
            "events": _merge(events), "segments": segments}
    if preset_index is not None:
        case["preset_index"] = preset_index
    return {"sample_rate": SAMPLE_RATE, "block_frames": BLOCK_FRAMES, "cases": [case]}


# --- the time a note takes, by its words --------------------------------------------

ISOLATED_ONSETS = 50


def isolated_timing_case(name, package, on_words, off_words, setup_words=(), seed=20261124):
    """50 isolated notes on A4 (one a second, each held a quarter second), as
    `timing_isolated`, with each note's words given: `on_words(index)` and
    `off_words(index)`, and `setup_words` at block 0."""
    generator = random.Random(seed)
    start = blocks(0.5)
    case = _timing_case(name, package, [start + i * blocks(1.0) for i in range(ISOLATED_ONSETS)], (69,), blocks(0.25), 0, generator)
    onset = 0
    for event in case["events"]:
        if "onset" in event:
            event["words"] = list(on_words(event["onset"]))
            onset = event["onset"]
        else:
            event["words"] = list(off_words(onset))
    if setup_words:
        case["events"].insert(0, {"block": 0, "phase": 0.0, "words": list(setup_words)})
    return case


def native_timing_script():
    """The isolated notes as requests for MeloPresto Support's words: the
    stated state, then each note start and end on Re0, which the plug-in
    sounds at about 294 Hz."""
    script = [(0, {"op": "state"}), (0, {"op": "motion", **NEUTRAL_MOTION})]
    for index in range(ISOLATED_ONSETS):
        script.append((index, {"op": "note_start", "voice": index + 1, "n_per": 0, "n_gen": 0, "strength": NATIVE_STRENGTH}))
        script.append((index, {"op": "note_end", "voice": index + 1}))
    return script
