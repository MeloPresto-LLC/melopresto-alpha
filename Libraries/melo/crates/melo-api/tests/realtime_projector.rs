// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The shared projector: one note stream, one receiver policy, and out come
//! the records a carrier delivers. Every app that sends notes to a
//! synthesizer plug-in uses these two functions, so two apps cannot disagree
//! about what a plug-in is sent.

use melo_api::{
    melo_realtime_projector_prepare, melo_realtime_projector_project, MpeEnable, MpePolicy, NoteIdentity,
    RealtimeProjectorError, RealtimeProjectorInput, RealtimeProjectorPolicy, RealtimeProjectorRecord,
    RealtimeProjectorRecordKind, RealtimeProjectorRoute, REALTIME_PROJECTOR_SETUP_RECORDS,
};

const PITCH_BEND: i16 = 129;

fn out() -> [RealtimeProjectorRecord; REALTIME_PROJECTOR_SETUP_RECORDS] {
    [RealtimeProjectorRecord::default(); REALTIME_PROJECTOR_SETUP_RECORDS]
}

fn policy(route: RealtimeProjectorRoute, identity: NoteIdentity) -> RealtimeProjectorPolicy {
    RealtimeProjectorPolicy { route, identity }
}

fn dexed() -> RealtimeProjectorPolicy {
    let mpe = MpePolicy::new(15, 2400, true, MpeEnable::AlreadyOn, false).unwrap();
    policy(RealtimeProjectorRoute::Mpe(mpe), NoteIdentity::ChannelAndKey)
}

fn surge() -> RealtimeProjectorPolicy {
    let mpe = MpePolicy::new(15, 4800, false, MpeEnable::ConfigurationMessage, true).unwrap();
    policy(RealtimeProjectorRoute::Mpe(mpe), NoteIdentity::ChannelAndKey)
}

#[test]
fn tuning_expression_route_sends_a_zero_field_and_the_whole_offset() {
    let mut projector =
        melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::Vst3TuningExpression, NoteIdentity::NoteId));
    let mut records = out();
    let count = melo_realtime_projector_project(
        &mut projector,
        RealtimeProjectorInput::note_start(7, 69, 50.0, 0.8),
        &mut records,
    )
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::NoteOn);
    assert_eq!((records[0].note_id, records[0].key_number, records[0].tuning_cents), (7, 69, 0.0));
    assert_eq!(records[1].kind, RealtimeProjectorRecordKind::TuningExpression);
    assert_eq!(records[1].note_id, 7);
    assert_eq!(records[1].value, 0.5 + 50.0 / 24000.0);
    assert!(!records[1].after_note_on, "the expression shares the note-on's instant");

    let count =
        melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::pitch_change(7, -20.0), &mut records)
            .unwrap();
    assert_eq!(count, 1);
    assert_eq!(records[0].value, 0.5 - 20.0 / 24000.0);
}

#[test]
fn note_on_tuning_route_carries_cents_in_the_field_and_cannot_move_a_held_note() {
    let mut projector =
        melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::Vst3NoteOnTuning, NoteIdentity::NoteId));
    let mut records = out();
    let count = melo_realtime_projector_project(
        &mut projector,
        RealtimeProjectorInput::note_start(7, 69, -31.2, 0.8),
        &mut records,
    )
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(records[0].tuning_cents, -31.2_f32);
    assert_eq!(
        melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::pitch_change(7, 5.0), &mut records),
        Err(RealtimeProjectorError::HeldNotePitchChangeUnsupported)
    );
}

