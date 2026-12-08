// SPDX-License-Identifier: Apache-2.0
//! Public request boundary: configuration edits retain the canonical timeline.

use serde_json::{json, Value};

#[test]
fn newly_authored_default_has_one_spelled_root_and_reference_free_configuration() {
    let configuration: Value = serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json().unwrap()).unwrap();
    let root: Value = serde_json::from_str(&melo_api::melo_staff_default_reference_timeline_v1_json().unwrap()).unwrap();
    assert_eq!(configuration["schema"], "melostaff-v3");
    assert_eq!(configuration["tonic_ambit"], "tonic-bounded");
    assert!(configuration.get("reference").is_none());
    assert_eq!(root["initial"], json!({"step":"D","alter":0,"octave":4}));
    let at = json!({"numerator":0,"denominator":1});
    let request = melo_api::melo_staff_request_v3_json(&json!([{"at":at,"configuration":configuration}]).to_string(),
                                                       &root.to_string(), &at.to_string()).unwrap();
    let label: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_tonic_pitch_label_json(&request).unwrap()).unwrap();
    assert_eq!(label["label"], "C4");
    assert!(root["events"].as_array().unwrap().is_empty());
}

#[test]
fn relative_interval_editor_previews_the_authored_source_context() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let after = request(generator);
        let mut before = after.clone();
        before["at"] = json!({"numerator": 0, "denominator": 1});
        let at = after["at"].to_string();
        let preview = |text: Option<&str>| -> Value {
            serde_json::from_str(&melo_api::melo_staff_relative_key_editor_v3_json(&before.to_string(), &after.to_string(), &at, text, "melo-canonical-solfa").unwrap()).unwrap()
        };
        let existing = preview(None);
        assert_eq!(existing["expression"], "M6");
        assert_eq!(existing["exists"], true);
        assert_eq!(existing["indicator"]["key_change"]["direction"], "up");
        assert_eq!(existing["interval"], json!({"nPer": -1, "nGen": 3}));
        assert_eq!(preview(Some("-M6"))["indicator"]["key_change"]["direction"], "down");
        let removed = preview(Some("P1"));
        assert!(removed["reference_timeline"]["events"].as_array().unwrap().is_empty());
        assert_eq!(removed["reference_timeline"]["initial"], after["reference_timeline"]["initial"]);
        let comma = preview(Some("7*M5 - 4*P8"));
        assert_eq!(comma["interval"], json!({"nPer": -4, "nGen": 7}));
        if generator == 4800.0 / 7.0 {
            assert_eq!(comma["indicator"]["key_change"]["direction"], "stationary");
            let stacks = comma["indicator"]["terrain"]["dot_stacks"].as_array().unwrap();
            assert_eq!(stacks.len(), 1, "coincident endpoints need one label row and one dot stack");
            assert_eq!(stacks[0]["members"].as_array().unwrap().len(), 2, "both authored identities survive");
        }
        // A key change has no default interval (owner decision 2026-11-17):
        // where no key change exists and none is stated, the reply states none.
        let unstated: Value = serde_json::from_str(&melo_api::melo_staff_relative_key_editor_v3_json(
            removed["source_state"].as_str().unwrap(), removed["destination_state"].as_str().unwrap(), &at, None, "melo-canonical-solfa").unwrap()).unwrap();
        assert_eq!(unstated["exists"], false);
        assert_eq!(unstated["interval"], Value::Null);
        assert_eq!(unstated["expression"], Value::Null);
        assert!(unstated.get("indicator").is_none());
        assert!(melo_api::melo_staff_relative_key_editor_v3_json(&before.to_string(), &after.to_string(), &at, Some("C4"), "melo-canonical-solfa").is_err());
        assert!(melo_api::melo_staff_relative_key_editor_v3_json(&after.to_string(), &after.to_string(), &at, Some("M6"), "melo-canonical-solfa").is_err());
    }
}

