// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Words kept for a later block are whole packets, in order.

use melopresto_synth_aap::kept::KeptWords;

#[test]
fn a_packet_cut_short_is_not_kept() {
    let mut kept = KeptWords::new(16);
    // A MIDI 1.0 Note On, then the first word of a two-word MIDI 2.0 Note On.
    assert_eq!(kept.keep(&[0x2090_4564, 0x4090_3C00], false), 1);
    assert_eq!(kept.as_slice(), [0x2090_4564]);
}

#[test]
fn what_does_not_fit_is_left_out_from_the_first_packet_that_does_not() {
    let mut kept = KeptWords::new(5);
    // A one-word packet, a four-word SysEx8 packet (fits: five words), then a
    // two-word packet that does not fit and a one-word one after it.
    let words = [
        0x2090_4564,
        0x5001_0000,
        1,
        2,
        3,
        0x4090_3C00,
        0xFFFF_0000,
        0x2080_4500,
    ];
    assert_eq!(kept.keep(&words, true), 3);
    assert_eq!(kept.as_slice(), &words[..5]);
    // Joined again: the packet that straddles the bound is never cut.
    let mut joined = KeptWords::new(6);
    assert_eq!(joined.keep(kept.as_slice(), true), 0);
    assert_eq!(joined.keep(&[0x4090_3C00, 0xFFFF_0000], true), 2);
    assert_eq!(joined.as_slice().len(), 5);
}

#[test]
fn timestamps_are_left_out_when_asked() {
    let mut kept = KeptWords::new(8);
    assert_eq!(kept.keep(&[0x0020_0010, 0x2090_4564], false), 0);
    assert_eq!(kept.as_slice(), [0x2090_4564]);
}
