// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use serde_json::{json, Value};

fn context(at: Value, curves: Value) -> Result<Value, String> {
    let configuration: Value = serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json()?).unwrap();
    let configurations = json!([{"at":{"numerator":0,"denominator":1},"configuration":configuration}]);
    let timeline = json!({"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},
        "events":[{"at":{"numerator":1,"denominator":4},"interval":{"nPer":7,"nGen":-12}}]});
    serde_json::from_str(&melo_api::melo_staff_request_with_trajectories_v3_json(
        &configurations.to_string(), &timeline.to_string(), &curves.to_string(), &at.to_string())?)
        .map_err(|error| error.to_string())
}

fn curve() -> Value {
    json!([{"start":{"numerator":0,"denominator":1},"end":{"numerator":1,"denominator":2},
        "generator_start_cents":700.0,"generator_end_cents":696.0,"interpolation":"linear"}])
}

#[test]
fn exact_time_curve_changes_tuning_without_folding_the_reference_path() {
    let opening = context(json!({"numerator":0,"denominator":1}), curve()).unwrap();
    let middle = context(json!({"numerator":1,"denominator":4}), curve()).unwrap();
    let ending = context(json!({"numerator":3,"denominator":4}), curve()).unwrap();
    assert_eq!(opening["configuration"]["generator_cents"], 700.0);
    assert_eq!(middle["configuration"]["generator_cents"], 698.0);
    assert_eq!(ending["configuration"]["generator_cents"], 696.0);
    assert_eq!(middle["reference_timeline"]["events"][0]["interval"], json!({"nPer":7,"nGen":-12}));
    let pitch: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(&middle.to_string(), 0, 0).unwrap()).unwrap();
    let mut ordinary = middle.clone();
    ordinary["reference_timeline"]["events"] = json!([]);
    let reference: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(&ordinary.to_string(), 0, 0).unwrap()).unwrap();
    let interval = 1200.0 * (pitch["frequency_hz"].as_f64().unwrap() / reference["frequency_hz"].as_f64().unwrap()).log2();
    assert!((interval - 24.0).abs() < 1e-8);
}

#[test]
fn cubic_curve_and_invalid_paths_use_the_existing_kernel_interpolator() {
    let mut cubic = curve();
    cubic[0]["interpolation"] = json!({"cubic-bezier":{"controls":[{"time":0.25,"value_cents":700.0},{"time":0.75,"value_cents":696.0}]}});
    let middle = context(json!({"numerator":1,"denominator":4}), cubic.clone()).unwrap();
    assert!((middle["configuration"]["generator_cents"].as_f64().unwrap() - 698.0).abs() < 1e-9);
    for defect in 0..4 {
        let mut bad = cubic.clone();
        match defect {
            0 => bad[0]["end"] = json!({"numerator":0,"denominator":1}),
            1 => bad[0]["generator_start_cents"] = json!(699.0),
            2 => { let overlapping = bad[0].clone(); bad.as_array_mut().unwrap().push(overlapping); },
            _ => bad[0]["interpolation"]["cubic-bezier"]["controls"][0]["time"] = json!(2.0),
        }
        assert!(context(json!({"numerator":1,"denominator":4}), bad).is_err(), "defect {defect}");
    }
}