#[test]
fn mpe_route_puts_each_note_on_its_own_channel_and_orders_the_bend_by_policy() {
    let mut projector = melo_realtime_projector_prepare(dexed());
    let mut records = out();
    let count = melo_realtime_projector_project(
        &mut projector,
        RealtimeProjectorInput::note_start(1, 69, 50.0, 0.8),
        &mut records,
    )
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::NoteOn);
    assert_eq!((records[0].channel, records[0].key_number, records[0].tuning_cents), (1, 69, 0.0));
    assert!(!records[0].after_note_on);
    assert_eq!(records[1].kind, RealtimeProjectorRecordKind::MidiControllerWrite);
    assert_eq!((records[1].channel, records[1].controller), (1, PITCH_BEND));
    assert_eq!(records[1].value, f64::from(8192_u16 + 171) / 16383.0);
    assert!(records[1].after_note_on, "Dexed loses a bend that does not follow its note-on");

    // A second note with the same key number sounds on its own channel.
    melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_start(2, 69, 0.0, 0.8), &mut records)
        .unwrap();
    assert_eq!(records[0].channel, 2);

    let count =
        melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_end(1), &mut records).unwrap();
    assert_eq!(count, 1, "the note-off alone; the bend is left for the dying sound");
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::NoteOff);
    assert_eq!((records[0].channel, records[0].key_number, records[0].note_id), (1, 69, 1));

    let mut before = melo_realtime_projector_prepare(surge());
    melo_realtime_projector_project(&mut before, RealtimeProjectorInput::note_start(1, 69, 50.0, 0.8), &mut records)
        .unwrap();
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::MidiControllerWrite, "bend first");
    assert_eq!(records[1].kind, RealtimeProjectorRecordKind::NoteOn);
    assert!(!records[0].after_note_on && !records[1].after_note_on);
}

#[test]
fn setup_states_how_the_receiver_is_prepared() {
    let mut records = out();
    let mut surge_projector = melo_realtime_projector_prepare(surge());
    let count =
        melo_realtime_projector_project(&mut surge_projector, RealtimeProjectorInput::setup(), &mut records).unwrap();
    assert_eq!(count, 96);
    assert!(records[..count].iter().all(|record| record.kind == RealtimeProjectorRecordKind::MidiControllerWrite));
    // Registered parameter 6 on the manager channel with 15 members.
    assert_eq!((records[0].channel, records[0].controller, records[0].value), (0, 101, 0.0));
    assert_eq!((records[1].controller, records[1].value), (100, 6.0 / 127.0));
    assert_eq!((records[2].controller, records[2].value), (6, 15.0 / 127.0));

    let mut dexed_projector = melo_realtime_projector_prepare(dexed());
    assert_eq!(
        melo_realtime_projector_project(&mut dexed_projector, RealtimeProjectorInput::setup(), &mut records),
        Ok(0),
        "Dexed needs no preparation"
    );
    let mut vst3 =
        melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::Vst3NoteOnTuning, NoteIdentity::NoteId));
    assert_eq!(melo_realtime_projector_project(&mut vst3, RealtimeProjectorInput::setup(), &mut records), Ok(0));
}

#[test]
fn key_number_route_sends_the_key_alone() {
    let mut projector =
        melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::KeyNumberOnly, NoteIdentity::Unknown));
    let mut records = out();
    let count = melo_realtime_projector_project(
        &mut projector,
        RealtimeProjectorInput::note_start(1, 69, 50.0, 0.8),
        &mut records,
    )
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(records[0].tuning_cents, 0.0, "no exact pitch at this level");
    assert_eq!(
        melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::pitch_change(1, 5.0), &mut records),
        Err(RealtimeProjectorError::HeldNotePitchChangeUnsupported)
    );
}

