//! Empty defaults enclose their centred half-P8 minimum with ratio-lines.

const STATE: &str = r#"{"schema":"melostaff-request-v3","configuration":{"scale":["M2","m2","M2","M2","M2","m2","M2"],"collection_rotation":0,"mode_rotation":0,"generator_cents":700.0,"period_cents":1200.0,"embedding":{"large_steps":5,"small_steps":2},"extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"tonic_ambit":"tonic-bounded","schema":"melostaff-v3"},"reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},"at":{"numerator":0,"denominator":1},"initial_generator_cents":700.0,"initial_period_cents":1200.0,"tunings":[]}"#;

#[test]
fn empty_melody_json_frame_encloses_half_period_on_legacy_default() {
    let json = melo_api::melo_staff_state_v1_frame_json(STATE, r#"{"notes":[]}"#, "tonic-centered")
        .expect("empty melody frame");
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["schema"], "melo.frame.v2");
    assert_eq!(v["tonic_ambit"], "tonic-centered");
    assert_eq!(
        v["extent_lower"],
        serde_json::json!({"nPer": 1, "nGen": -2})
    );
    let segs = v["segments"].as_array().unwrap();
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0]["whole"], false);
    assert!(
        (segs[0]["lower_cents"].as_f64().unwrap() - 1200.0 * (9.0_f64 / 8.0).log2()).abs() < 1e-9
    );
    // The window's upper edge, tempered La at 900 cents, lies within the
    // Kernel's tempering snap of the La line (5/3, 884 cents), so the frame
    // ends on La rather than expanding a whole row to Ti (owner 2026-09-15).
    assert!(
        (segs[0]["upper_cents"].as_f64().unwrap() - 1200.0 * (5.0_f64 / 3.0).log2()).abs() < 1e-9
    );
}

#[test]
fn malformed_melody_json_is_still_rejected() {
    assert!(
        melo_api::melo_staff_state_v1_frame_json(STATE, r#"{"nope":[]}"#, "tonic-bounded").is_err()
    );
    assert!(
        melo_api::melo_staff_state_v1_frame_json(STATE, r#"{"notes":[]}"#, "not-a-token").is_err()
    );
}

#[test]
fn deleted_written_notes_keep_their_edit_session_frame() {
    let written = r#"{"notes":[{"nPer":1,"nGen":-2},{"nPer":2,"nGen":-2}]}"#;
    let retained = r#"{"retain_written_extent":true}"#;
    let before = melo_api::melo_staff_state_v1_frame_with_options_json(
        STATE,
        written,
        "tonic-bounded",
        retained,
    )
    .unwrap();
    let after = melo_api::melo_staff_state_v1_frame_with_options_json(
        STATE,
        r#"{"notes":[]}"#,
        "tonic-bounded",
        retained,
    )
    .unwrap();
    assert_eq!(
        before, after,
        "deleting every note must retain the written edit-session bounds until reload fitting"
    );
}

#[test]
fn empty_system_of_written_staff_keeps_its_bounds_in_banded_transport() {
    let plain: serde_json::Value = serde_json::from_str(
        &melo_api::melo_staff_state_v1_frame_with_options_json(
            STATE,
            r#"{"notes":[]}"#,
            "tonic-bounded",
            r#"{"retain_written_extent":true}"#,
        )
        .unwrap(),
    )
    .unwrap();
    let banded: serde_json::Value = serde_json::from_str(
        &melo_api::melo_staff_state_v1_frame_bands_json(
            STATE,
            r#"{"notes":[]}"#,
            "tonic-bounded",
            r#"{"retain_written_extent":true,"elide_empty_periods":true}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(banded["bands"][0]["segments"], plain["segments"]);
    assert_eq!(banded["bands"][0]["lower_cents"], 0.0);
    assert_eq!(banded["bands"][0]["upper_cents"], 1200.0);
}
