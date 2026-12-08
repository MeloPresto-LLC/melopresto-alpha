// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Conventional key regions become one Reference Pitch timeline.
use serde_json::{json, Value};

fn regions(request: &Value) -> Value {
    serde_json::from_str(&melo_musicxml_conversion::melo_ready_diatonic_regions_v1_json(&request.to_string()).unwrap()).unwrap()
}

#[test]
fn source_key_labels_do_not_invent_octave_key_changes_for_relative_modes() {
    let request = json!({"schema":"melopresto.melo-ready-diatonic-regions.v1",
    "reference_register_policy":"preserve-opening-reference-octave",
    "generator_cents":696.5784284662087,"period_cents":1200.0,
    "regions":[
        {"id":"d-minor","at":{"numerator":0,"denominator":1},"tonic":{"step":"D","alter":0,"octave":4},"mode_rotation":5},
        {"id":"f-major","at":{"numerator":4,"denominator":1},"tonic":{"step":"F","alter":0,"octave":4},"mode_rotation":0},
        {"id":"d-minor-return","at":{"numerator":27,"denominator":4},"tonic":{"step":"D","alter":0,"octave":4},"mode_rotation":5}
    ]});
    let result: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_ready_diatonic_regions_v1_json(&request.to_string()).unwrap(),
    )
    .unwrap();
    assert_eq!(result["reference_timeline"]["events"], json!([]));
    assert_eq!(
        result["regions"][0]["reference_pitch"],
        result["regions"][1]["reference_pitch"]
    );
    assert_eq!(result["regions"][0]["mode_name"], "La");
    assert_eq!(result["regions"][1]["mode_name"], "Do");
}

#[test]
fn a_region_in_another_key_adds_one_relative_key_change_at_its_time() {
    let request = json!({"schema":"melopresto.melo-ready-diatonic-regions.v1",
    "reference_register_policy":"preserve-opening-reference-octave",
    "generator_cents":700.0,"period_cents":1200.0,
    "regions":[
        {"id":"c-major","at":{"numerator":0,"denominator":1},"tonic":{"step":"C","alter":0,"octave":4},"mode_rotation":0},
        {"id":"g-major","at":{"numerator":8,"denominator":2},"tonic":{"step":"G","alter":0,"octave":4},"mode_rotation":0},
        {"id":"g-la-mode","at":{"numerator":6,"denominator":1},"tonic":{"step":"G","alter":0,"octave":4},"mode_rotation":5}
    ]});
    let result = regions(&request);
    // C to G is one generator; the opening octave is kept. A mode change on
    // the same tonic G is also a key change: Do-mode G and La-mode G have
    // different Reference Pitches.
    assert_eq!(result["reference_timeline"]["events"][0], json!({"at":{"numerator":4,"denominator":1},"interval":{"nPer":0,"nGen":1}}));
    assert_eq!(result["reference_timeline"]["events"].as_array().unwrap().len(), 2);
    assert_eq!(result["regions"][1]["at"], json!({"numerator":4,"denominator":1}));
    assert_eq!(result["regions"][2]["mode_name"], "La");
    assert!(result["regions"][0]["configuration"].get("tonic_ambit").is_none());
}

#[test]
fn regions_refuse_a_late_start_repeated_identities_and_unordered_times() {
    let region = |id: &str, numerator: i64| json!({"id":id,"at":{"numerator":numerator,"denominator":1},"tonic":{"step":"C","alter":0,"octave":4},"mode_rotation":0});
    for list in [json!([region("a", 1)]), json!([region("a", 0), region("a", 1)]), json!([region("a", 0), region("b", 2), region("c", 1)])] {
        let request = json!({"schema":"melopresto.melo-ready-diatonic-regions.v1","reference_register_policy":"preserve-opening-reference-octave",
            "generator_cents":700.0,"period_cents":1200.0,"regions":list});
        assert!(melo_musicxml_conversion::melo_ready_diatonic_regions_v1_json(&request.to_string()).is_err());
    }
}
