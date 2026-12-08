// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! A MIDI 1.0 channel voice message travels in a UMP (Universal MIDI Packet)
//! as message type 2: one 32-bit word. The words expected here are written
//! out by hand from the MIDI 2.0 UMP specification: the top four bits are the
//! message type (2), the next four the group, then the MIDI 1.0 status byte
//! and its two data bytes; a message with one data byte leaves the last byte
//! zero.

use melo_midi::{midi1_channel_voice_ump, MidiError};

fn word(group: u8, message: &[u8]) -> u32 {
    let packet = midi1_channel_voice_ump(group, message).unwrap();
    assert_eq!(packet.words().len(), 1, "message type 2 is one word");
    packet.words()[0]
}

#[test]
fn a_three_byte_message_fills_the_word() {
    // Note On, channel index 0, key 60 (0x3C), velocity 100 (0x64).
    assert_eq!(word(0, &[0x90, 60, 100]), 0x2090_3C64);
    // Note Off, channel index 3, key 69 (0x45), velocity 0.
    assert_eq!(word(0, &[0x83, 69, 0]), 0x2083_4500);
    // Pitch bend, channel index 1, value 8245 = 64 * 128 + 53: low seven bits 53 (0x35) first, then 64 (0x40).
    assert_eq!(word(0, &[0xE1, 53, 64]), 0x20E1_3540);
    // Control change, channel index 0, controller 101 (0x65), value 0.
    assert_eq!(word(0, &[0xB0, 101, 0]), 0x20B0_6500);
    // Polyphonic key pressure, channel index 15, key 127, value 127.
    assert_eq!(word(0, &[0xAF, 127, 127]), 0x20AF_7F7F);
}

#[test]
fn a_two_byte_message_leaves_the_last_byte_zero() {
    // Channel pressure, channel index 2, value 64 (0x40).
    assert_eq!(word(0, &[0xD2, 64]), 0x20D2_4000);
    // Program change, channel index 0, program 5.
    assert_eq!(word(0, &[0xC0, 5]), 0x20C0_0500);
}

#[test]
fn the_group_is_the_second_four_bits() {
    assert_eq!(word(5, &[0x90, 60, 100]), 0x2590_3C64);
    assert_eq!(word(15, &[0x80, 0, 0]), 0x2F80_0000);
    assert_eq!(midi1_channel_voice_ump(16, &[0x90, 60, 100]), Err(MidiError::InvalidMessage));
}

#[test]
fn only_one_whole_channel_voice_message_is_carried() {
    let refused = |message: &[u8]| assert_eq!(midi1_channel_voice_ump(0, message), Err(MidiError::InvalidMessage), "{message:?}");
    refused(&[]);
    // No status byte (running status is a byte-stream device, not a message).
    refused(&[60, 100]);
    // Too short and too long for the status.
    refused(&[0x90, 60]);
    refused(&[0x90, 60, 100, 0]);
    refused(&[0xD2, 64, 0]);
    refused(&[0xC0]);
    // A data byte above 127.
    refused(&[0x90, 128, 100]);
    refused(&[0x90, 60, 0x80]);
    // System messages are not channel voice messages: message type 2 does not carry them.
    refused(&[0xF0, 0x7E, 0xF7]);
    refused(&[0xF8]);
}
