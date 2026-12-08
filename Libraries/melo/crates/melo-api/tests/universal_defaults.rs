// SPDX-License-Identifier: Apache-2.0
//! `KERN-009`: universal defaults are declared once, in `melo-defaults`, and
//! what `melo-api` offers for a new instrument or a new staff is read from it.

use serde_json::Value;

/// An app reads the whole table through one function (owner decision 2026-11-19).
#[test]
fn an_app_reads_the_whole_table_through_one_function() {
    let text = melo_api::universal_defaults_json();
    assert_eq!(
        text,
        r#"{"fingertip_width_mm":18.0,"fingertip_width_min_mm":8.0,"fingertip_width_max_mm":30.0,"concert_pitch_a4_hz":440.0,"new_staff_reference_pitch":{"step":"D","alter":0,"octave":4},"new_staff_generator_cents":700.0,"new_staff_tonic_ambit":"tonic-bounded"}"#
    );
    let table: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(table["fingertip_width_mm"], melo_defaults::FINGERTIP_WIDTH_MM);
    assert_eq!(table["fingertip_width_min_mm"], melo_defaults::FINGERTIP_WIDTH_MIN_MM);
    assert_eq!(table["fingertip_width_max_mm"], melo_defaults::FINGERTIP_WIDTH_MAX_MM);
    assert_eq!(table["concert_pitch_a4_hz"], melo_defaults::CONCERT_PITCH_A4_HZ);
    let pitch = melo_defaults::NEW_STAFF_REFERENCE_PITCH;
    assert_eq!(table["new_staff_reference_pitch"]["step"], pitch.step.to_string());
    assert_eq!(table["new_staff_reference_pitch"]["alter"], pitch.alter);
    assert_eq!(table["new_staff_reference_pitch"]["octave"], pitch.octave);
    assert_eq!(table["new_staff_generator_cents"], melo_defaults::NEW_STAFF_GENERATOR_CENTS);
    assert_eq!(table["new_staff_tonic_ambit"], melo_defaults::NEW_STAFF_TONIC_AMBIT);
    // Every entry of the table is in the reply and nothing else is.
    assert_eq!(table.as_object().unwrap().len(), 7);
}

#[test]
fn the_fingertip_width_limits_of_a_layout_are_the_table_entries() {
    let layout = |width: f64| melo_api::whobawi_pane_layout_json(1000.0, 700.0, 4.0, width, false, 0, 0);
    assert!(layout(melo_defaults::FINGERTIP_WIDTH_MIN_MM).is_ok());
    assert!(layout(melo_defaults::FINGERTIP_WIDTH_MAX_MM).is_ok());
    assert!(layout(melo_defaults::FINGERTIP_WIDTH_MIN_MM - 0.1).is_err());
    assert!(layout(melo_defaults::FINGERTIP_WIDTH_MAX_MM + 0.1).is_err());
}

#[test]
fn a_new_staff_starts_from_the_table_entries() {
    let pitch = melo_defaults::NEW_STAFF_REFERENCE_PITCH;
    let root: Value = serde_json::from_str(&melo_api::melo_staff_default_reference_timeline_v1_json().unwrap()).unwrap();
    assert_eq!(root["initial"]["step"], pitch.step.to_string());
    assert_eq!(root["initial"]["alter"], pitch.alter);
    assert_eq!(root["initial"]["octave"], pitch.octave);
    let configuration: Value = serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json().unwrap()).unwrap();
    assert_eq!(configuration["generator_cents"], melo_defaults::NEW_STAFF_GENERATOR_CENTS);
    assert_eq!(configuration["tonic_ambit"], melo_defaults::NEW_STAFF_TONIC_AMBIT);
}

#[test]
fn a_conventional_pitch_name_gets_its_frequency_from_concert_pitch() {
    let a4 = melo_staff::SpelledPitch::new('A', 0, 4).unwrap();
    assert_eq!(a4.frequency_hz(), melo_defaults::CONCERT_PITCH_A4_HZ);
}
