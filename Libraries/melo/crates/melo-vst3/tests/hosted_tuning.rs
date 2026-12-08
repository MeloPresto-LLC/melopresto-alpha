// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! How one note's exact pitch travels to a hosted VST3 plug-in as VST3's own
//! note events, in the two forms unmodified plug-ins were measured to obey.

use melo_vst3::hosted::{
    hosted_note_off, hosted_note_on, hosted_pitch_update, HostedError, HostedEventKind, HostedTuningMode,
};
use melo_vst3::{cents_to_vst3_tuning_normalized, VST3_NOTE_EXPRESSION_TUNING_TYPE_ID};

#[test]
fn note_on_tuning_mode_puts_the_cents_in_the_note_on_field() {
    let batch = hosted_note_on(HostedTuningMode::NoteOnTuning, 7, 69, 50.0, 0.8).unwrap();
    let events = batch.as_slice();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, HostedEventKind::NoteOn);
    assert_eq!((events[0].note_id, events[0].key_number), (7, 69));
    assert_eq!(events[0].tuning_cents, 50.0);
    assert_eq!(events[0].velocity, 0.8);
}

#[test]
fn tuning_expression_mode_zeroes_the_field_and_states_the_whole_offset() {
    for cents in [50.0, -31.2, 0.0] {
        let batch = hosted_note_on(HostedTuningMode::TuningExpression, 7, 69, cents, 0.8).unwrap();
        let events = batch.as_slice();
        assert_eq!(events.len(), 2, "a note-on and its expression, zero cents included");
        assert_eq!(events[0].kind, HostedEventKind::NoteOn);
        assert_eq!(events[0].tuning_cents, 0.0, "the field is zero so the offset is never counted twice");
        assert_eq!(events[1].kind, HostedEventKind::NoteExpression);
        assert_eq!(events[1].note_id, 7);
        assert_eq!(events[1].expression_type_id, VST3_NOTE_EXPRESSION_TUNING_TYPE_ID);
        assert_eq!(events[1].expression_value, cents_to_vst3_tuning_normalized(cents));
    }
}

#[test]
fn two_notes_with_one_key_number_keep_their_own_note_ids() {
    let first = hosted_note_on(HostedTuningMode::NoteOnTuning, 1, 69, 0.0, 0.8).unwrap();
    let second = hosted_note_on(HostedTuningMode::NoteOnTuning, 2, 69, 50.0, 0.8).unwrap();
    assert_eq!(first.as_slice()[0].key_number, second.as_slice()[0].key_number);
    assert_ne!(first.as_slice()[0].note_id, second.as_slice()[0].note_id);
    assert_ne!(first.as_slice()[0].tuning_cents, second.as_slice()[0].tuning_cents);
}

#[test]
fn a_held_note_takes_a_new_pitch_only_through_the_expression() {
    let update = hosted_pitch_update(HostedTuningMode::TuningExpression, 7, 20.0).unwrap();
    assert_eq!(update.kind, HostedEventKind::NoteExpression);
    assert_eq!(update.expression_value, cents_to_vst3_tuning_normalized(20.0), "the whole offset, not a change");
    assert_eq!(
        hosted_pitch_update(HostedTuningMode::NoteOnTuning, 7, 20.0),
        Err(HostedError::HeldNotePitchChangeUnsupported),
        "the note-on field cannot move a sounding note"
    );
}

#[test]
fn note_off_names_the_note_by_its_id() {
    let off = hosted_note_off(7, 69);
    assert_eq!(off.kind, HostedEventKind::NoteOff);
    assert_eq!((off.note_id, off.key_number, off.tuning_cents), (7, 69, 0.0));
}

#[test]
fn values_no_plug_in_could_take_are_refused() {
    let mode = HostedTuningMode::NoteOnTuning;
    assert_eq!(hosted_note_on(mode, -1, 69, 0.0, 0.8), Err(HostedError::NoteIdMissing));
    assert_eq!(hosted_note_on(mode, 1, 128, 0.0, 0.8), Err(HostedError::KeyNumberOutOfRange));
    assert_eq!(hosted_note_on(mode, 1, 69, f64::NAN, 0.8), Err(HostedError::CentsOutOfRange));
    assert_eq!(hosted_note_on(mode, 1, 69, 0.0, 1.5), Err(HostedError::VelocityOutOfRange));
    assert_eq!(
        hosted_note_on(HostedTuningMode::TuningExpression, 1, 69, 12_500.0, 0.8),
        Err(HostedError::CentsOutOfRange),
        "beyond the expression's 12,000 cents each way"
    );
}