#[test]
fn a_receiver_that_knows_notes_only_by_key_holds_one_key_until_its_last_note_ends() {
    let mut projector =
        melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::KeyNumberOnly, NoteIdentity::Key));
    let mut records = out();
    let start = |token| RealtimeProjectorInput::note_start(token, 69, 0.0, 0.8);
    assert_eq!(melo_realtime_projector_project(&mut projector, start(1), &mut records), Ok(1));
    assert_eq!(melo_realtime_projector_project(&mut projector, start(2), &mut records), Ok(0), "the key is down");
    assert_eq!(
        melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_end(1), &mut records),
        Ok(0),
        "the second note still holds the key"
    );
    assert_eq!(melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_end(2), &mut records), Ok(1));
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::NoteOff);

    // A receiver that tells notes apart by note id is sent both.
    let mut by_id =
        melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::KeyNumberOnly, NoteIdentity::NoteId));
    assert_eq!(melo_realtime_projector_project(&mut by_id, start(1), &mut records), Ok(1));
    assert_eq!(melo_realtime_projector_project(&mut by_id, start(2), &mut records), Ok(1));
}

#[test]
fn a_short_output_buffer_changes_nothing() {
    let mut projector = melo_realtime_projector_prepare(dexed());
    let mut short = [RealtimeProjectorRecord::default(); 1];
    assert_eq!(
        melo_realtime_projector_project(
            &mut projector,
            RealtimeProjectorInput::note_start(1, 69, 50.0, 0.8),
            &mut short
        ),
        Err(RealtimeProjectorError::OutputTooSmall { needed: 2 })
    );
    // The note was not started, so it starts cleanly on the first channel now.
    let mut records = out();
    melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_start(1, 69, 50.0, 0.8), &mut records)
        .unwrap();
    assert_eq!(records[0].channel, 1);
}

#[test]
fn faults_are_named_and_leave_the_voices_as_they_were() {
    let mut projector =
        melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::Vst3NoteOnTuning, NoteIdentity::NoteId));
    let mut records = out();
    let project = |projector: &mut _, input, records: &mut [RealtimeProjectorRecord]| {
        melo_realtime_projector_project(projector, input, records)
    };
    assert_eq!(
        project(&mut projector, RealtimeProjectorInput::note_start(0, 69, 0.0, 0.8), &mut records),
        Err(RealtimeProjectorError::VoiceTokenInvalid)
    );
    assert_eq!(
        project(&mut projector, RealtimeProjectorInput::note_start(1, 128, 0.0, 0.8), &mut records),
        Err(RealtimeProjectorError::KeyNumberOutOfRange)
    );
    assert_eq!(
        project(&mut projector, RealtimeProjectorInput::note_start(1, 69, f64::NAN, 0.8), &mut records),
        Err(RealtimeProjectorError::CentsOutOfRange)
    );
    assert_eq!(
        project(&mut projector, RealtimeProjectorInput::note_end(1), &mut records),
        Err(RealtimeProjectorError::VoiceUnknown)
    );
    project(&mut projector, RealtimeProjectorInput::note_start(1, 69, 0.0, 0.8), &mut records).unwrap();
    assert_eq!(
        project(&mut projector, RealtimeProjectorInput::note_start(1, 70, 0.0, 0.8), &mut records),
        Err(RealtimeProjectorError::VoiceAlreadySounding)
    );
    assert_eq!(project(&mut projector, RealtimeProjectorInput::reset(), &mut records), Ok(0));
    assert_eq!(
        project(&mut projector, RealtimeProjectorInput::note_end(1), &mut records),
        Err(RealtimeProjectorError::VoiceUnknown),
        "a reset forgets every voice"
    );
}

#[test]
fn clap_tuning_expression_route_states_the_offset_in_cents_by_note_id() {
    let mut projector =
        melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::ClapTuningExpression, NoteIdentity::NoteId));
    let mut records = out();
    let count = melo_realtime_projector_project(
        &mut projector,
        RealtimeProjectorInput::note_start(7, 69, -31.2, 0.8),
        &mut records,
    )
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::NoteOn);
    assert_eq!((records[0].note_id, records[0].key_number, records[0].tuning_cents), (7, 69, 0.0));
    assert_eq!(records[1].kind, RealtimeProjectorRecordKind::TuningExpression);
    assert_eq!((records[1].note_id, records[1].tuning_cents), (7, -31.2_f32), "a CLAP host reads the offset in cents");

    let count =
        melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::pitch_change(7, 18.8), &mut records)
            .unwrap();
    assert_eq!(count, 1);
    assert_eq!(records[0].tuning_cents, 18.8_f32);
}

