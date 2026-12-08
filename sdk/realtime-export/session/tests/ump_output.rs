// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! A receiver that takes UMP (Universal MIDI Packets), such as an AAP (Audio
//! Plugins For Android) plug-in on its `midi2` port, is fed by the same
//! projector as a MIDI port. Each MIDI 1.0 channel voice message travels as
//! UMP message type 2: one 32-bit word whose top four bits are 2, then the
//! group, the MIDI 1.0 status byte and its two data bytes. The words expected
//! here are written out by hand from the MIDI 2.0 UMP, MIDI 1.0 and MPE (MIDI
//! Polyphonic Expression) specifications.

use melo_realtime_session::{
    MidiPortOutput, MpeEnable, MpePolicy, NoteIdentity, RealtimeProjectorPolicy, RealtimeProjectorRoute, UmpOutput,
    UmpOutputPacket,
};

fn words(packets: &[UmpOutputPacket]) -> Vec<Vec<u32>> {
    packets.iter().map(|packet| packet.words.clone()).collect()
}

fn marks(packets: &[UmpOutputPacket]) -> Vec<bool> {
    packets.iter().map(|packet| packet.after_note_on).collect()
}

fn key_numbers(identity: NoteIdentity) -> UmpOutput {
    UmpOutput::new(RealtimeProjectorPolicy { route: RealtimeProjectorRoute::KeyNumberOnly, identity }, 0).unwrap()
}

fn mpe(range_cents: u16, follows_note_on: bool, enable: MpeEnable, settable: bool, group: u8) -> UmpOutput {
    let policy = MpePolicy::new(15, range_cents, follows_note_on, enable, settable).unwrap();
    UmpOutput::new(
        RealtimeProjectorPolicy { route: RealtimeProjectorRoute::Mpe(policy), identity: NoteIdentity::ChannelAndKey },
        group,
    )
    .unwrap()
}

#[test]
fn key_number_words_are_one_note_on_and_one_note_off() {
    let mut output = key_numbers(NoteIdentity::Unknown);
    assert!(output.setup().unwrap().is_empty());
    // Key 69 (0x45), strength 0.8 -> velocity 102 (0x66), channel index 0; the offset of 31 cents is not sent.
    let start = output.note_start(1, 69, 31.0, 0.8).unwrap();
    assert_eq!(words(&start), [[0x2090_4566]]);
    assert_eq!(marks(&start), [false]);
    assert_eq!(output.held_note_count(), 1);
    assert_eq!(words(&output.note_end(1).unwrap()), [[0x2080_4500]]);
    assert_eq!(output.held_note_count(), 0);
}

#[test]
fn mpe_words_keep_the_order_and_the_mark_of_a_bend_that_follows_its_note_on() {
    // The receiver's own range is 2,400 cents, MPE is on as loaded, and a bend before the Note On is lost.
    let mut output = mpe(2400, true, MpeEnable::AlreadyOn, false, 0);
    assert!(output.setup().unwrap().is_empty());
    // Member channel 2 is status nibble 1. 50 cents of 2,400: 8192 + round(50 / 2400 * 8191) = 8192 + 171 = 8363
    // = 65 * 128 + 43, so the data bytes are 43 (0x2B) then 65 (0x41).
    let first = output.note_start(1, 69, 50.0, 0.8).unwrap();
    assert_eq!(words(&first), [[0x2091_4566], [0x20E1_2B41]]);
    assert_eq!(marks(&first), [false, true], "the bend is marked to follow the Note On");
    // A held note is moved by its channel's bend alone: 40 cents = 8192 + round(136.52) = 8329 = 65 * 128 + 9.
    let moved = output.pitch_change(1, 40.0).unwrap();
    assert_eq!(words(&moved), [[0x20E1_0941]]);
    assert_eq!(marks(&moved), [false]);
    // The Note Off alone: the dying sound keeps its bend.
    assert_eq!(words(&output.note_end(1).unwrap()), [[0x2081_4500]]);
}

#[test]
fn mpe_words_for_a_receiver_that_needs_the_configuration_message() {
    // The range is 4,800 cents, the configuration message switches MPE on, and the bend may precede the Note On.
    let mut output = mpe(4800, false, MpeEnable::ConfigurationMessage, true, 0);
    let setup = words(&output.setup().unwrap());
    assert_eq!(setup.len(), 96);
    // Registered parameter 0/6 on the manager channel (controllers 101 = 0x65 and 100 = 0x64), data entry
    // 15 member channels (controller 6), data entry low (controller 38 = 0x26), then the parameter set to none.
    assert_eq!(
        setup[..6].concat(),
        [0x20B0_6500, 0x20B0_6406, 0x20B0_060F, 0x20B0_2600, 0x20B0_657F, 0x20B0_647F]
    );
    // Registered parameter 0/0 (pitch-bend sensitivity) on member channel 2: 48 (0x30) twelve-equal steps, 0 cents.
    assert_eq!(setup[6..10].concat(), [0x20B1_6500, 0x20B1_6400, 0x20B1_0630, 0x20B1_2600]);
    // The last member channel is status nibble 15.
    assert_eq!(setup[92], [0x20BF_0630]);

    // 31 cents of 4,800: 8192 + round(31 / 4800 * 8191) = 8192 + 53 = 8245 = 64 * 128 + 53: 0x35 then 0x40.
    let first = output.note_start(1, 69, 31.0, 0.8).unwrap();
    assert_eq!(words(&first), [[0x20E1_3540], [0x2091_4566]]);
    assert_eq!(marks(&first), [false, false], "the bend precedes the Note On at the same instant");
    // A second note with the same key number takes member channel 3. -31 cents: 8192 - round(31 / 4800 * 8192)
    // = 8192 - 53 = 8139 = 63 * 128 + 75: 0x4B then 0x3F.
    assert_eq!(words(&output.note_start(2, 69, -31.0, 0.8).unwrap()), [[0x20E2_4B3F], [0x2092_4566]]);
    // The first note moved to 40 cents: 8192 + round(40 / 4800 * 8191) = 8192 + 68 = 8260 = 64 * 128 + 68 (0x44).
    assert_eq!(words(&output.pitch_change(1, 40.0).unwrap()), [[0x20E1_4440]]);
}