#[test]
fn relative_editor_preserves_intervals_beyond_the_named_note_classes() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let after = request(generator);
        let mut before = after.clone();
        before["at"] = json!({"numerator": 0, "denominator": 1});
        for expression in ["100*M5 - 57*P8", "57*P8 - 100*M5"] {
            let interval = melo_staff::parse_relative_interval(expression).unwrap();
            let preview: Value = serde_json::from_str(&melo_api::melo_staff_relative_key_editor_v3_json(
                &before.to_string(), &after.to_string(), &after["at"].to_string(), Some(expression), "melo-canonical-solfa").unwrap()).unwrap();
            assert_eq!(preview["interval"], serde_json::to_value(interval).unwrap());
            assert_eq!(preview["indicator"]["key_change"]["delta"], preview["interval"]);
            let endpoint = &preview["indicator"]["key_change"]["new_dot"];
            assert_eq!(endpoint["label"], format!("Do + ({})", melo_staff::relative_interval_text(interval)));
            assert_eq!(endpoint["notehead_token"], "conventional");
            // The interval expression starts from Do's label in the caller's pack.
            let slendro: Value = serde_json::from_str(&melo_api::melo_staff_relative_key_editor_v3_json(
                &before.to_string(), &after.to_string(), &after["at"].to_string(), Some(expression), "slendro").unwrap()).unwrap();
            assert_eq!(slendro["indicator"]["key_change"]["new_dot"]["label"], format!("Ji + ({})", melo_staff::relative_interval_text(interval)));
            let sound: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(
                preview["destination_state"].as_str().unwrap(), 0, 0).unwrap()).unwrap();
            assert_eq!(sound["nPer"], 0);
            assert_eq!(sound["nGen"], 0);
            assert!((-2..=2).contains(&sound["alter"].as_i64().unwrap()));
            let expected = 293.6647679174076 * 2.0_f64.powf((f64::from(interval.n_per) * 1200.0 + f64::from(interval.n_gen) * generator) / 1200.0);
            assert!((sound["frequency_hz"].as_f64().unwrap() - expected).abs() < 1e-8);
        }
    }
}

#[test]
fn relative_editor_creates_revises_and_removes_only_intervals() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let mut state = request(generator);
        let time = json!({"numerator": 15, "denominator": 16}).to_string();
        for interval in [json!({"nPer": -1, "nGen": 3}), json!({"nPer": 2, "nGen": -1}), json!({"nPer": 0, "nGen": 0})] {
            let root: Value = serde_json::from_str(&melo_api::melo_staff_relative_key_edit_v3_json(&state.to_string(), &time, &interval.to_string()).unwrap()).unwrap();
            assert_eq!(root["initial"], state["reference_timeline"]["initial"]);
            assert_eq!(root["events"][0], state["reference_timeline"]["events"][0]);
            if interval == json!({"nPer":0,"nGen":0}) {
                assert_eq!(root["events"].as_array().unwrap().len(), 1);
            } else { assert_eq!(root["events"][1]["interval"], interval); }
            state["reference_timeline"] = root;
        }
        for invalid in [json!({"pitch":"D4"}), json!({"nPer":0,"nGen":1,"pitch":"D4"})] {
            assert!(melo_api::melo_staff_relative_key_edit_v3_json(&state.to_string(), &time, &invalid.to_string()).is_err());
        }
        assert!(melo_api::melo_staff_relative_key_edit_v3_json(&state.to_string(), r#"{"numerator":0,"denominator":1}"#, r#"{"nPer":0,"nGen":1}"#).is_err());
    }
}

fn request(generator: f64) -> Value {
    json!({
        "schema": "melostaff-request-v3",
        "configuration": {
            "schema": "melostaff-v3",
            "scale": ["M2", "m2", "M2", "M2", "M2", "m2", "M2"],
            "collection_rotation": 0,
            "mode_rotation": 0,
            "generator_cents": generator,
            "period_cents": 1200.0,
            "embedding": {"large_steps": 5, "small_steps": 2},
            "extent": {"lower": {"nPer": 1, "nGen": -2}, "upper": {"nPer": 2, "nGen": -2}},
            "tonic_ambit": "tonic-bounded"
        },
        "reference_timeline": {
            "schema": "melostaff-reference-v1",
            "initial": {"step": "D", "alter": 0, "octave": 4},
            "events": [{"at": {"numerator": 7, "denominator": 8}, "interval": {"nPer": -1, "nGen": 3}}]
        },
        "at": {"numerator": 7, "denominator": 8},
        "initial_generator_cents": generator,
        "initial_period_cents": 1200.0,
        "tunings": []
    })
}