#[test]
fn every_tuning_expression_record_also_states_its_cents() {
    let mut projector =
        melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::Vst3TuningExpression, NoteIdentity::NoteId));
    let mut records = out();
    melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_start(7, 69, 50.0, 0.8), &mut records)
        .unwrap();
    assert_eq!(records[1].value, 0.5 + 50.0 / 24000.0, "the VST3 value is as it was");
    assert_eq!(records[1].tuning_cents, 50.0);
}

#[test]
fn records_become_midi_1_bytes_written_out_from_the_specification() {
    use melo_api::{melo_realtime_projector_midi1, RealtimeProjectorMidi1};
    let bytes = |record: &RealtimeProjectorRecord| -> Vec<u8> {
        let message: RealtimeProjectorMidi1 = melo_realtime_projector_midi1(record).unwrap();
        message.bytes[..usize::from(message.length)].to_vec()
    };
    let base = RealtimeProjectorRecord::default();
    // Note On, channel 2 (status 0x91), key 69, strength 0.8 -> velocity 102.
    let on = RealtimeProjectorRecord { kind: RealtimeProjectorRecordKind::NoteOn, channel: 1, key_number: 69, velocity: 0.8, ..base };
    assert_eq!(bytes(&on), [0x91, 69, 102]);
    // A Note On never has velocity 0, which MIDI 1.0 reads as a Note Off.
    assert_eq!(bytes(&RealtimeProjectorRecord { velocity: 0.0, ..on }), [0x91, 69, 1]);
    // Note Off, channel 2 (status 0x81), release velocity 0.
    let off = RealtimeProjectorRecord { kind: RealtimeProjectorRecordKind::NoteOff, channel: 1, key_number: 69, ..base };
    assert_eq!(bytes(&off), [0x81, 69, 0]);
    // Pitch bend at centre: 8192 = least significant 7 bits 0, most significant 64.
    let write = |controller: i16, value: f64| RealtimeProjectorRecord {
        kind: RealtimeProjectorRecordKind::MidiControllerWrite,
        channel: 1,
        controller,
        value,
        ..base
    };
    assert_eq!(bytes(&write(129, 8192.0 / 16383.0)), [0xE1, 0, 64]);
    // 8192 + 171 = 8363 = 65 * 128 + 43.
    assert_eq!(bytes(&write(129, 8363.0 / 16383.0)), [0xE1, 43, 65]);
    assert_eq!(bytes(&write(129, 1.0)), [0xE1, 127, 127]);
    assert_eq!(bytes(&write(129, 0.0)), [0xE1, 0, 0]);
    // Channel pressure has two bytes.
    assert_eq!(bytes(&write(128, 1.0)), [0xD1, 127]);
    // Controller 101 with value 0, and controller 6 with value 15 of 127.
    assert_eq!(bytes(&write(101, 0.0)), [0xB1, 101, 0]);
    assert_eq!(bytes(&write(6, 15.0 / 127.0)), [0xB1, 6, 15]);

    // A tuning note expression is not a MIDI 1.0 message; out-of-range fields are refused.
    let tuning = RealtimeProjectorRecord { kind: RealtimeProjectorRecordKind::TuningExpression, ..base };
    assert!(melo_realtime_projector_midi1(&tuning).is_err());
    assert!(melo_realtime_projector_midi1(&write(130, 0.5)).is_err());
    assert!(melo_realtime_projector_midi1(&RealtimeProjectorRecord { channel: 16, ..on }).is_err());
    assert!(melo_realtime_projector_midi1(&write(129, 1.5)).is_err());
}

