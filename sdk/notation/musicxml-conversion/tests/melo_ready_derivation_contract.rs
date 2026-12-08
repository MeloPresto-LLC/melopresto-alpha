// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use serde_json::{json, Value};

fn standalone(fragment: &str) -> String {
    let end = fragment.find('>').unwrap();
    format!(
        "{} xmlns:melo=\"urn:melopresto:musicxml:5\"{}",
        &fragment[..end],
        &fragment[end..]
    )
}

fn input(generator: f64) -> Value {
    let mut configuration: Value =
        serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json().unwrap())
            .unwrap();
    configuration["generator_cents"] = json!(generator);
    configuration["tonic_ambit"] = Value::Null;
    json!({"schema":"melopresto.melo-ready-derivation.v1",
      "reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},
      "staves":[
        {"id":"voice","number":1,"configurations":[{"at":{"numerator":0,"denominator":1},"configuration":configuration}]},
        {"id":"keyboard","number":2,"configurations":[{"at":{"numerator":0,"denominator":1},"configuration":configuration}]}],
      "notes":[
        {"id":"melody-c","staff_id":"voice","at":{"numerator":0,"denominator":1},"duration":{"numerator":1,"denominator":4},"pitch":{"step":"C","alter":0,"octave":4}},
        {"id":"melody-e","staff_id":"voice","at":{"numerator":1,"denominator":4},"duration":{"numerator":1,"denominator":4},"pitch":{"step":"E","alter":0,"octave":4}},
        {"id":"bass","staff_id":"keyboard","at":{"numerator":0,"denominator":1},"duration":{"numerator":1,"denominator":2},"pitch":{"step":"C","alter":0,"octave":2}}],
      "melody_note_ids":["melody-c","melody-e"],
      "ambit_reference":{"staff_id":"voice","at":{"numerator":0,"denominator":1}}
    })
}

#[test]
fn wide_melody_keeps_every_pitch_and_receives_an_ambit() {
    let mut request = input(700.0);
    request["notes"][1]["pitch"]["octave"] = json!(7);
    let result: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).unwrap()).unwrap();
    assert_eq!(result["notes"].as_array().unwrap().len(), 3);
    assert_eq!(result["tonic_ambit"], "tonic-centered");
    assert_eq!(result["staves"][0]["configurations"][0]["extent_pitches"]["upper"]["octave"], 7);
    request["melody_note_ids"] = json!([]);
    assert!(melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).is_err());
}

#[test]
fn notation_oracle_reports_source_derived_vertical_positions_and_shapes() {
    let result: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_ready_derivation_v1_json(&input(700.0).to_string()).unwrap(),
    ).unwrap();
    assert_eq!(result["notes"][0]["notation"]["cents_above_extent_lower"], 0.0);
    assert_eq!(result["notes"][1]["notation"]["cents_above_extent_lower"], 400.0);
    assert_eq!(result["notes"][1]["notation"]["notehead"], "conventional");
}

#[test]
fn silent_spans_use_selected_source_ranges_and_export_exact_boundary_spellings() {
    let mut request = input(700.0);
    let configuration = request["staves"][1]["configurations"][0]["configuration"].clone();
    request["staves"][1]["configurations"].as_array_mut().unwrap().push(json!({
        "at":{"numerator":1,"denominator":2},"configuration":configuration}));
    request["staves"][1]["empty_span_range"] = json!({"low_key":41,"high_key":60,"vocal_role":"bass"});
    let result: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).unwrap()).unwrap();
    let states = &result["staves"][1]["configurations"];
    assert_eq!(states[0]["extent_pitches"]["lower"], json!({"step":"C","alter":0,"octave":2,"anchor":"explicit-reference"}));
    assert_eq!(states[1]["configuration"]["extent"], json!({"lower":{"nPer":-1,"nGen":0},"upper":{"nPer":-1,"nGen":0}}));
    assert_eq!(states[1]["extent_pitches"]["lower"], json!({"step":"D","alter":0,"octave":3,"anchor":"explicit-reference"}));
    request["staves"][1]["empty_span_range"]["vocal_role"] = json!("invented");
    assert!(melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).is_err());
}

#[test]
fn complete_derivations_use_explicit_melody_and_kernel_owned_staff_extents() {
    for generator in [700.0, 696.5784284662087, 4800.0 / 7.0, 720.0] {
        let request = input(generator);
        let result: Value = serde_json::from_str(
            &melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).unwrap(),
        )
        .unwrap();
        assert_eq!(result["notes"].as_array().unwrap().len(), 3);
        assert_ne!(
            result["staves"][0]["configurations"][0]["configuration"]["extent"],
            result["staves"][1]["configurations"][0]["configuration"]["extent"]
        );
        let ambit = &result["tonic_ambit"];
        assert!(ambit == "tonic-bounded" || ambit == "tonic-centered");
        for staff in result["staves"].as_array().unwrap() {
            assert_eq!(
                &staff["configurations"][0]["configuration"]["tonic_ambit"],
                ambit
            );
            let xml = staff["configurations"][0]["xml"].as_str().unwrap();
            assert!(xml.starts_with("<melo:staff-state"));
            assert!(!xml.contains("reference-pitch"));
            melo_api::melo_musicxml_staff_configuration_v5_json(&standalone(xml)).unwrap();
        }
        melo_api::melo_musicxml_reference_timeline_v5_json(&standalone(
            result["reference_xml"].as_str().unwrap(),
        ))
        .unwrap();
        let notes = result["notes"].as_array().unwrap();
        assert_eq!(
            notes[0]["projection"]["nGen"],
            notes[2]["projection"]["nGen"]
        );
        assert_eq!(
            notes[0]["projection"]["nPer"].as_i64().unwrap()
                - notes[2]["projection"]["nPer"].as_i64().unwrap(),
            2
        );
    }
}

