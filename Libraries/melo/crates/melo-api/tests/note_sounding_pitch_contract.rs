//! Milestone 7: the sounding-pitch JSON op. (The change panel's option list
//! moved to the Score bridge crate, `KERN-012`; its tests are there.)
const STATE: &str = r#"{"schema":"melostaff-request-v3","configuration":{"scale":["M2","m2","M2","M2","M2","m2","M2"],"collection_rotation":0,"mode_rotation":0,"generator_cents":700.0,"period_cents":1200.0,"embedding":{"large_steps":5,"small_steps":2},"extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"schema":"melostaff-v3"},"reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},"at":{"numerator":0,"denominator":1},"initial_generator_cents":700.0,"initial_period_cents":1200.0,"tunings":[]}"#;

// Milestone 7: the sounding-pitch JSON op — deterministic schema, the
// Kernel's numbers verbatim, the anchor as the FallbackAnchorV1 token.
#[test]
fn note_sounding_pitch_json_carries_the_kernel_answer() {
    let v: serde_json::Value = serde_json::from_str(
        &melo_api::melo_staff_state_v1_note_sounding_pitch_json(STATE, 1, -2).expect("op"),
    )
    .unwrap();
    assert_eq!(v["schema"], "melo.note-sounding-pitch.v2");
    assert_eq!(v["key_number"], 60);
    assert_eq!(v["reference_key_number"], 62);
    assert_eq!(v["anchor"], "explicit-reference");
    assert!(v.get("reference").is_none());
    for k in [
        "frequency_hz",
        "cents_offset",
        "reference_frequency_hz",
        "nPer",
        "nGen",
    ] {
        assert!(v.get(k).is_some(), "{k} present");
    }
    // The conventional key number has no upper limit: six periods above Re0 is 134.
    let far: serde_json::Value =
        serde_json::from_str(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(STATE, 6, 0).unwrap()).unwrap();
    assert_eq!(far["key_number"], 134);
}
