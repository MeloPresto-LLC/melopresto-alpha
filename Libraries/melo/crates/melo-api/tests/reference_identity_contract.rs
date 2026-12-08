// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! `melo_staff_state_v1_reference_identity_json`: the Reference Pitch of a
//! resolved staff state, as the timeline's initial pitch name and the whole
//! periods and generators that the key changes up to the state's time have
//! added to it.

use serde_json::{json, Value};

fn time(numerator: i64, denominator: u64) -> Value {
    json!({"numerator": numerator, "denominator": denominator})
}

/// A staff state read at `at`, with the default configuration at the given
/// generator and a timeline from `initial` with the given key changes.
fn state(generator: f64, initial: Value, events: Value, at: Value) -> String {
    let mut configuration: Value = serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json().unwrap()).unwrap();
    configuration["generator_cents"] = json!(generator);
    let configurations = json!([{"at": time(0, 1), "configuration": configuration}]);
    let timeline = json!({"schema": "melostaff-reference-v1", "initial": initial, "events": events});
    melo_api::melo_staff_request_v3_json(&configurations.to_string(), &timeline.to_string(), &at.to_string()).unwrap()
}

fn identity(state: &str) -> Value {
    serde_json::from_str(&melo_api::melo_staff_state_v1_reference_identity_json(state).unwrap()).unwrap()
}

fn d4() -> Value {
    json!({"step": "D", "alter": 0, "octave": 4})
}

#[test]
fn a_state_with_no_key_change_has_no_displacement() {
    for generator in [700.0, 696.578, 720.0] {
        let reply = identity(&state(generator, d4(), json!([]), time(3, 1)));
        assert_eq!(reply, json!({"initial": d4(), "displacement": {"nPer": 0, "nGen": 0}}));
    }
}

#[test]
fn the_displacement_sums_the_key_changes_in_effect_at_the_state_time_only() {
    let events = json!([
        {"at": time(1, 4), "interval": {"nPer": -1, "nGen": 3}},
        {"at": time(3, 4), "interval": {"nPer": 3, "nGen": -5}},
        {"at": time(2, 1), "interval": {"nPer": 0, "nGen": 1}},
    ]);
    for (at, n_per, n_gen) in [
        (time(0, 1), 0, 0),
        (time(1, 8), 0, 0),
        (time(1, 4), -1, 3),
        (time(1, 2), -1, 3),
        (time(3, 4), 2, -2),
        (time(1, 1), 2, -2),
        (time(2, 1), 2, -1),
        (time(9, 1), 2, -1),
    ] {
        for generator in [700.0, 4800.0 / 7.0, 709.0] {
            let reply = identity(&state(generator, d4(), events.clone(), at.clone()));
            assert_eq!(reply["displacement"], json!({"nPer": n_per, "nGen": n_gen}), "at {at} generator {generator}");
            assert_eq!(reply["initial"], d4(), "the initial pitch name is the timeline's, whatever key changes exist");
        }
    }
}

#[test]
fn the_initial_pitch_name_is_the_timelines_whatever_its_spelling() {
    let events = json!([{"at": time(1, 1), "interval": {"nPer": 4, "nGen": -7}}]);
    for initial in [json!({"step": "B", "alter": -2, "octave": 1}), json!({"step": "F", "alter": 2, "octave": 7})] {
        let reply = identity(&state(696.578, initial.clone(), events.clone(), time(1, 1)));
        assert_eq!(reply, json!({"initial": initial, "displacement": {"nPer": 4, "nGen": -7}}));
    }
}

#[test]
fn a_state_that_is_not_a_staff_request_is_refused() {
    let error = melo_api::melo_staff_state_v1_reference_identity_json(r#"{"configuration":1}"#).unwrap_err();
    assert_eq!(error.code_text(), "staff.request.unreadable");
}