#[test]
fn source_matched_sound_and_read_only_legacy_boundary() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let state = request(generator).to_string();
        melo_api::melo_staff_state_v1_validate_json(&state).unwrap();
        let sound: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(&state, 0, 0).unwrap()).unwrap();
        let expected = 293.6647679174076 * 2.0_f64.powf((-1200.0 + 3.0 * generator) / 1200.0);
        assert!((sound["frequency_hz"].as_f64().unwrap() - expected).abs() < 1e-9);
        assert!(sound.get("reference").is_none());
    }
}

#[test]
fn conflicting_or_numeric_new_contract_input_is_rejected() {
    let mut state = request(700.0);
    state["reference_timeline"]["initial"] = json!({"key_number": 62});
    assert!(melo_api::melo_staff_state_v1_validate_json(&state.to_string()).is_err());
    state = request(700.0);
    state["configuration"]["reference"] = json!({"frequency-hz": {"hertz": 440.0}});
    assert!(melo_api::melo_staff_state_v1_validate_json(&state.to_string()).is_err());
    state = request(700.0);
    state["reference_timeline"]["events"][0]["pitch"] = json!({"step":"E","alter":0,"octave":4});
    assert!(melo_api::melo_staff_state_v1_validate_json(&state.to_string()).is_err());
}

#[test]
fn request_configuration_must_agree_with_the_tuning_at_its_exact_time() {
    let mut state = request(700.0);
    state["configuration"]["generator_cents"] = json!(720.0);
    assert!(melo_api::melo_staff_state_v1_validate_json(&state.to_string()).is_err());
    state["tunings"] = json!([{"at": {"numerator": 7, "denominator": 8}, "generator_cents": 720.0, "period_cents": 1200.0}]);
    melo_api::melo_staff_state_v1_validate_json(&state.to_string()).unwrap();
    // Every displacement from the sole Re0 reference uses the current tuning.
    let sound: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(&state.to_string(), 0, 1).unwrap()).unwrap();
    let expected = 293.6647679174076 * 2.0_f64.powf((-1200.0 + 4.0 * 720.0) / 1200.0);
    assert!((sound["frequency_hz"].as_f64().unwrap() - expected).abs() < 1e-9);
    state["at"] = json!({"numerator": 13, "denominator": 16});
    assert!(melo_api::melo_staff_state_v1_validate_json(&state.to_string()).is_err());
    state["configuration"]["generator_cents"] = json!(700.0);
    melo_api::melo_staff_state_v1_validate_json(&state.to_string()).unwrap();
    state["configuration"]["period_cents"] = json!(1199.0);
    assert!(melo_api::melo_staff_state_v1_validate_json(&state.to_string()).is_err());
    state = request(700.0);
    state["reference_timeline"]["events"][0]["interval"]["absolute_pitch"] = json!(64);
    assert!(melo_api::melo_staff_state_v1_validate_json(&state.to_string()).is_err());
}

#[test]
fn indicators_use_authored_intervals_including_coincident_changes() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let after = request(generator);
        let mut before = after.clone();
        before["at"] = json!({"numerator": 0, "denominator": 1});
        let indicator: Value = serde_json::from_str(&melo_api::melo_staff_change_indicator_v1_json(&before.to_string(), &after.to_string(), "melo-canonical-solfa").unwrap()).unwrap();
        assert_eq!(indicator["key_change"]["delta"], json!({"nPer": -1, "nGen": 3}));
        assert_eq!(indicator["key_change"]["direction"], "up");
    }
    for (generator, interval) in [(4800.0 / 7.0, json!({"nPer": -4, "nGen": 7})), (720.0, json!({"nPer": -3, "nGen": 5}))] {
        let mut after = request(generator);
        after["reference_timeline"]["events"][0]["interval"] = interval.clone();
        let mut before = after.clone();
        before["at"] = json!({"numerator": 0, "denominator": 1});
        let indicator: Value = serde_json::from_str(&melo_api::melo_staff_change_indicator_v1_json(&before.to_string(), &after.to_string(), "melo-canonical-solfa").unwrap()).unwrap();
        assert_eq!(indicator["key_change"]["delta"], interval);
        assert_eq!(indicator["key_change"]["direction"], "stationary");
        assert_eq!(indicator["kinds"], json!(["key"]));
    }
}