#[test]
fn the_bytes_of_an_mpe_note_agree_with_the_records_the_hosted_route_delivers() {
    use melo_api::melo_realtime_projector_midi1;
    let mut projector = melo_realtime_projector_prepare(dexed());
    let mut records = out();
    let count = melo_realtime_projector_project(
        &mut projector,
        RealtimeProjectorInput::note_start(1, 69, 50.0, 0.8),
        &mut records,
    )
    .unwrap();
    let messages: Vec<Vec<u8>> = records[..count]
        .iter()
        .map(|record| {
            let message = melo_realtime_projector_midi1(record).unwrap();
            message.bytes[..usize::from(message.length)].to_vec()
        })
        .collect();
    // Note On on member channel 2, then the bend: 8192 + 171 (50 of 2,400 cents).
    assert_eq!(messages, [vec![0x91, 69, 102], vec![0xE1, 43, 65]]);
}

// The route for a receiver that reads a tuning table per MIDI channel (an
// MTS-ESP client; MTS-ESP is ODDSound's shared tuning table). Generators from
// Re in these tests: Re at 0, a flat at -6 and a sharp at +6 (which share key
// 68), a double flat at -13 and a double sharp at +13.

fn key_table(identity: NoteIdentity) -> melo_api::RealtimeProjector {
    melo_realtime_projector_prepare(policy(
        RealtimeProjectorRoute::KeyTablePerAccidentalClass { held_notes_follow: true },
        identity,
    ))
}

fn lattice_note(voice: u64, key_number: i16, cents: f64, generators_from_re: i32) -> RealtimeProjectorInput {
    RealtimeProjectorInput::note_start_with_generators(voice, key_number, cents, 0.8, generators_from_re)
}

#[test]
fn key_table_route_gives_each_accidental_class_its_channel_and_sets_the_key_before_the_note_on() {
    let mut projector = key_table(NoteIdentity::NoteId);
    let mut records = out();
    // A natural note at its key's 12-TET pitch: the table already holds it.
    let count = melo_realtime_projector_project(&mut projector, lattice_note(1, 62, 0.0, 0), &mut records).unwrap();
    assert_eq!(count, 1);
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::NoteOn);
    assert_eq!((records[0].channel, records[0].key_number, records[0].note_id, records[0].velocity), (0, 62, 1, 0.8));

    // A sharp and a flat that share key 68 sound together, on two channels.
    let count = melo_realtime_projector_project(&mut projector, lattice_note(2, 68, -20.5, 6), &mut records).unwrap();
    assert_eq!(count, 2);
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::KeyTableWrite);
    assert_eq!((records[0].channel, records[0].key_number, records[0].tuning_cents), (2, 68, -20.5));
    assert!(!records[0].after_note_on, "the key is set at the note-on's instant, ahead of it");
    assert_eq!(records[1].kind, RealtimeProjectorRecordKind::NoteOn);
    assert_eq!((records[1].channel, records[1].key_number, records[1].note_id), (2, 68, 2));
    assert_eq!(records[1].tuning_cents, 0.0, "the note-on carries no pitch of its own");

    let count = melo_realtime_projector_project(&mut projector, lattice_note(3, 68, 20.5, -6), &mut records).unwrap();
    assert_eq!(count, 2);
    assert_eq!((records[0].kind, records[0].channel, records[0].tuning_cents), (RealtimeProjectorRecordKind::KeyTableWrite, 1, 20.5));
    assert_eq!((records[1].kind, records[1].channel, records[1].key_number), (RealtimeProjectorRecordKind::NoteOn, 1, 68));

    // Double flats and double sharps take the last two channels.
    melo_realtime_projector_project(&mut projector, lattice_note(4, 60, 3.0, -13), &mut records).unwrap();
    assert_eq!((records[0].channel, records[1].channel), (3, 3));
    melo_realtime_projector_project(&mut projector, lattice_note(5, 64, -3.0, 13), &mut records).unwrap();
    assert_eq!((records[0].channel, records[1].channel), (4, 4));

    // The note-off names the channel the note sounds on.
    let count = melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_end(2), &mut records).unwrap();
    assert_eq!(count, 1);
    assert_eq!((records[0].kind, records[0].channel, records[0].key_number, records[0].note_id), (RealtimeProjectorRecordKind::NoteOff, 2, 68, 2));

    // The same key at the same offset again: the table is not written twice.
    let count = melo_realtime_projector_project(&mut projector, lattice_note(6, 68, -20.5, 6), &mut records).unwrap();
    assert_eq!(count, 1);
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::NoteOn);
}

