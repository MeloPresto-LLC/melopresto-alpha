// SPDX-License-Identifier: Apache-2.0
//! Persistence inputs assemble disposable contexts without duplicating anchors.
use serde_json::{json, Value};

fn configurations() -> Value {
    json!([{"at":{"numerator":0,"denominator":1},"configuration":{
        "schema":"melostaff-v3","scale":["M2","m2","M2","M2","M2","m2","M2"],
        "collection_rotation":0,"mode_rotation":0,"generator_cents":700.0,"period_cents":1200.0,
        "embedding":{"large_steps":5,"small_steps":2},
        "extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"tonic_ambit":"tonic-bounded"
    }}])
}

#[test]
fn configuration_timeline_resolves_exact_boundaries_and_extracts_only_configuration() {
    let root = json!({"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[{"at":{"numerator":7,"denominator":8},"interval":{"nPer":-1,"nGen":3}}]});
    let mut configs = configurations();
    for (numerator, denominator, generator) in [(7,8,4800.0/7.0),(15,16,720.0)] {
        let mut next = configs[0].clone();
        next["at"] = json!({"numerator":numerator,"denominator":denominator});
        next["configuration"]["generator_cents"] = json!(generator);
        configs.as_array_mut().unwrap().push(next);
    }
    for (numerator, denominator, generator) in [(0,1,700.0),(7,8,4800.0/7.0),(1,1,720.0)] {
        let at = json!({"numerator":numerator,"denominator":denominator});
        let context = melo_api::melo_staff_request_v3_json(&configs.to_string(), &root.to_string(), &at.to_string()).unwrap();
        let parsed: Value = serde_json::from_str(&context).unwrap();
        assert_eq!(parsed["configuration"]["generator_cents"], generator);
        assert_eq!(parsed["reference_timeline"], root);
        let stored: Value = serde_json::from_str(&melo_api::melo_staff_configuration_v3_json(&context).unwrap()).unwrap();
        assert_eq!(stored, parsed["configuration"]);
        assert!(stored.get("reference").is_none());
        assert!(stored.get("reference_timeline").is_none());
        if numerator != 0 {
            let sound: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(&context,0,0).unwrap()).unwrap();
            let expected = 293.6647679174076 * 2.0_f64.powf((-1200.0 + 3.0 * generator) / 1200.0);
            assert!((sound["frequency_hz"].as_f64().unwrap() - expected).abs() < 1e-9);
        }
    }
}

#[test]
fn malformed_configuration_histories_and_legacy_numeric_inputs_refuse() {
    let root = melo_api::melo_staff_default_reference_timeline_v1_json().unwrap();
    let initial: Value = serde_json::from_str(&root).unwrap();
    assert_eq!(initial["initial"], json!({"step":"D","alter":0,"octave":4}));
    let at = r#"{"numerator":0,"denominator":1}"#;
    for bad in [json!([]), json!([configurations()[0].clone(), configurations()[0].clone()])] {
        assert!(melo_api::melo_staff_request_v3_json(&bad.to_string(), &root, at).is_err());
    }
    let mut bad = configurations();
    bad[0]["configuration"]["reference"] = json!({"reference-pitch":{"key_number":62}});
    assert!(melo_api::melo_staff_request_v3_json(&bad.to_string(), &root, at).is_err());
    assert!(melo_api::melo_staff_configuration_v3_json(&bad[0]["configuration"].to_string()).is_err());
}

#[test]
fn stale_context_cannot_replace_the_owning_root_or_tuning_history() {
    let root = melo_api::melo_staff_default_reference_timeline_v1_json().unwrap();
    let at = r#"{"numerator":0,"denominator":1}"#;
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let mut configs = configurations();
        configs[0]["configuration"]["generator_cents"] = json!(generator);
        let context = melo_api::melo_staff_request_v3_json(&configs.to_string(), &root, at).unwrap();
        let parsed: Value = serde_json::from_str(&context).unwrap();
        assert_eq!(melo_api::melo_staff_same_context_v3(&context, &serde_json::to_string_pretty(&parsed).unwrap()), Ok(true));
        let mut other_root: Value = serde_json::from_str(&root).unwrap();
        other_root["initial"]["step"] = json!("E");
        let other = melo_api::melo_staff_request_v3_json(&configs.to_string(), &other_root.to_string(), at).unwrap();
        assert_eq!(melo_api::melo_staff_same_context_v3(&other, &context), Ok(false));
        let mut future = configs[0].clone();
        future["at"] = json!({"numerator":1,"denominator":1});
        future["configuration"]["generator_cents"] = json!(701.0);
        configs.as_array_mut().unwrap().push(future);
        let other = melo_api::melo_staff_request_v3_json(&configs.to_string(), &root, at).unwrap();
        assert_eq!(melo_api::melo_staff_same_context_v3(&other, &context), Ok(false));
        assert!(melo_api::melo_staff_same_context_v3(&parsed["configuration"].to_string(), &context).is_err());
    }
}
