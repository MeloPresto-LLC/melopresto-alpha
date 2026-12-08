// SPDX-License-Identifier: Apache-2.0
//! A score's Tone Diamond point travels with its staff configuration, and a
//! note's frequency on the staff is the frequency sound production gives it
//! (owner ruling 2026-11-14; owner decision 2026-11-17).
#![allow(non_snake_case)]
use serde_json::{json, Value};

fn temperament_text() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../Sounds/library/temperaments/syntonic.temperament.json"
    ))
    .unwrap()
}

fn configuration(generator: f64, point: Option<Value>) -> Value {
    let mut configuration: Value =
        serde_json::from_str(&melo_api::melo_staff_default_configuration_v3_json().unwrap()).unwrap();
    configuration["generator_cents"] = json!(generator);
    if let Some(point) = point {
        configuration["tone_diamond"] = point;
    }
    configuration
}

fn request(configuration: &Value, initial: Value) -> String {
    melo_api::melo_staff_request_v3_json(
        &json!([{"at":{"numerator":0,"denominator":1},"configuration":configuration}]).to_string(),
        &json!({"schema":"melostaff-reference-v1","initial":initial,"events":[]}).to_string(),
        &json!({"numerator":0,"denominator":1}).to_string(),
    )
    .unwrap()
}

#[test]
fn a_staff_note_sounds_at_the_frequency_sound_production_gives_it() {
    // Values a 32-bit float holds exactly, so the sound side's prepared
    // numbers equal the staff's.
    let temperament = melo_api::TemperamentData::from_json(&temperament_text()).unwrap();
    for (generator, x, y) in [(696.5, 60.0_f32, 40.0_f32), (700.0, 50.0, -80.0), (702.25, 25.0, 0.0)] {
        let staff = request(&configuration(generator, Some(json!({"x": x, "y": y}))), json!({"step":"A","alter":0,"octave":4}));
        let sound_state = melo_api::syntonic_realtime_snapshot(
            melo_api::DtTuningDto { period_cents: 1200.0, generator_cents: generator, reference_tone_hz: 440.0, tone_diamond_x: x, tone_diamond_y: y },
            1,
            11,
        )
        .unwrap();
        for (nPer, nGen) in [(0, 0), (0, 1), (1, -2), (-1, 2), (0, 3), (0, 4), (1, -3), (2, -6)] {
            let shown: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_note_sounding_pitch_json(&staff, nPer, nGen).unwrap()).unwrap();
            let sounded = melo_api::note_frequency(nPer, nGen, &sound_state, &temperament).unwrap();
            assert_eq!(shown["frequency_hz"].as_f64().unwrap().to_bits(), sounded.frequency_hz.to_bits(), "{generator} ({nPer}, {nGen})");
        }
    }
}

#[test]
fn staff_state_xml_carries_the_point_after_the_period_and_only_when_stated() {
    let mut stored = configuration(696.5784284662087, Some(json!({"x": 62.5, "y": -35.25})));
    stored["tonic_ambit"] = json!("tonic-bounded");
    for shared in [false, true] {
        let xml = melo_api::melo_musicxml_staff_configuration_v5_xml(&stored.to_string(), Some(1), shared).unwrap();
        assert!(xml.contains("</melo:period-cents>\n  <melo:tone-diamond x=\"62.5\" y=\"-35.25\"/>\n  <melo:embedding"), "{xml}");
        if !shared {
            let wrapped = xml.replacen("<melo:staff-state", "<melo:staff-state xmlns:melo=\"urn:melopresto:musicxml:5\"", 1);
            let back: Value = serde_json::from_str(&melo_api::melo_musicxml_staff_configuration_v5_json(&wrapped).unwrap()).unwrap();
            assert_eq!(back, stored);
            let outside = wrapped.replace("x=\"62.5\"", "x=\"10\"");
            assert!(melo_api::melo_musicxml_staff_configuration_v5_json(&outside).is_err());
            let extra = wrapped.replace("y=\"-35.25\"", "y=\"-35.25\" z=\"1\"");
            assert!(melo_api::melo_musicxml_staff_configuration_v5_json(&extra).is_err());
        }
    }
    let plain = configuration(700.0, None);
    let xml = melo_api::melo_musicxml_staff_configuration_v5_xml(&plain.to_string(), Some(1), false).unwrap();
    assert!(!xml.contains("tone-diamond"));
    let wrapped = xml.replacen("<melo:staff-state", "<melo:staff-state xmlns:melo=\"urn:melopresto:musicxml:5\"", 1);
    let back: Value = serde_json::from_str(&melo_api::melo_musicxml_staff_configuration_v5_json(&wrapped).unwrap()).unwrap();
    assert_eq!(back, plain);
    assert!(back.get("tone_diamond").is_none());
}

#[test]
fn a_point_outside_the_diamond_is_refused_where_a_configuration_is_stored() {
    for point in [json!({"x": 10.0, "y": 60.0}), json!({"x": 101.0, "y": 0.0}), json!({"x": 50.0}), json!({"x": 50.0, "y": 0.0, "z": 1.0})] {
        let refused = configuration(700.0, Some(point.clone()));
        assert!(melo_api::melo_staff_stored_configuration_v3_json(&refused.to_string()).is_err(), "{point}");
    }
    let stated = configuration(700.0, Some(json!({"x": 50.0, "y": 100.0})));
    let stored: Value = serde_json::from_str(&melo_api::melo_staff_stored_configuration_v3_json(&stated.to_string()).unwrap()).unwrap();
    assert_eq!(stored, stated);
}
