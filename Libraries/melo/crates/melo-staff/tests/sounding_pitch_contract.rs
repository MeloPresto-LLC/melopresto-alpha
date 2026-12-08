//! Milestone 7 (playback): the Kernel owns a note's SOUNDING pitch —
//! frequency, nearest MIDI key, residual cents — from its lattice identity
//! and the section's state (tuning + reference). Owner rulings 2026-08-17:
//! the reference is a Kernel fact per staff/section; an unpinned staff
//! uses the Kernel default Re0 = 62; the fork does no pitch arithmetic.
use melo_staff::*;
mod support;

fn base() -> MeloStaffStateV2 {
    support::state_from_configuration(r#"{"scale":["M2","m2","M2","M2","M2","m2","M2"],"collection_rotation":0,"mode_rotation":0,"generator_cents":700.0,"period_cents":1200.0,"embedding":{"large_steps":5,"small_steps":2},"extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"tonic_ambit":"tonic-bounded","schema":"melostaff-v3"}"#).unwrap()
}

fn hz_of_key(k: f64) -> f64 {
    440.0 * 2f64.powf((k - 69.0) / 12.0)
}

#[test]
fn unpinned_staff_sounds_from_the_kernel_default_reference() {
    let st = base();
    let re0 = st.note_sounding_pitch(0, 0, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!(re0.schema, "melo.note-sounding-pitch.v2");
    assert_eq!(re0.key_number, 62);
    assert!(re0.cents_offset.abs() < 1e-9);
    assert!((re0.frequency_hz - hz_of_key(62.0)).abs() < 1e-6);
    assert_eq!(re0.reference_key_number, 62);
    assert!((re0.reference_frequency_hz - hz_of_key(62.0)).abs() < 1e-6);
    assert_eq!(re0.anchor, FallbackAnchorV1::ExplicitReference);
    assert!(serde_json::to_value(&re0).unwrap().get("reference").is_none());
    // C4 = (1,-2): a period up and two fifths down = 1200 - 1400 = -200 from Re0.
    let c4 = st.note_sounding_pitch(1, -2, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!(c4.key_number, 60);
    assert!(c4.cents_offset.abs() < 1e-9);
    assert!((c4.frequency_hz - hz_of_key(60.0)).abs() < 1e-6);
    // E4 = (-1, 2): 2*700 - 1200 = 200 above Re0 -> 64. Across periods: E5, E3.
    assert_eq!(st.note_sounding_pitch(-1, 2, &dt_tuning::Dtf0JiMap::default()).unwrap().key_number, 64);
    assert_eq!(st.note_sounding_pitch(0, 2, &dt_tuning::Dtf0JiMap::default()).unwrap().key_number, 76);
    assert_eq!(st.note_sounding_pitch(-2, 2, &dt_tuning::Dtf0JiMap::default()).unwrap().key_number, 52);
}

#[test]
fn pinned_reference_pitch_moves_every_note() {
    // The M6 gate file's bar-2 section: reference 53 (Re0 = F3), mode La.
    let mut st = base();
    st.reference = support::reference(('F', 0, 3));
    st.mode_rotation = 5;
    let c4_identity = st.note_sounding_pitch(1, -2, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!(
        c4_identity.key_number, 51,
        "the C4 identity sounds Eb3 under reference 53"
    );
    assert!(c4_identity.cents_offset.abs() < 1e-9);
    assert!((c4_identity.frequency_hz - hz_of_key(51.0)).abs() < 1e-6);
    assert_eq!(c4_identity.anchor, FallbackAnchorV1::ExplicitReference);
    assert_eq!(c4_identity.reference_key_number, 53);
    assert!(serde_json::to_value(&c4_identity).unwrap().get("reference").is_none());
}

#[test]
fn spelled_reference_uses_its_explicit_octave() {
    for (pitch,key) in [(('A', 0, 3),57),(('A', 0, 4),69)] {
        let mut st = base(); st.reference=support::reference(pitch);
        assert_eq!(st.note_sounding_pitch(0,0, &dt_tuning::Dtf0JiMap::default()).unwrap().key_number,key);
    }
}

#[test]
fn relative_reference_keeps_exact_frequency_in_all_three_tunings() {
    for generator in [700.0,4800.0/7.0,720.0] {
        let mut st=base(); st.generator_cents=generator; st.reference=support::relative(generator,-1,3);
        let re=st.note_sounding_pitch(0,0, &dt_tuning::Dtf0JiMap::default()).unwrap();
        let expected=hz_of_key(62.0)*2_f64.powf((-1200.0+3.0*generator)/1200.0);
        assert!((re.frequency_hz-expected).abs()<1e-9);
        assert!((re.reference_frequency_hz-expected).abs()<1e-9);
        let cents=1200.0*(expected/hz_of_key(f64::from(re.key_number))).log2();
        assert!((re.cents_offset-cents).abs()<1e-8);
    }
}

#[test]
fn non_twelve_tet_generator_sounds_its_own_cents() {
    // 17-TET: generator 705.882352..., period 1200.
    let mut st = base();
    st.generator_cents = 1200.0 * 10.0 / 17.0;
    let g = st.generator_cents;
    // E4 = (-1, 2): 2g - 1200 above Re0 (62) = 211.76 cents above D4 -> 62 + 2.1176 keys.
    let e4 = st.note_sounding_pitch(-1, 2, &dt_tuning::Dtf0JiMap::default()).unwrap();
    let cents_above_re0 = 2.0 * g - 1200.0;
    let expected_hz = hz_of_key(62.0) * 2f64.powf(cents_above_re0 / 1200.0);
    assert!((e4.frequency_hz - expected_hz).abs() < 1e-6);
    assert_eq!(e4.key_number, 64);
    assert!(
        (e4.cents_offset - (cents_above_re0 - 200.0)).abs() < 1e-6,
        "{}",
        e4.cents_offset
    );
    // C4 = (1,-2): 1200 - 2g = -211.76 -> key 60 with -11.76 cents.
    let c4 = st.note_sounding_pitch(1, -2, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!(c4.key_number, 60);
    assert!(
        (c4.cents_offset - (1200.0 - 2.0 * g + 200.0)).abs() < 1e-6,
        "{}",
        c4.cents_offset
    );
    // A period up is exactly +12 keys, same cents.
    let c5 = st.note_sounding_pitch(2, -2, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!(c5.key_number, 72);
    assert!((c5.cents_offset - c4.cents_offset).abs() < 1e-9);
}

#[test]
fn half_key_rounds_upward_at_both_boundaries() {
    // Reference exactly a quarter tone above/below a key: an exact half key
    // rounds upward (Rust round(): half away from zero on the key number),
    // so the residual is -50, never +50.
    let mut st = base();
    st.generator_cents = 715.0;
    st.reference = support::relative(715.0, 6, -10);
    let re0 = st.note_sounding_pitch(0, 0, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!(re0.key_number, 63);
    assert!(
        (re0.cents_offset + 50.0).abs() < 1e-6,
        "{}",
        re0.cents_offset
    );
    assert!(re0.cents_offset.abs() <= 50.0 + 1e-9);
    // Just under the half rounds down (+49.99...).
    st.generator_cents = 715.001;
    st.reference = support::relative(715.001, 6, -10);
    let re0 = st.note_sounding_pitch(0, 0, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!(re0.key_number, 62);
    assert!(re0.cents_offset > 49.9 && re0.cents_offset < 50.0);
}

#[test]
fn the_conventional_key_number_has_no_lower_or_upper_limit() {
    let st = base();
    // (6, 0): six periods above Re0 = 62 + 72 = 134.
    assert_eq!(st.note_sounding_pitch(6, 0, &dt_tuning::Dtf0JiMap::default()).unwrap().key_number, 134);
    // (-6, 0): 62 - 72 = -10.
    assert_eq!(st.note_sounding_pitch(-6, 0, &dt_tuning::Dtf0JiMap::default()).unwrap().key_number, -10);
    // (5, 0) = 122 is fine.
    assert_eq!(st.note_sounding_pitch(5, 0, &dt_tuning::Dtf0JiMap::default()).unwrap().key_number, 122);
}

#[test]
fn invalid_state_and_out_of_scope_identity_are_errors() {
    let mut bad = base();
    bad.generator_cents = f64::NAN;
    assert!(bad.note_sounding_pitch(0, 0, &dt_tuning::Dtf0JiMap::default()).is_err());
    assert!(
        base().note_sounding_pitch(0, 40, &dt_tuning::Dtf0JiMap::default()).is_err(),
        "nGen outside the 35-class scope"
    );
}
