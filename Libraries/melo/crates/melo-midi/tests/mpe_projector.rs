// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The MPE (MIDI Polyphonic Expression) projector obeys a receiver's measured
//! behaviour, handed to it as an `MpePolicy`: whether the pitch bend follows
//! the note-on, the bend range, and how MPE is switched on.

use melo_midi::{MidiError, MpeEnable, MpePolicy, MpeProjector};
use melo_realtime_export::VoiceId;

fn voice(token: u64) -> VoiceId {
    VoiceId::new(token).expect("non-zero voice token")
}

fn bytes(batch: &[melo_midi::Midi1Message]) -> Vec<Vec<u8>> {
    batch.iter().map(|message| message.bytes().to_vec()).collect()
}

fn bend_value(message: &[u8]) -> u16 {
    assert_eq!(message[0] & 0xF0, 0xE0, "a pitch-bend message");
    u16::from(message[1]) | (u16::from(message[2]) << 7)
}

/// Dexed 1.1.0 as measured on 2026-11-23: MPE on as loaded, 2,400 cents, no
/// message changes the range, a bend before the note-on is lost.
fn dexed() -> MpePolicy {
    MpePolicy::new(15, 2400, true, MpeEnable::AlreadyOn, false).expect("valid policy")
}

/// Surge XT 1.3.4 as measured on 2026-11-23: MPE on by the MPE configuration
/// message, 4,800 cents, the range message is obeyed, either order works.
fn surge() -> MpePolicy {
    MpePolicy::new(15, 4800, false, MpeEnable::ConfigurationMessage, true).expect("valid policy")
}

#[test]
fn the_bend_follows_the_note_on_when_the_policy_says_so() {
    let mut projector = MpeProjector::new(dexed());
    let start = projector.note_on(voice(1), 69, 50.0, 0.8, None).expect("note on");
    assert_eq!(start.channel, 1);
    let at = bytes(start.at_note_on.as_slice());
    let after = bytes(start.after_note_on.as_slice());
    assert_eq!(at, vec![vec![0x91, 69, 102]], "only the note-on at the note's own instant");
    assert_eq!(after.len(), 1, "the bend alone follows");
    assert_eq!(after[0][0], 0xE1);
}

#[test]
fn the_bend_precedes_the_note_on_when_the_policy_says_so() {
    let mut projector = MpeProjector::new(surge());
    let start = projector.note_on(voice(1), 69, 50.0, 0.8, None).expect("note on");
    let at = bytes(start.at_note_on.as_slice());
    assert_eq!(at.len(), 2);
    assert_eq!(at[0][0], 0xE1, "bend first");
    assert_eq!(at[1], vec![0x91, 69, 102], "then the note-on");
    assert!(start.after_note_on.as_slice().is_empty());
}

#[test]
fn the_bend_is_sized_from_the_policy_range() {
    let mut dexed_projector = MpeProjector::new(dexed());
    let start = dexed_projector.note_on(voice(1), 69, 50.0, 0.8, None).unwrap();
    // 50 / 2400 of the upper half-range of 8191 steps.
    assert_eq!(bend_value(&bytes(start.after_note_on.as_slice())[0]), 8192 + 171);

    let mut surge_projector = MpeProjector::new(surge());
    let up = surge_projector.note_on(voice(1), 69, 50.0, 0.8, None).unwrap();
    assert_eq!(bend_value(&bytes(up.at_note_on.as_slice())[0]), 8192 + 85);
    let down = surge_projector.note_on(voice(2), 69, -31.2, 0.8, None).unwrap();
    assert_eq!(bend_value(&bytes(down.at_note_on.as_slice())[0]), 8192 - 53);
}

#[test]
fn a_note_with_no_offset_still_states_its_bend() {
    let mut projector = MpeProjector::new(dexed());
    let start = projector.note_on(voice(1), 60, 0.0, 0.5, None).unwrap();
    assert_eq!(bend_value(&bytes(start.after_note_on.as_slice())[0]), 8192);
}

#[test]
fn two_notes_with_one_key_number_take_two_channels() {
    let mut projector = MpeProjector::new(dexed());
    let first = projector.note_on(voice(1), 69, 0.0, 0.8, None).unwrap();
    let second = projector.note_on(voice(2), 69, 50.0, 0.8, None).unwrap();
    assert_ne!(first.channel, second.channel);
    assert_eq!(projector.active_voice_count(), 2);
}

#[test]
fn a_new_note_takes_the_channel_released_longest_ago() {
    let mut projector = MpeProjector::new(MpePolicy::new(3, 4800, true, MpeEnable::AlreadyOn, false).unwrap());
    // Channels that were never used are taken first, lowest first.
    assert_eq!(projector.note_on(voice(1), 60, 0.0, 0.8, None).unwrap().channel, 1);
    assert_eq!(projector.note_on(voice(2), 62, 0.0, 0.8, None).unwrap().channel, 2);
    assert_eq!(projector.note_on(voice(3), 64, 0.0, 0.8, None).unwrap().channel, 3);
    // Release 2, then 1, then 3: the next three notes reuse them in that order.
    projector.note_off(voice(2)).unwrap();
    projector.note_off(voice(1)).unwrap();
    projector.note_off(voice(3)).unwrap();
    assert_eq!(projector.note_on(voice(4), 60, 0.0, 0.8, None).unwrap().channel, 2);
    assert_eq!(projector.note_on(voice(5), 60, 0.0, 0.8, None).unwrap().channel, 1);
    assert_eq!(projector.note_on(voice(6), 60, 0.0, 0.8, None).unwrap().channel, 3);
}

