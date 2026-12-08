// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use serde_json::Value;

#[test]
fn stock_analysis_preserves_spelled_reference_without_numeric_authority() {
    for (step, alter, reference_step) in [('C', 1, 'D'), ('D', -1, 'E')] {
        let input = serde_json::json!({"schema":"melo.stock-musicxml-analysis.v1",
            "tonic":{"step":step.to_string(),"alter":alter,"octave":4},"mode_rotation":0,
            "melody":[{"step":step.to_string(),"alter":alter,"octave":4}],
            "pitches":[{"step":step.to_string(),"alter":alter,"octave":4}]});
        let output: Value = serde_json::from_str(&melo_musicxml_conversion::melo_stock_musicxml_analysis_v1_json(&input.to_string()).unwrap()).unwrap();
        assert_eq!(output["reference_timeline"]["initial"], serde_json::json!({"step":reference_step.to_string(),"alter":alter,"octave":4}));
        assert_eq!(output["configuration"]["schema"], "melostaff-v3");
        assert!(output.get("state").is_none());
        assert!(output["configuration"].get("reference").is_none());
    }
}

#[test]
fn stock_musicxml_analysis_derives_state_ambit_and_pitch_identities() {
    let request = r#"{
        "schema":"melo.stock-musicxml-analysis.v1",
        "tonic":{"step":"C","alter":0,"octave":4},
        "mode_rotation":0,
        "melody":[
            {"step":"C","alter":0,"octave":4},
            {"step":"E","alter":0,"octave":4},
            {"step":"G","alter":0,"octave":4},
            {"step":"C","alter":0,"octave":5}
        ],
        "pitches":[
            {"step":"B","alter":0,"octave":2},
            {"step":"C","alter":0,"octave":4},
            {"step":"E","alter":0,"octave":4},
            {"step":"G","alter":0,"octave":4}
        ]
    }"#;
    let output: Value = serde_json::from_str(
        &melo_musicxml_conversion::melo_stock_musicxml_analysis_v1_json(request).expect("analysis"),
    )
    .unwrap();
    assert_eq!(output["schema"], "melo.stock-musicxml-kernel-result.v2");
    assert_eq!(output["configuration"]["mode_rotation"], 0);
    assert_eq!(output["configuration"]["tonic_ambit"], "tonic-bounded");
    assert_eq!(output["tonic"]["label"], "C3");
    assert_eq!(
        output["configuration"]["extent"]["lower"]["nPer"],
        output["pitches"][0]["nPer"]
    );
    assert_eq!(
        output["configuration"]["extent"]["lower"]["nGen"],
        output["pitches"][0]["nGen"]
    );
    assert_eq!(
        output["configuration"]["extent"]["upper"]["nPer"],
        output["pitches"][3]["nPer"]
    );
    assert_eq!(
        output["configuration"]["extent"]["upper"]["nGen"],
        output["pitches"][3]["nGen"]
    );
    assert!(output["configuration"]["extent"].get("lower_do_register").is_none());
    assert!(output["configuration"]["extent"].get("period_count").is_none());
    assert_eq!(output["pitches"].as_array().unwrap().len(), 4);
    assert_eq!(output["pitches"][1]["nGen"], -2);
    assert_eq!(output["pitches"][2]["nGen"], 2);
    assert_eq!(output["pitches"][3]["nGen"], -1);
}

#[test]
fn stock_musicxml_analysis_rejects_unknown_fields_and_bad_modes() {
    let unknown = r#"{"schema":"melo.stock-musicxml-analysis.v1","tonic":{"step":"C","alter":0,"octave":4},"mode_rotation":0,"melody":[],"pitches":[],"surprise":true}"#;
    assert!(melo_musicxml_conversion::melo_stock_musicxml_analysis_v1_json(unknown).is_err());
    let bad_mode = r#"{"schema":"melo.stock-musicxml-analysis.v1","tonic":{"step":"C","alter":0,"octave":4},"mode_rotation":7,"melody":[],"pitches":[]}"#;
    assert!(melo_musicxml_conversion::melo_stock_musicxml_analysis_v1_json(bad_mode).is_err());
}

#[test]
fn stock_musicxml_analysis_rejects_extreme_octaves() {
    // JSON deserialization accepts any i32 octave; extreme values reaching
    // the conventional-entry arithmetic must surface as errors, never wrap
    // or panic (adversarial review 2026-08-25, conventional-entry cousin of
    // the key-number overflow family). Both routes: the tonic through
    // standard_diatonic_12tet_for_tonic, a melody pitch through
    // note_from_standard_pitch.
    for octave in ["2147483647", "-2147483648"] {
        let extreme_tonic = format!(
            r#"{{"schema":"melo.stock-musicxml-analysis.v1","tonic":{{"step":"C","alter":0,"octave":{octave}}},"mode_rotation":0,"melody":[],"pitches":[]}}"#
        );
        assert!(melo_musicxml_conversion::melo_stock_musicxml_analysis_v1_json(&extreme_tonic).is_err());
        let extreme_melody = format!(
            r#"{{"schema":"melo.stock-musicxml-analysis.v1","tonic":{{"step":"C","alter":0,"octave":4}},"mode_rotation":0,"melody":[{{"step":"C","alter":0,"octave":{octave}}}],"pitches":[]}}"#
        );
        assert!(melo_musicxml_conversion::melo_stock_musicxml_analysis_v1_json(&extreme_melody).is_err());
    }
}
