//! Milestone 5: JSON change-indicator op — Kernel model plus canonical-solfa
//! labels on every point, deterministic schema, no unauthorized fields.
const OLD: &str = r#"{"schema":"melostaff-request-v3","configuration":{"scale":["M2","m2","M2","M2","M2","m2","M2"],"collection_rotation":0,"mode_rotation":0,"generator_cents":700.0,"period_cents":1200.0,"embedding":{"large_steps":5,"small_steps":2},"extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"schema":"melostaff-v3"},"reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},"at":{"numerator":0,"denominator":1},"initial_generator_cents":700.0,"initial_period_cents":1200.0,"tunings":[]}"#;

fn with(mode: u32, coll: i32, interval: Option<(i32,i32)>) -> String {
    let mut value:serde_json::Value=serde_json::from_str(OLD).unwrap();
    value["configuration"]["mode_rotation"]=serde_json::json!(mode);
    value["configuration"]["collection_rotation"]=serde_json::json!(coll);
    value["at"]=serde_json::json!({"numerator":1,"denominator":1});
    if let Some((n_per,n_gen))=interval {
        value["reference_timeline"]["events"]=serde_json::json!([{"at":value["at"],"interval":{"nPer":n_per,"nGen":n_gen}}]);
    }
    value.to_string()
}

fn model(new: &str) -> serde_json::Value {
    let after:serde_json::Value=serde_json::from_str(new).unwrap();
    let mut before:serde_json::Value=serde_json::from_str(OLD).unwrap();
    before["reference_timeline"]=after["reference_timeline"].clone();
    serde_json::from_str(&melo_api::melo_staff_change_indicator_v1_json(&before.to_string(), new, "melo-canonical-solfa").expect("op")).unwrap()
}

#[test]
fn worked_example_json_carries_labels_and_trumps() {
    let m = model(&with(5, 0, Some((-1,3)))); // Owner worked example: Do-mode -> La-mode with new Do on preceding La
    assert_eq!(m["schema"], "melo.change-indicator.v2");
    assert_eq!(m["kinds"], serde_json::json!(["key", "mode"]));
    let t = &m["terrain"];
    assert_eq!(t["arrows"].as_array().unwrap().len(), 1);
    let a = &t["arrows"][0];
    assert_eq!(a["kind"], "key");
    assert_eq!(a["direction"], "up");
    assert_eq!(a["trumps"], "mode");
    assert_eq!(a["from"]["label"], "Do");
    assert_eq!(a["to"]["label"], "La");
    let ti: Vec<&str> = t["tonic_indicators"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["label"].as_str().unwrap())
        .collect();
    assert_eq!(ti, vec!["Do", "La"]);
    let dots: Vec<&str> = t["dot_stacks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| {
            s["members"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["label"].as_str().unwrap())
        })
        .collect();
    assert_eq!(dots, vec!["Do", "La"]);
    // Every point carries nGen, label, ordinate, period_offset and nothing else.
    for p in [&a["from"], &a["to"]] {
        let keys: Vec<&String> = p.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 4);
        for k in ["nGen", "label", "ordinate", "period_offset"] {
            assert!(p.get(k).is_some(), "{k}");
        }
    }
}

#[test]
fn parallel_minor_json_stack_is_labelled_with_parallel_minor_note_names() {
    let m = model(&with(0, -3, None));
    assert_eq!(m["kinds"], serde_json::json!(["scale"]));
    let labels: Vec<&str> = m["terrain"]["dot_stacks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| {
            s["members"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["label"].as_str().unwrap())
        })
        .collect();
    for name in ["Do", "Re", "Me", "Fa", "So", "Le", "Te"] {
        assert!(labels.contains(&name), "{name} in {labels:?}");
    }
    assert!(m["terrain"]["arrows"].as_array().unwrap().is_empty());
    assert_eq!(m["terrain"]["tonic_indicators"][0]["label"], "Do");
}

#[test]
fn same_state_json_is_empty_model() {
    let m = model(OLD);
    assert_eq!(m["kinds"], serde_json::json!([]));
    assert!(
        m.get("mode_change").is_none()
            && m.get("key_change").is_none()
            && m.get("scale_change").is_none()
    );
    assert!(m["terrain"]["arrows"].as_array().unwrap().is_empty());
}

#[test]
fn malformed_and_unrecoverable_inputs_are_errors() {
    assert!(melo_api::melo_staff_change_indicator_v1_json("{nope", OLD, "melo-canonical-solfa").is_err());
    let pc = r#"{"scale":["M2","m2","M2","M2","M2","m2","M2"],"collection_rotation":0,"mode_rotation":0,"generator_cents":700.0,"period_cents":1200.0,"embedding":{"large_steps":5,"small_steps":2},"extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"reference":{"pitch-class":{"pitch_class":2}}}"#;
    let pc2 = pc.replace("\"pitch_class\":2", "\"pitch_class\":9");
    assert!(melo_api::melo_staff_change_indicator_v1_json(pc, &pc2, "melo-canonical-solfa").is_err());
}

#[test]
fn points_are_labelled_in_the_callers_pack() {
    // Owner decision 2026-11-27: the application holds the current note-name
    // set; the same worked example in the Slendro pack reads Ji to Nem.
    let after: serde_json::Value = serde_json::from_str(&with(5, 0, Some((-1, 3)))).unwrap();
    let mut before: serde_json::Value = serde_json::from_str(OLD).unwrap();
    before["reference_timeline"] = after["reference_timeline"].clone();
    let slendro: serde_json::Value = serde_json::from_str(
        &melo_api::melo_staff_change_indicator_v1_json(&before.to_string(), &after.to_string(), "slendro").unwrap(),
    )
    .unwrap();
    assert_eq!(slendro["terrain"]["arrows"][0]["from"]["label"], "Ji");
    assert_eq!(slendro["terrain"]["arrows"][0]["to"]["label"], "Nem");
    let error = melo_api::melo_staff_change_indicator_v1_json(&before.to_string(), &after.to_string(), "no-such-pack").unwrap_err();
    assert!(error.to_string().contains("unknown note-label pack: no-such-pack"), "{error}");
    // A pack is checked even when nothing changes and no point is labelled.
    assert!(melo_api::melo_staff_change_indicator_v1_json(OLD, OLD, "no-such-pack").is_err());
}
