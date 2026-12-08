// SPDX-License-Identifier: Apache-2.0
//! V5 persistence has one spelled root and configuration-only staff records.

use serde_json::json;

#[test]
fn reference_xml_preserves_spelling_exact_time_and_structural_coincidence() {
    let root = json!({"schema":"melostaff-reference-v1", "initial":{"step":"D","alter":-1,"octave":4},
        "events":[{"at":{"numerator":7,"denominator":8},"interval":{"nPer":-4,"nGen":7}},
                  {"at":{"numerator":15,"denominator":8},"interval":{"nPer":-3,"nGen":5}}]});
    let xml = melo_api::melo_musicxml_reference_timeline_v5_xml(&root.to_string()).unwrap();
    let wrapped = xml.replacen("<melo:reference-timeline>", "<melo:reference-timeline xmlns:melo=\"urn:melopresto:musicxml:5\">", 1);
    let roundtrip: serde_json::Value = serde_json::from_str(&melo_api::melo_musicxml_reference_timeline_v5_json(&wrapped).unwrap()).unwrap();
    assert_eq!(roundtrip, root);
    for invalid in [wrapped.replace(" n-gen=\"7\"", " n-gen=\"7\" pitch=\"D4\""),
        wrapped.replace("musicxml:5", "musicxml:4"),
        wrapped.replace("</melo:reference-timeline>", "<melo:initial-pitch step=\"C\" alter=\"0\" octave=\"4\"/></melo:reference-timeline>")] {
        assert!(melo_api::melo_musicxml_reference_timeline_v5_json(&invalid).is_err());
    }
    assert!(xml.contains("<melo:initial-pitch step=\"D\" alter=\"-1\" octave=\"4\"/>"));
    assert!(xml.contains("<melo:relative-key-change numerator=\"7\" denominator=\"8\" n-per=\"-4\" n-gen=\"7\"/>"));
    assert!(xml.contains("<melo:relative-key-change numerator=\"15\" denominator=\"8\" n-per=\"-3\" n-gen=\"5\"/>"));
    for forbidden in ["key-number", "frequency", "direction", "destination", "reference-pitch"] {
        assert!(!xml.contains(forbidden), "{forbidden}");
    }
    let mut invalid = root.clone();
    invalid["initial"] = json!({"key_number":61});
    assert!(melo_api::melo_musicxml_reference_timeline_v5_xml(&invalid.to_string()).is_err());
    invalid = root;
    invalid["events"][0]["pitch"] = json!("D4");
    assert!(melo_api::melo_musicxml_reference_timeline_v5_xml(&invalid.to_string()).is_err());
}

#[test]
fn configuration_xml_has_no_reference_and_preserves_exact_tuning() {
    let mut config = json!({"schema":"melostaff-v3", "scale":["M2","m2","M2","M2","M2","m2","M2"],
        "collection_rotation":0,"mode_rotation":0,"generator_cents":4800.0/7.0,"period_cents":1200.0,
        "embedding":{"large_steps":5,"small_steps":2},
        "extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"tonic_ambit":"tonic-bounded"});
    let xml = melo_api::melo_musicxml_staff_configuration_v5_xml(&config.to_string(), Some(2), false).unwrap();
    assert!(xml.starts_with("<melo:staff-state number=\"2\">"));
    assert!(xml.contains(&format!("<melo:generator-cents>{}</melo:generator-cents>",4800.0/7.0)));
    assert!(xml.contains("<melo:extent "));
    assert!(!xml.contains("reference"));
    let wrapped = xml.replacen("number=\"2\"", "number=\"2\" xmlns:melo=\"urn:melopresto:musicxml:5\"", 1);
    let roundtrip: serde_json::Value = serde_json::from_str(&melo_api::melo_musicxml_staff_configuration_v5_json(&wrapped).unwrap()).unwrap();
    assert_eq!(roundtrip, config);
    for invalid in [wrapped.replace("</melo:staff-state>", "<melo:reference><melo:none/></melo:reference></melo:staff-state>"),
        wrapped.replace("<melo:mode-rotation>0</melo:mode-rotation>", "<melo:mode-rotation>0</melo:mode-rotation><melo:mode-rotation>1</melo:mode-rotation>")] {
        assert!(melo_api::melo_musicxml_staff_configuration_v5_json(&invalid).is_err());
    }
    let shared = melo_api::melo_musicxml_staff_configuration_v5_xml(&config.to_string(), None, true).unwrap();
    assert!(!shared.contains("extent"));
    assert!(shared.contains("tonic-bounded"));
    assert!(melo_api::melo_musicxml_staff_configuration_v5_xml(&config.to_string(), Some(0), false).is_err());
    config["reference"] = json!({"reference-pitch":{"key_number":62}});
    assert!(melo_api::melo_musicxml_staff_configuration_v5_xml(&config.to_string(), None, false).is_err());
}