#[test]
fn key_table_route_refuses_a_note_with_no_accidental_class() {
    let mut projector = key_table(NoteIdentity::NoteId);
    let mut records = out();
    assert_eq!(
        melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_start(1, 69, 0.0, 0.8), &mut records),
        Err(RealtimeProjectorError::AccidentalClassUnknown),
        "a note start that states no generators from Re"
    );
    assert_eq!(
        melo_realtime_projector_project(&mut projector, lattice_note(1, 69, 0.0, 18), &mut records),
        Err(RealtimeProjectorError::AccidentalClassUnknown),
        "generators outside the Kernel's note-class range"
    );
    assert_eq!(projector.active_voice_count(), 0);
    // The other routes take the generators and do nothing with them.
    let mut plain = melo_realtime_projector_prepare(policy(RealtimeProjectorRoute::KeyNumberOnly, NoteIdentity::Unknown));
    assert_eq!(melo_realtime_projector_project(&mut plain, lattice_note(1, 69, 0.0, 18), &mut records), Ok(1));
    assert_eq!(records[0].channel, 0);
}

#[test]
fn key_table_route_refuses_a_second_offset_for_a_sounding_key_of_one_channel() {
    let mut projector = key_table(NoteIdentity::NoteId);
    let mut records = out();
    // Two sharps that need key 68: the first holds the key at -20.5 cents.
    melo_realtime_projector_project(&mut projector, lattice_note(1, 68, -20.5, 6), &mut records).unwrap();
    assert_eq!(
        melo_realtime_projector_project(&mut projector, lattice_note(2, 68, 41.0, 5), &mut records),
        Err(RealtimeProjectorError::KeyTableEntryInUse)
    );
    assert_eq!(projector.active_voice_count(), 1, "the refused note changed nothing");
    // When the first note has ended the key is free, and is set anew.
    melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_end(1), &mut records).unwrap();
    let count = melo_realtime_projector_project(&mut projector, lattice_note(2, 68, 41.0, 5), &mut records).unwrap();
    assert_eq!(count, 2);
    assert_eq!((records[0].kind, records[0].channel, records[0].tuning_cents), (RealtimeProjectorRecordKind::KeyTableWrite, 2, 41.0));
}