#[test]
fn the_group_is_stated_once_and_is_in_every_word() {
    let mut output = mpe(2400, true, MpeEnable::AlreadyOn, false, 3);
    assert_eq!(words(&output.note_start(1, 69, 50.0, 0.8).unwrap()), [[0x2391_4566], [0x23E1_2B41]]);
    let policy = RealtimeProjectorPolicy { route: RealtimeProjectorRoute::KeyNumberOnly, identity: NoteIdentity::Unknown };
    assert!(UmpOutput::new(policy, 16).is_err(), "a UMP group is 0 through 15");
}

#[test]
fn key_numbers_alone_cannot_move_a_held_note_and_the_refusal_changes_nothing() {
    let mut output = key_numbers(NoteIdentity::Key);
    output.note_start(1, 69, 0.0, 0.8).unwrap();
    assert!(output.pitch_change(1, 40.0).is_err(), "this route sets pitch only at note start");
    assert!(output.pitch_change(9, 40.0).is_err(), "no such note");
    // A receiver that knows notes only by key is sent one Note On per key; the second note joins it.
    assert!(output.note_start(2, 69, 50.0, 0.8).unwrap().is_empty());
    assert!(output.note_end(1).unwrap().is_empty(), "the key is still held by the second note");
    assert_eq!(words(&output.note_end(2).unwrap()), [[0x2080_4500]]);
}

#[test]
fn reset_releases_every_held_note_in_the_order_the_notes_began() {
    let mut output = key_numbers(NoteIdentity::Unknown);
    output.note_start(1, 69, 0.0, 0.8).unwrap();
    output.note_start(2, 71, 0.0, 0.8).unwrap();
    assert_eq!(words(&output.reset()), [[0x2080_4500], [0x2080_4700]]);
    assert!(output.reset().is_empty());
    assert!(output.note_end(1).is_err(), "a released note cannot be ended twice");
}

#[test]
fn a_note_stated_by_its_frequency_takes_the_nearest_key_and_the_offset_from_it() {
    let mut output = mpe(2400, true, MpeEnable::AlreadyOn, false, 0);
    // 440 Hz lowered by 31.2 cents: key 69, bend 8192 - round(31.2 / 2400 * 8192) = 8192 - 106 = 8086
    // = 63 * 128 + 22: 0x16 then 0x3F.
    let flat = output.note_start_at_frequency(1, 440.0 * 2.0_f64.powf(-31.2 / 1200.0), 0.8).unwrap();
    assert_eq!(words(&flat), [[0x2091_4566], [0x20E1_163F]]);
    assert!(output.note_start_at_frequency(2, f64::NAN, 0.8).is_err());
}

#[test]
fn a_record_that_is_not_a_midi_1_message_is_refused_and_the_note_is_not_held() {
    let policy = RealtimeProjectorPolicy { route: RealtimeProjectorRoute::Vst3TuningExpression, identity: NoteIdentity::NoteId };
    let mut output = UmpOutput::new(policy, 0).unwrap();
    assert!(output.note_start(1, 69, 10.0, 0.8).is_err(), "a tuning note expression is not a MIDI 1.0 message");
    assert_eq!(output.held_note_count(), 0);
    assert!(output.reset().is_empty());
}

#[test]
fn a_midi_port_moves_a_held_note_by_the_same_message() {
    let policy = MpePolicy::new(15, 2400, true, MpeEnable::AlreadyOn, false).unwrap();
    let mut port =
        MidiPortOutput::new(RealtimeProjectorPolicy { route: RealtimeProjectorRoute::Mpe(policy), identity: NoteIdentity::ChannelAndKey });
    port.note_start(1, 69, 50.0, 0.8).unwrap();
    // 40 cents of 2,400 = 8329 = 65 * 128 + 9 on member channel 2.
    let moved = port.pitch_change(1, 40.0).unwrap();
    assert_eq!(moved.iter().map(|packet| packet.bytes.clone()).collect::<Vec<_>>(), [[0xE1, 9, 65]]);
    assert!(port.pitch_change(2, 40.0).is_err(), "no such note");
}

#[test]
fn the_smallest_step_of_a_ump_stream_is_one_jr_timestamp_unit() {
    // A host whose stream carries no time of its own (an AAP plug-in's `midi2` port) puts this
    // before a packet marked `after_note_on`: the JR Timestamp utility word 0x0020tttt with one unit.
    assert_eq!(melo_realtime_session::ump_smallest_step_words(), [0x0020_0001]);
}
