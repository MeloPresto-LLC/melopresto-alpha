//! Milestone 8 (octave-band elision): the JSON seam of the banded frame.
//! The unbanded op is untouched; the banded writer is additive and its
//! false-options band is the unbanded frame's segments, field for field.

const STATE: &str = r#"{"schema":"melostaff-request-v3","configuration":{"scale":["M2","m2","M2","M2","M2","m2","M2"],"collection_rotation":0,"mode_rotation":0,"generator_cents":700.0,"period_cents":1200.0,"embedding":{"large_steps":5,"small_steps":2},"extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"tonic_ambit":"tonic-bounded","schema":"melostaff-v3"},"reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},"at":{"numerator":0,"denominator":1},"initial_generator_cents":700.0,"initial_period_cents":1200.0,"tunings":[]}"#;

// Every existing frame fixture melody, by name (frame_derivation_contract
// + empty_frame_contract + the two-hand fixture).
const FIXTURES: [(&str, &str); 7] = [
    (
        "full_ambitus",
        r#"{"notes":[{"nPer":1,"nGen":-2},{"nPer":1,"nGen":-1},{"nPer":2,"nGen":-2},{"nPer":3,"nGen":-2}]}"#,
    ),
    (
        "la_mode_bounded",
        r#"{"notes":[{"nPer":0,"nGen":1},{"nPer":1,"nGen":1},{"nPer":1,"nGen":-1}]}"#,
    ),
    (
        "wide_melody",
        r#"{"notes":[{"nPer":-1,"nGen":1},{"nPer":2,"nGen":0}]}"#,
    ),
    (
        "near_boundary_promotion",
        r#"{"notes":[{"nPer":1,"nGen":-1},{"nPer":2,"nGen":-2}]}"#,
    ),
    (
        "narrow",
        r#"{"notes":[{"nPer":0,"nGen":0},{"nPer":-1,"nGen":2}]}"#,
    ),
    ("empty", r#"{"notes":[]}"#),
    (
        "two_hand",
        r#"{"notes":[{"nPer":-2,"nGen":0},{"nPer":-2,"nGen":1},{"nPer":2,"nGen":0},{"nPer":1,"nGen":3}]}"#,
    ),
];

#[test]
fn false_options_band_equals_the_unbanded_frame_for_every_fixture() {
    for (name, melody) in FIXTURES {
        let plain = melo_api::melo_staff_state_v1_frame_json(STATE, melody, "tonic-bounded")
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let banded = melo_api::melo_staff_state_v1_frame_bands_json(
            STATE,
            melody,
            "tonic-bounded",
            r#"{"elide_empty_periods":false}"#,
        )
        .unwrap_or_else(|error| panic!("{name}: {error}"));
        let p: serde_json::Value = serde_json::from_str(&plain).unwrap();
        let b: serde_json::Value = serde_json::from_str(&banded).unwrap();
        assert_eq!(b["schema"], "melo.frame-bands.v1", "{name}");
        assert_eq!(b["bands"].as_array().unwrap().len(), 1, "{name}");
        assert_eq!(b["bands"][0]["segments"], p["segments"], "{name}");
        assert_eq!(b["omitted_period_count"], 0, "{name}");
        assert_eq!(b["extent_lower"], p["extent_lower"], "{name}");
        assert_eq!(b["tonic_ambit"], p["tonic_ambit"], "{name}");
        // Defaults: a missing min_band_periods reads as 1.
        assert_eq!(b["options"]["min_band_periods"], 1, "{name}");
    }
}

#[test]
fn two_hand_fixture_bands_and_omitted_count_reach_json() {
    let banded = melo_api::melo_staff_state_v1_frame_bands_json(
        STATE,
        FIXTURES[6].1,
        "tonic-bounded",
        r#"{"elide_empty_periods":true,"min_band_periods":1}"#,
    )
    .unwrap();
    let b: serde_json::Value = serde_json::from_str(&banded).unwrap();
    let bands = b["bands"].as_array().unwrap();
    assert_eq!(bands.len(), 2);
    assert_eq!(b["omitted_period_count"], 3);
    assert_eq!(bands[0]["lower_cents"], -2400.0);
    assert_eq!(bands[0]["upper_cents"], -1200.0);
    assert_eq!(bands[0]["tonic_label"]["label"], "C2");
    assert_eq!(bands[0]["label_period_index"], -2);
    assert_eq!(bands[1]["lower_cents"], 2400.0);
    assert_eq!(bands[1]["upper_cents"], 3600.0);
    assert_eq!(bands[1]["tonic_label"]["label"], "C6");
    assert_eq!(bands[1]["label_period_index"], 2);
}

#[test]
fn malformed_options_and_melodies_are_rejected() {
    assert!(melo_api::melo_staff_state_v1_frame_bands_json(
        STATE,
        r#"{"notes":[]}"#,
        "tonic-bounded",
        r#"{"elide_empty_periods":"yes"}"#
    )
    .is_err());
    assert!(melo_api::melo_staff_state_v1_frame_bands_json(
        STATE,
        r#"{"notes":[]}"#,
        "tonic-bounded",
        r#"{"elide_empty_periods":true,"min_band_periods":0}"#
    )
    .is_err());
    assert!(melo_api::melo_staff_state_v1_frame_bands_json(
        STATE,
        r#"{"nope":[]}"#,
        "tonic-bounded",
        r#"{}"#
    )
    .is_err());
    assert!(melo_api::melo_staff_state_v1_frame_bands_json(
        STATE,
        r#"{"notes":[]}"#,
        "not-a-token",
        r#"{}"#
    )
    .is_err());
}

#[test]
fn tonic_pitch_label_in_period_names_that_periods_octave() {
    let p0 = melo_api::melo_staff_state_v1_tonic_pitch_label_json(STATE).unwrap();
    let p0b = melo_api::melo_staff_state_v1_tonic_pitch_label_in_period_json(STATE, 0).unwrap();
    assert_eq!(p0, p0b);
    let low: serde_json::Value = serde_json::from_str(
        &melo_api::melo_staff_state_v1_tonic_pitch_label_in_period_json(STATE, -2).unwrap(),
    )
    .unwrap();
    assert_eq!(low["label"], "C2");
    assert_eq!(low["key_number"], 36);
    let high: serde_json::Value = serde_json::from_str(
        &melo_api::melo_staff_state_v1_tonic_pitch_label_in_period_json(STATE, 2).unwrap(),
    )
    .unwrap();
    assert_eq!(high["label"], "C6");
    assert!(melo_api::melo_staff_state_v1_tonic_pitch_label_in_period_json("{}", 0).is_err());
}
