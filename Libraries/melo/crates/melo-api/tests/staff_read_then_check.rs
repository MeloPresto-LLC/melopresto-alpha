// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! A staff document is read in two steps (`melo_staff::CheckAfterReading`):
//! JSON of the wrong shape is `staff.*.unreadable` with the parser's
//! position; a well-shaped document holding a value the Kernel refuses gets
//! that value's own code, with the field `path` saying where it sits.

use serde_json::{json, Value};

fn request() -> Value {
    serde_json::from_str(&melo_api::diatonic_import_state_json("C".into(), 0, 4, 0).unwrap()).unwrap()
}

fn with(pointer: &str, value: Value) -> String {
    let mut request = request();
    *request.pointer_mut(pointer).unwrap() = value;
    request.to_string()
}

#[test]
fn an_impossible_pitch_name_inside_a_staff_request_is_refused_for_its_reason_and_place() {
    let error = melo_api::melo_staff_state_v1_validate_json(&with("/reference_timeline/initial/step", json!("H")))
        .unwrap_err();
    assert_eq!(error.code_text(), "staff.pitch_name.spelling_out_of_range");
    assert_eq!(error.fields_json(), r#"{"step":"H","alter":0,"path":"reference_timeline.initial"}"#);
    assert_eq!(error.message(), "Use a pitch letter A–G with at most a double accidental.");
}

#[test]
fn an_impossible_score_time_inside_a_staff_request_is_refused_for_its_reason_and_place() {
    let error = melo_api::melo_staff_configuration_v3_json(&with("/at", json!({"numerator": 1, "denominator": 0})))
        .unwrap_err();
    assert_eq!(error.code_text(), "staff.score_time.invalid");
    assert_eq!(error.fields_json(), r#"{"numerator":1,"denominator":0,"path":"at"}"#);
}

#[test]
fn a_zero_key_change_inside_a_staff_request_is_refused_for_its_reason_and_place() {
    let events = json!([{"at": {"numerator": 1, "denominator": 1}, "interval": {"nPer": 0, "nGen": 0}}]);
    let error = melo_api::melo_staff_configuration_v3_json(&with("/reference_timeline/events", events)).unwrap_err();
    assert_eq!(error.code_text(), "staff.key_change.zero_interval");
    assert_eq!(
        error.fields_json(),
        r#"{"at":{"denominator":1,"numerator":1},"path":"reference_timeline.events[0]"}"#
    );
}

#[test]
fn a_staff_request_of_the_wrong_shape_is_still_unreadable() {
    let error = melo_api::melo_staff_state_v1_validate_json(&with("/at/denominator", json!(-1))).unwrap_err();
    assert_eq!(error.code_text(), "staff.request.unreadable");
    assert!(error.field("line").is_some());
}

#[test]
fn a_value_refused_outside_a_document_has_no_path() {
    let c4 = json!({"step": "C", "alter": 0, "octave": 4}).to_string();
    let error = melo_api::spelled_pitch_at_displacement_json(&c4, 0, 20).unwrap_err();
    assert_eq!(error.code_text(), "staff.pitch_name.spelling_out_of_range");
    assert_eq!(error.field("path"), Some(&Value::Null));
}

#[test]
fn the_configuration_of_a_staff_request_is_read_from_a_staff_request_only() {
    let stored = melo_api::melo_staff_configuration_v3_json(&request().to_string()).unwrap();
    assert_eq!(stored, melo_api::melo_staff_stored_configuration_v3_json(&request()["configuration"].to_string()).unwrap());
    let error = melo_api::melo_staff_configuration_v3_json(&request()["configuration"].to_string()).unwrap_err();
    assert_eq!(error.code_text(), "staff.request.unreadable");
}