#[test]
fn indicator_comparisons_cannot_skip_events_or_mix_reference_histories() {
    let mut after = request(720.0);
    after["at"] = json!({"numerator": 1, "denominator": 1});
    after["initial_generator_cents"] = json!(700.0);
    after["tunings"] = json!([{"at": {"numerator": 7, "denominator": 8}, "generator_cents": 720.0, "period_cents": 1200.0}]);
    after["reference_timeline"]["events"].as_array_mut().unwrap().push(json!({"at": {"numerator":1,"denominator":1}, "interval":{"nPer":1,"nGen":-3}}));
    let mut before = after.clone();
    before["at"] = json!({"numerator":0,"denominator":1});
    before["configuration"]["generator_cents"] = json!(700.0);
    assert!(melo_api::melo_staff_change_indicator_v1_json(&before.to_string(), &after.to_string(), "melo-canonical-solfa").is_err());
    before = after.clone();
    before["at"] = json!({"numerator":7,"denominator":8});
    let indicator: Value = serde_json::from_str(&melo_api::melo_staff_change_indicator_v1_json(&before.to_string(), &after.to_string(), "melo-canonical-solfa").unwrap()).unwrap();
    assert_eq!(indicator["key_change"]["delta"], json!({"nPer":1,"nGen":-3}));
    assert_eq!(indicator["key_change"]["direction"], "down");
    after["reference_timeline"]["events"][0]["interval"] = json!({"nPer":0,"nGen":1});
    assert!(melo_api::melo_staff_change_indicator_v1_json(&before.to_string(), &after.to_string(), "melo-canonical-solfa").is_err());
}

#[test]
fn section_frames_and_songwide_analysis_resolve_embedded_reference_contexts() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let after = request(generator);
        let mut before = after.clone();
        before["at"] = json!({"numerator":0,"denominator":1});
        let sections = json!([
            {"state":before,"segments":[{"lower_cents":0.0,"upper_cents":1200.0,"whole":true}]},
            {"state":after,"segments":[{"lower_cents":0.0,"upper_cents":1200.0,"whole":true}]}
        ]);
        let frame: Value = serde_json::from_str(&melo_api::melo_staff_align_section_frames_json(&after.to_string(), &sections.to_string(), false).unwrap()).unwrap();
        assert!(!frame["bands"].as_array().unwrap().is_empty());
        let spans = json!([{ "state":before,"duration":1,"melody":{"notes":[{"nPer":1,"nGen":-2},{"nPer":2,"nGen":-2}]}}]);
        assert_eq!(melo_api::melo_staff_songwide_tonic_ambit_v1_json(&spans.to_string()).unwrap(), "\"tonic-bounded\"");
    }
}

#[test]
fn public_staff_operations_refuse_legacy_absolute_reference_authorities() {
    let config=melo_api::melo_staff_default_configuration_v3_json().unwrap();
    for reference in [json!("none"),json!({"reference-pitch":{"key_number":62}}),json!({"pitch-class":{"pitch_class":2}}),json!({"frequency-hz":{"hertz":293.6647679174076}})] {
        let mut raw:Value=serde_json::from_str(&config).unwrap();raw.as_object_mut().unwrap().remove("schema");raw["reference"]=reference;
        assert!(melo_api::melo_staff_state_v1_validate_json(&raw.to_string()).is_err());
        assert!(melo_api::melo_staff_state_v1_tonic_pitch_label_json(&raw.to_string()).is_err());
        assert!(melo_api::melo_staff_state_v1_retune_generator_json(&raw.to_string(),720.0).is_err());
    }
}