#[test]
fn refuse_missing_melody_duplicate_ids_unknown_staff_and_conflicting_shared_tuning() {
    for case in 0..4 {
        let mut request = input(700.0);
        match case {
            0 => request["melody_note_ids"] = json!([]),
            1 => request["notes"][1]["id"] = json!("melody-c"),
            2 => request["notes"][0]["staff_id"] = json!("absent"),
            _ => {
                request["staves"][1]["configurations"][0]["configuration"]["generator_cents"] =
                    json!(720.0)
            }
        }
        assert!(
            melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).is_err(),
            "case {case}"
        );
    }
}

#[test]
fn equal_sound_does_not_close_a_non_toroidal_reference_path() {
    let mut request = input(700.0);
    request["reference_timeline"]["events"] = json!([
        {"at":{"numerator":1,"denominator":4},"interval":{"nPer":7,"nGen":-12}},
        {"at":{"numerator":1,"denominator":2},"interval":{"nPer":-7,"nGen":12}}
    ]);
    for staff in request["staves"].as_array_mut().unwrap() {
        let config = staff["configurations"][0]["configuration"].clone();
        staff["configurations"].as_array_mut().unwrap().extend([
            json!({"at":{"numerator":1,"denominator":4},"configuration":config}),
            json!({"at":{"numerator":1,"denominator":2},"configuration":config}),
        ]);
    }
    let result: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).unwrap(),
    )
    .unwrap();
    let states = &result["staves"][0]["configurations"];
    assert_ne!(
        states[0]["reference_identity"],
        states[1]["reference_identity"]
    );
    assert_eq!(
        states[0]["reference_identity"],
        states[2]["reference_identity"]
    );
    assert_eq!(
        states[1]["reference_identity"]["displacement"],
        json!({"nPer":7,"nGen":-12})
    );
}

#[test]
fn analytical_pitch_queries_do_not_expand_the_source_staff_extent() {
    let mut request = input(696.5784284662087);
    let before: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).unwrap(),
    )
    .unwrap();
    request["queries"] = json!([{"id":"declared-root", "staff_id":"voice",
        "at":{"numerator":0,"denominator":1}, "pitch":{"step":"C","alter":0,"octave":1}}]);
    let after: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).unwrap(),
    )
    .unwrap();
    assert_eq!(before["staves"], after["staves"]);
    assert_eq!(before["tonic_ambit"], after["tonic_ambit"]);
    assert_eq!(
        after["queries"][0]["projection"]["nGen"],
        before["notes"][0]["projection"]["nGen"]
    );
    assert!(
        after["queries"][0]["sounding"]["frequency_hz"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert!(after["staves"][0]["configurations"][0]["mode_name"]
        .as_str()
        .is_some());
}

#[test]
fn source_notation_expectations_include_the_selected_mode_indicator() {
    let mut request = input(700.0);
    for staff in request["staves"].as_array_mut().unwrap() {
        let mut configuration = staff["configurations"][0]["configuration"].clone();
        configuration["mode_rotation"] = json!(5);
        staff["configurations"].as_array_mut().unwrap().push(
            json!({"at":{"numerator":1,"denominator":4},"configuration":configuration}),
        );
    }
    let result: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).unwrap(),
    ).unwrap();
    let states = &result["staves"][0]["configurations"];
    assert!(states[0]["indicator"].is_null());
    assert_eq!(states[1]["indicator"]["kinds"], json!(["mode"]));
    assert_eq!(states[1]["indicator"]["terrain"]["arrows"].as_array().unwrap().len(), 1);
}

#[test]
fn a_stated_vocal_role_is_checked_by_the_kernel_even_where_its_range_is_unused() {
    // The voice staff's spans all have notes, so its range is never used.
    let mut request = input(700.0);
    request["staves"][0]["empty_span_range"] = json!({"low_key":41,"high_key":60,"vocal_role":"invented"});
    assert_eq!(
        melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).unwrap_err(),
        "unknown vocal role \"invented\""
    );
    // A known role is accepted, and an unused range is not derived.
    request["staves"][0]["empty_span_range"] = json!({"low_key":90,"high_key":20,"vocal_role":"bass"});
    melo_musicxml_conversion::melo_ready_derivation_v1_json(&request.to_string()).unwrap();
}