#[test]
fn a_just_released_channel_is_not_reused_while_another_is_free() {
    let mut projector = MpeProjector::new(dexed());
    let first = projector.note_on(voice(1), 60, 20.0, 0.8, None).unwrap();
    projector.note_off(voice(1)).unwrap();
    let second = projector.note_on(voice(2), 60, -20.0, 0.8, None).unwrap();
    assert_ne!(first.channel, second.channel, "the first note's dying sound keeps its bend");
}

#[test]
fn the_sixteenth_held_note_is_refused_and_nothing_else_changes() {
    let mut projector = MpeProjector::new(dexed());
    for token in 1..=15 {
        projector.note_on(voice(token), 60, 0.0, 0.8, None).expect("fifteen notes fit");
    }
    assert_eq!(
        projector.note_on(voice(16), 60, 0.0, 0.8, None),
        Err(MidiError::VoiceCapacityExhausted { max: 15 })
    );
    assert_eq!(projector.active_voice_count(), 15);
    // Every earlier voice is still addressable.
    for token in 1..=15 {
        projector.pitch_update(voice(token), 1.0).expect("still held");
    }
}

#[test]
fn a_voice_token_already_sounding_is_refused() {
    let mut projector = MpeProjector::new(dexed());
    projector.note_on(voice(1), 60, 0.0, 0.8, None).unwrap();
    assert_eq!(projector.note_on(voice(1), 62, 0.0, 0.8, None), Err(MidiError::InvalidMessage));
    assert_eq!(projector.active_voice_count(), 1);
}

#[test]
fn a_bend_outside_the_range_is_refused_before_any_state_changes() {
    let mut projector = MpeProjector::new(MpePolicy::new(15, 200, true, MpeEnable::AlreadyOn, false).unwrap());
    assert_eq!(projector.note_on(voice(1), 60, 250.0, 0.8, None), Err(MidiError::NoteOutOfRange));
    assert_eq!(projector.active_voice_count(), 0);
}

#[test]
fn note_off_sends_the_note_off_alone() {
    let mut projector = MpeProjector::new(dexed());
    let start = projector.note_on(voice(1), 69, 50.0, 0.8, None).unwrap();
    let off = projector.note_off(voice(1)).unwrap();
    assert_eq!(bytes(off.as_slice()), vec![vec![0x80 | start.channel, 69, 0]], "no bend change at note-off");
    assert_eq!(projector.note_off(voice(1)), Err(MidiError::UnmatchedNoteOff));
}

#[test]
fn a_held_note_can_be_given_a_new_pitch() {
    let mut projector = MpeProjector::new(surge());
    let start = projector.note_on(voice(1), 69, 0.0, 0.8, None).unwrap();
    let update = bytes(projector.pitch_update(voice(1), 50.0).unwrap().as_slice());
    assert_eq!(update.len(), 1);
    assert_eq!(update[0][0], 0xE0 | start.channel);
    assert_eq!(bend_value(&update[0]), 8192 + 85);
    assert_eq!(projector.pitch_update(voice(9), 0.0), Err(MidiError::UnmatchedNoteOff));
}

#[test]
fn setup_follows_how_the_receiver_switches_mpe_on() {
    // Configuration message, range settable: one message set on the manager
    // channel, then the range on each of the 15 member channels.
    let configured = MpeProjector::new(surge()).setup().unwrap();
    let configured = bytes(configured.as_slice());
    assert_eq!(configured.len(), 6 + 15 * 6);
    assert_eq!(&configured[0..3], &[vec![0xB0, 101, 0], vec![0xB0, 100, 6], vec![0xB0, 6, 15]]);
    assert_eq!(&configured[6..9], &[vec![0xB1, 101, 0], vec![0xB1, 100, 0], vec![0xB1, 6, 48]]);

    // Already on, range not settable: nothing is sent.
    assert!(MpeProjector::new(dexed()).setup().unwrap().as_slice().is_empty());

    // Switched on only by the receiver's own setting, range settable: no
    // configuration message, only the range.
    let by_setting = MpePolicy::new(15, 1200, true, MpeEnable::ReceiverSetting, true).unwrap();
    let by_setting = bytes(MpeProjector::new(by_setting).setup().unwrap().as_slice());
    assert_eq!(by_setting.len(), 15 * 6);
    assert_eq!(by_setting[2], vec![0xB1, 6, 12]);
}

#[test]
fn a_policy_must_name_one_to_fifteen_members_and_a_range() {
    assert!(MpePolicy::new(0, 4800, true, MpeEnable::AlreadyOn, false).is_err());
    assert!(MpePolicy::new(16, 4800, true, MpeEnable::AlreadyOn, false).is_err());
    assert!(MpePolicy::new(15, 0, true, MpeEnable::AlreadyOn, false).is_err());
    assert!(MpePolicy::new(15, 12_800, true, MpeEnable::AlreadyOn, false).is_err(), "above 127 twelve-equal steps");
}

#[test]
fn reset_forgets_every_voice() {
    let mut projector = MpeProjector::new(dexed());
    projector.note_on(voice(1), 60, 0.0, 0.8, None).unwrap();
    projector.reset();
    assert_eq!(projector.active_voice_count(), 0);
    assert_eq!(projector.note_on(voice(1), 60, 0.0, 0.8, None).unwrap().channel, 1);
}
