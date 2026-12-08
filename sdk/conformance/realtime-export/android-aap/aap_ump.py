# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""UMP (Universal MIDI Packet) words for the AAP (Audio Plugins For Android) measuring tool.

Each function returns a list of 32-bit words. MIDI 1.0 channel messages travel
as UMP message type 2 (one word); MIDI 2.0 channel voice messages as message
type 4 (two words). Group is always 0. These builders exist only to probe what
a receiver follows; they are not a MeloPresto pitch rule and nothing in a
product reads them.
"""
import struct

GROUP = 0


def _midi1(status, channel, data1, data2):
    return [(0x2 << 28) | (GROUP << 24) | ((status | channel) << 16) | (data1 << 8) | data2]


def _midi2(status, channel, index1, index2, data):
    return [(0x4 << 28) | (GROUP << 24) | ((status | channel) << 16) | (index1 << 8) | index2, data & 0xFFFFFFFF]


# --- MIDI 1.0 channel messages in UMP (message type 2) ---------------------

def midi1_note_on(channel, key, velocity):
    return _midi1(0x90, channel, key, velocity)


def midi1_note_off(channel, key, velocity=0):
    return _midi1(0x80, channel, key, velocity)


def midi1_control(channel, controller, value):
    return _midi1(0xB0, channel, controller, value)


def midi1_pitch_bend(channel, value14):
    return _midi1(0xE0, channel, value14 & 0x7F, (value14 >> 7) & 0x7F)


def midi1_rpn(channel, parameter_msb, parameter_lsb, value_msb):
    """RPN (Registered Parameter Number): controllers 101, 100, then 6."""
    return (midi1_control(channel, 101, parameter_msb) + midi1_control(channel, 100, parameter_lsb)
            + midi1_control(channel, 6, value_msb))


def mpe_configuration(member_channels):
    """MPE (MIDI Polyphonic Expression) Configuration Message for the lower zone: RPN 6 on channel 0."""
    return midi1_rpn(0, 0, 6, member_channels)


def bend14_for_cents(cents, range_semitones):
    return max(0, min(16383, 8192 + round(cents / 100.0 / range_semitones * 8192)))


def cents_of_bend14(value14, range_semitones):
    return (value14 - 8192) / 8192 * range_semitones * 100.0


# --- MIDI 2.0 channel voice messages (message type 4) ----------------------

def _bend32(cents, range_semitones):
    return max(0, min(0xFFFFFFFF, 0x80000000 + round(cents / 100.0 / range_semitones * 2 ** 31)))


def midi2_note_on(channel, note, velocity16, pitch_semitones=None):
    """Note On; with pitch_semitones, attribute type 3 (Pitch 7.9) carries the pitch."""
    if pitch_semitones is None:
        return _midi2(0x90, channel, note, 0, velocity16 << 16)
    attribute = round(pitch_semitones * 512) & 0xFFFF
    return _midi2(0x90, channel, note, 3, (velocity16 << 16) | attribute)


def midi2_note_off(channel, note, velocity16=0):
    return _midi2(0x80, channel, note, 0, velocity16 << 16)


def midi2_per_note_pitch_bend(channel, note, cents, range_semitones=48):
    """Per-note pitch bend; 48 semitones is the range the specification gives when none is set."""
    return _midi2(0x60, channel, note, 0, _bend32(cents, range_semitones))


def midi2_per_note_pitch_7_25(channel, note, pitch_semitones):
    """Registered per-note controller 3: Pitch 7.25 (7 bits of semitone, 25 of fraction)."""
    return _midi2(0x00, channel, note, 3, round(pitch_semitones * 2 ** 25))


def midi2_pitch_bend(channel, cents, range_semitones):
    return _midi2(0xE0, channel, 0, 0, _bend32(cents, range_semitones))


def midi2_rpn(channel, bank, index, data32):
    return _midi2(0x20, channel, bank, index, data32)


# --- packing ---------------------------------------------------------------

def packet_words(first_word):
    """How many 32-bit words the packet that starts with first_word holds."""
    return {0x0: 1, 0x1: 1, 0x2: 1, 0x3: 2, 0x4: 2, 0x5: 4, 0xD: 4, 0xF: 4}.get(first_word >> 28, 1)


def is_whole_packets(words):
    position = 0
    while position < len(words):
        position += packet_words(words[position])
    return position == len(words)


def words_to_bytes(words):
    """Native byte order, as the AAP event port holds them."""
    return struct.pack(f"={len(words)}I", *words)
