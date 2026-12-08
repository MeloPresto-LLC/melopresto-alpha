// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The JR (Jitter Reduction) Timestamp of UMP (Universal MIDI Packet): a
//! utility message, message type 0 with status 2, whose low sixteen bits
//! count units of 1/31250 second. The expected words are written out by hand
//! from the UMP format.

use melo_midi::jr_timestamp_ump;

#[test]
fn a_jr_timestamp_is_one_word_of_message_type_0_status_2() {
    assert_eq!(jr_timestamp_ump(0).words(), [0x0020_0000]);
    assert_eq!(jr_timestamp_ump(1).words(), [0x0020_0001]);
    assert_eq!(jr_timestamp_ump(0x1234).words(), [0x0020_1234]);
    assert_eq!(jr_timestamp_ump(u16::MAX).words(), [0x0020_FFFF]);
}
