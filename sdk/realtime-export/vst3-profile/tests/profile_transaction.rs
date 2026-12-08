// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use melo_vst3::profile::KernelTuningProfileV1;
use melo_vst3_staff_profile::melo_staff_state_v1_vst3_profile_points_json;

const STATE: &str = r#"{"schema":"melostaff-request-v3","configuration":{
    "scale": ["M2","m2","M2","M2","M2","m2","M2"],
    "collection_rotation": 0, "mode_rotation": 0,
    "generator_cents": 700.0, "period_cents": 1200.0,
    "embedding": {"large_steps": 5, "small_steps": 2},
    "extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"schema":"melostaff-v3"},"reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},"at":{"numerator":0,"denominator":1},"initial_generator_cents":700.0,"initial_period_cents":1200.0,"tunings":[]}"#;

fn independent_points(state: &str, slot: u32, generation: u32, offset: u32) -> String {
    let metrics: serde_json::Value =
        serde_json::from_str(&melo_api::melo_staff_state_v1_staff_metrics_json(state).unwrap())
            .unwrap();
    let profile = KernelTuningProfileV1::new(
        1,
        0,
        melo_vst3::MIN_NPER_TRANSPORT,
        melo_vst3::MAX_NPER_TRANSPORT,
        -17,
        17,
        0,
        0,
        metrics["reference_frequency_hz"].as_f64().unwrap(),
        metrics["period_cents"].as_f64().unwrap() / 1200.0,
        metrics["generator_cents"].as_f64().unwrap() / 1200.0,
    )
    .unwrap();
    serde_json::to_string(&profile.parameter_points(slot, generation, offset).unwrap()).unwrap()
}

#[test]
fn the_700_cent_state_gives_the_kernel_profile_transaction() {
    let text = melo_staff_state_v1_vst3_profile_points_json(STATE, 1, 4294967295, 17).unwrap();
    let points: serde_json::Value = serde_json::from_str(&text).unwrap();
    let points = points.as_array().unwrap();
    assert_eq!(points.len(), 26);
    assert_eq!(points[0]["param_id"], 0x4A50_0100u32);
    assert_eq!(points[0]["normalized"], 0.000015258789066052714);
    assert_eq!(points[25]["param_id"], 0x4A50_0119u32);
    assert!(points.iter().all(|point| point["sample_offset"] == 17));
    assert_eq!(text, independent_points(STATE, 1, 4294967295, 17));
}

#[test]
fn a_696_cent_state_round_trips_its_numbers_exactly() {
    let state = STATE
        .replace(r#""generator_cents": 700.0"#, r#""generator_cents": 696.578"#)
        .replace(r#""initial_generator_cents":700.0"#, r#""initial_generator_cents":696.578"#);
    let text = melo_staff_state_v1_vst3_profile_points_json(&state, 0, 12, 480).unwrap();
    assert_eq!(text, independent_points(&state, 0, 12, 480));
    assert_ne!(
        text,
        melo_staff_state_v1_vst3_profile_points_json(STATE, 0, 12, 480).unwrap()
    );
}

#[test]
fn a_bad_state_is_refused_with_the_kernel_error() {
    let error = melo_staff_state_v1_vst3_profile_points_json("{}", 1, 1, 0).unwrap_err();
    assert_eq!(
        Err(error),
        melo_api::melo_staff_state_v1_staff_metrics_json("{}").map_err(String::from)
    );
}

#[test]
fn a_bad_slot_is_refused() {
    assert_eq!(
        melo_staff_state_v1_vst3_profile_points_json(STATE, 1000, 1, 0).unwrap_err(),
        "invalid VST3 profile transaction: InvalidSlot"
    );
}