#[test]
fn key_table_route_follows_the_note_identity_for_a_second_note_at_the_same_offset() {
    let mut records = out();
    // By note id: both notes are sent; the table is written once.
    let mut by_id = key_table(NoteIdentity::NoteId);
    assert_eq!(melo_realtime_projector_project(&mut by_id, lattice_note(1, 68, -20.5, 6), &mut records), Ok(2));
    assert_eq!(melo_realtime_projector_project(&mut by_id, lattice_note(2, 68, -20.5, 6), &mut records), Ok(1));
    assert_eq!((records[0].kind, records[0].note_id), (RealtimeProjectorRecordKind::NoteOn, 2));

    // By channel and key: the second joins the first, and the key is released when the last ends.
    let mut by_channel = key_table(NoteIdentity::ChannelAndKey);
    assert_eq!(melo_realtime_projector_project(&mut by_channel, lattice_note(1, 68, -20.5, 6), &mut records), Ok(2));
    assert_eq!(melo_realtime_projector_project(&mut by_channel, lattice_note(2, 68, -20.5, 6), &mut records), Ok(0));
    // The flat on the same key is another channel's note, so it sounds apart.
    assert_eq!(melo_realtime_projector_project(&mut by_channel, lattice_note(3, 68, 20.5, -6), &mut records), Ok(2));
    assert_eq!(melo_realtime_projector_project(&mut by_channel, RealtimeProjectorInput::note_end(1), &mut records), Ok(0));
    assert_eq!(melo_realtime_projector_project(&mut by_channel, RealtimeProjectorInput::note_end(2), &mut records), Ok(1));
    assert_eq!((records[0].kind, records[0].channel, records[0].note_id), (RealtimeProjectorRecordKind::NoteOff, 2, 1));
    assert_eq!(melo_realtime_projector_project(&mut by_channel, RealtimeProjectorInput::note_end(3), &mut records), Ok(1));
    assert_eq!(records[0].channel, 1);

    // By key alone: the receiver sounds a key once, whatever the channel.
    let mut by_key = key_table(NoteIdentity::Key);
    assert_eq!(melo_realtime_projector_project(&mut by_key, lattice_note(1, 68, -20.5, 6), &mut records), Ok(2));
    assert_eq!(
        melo_realtime_projector_project(&mut by_key, lattice_note(2, 68, 20.5, -6), &mut records),
        Err(RealtimeProjectorError::KeyTableEntryInUse),
        "the key sounds at another offset"
    );
    assert_eq!(melo_realtime_projector_project(&mut by_key, lattice_note(3, 68, -20.5, -6), &mut records), Ok(0), "the same pitch joins the sounding key");
    assert_eq!(melo_realtime_projector_project(&mut by_key, RealtimeProjectorInput::note_end(1), &mut records), Ok(0));
    assert_eq!(melo_realtime_projector_project(&mut by_key, RealtimeProjectorInput::note_end(3), &mut records), Ok(1));
    assert_eq!((records[0].channel, records[0].note_id), (2, 1), "the note-off is for the note-on that was sent");
}

#[test]
fn key_table_route_moves_a_held_note_and_with_it_every_sounding_of_the_same_note() {
    let mut projector = key_table(NoteIdentity::NoteId);
    let mut records = out();
    let change = |projector: &mut melo_api::RealtimeProjector, voice, cents, records: &mut [RealtimeProjectorRecord]| {
        melo_realtime_projector_project(projector, RealtimeProjectorInput::pitch_change(voice, cents), records)
    };
    melo_realtime_projector_project(&mut projector, lattice_note(1, 68, -20.5, 6), &mut records).unwrap();
    assert_eq!(change(&mut projector, 1, -14.0, &mut records), Ok(1));
    assert_eq!(records[0].kind, RealtimeProjectorRecordKind::KeyTableWrite);
    assert_eq!((records[0].channel, records[0].key_number, records[0].tuning_cents), (2, 68, -14.0));
    assert_eq!(change(&mut projector, 1, -14.0, &mut records), Ok(0), "the key is already at that offset");

    // The same note sounded a second time: the same generators from Re on the same key. A change of
    // tuning moves both by the same amount, so the first change writes the entry and the second finds it there.
    assert_eq!(melo_realtime_projector_project(&mut projector, lattice_note(2, 68, -14.0, 6), &mut records), Ok(1));
    assert_eq!(change(&mut projector, 1, 5.0, &mut records), Ok(1));
    assert_eq!((records[0].kind, records[0].channel, records[0].tuning_cents), (RealtimeProjectorRecordKind::KeyTableWrite, 2, 5.0));
    assert_eq!(change(&mut projector, 2, 5.0, &mut records), Ok(0));

    // Another note on that key of that channel (other generators): one entry cannot move for one and stay for the other.
    assert_eq!(melo_realtime_projector_project(&mut projector, lattice_note(3, 68, 5.0, 5), &mut records), Ok(1));
    assert_eq!(change(&mut projector, 1, 9.0, &mut records), Err(RealtimeProjectorError::KeyTableEntryInUse));
    assert_eq!(change(&mut projector, 3, 9.0, &mut records), Err(RealtimeProjectorError::KeyTableEntryInUse));
    melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::note_end(3), &mut records).unwrap();
    assert_eq!(change(&mut projector, 2, 9.0, &mut records), Ok(1));
    assert_eq!(change(&mut projector, 1, 9.0, &mut records), Ok(0));

    // Two soundings of one note at a receiver that sounds a key of a channel once: one note-on, and one write moves it.
    let mut joined = key_table(NoteIdentity::ChannelAndKey);
    assert_eq!(melo_realtime_projector_project(&mut joined, lattice_note(1, 68, -20.5, 6), &mut records), Ok(2));
    assert_eq!(melo_realtime_projector_project(&mut joined, lattice_note(2, 68, -20.5, 6), &mut records), Ok(0));
    assert_eq!(change(&mut joined, 2, 5.0, &mut records), Ok(1));
    assert_eq!(change(&mut joined, 1, 5.0, &mut records), Ok(0));

    // A receiver whose held notes do not follow the table is not sent a change.
    let mut fixed = melo_realtime_projector_prepare(policy(
        RealtimeProjectorRoute::KeyTablePerAccidentalClass { held_notes_follow: false },
        NoteIdentity::NoteId,
    ));
    melo_realtime_projector_project(&mut fixed, lattice_note(1, 68, -20.5, 6), &mut records).unwrap();
    assert_eq!(change(&mut fixed, 1, 5.0, &mut records), Err(RealtimeProjectorError::HeldNotePitchChangeUnsupported));
}

