// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! A score's Tone Diamond point travels with its staff configuration through
//! the Melo-Ready derivation, and every staff states the same point at each
//! moment (owner ruling 2026-11-14; owner decision 2026-11-17). Moved from
//! `melo-api` with the derivation.
use serde_json::{json, Value};

fn configuration(generator: f64, point: Option<Value>) -> Value {
    let mut configuration: Value =
        serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json().unwrap()).unwrap();
    configuration["generator_cents"] = json!(generator);
    if let Some(point) = point {
        configuration["tone_diamond"] = point;
    }
    configuration
}

fn derivation(voice: Option<Value>, keyboard: Option<Value>) -> Value {
    let mut voice_configuration = configuration(700.0, voice);
    voice_configuration["tonic_ambit"] = Value::Null;
    let mut keyboard_configuration = configuration(700.0, keyboard);
    keyboard_configuration["tonic_ambit"] = Value::Null;
    json!({"schema":"melopresto.melo-ready-derivation.v1",
      "reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},
      "staves":[
        {"id":"voice","number":1,"configurations":[{"at":{"numerator":0,"denominator":1},"configuration":voice_configuration}]},
        {"id":"keyboard","number":2,"configurations":[{"at":{"numerator":0,"denominator":1},"configuration":keyboard_configuration}]}],
      "notes":[
        {"id":"melody-c","staff_id":"voice","at":{"numerator":0,"denominator":1},"duration":{"numerator":1,"denominator":4},"pitch":{"step":"C","alter":0,"octave":4}},
        {"id":"melody-e","staff_id":"voice","at":{"numerator":1,"denominator":4},"duration":{"numerator":1,"denominator":4},"pitch":{"step":"E","alter":0,"octave":4}},
        {"id":"bass","staff_id":"keyboard","at":{"numerator":0,"denominator":1},"duration":{"numerator":1,"denominator":2},"pitch":{"step":"C","alter":0,"octave":2}}],
      "melody_note_ids":["melody-c","melody-e"],
      "ambit_reference":{"staff_id":"voice","at":{"numerator":0,"denominator":1}}
    })
}

#[test]
fn every_staff_states_the_same_point_at_each_moment() {
    let point = json!({"x": 50.0, "y": 60.0});
    let agreed: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_ready_derivation_v1_json(&derivation(Some(point.clone()), Some(point.clone())).to_string()).unwrap(),
    )
    .unwrap();
    let plain: Value = serde_json::from_str(&melo_musicxml_conversion::melo_ready_derivation_v1_json(&derivation(None, None).to_string()).unwrap()).unwrap();
    // E4 is pulled toward its just pitch above Re0; the derivation reports
    // the pulled pitch.
    let pulled = agreed["notes"][1]["sounding"]["frequency_hz"].as_f64().unwrap();
    let regular = plain["notes"][1]["sounding"]["frequency_hz"].as_f64().unwrap();
    assert!((1200.0 * (regular / pulled).log2()).abs() > 1.0);
    assert_eq!(agreed["staves"][0]["configurations"][0]["configuration"]["tone_diamond"], point);
    for (voice, keyboard) in [(Some(point.clone()), None), (Some(point.clone()), Some(json!({"x": 50.0, "y": 20.0}))), (None, Some(point))] {
        let error = melo_musicxml_conversion::melo_ready_derivation_v1_json(&derivation(voice, keyboard).to_string()).unwrap_err();
        assert_eq!(error, "Staves disagree on shared musical configuration");
    }
}
