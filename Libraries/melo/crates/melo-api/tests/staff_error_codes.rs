// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! A staff refusal is a code with named fields; its message is the sentence
//! `melo-staff` writes, without a Rust `Debug` wrapper (`KERN-003`).

use serde_json::{json, Value};

fn state() -> String {
    melo_api::diatonic_import_state_json("C".into(), 0, 4, 0).unwrap()
}

#[test]
fn a_note_class_outside_the_scope_is_refused_with_its_n_gen() {
    let error = melo_api::melo_staff_state_v1_notehead_class(18).unwrap_err();
    assert_eq!(error.code_text(), "theory.note_class.out_of_scope");
    assert_eq!(error.field("value"), Some(&json!(18)));
    assert_eq!(error.message(), "nGen = 18 is outside MeloPresto scope [-17, +17]");
}

#[test]
fn a_key_number_outside_the_midi_keys_is_not_refused() {
    let candidates: Value =
        serde_json::from_str(&melo_api::melo_staff_key_number_pitch_candidates_json(&state(), 128).unwrap()).unwrap();
    assert!(candidates.as_array().is_some_and(|candidates| candidates.iter().all(|c| c["key_number"] == 128)));
}

#[test]
fn an_unreadable_staff_request_carries_the_parser_position() {
    let error = melo_api::melo_staff_state_v1_validate_json("{").unwrap_err();
    assert_eq!(error.code_text(), "staff.request.unreadable");
    assert_eq!(error.field("line"), Some(&json!(1)));
    assert!(error.message().starts_with("A staff request needs a spelled initial reference"));
}

#[test]
fn a_pitch_name_no_spelling_can_reach_is_refused_with_its_letter_and_alteration() {
    let c4 = json!({"step": "C", "alter": 0, "octave": 4}).to_string();
    let error = melo_api::spelled_pitch_at_displacement_json(&c4, 0, 20).unwrap_err();
    assert_eq!(error.code_text(), "staff.pitch_name.spelling_out_of_range");
    assert_eq!(error.field("alter"), Some(&json!(3)));
    assert_eq!(error.message(), "Use a pitch letter A–G with at most a double accidental.");
}

#[test]
fn an_interval_expression_that_cannot_be_read_is_refused_with_its_text() {
    let at = json!({"numerator": 0, "denominator": 1});
    let configuration: Value =
        serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json().unwrap()).unwrap();
    let root = melo_api::melo_staff_default_reference_timeline_v1_json().unwrap();
    let before = melo_api::melo_staff_request_v3_json(
        &json!([{"at": at, "configuration": configuration}]).to_string(),
        &root,
        &at.to_string(),
    )
    .unwrap();
    let later = json!({"numerator": 4, "denominator": 1}).to_string();
    let after = melo_api::melo_staff_request_at_v3_json(&before, "[]", &later).unwrap();
    let error = melo_api::melo_staff_relative_key_editor_v3_json(&before, &after, &later, Some("bogus"), "melo-canonical-solfa").unwrap_err();
    assert_eq!(error.code_text(), "staff.interval.unreadable");
    assert_eq!(error.field("text"), Some(&json!("bogus")));
    assert_eq!(
        error.message(),
        "Enter an interval such as M6, -M6, or P8 + M6. Use integer multipliers for other intervals."
    );
}

/// A pitch name that is readable JSON but names no pitch is refused for its
/// reason, not as unreadable JSON (one code per reason).
#[test]
fn a_readable_pitch_name_that_names_no_pitch_is_refused_for_its_reason() {
    let c4 = json!({"step": "C", "alter": 0, "octave": 4}).to_string();
    let h4 = json!({"step": "H", "alter": 0, "octave": 4}).to_string();
    let error = melo_api::spelled_pitch_displacement_json(&h4, &c4).unwrap_err();
    assert_eq!(error.code_text(), "staff.pitch_name.spelling_out_of_range");
    assert_eq!(error.field("step"), Some(&json!("H")));
    assert_eq!(error.message(), "Use a pitch letter A–G with at most a double accidental.");
    let c2000 = json!({"step": "C", "alter": 0, "octave": 2000}).to_string();
    let error = melo_api::spelled_pitch_at_displacement_json(&c2000, 0, 0).unwrap_err();
    assert_eq!(error.code_text(), "staff.pitch_name.octave_no_frequency");
    let error = melo_api::spelled_pitch_displacement_json("{", &c4).unwrap_err();
    assert_eq!(error.code_text(), "staff.spelled_pitch.unreadable");
    assert_eq!(error.field("line"), Some(&json!(1)));
}

/// A staff's MOS embedding and an isotone staff are refused by the same
/// `dt-geometry` check, so they share one set of codes, with the values.
#[test]
fn a_staff_embedding_refusal_takes_the_isotone_lane_code_with_its_values() {
    let mut request: Value = serde_json::from_str(&state()).unwrap();
    request["configuration"]["embedding"] = json!({"large_steps": 4, "small_steps": 2});
    let error = melo_api::melo_staff_state_v1_validate_json(&request.to_string()).unwrap_err();
    assert_eq!(error.code_text(), "layout.isotone_lane.step_counts_not_coprime");
    assert_eq!(error.fields_json(), r#"{"large_steps":4,"small_steps":2}"#);
    assert_eq!(error.message(), "The MOS embedding's large and small step counts must have no common factor.");
    request["configuration"]["embedding"] = json!({"large_steps": 0, "small_steps": 2});
    let error = melo_api::melo_staff_state_v1_validate_json(&request.to_string()).unwrap_err();
    assert_eq!(error.code_text(), "layout.isotone_lane.step_count_zero");
    assert_eq!(error.fields_json(), r#"{"large_steps":0,"small_steps":2}"#);
}

/// The three messages that named "legacy" input say what is required instead.
#[test]
fn refusal_messages_say_what_is_required() {
    let error = melo_api::melo_staff_state_v1_validate_json("{").unwrap_err();
    assert_eq!(error.message(), "A staff request needs a spelled initial reference and its relative key changes: EOF while parsing an object at line 1 column 1");
    let error = melo_api::parse_song("{").unwrap_err();
    assert_eq!(error.code_text(), "song.document.unreadable");
    assert_eq!(error.message(), "The Song is not readable JSON of a format-4 Song: EOF while parsing an object at line 1 column 1");
    let xml = r#"<melo:initial-pitch xmlns:melo="urn:melopresto:musicxml:5" step="C" alter="0" octave="4"/>"#;
    let error = melo_api::melo_musicxml_reference_timeline_v5_json(xml).unwrap_err();
    assert_eq!(error.code_text(), "musicxml.element.unexpected");
    assert_eq!(error.message(), "The element must be melo:reference-timeline in the MeloPresto MusicXML version 5 namespace.");
}