#[test]
fn key_table_route_reset_forgets_what_sounds_and_keeps_what_the_tables_hold() {
    let mut projector = key_table(NoteIdentity::NoteId);
    let mut records = out();
    melo_realtime_projector_project(&mut projector, lattice_note(1, 68, -20.5, 6), &mut records).unwrap();
    assert_eq!(melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::reset(), &mut records), Ok(0));
    assert_eq!(projector.active_voice_count(), 0);
    // Nothing sounds on the key, so another offset is accepted and written.
    assert_eq!(melo_realtime_projector_project(&mut projector, lattice_note(2, 68, 41.0, 5), &mut records), Ok(2));
    melo_realtime_projector_project(&mut projector, RealtimeProjectorInput::reset(), &mut records).unwrap();
    // A reset sends nothing, so the receiver's table still holds 41 cents there.
    assert_eq!(melo_realtime_projector_project(&mut projector, lattice_note(3, 68, 41.0, 5), &mut records), Ok(1));
}

#[test]
fn key_table_route_checks_the_output_before_anything_changes() {
    let mut projector = key_table(NoteIdentity::NoteId);
    let mut short = [RealtimeProjectorRecord::default(); 1];
    assert_eq!(
        melo_realtime_projector_project(&mut projector, lattice_note(1, 68, -20.5, 6), &mut short),
        Err(RealtimeProjectorError::OutputTooSmall { needed: 2 })
    );
    let mut records = out();
    assert_eq!(melo_realtime_projector_project(&mut projector, lattice_note(1, 68, -20.5, 6), &mut records), Ok(2), "the table was not marked as written");
}

#[test]
fn a_key_table_write_is_not_a_midi_1_message_and_its_note_on_carries_the_channel() {
    use melo_api::melo_realtime_projector_midi1;
    let mut projector = key_table(NoteIdentity::NoteId);
    let mut records = out();
    melo_realtime_projector_project(&mut projector, lattice_note(1, 68, -20.5, 6), &mut records).unwrap();
    assert_eq!(melo_realtime_projector_midi1(&records[0]), Err(RealtimeProjectorError::NotAMidi1Message));
    let on = melo_realtime_projector_midi1(&records[1]).unwrap();
    // Note On on channel 3 (status 0x92), key 68, strength 0.8 -> velocity 102.
    assert_eq!(on.bytes[..usize::from(on.length)], [0x92, 68, 102]);
}
