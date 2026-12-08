// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Contract tests for the MeloPresto Synth VST3 adoption surface in `melo-api`:
//! the host-voice projection (Binding Requirement 4) and the lattice
//! note-expression transport (Binding Requirement 8) — bounds, discrete-step
//! encode/decode, the rejection rules, and the tracked conformance fixture
//! (`sdk/conformance/melo_lattice_note_expression_v1.json`, GEN-001: a stale
//! tracked file fails here).

use melo_api::{HostVoiceErrorDto, HostVoiceLatticeDto, HostVoiceStartDto, ModalEngine};
/// The three lists as the sound-library text the Kernel reads.
fn library_text(temperaments: &[&str], bodies: &[&str], sounds: &[&str]) -> String {
    let sounds = sounds
        .iter()
        .enumerate()
        .map(|(i, text)| serde_json::json!({"file_name": format!("{i}.melosound"), "text": text}))
        .collect::<Vec<_>>();
    serde_json::json!({"temperaments": temperaments, "bodies": bodies, "sounds": sounds}).to_string()
}

use melo_vst3::{
    lattice_coordinate_to_normalized, lattice_note_expression_bounds,
    lattice_note_expression_default_normalized, lattice_note_expression_fixture_json,
    normalized_to_lattice_coordinate, LATTICE_NOTE_EXPRESSION_STEP_TOLERANCE,
};

fn lib_dir() -> String {
    format!(
        "{}/../../../../Sounds/library",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// Reads the library directory (file-name order, `.json` / `.melosound` only) and builds the engine from the text.
fn load_library(lib_dir: impl AsRef<std::path::Path>) -> ModalEngine {
    let dir = lib_dir.as_ref();
    let texts = |sub: &str, ext: &str| -> Vec<String> {
        let mut paths: Vec<_> = std::fs::read_dir(dir.join(sub))
            .expect("read library subdirectory")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(ext))
            .collect();
        paths.sort();
        paths
            .iter()
            .map(|p| std::fs::read_to_string(p).expect("read library file"))
            .collect()
    };
    let (temperaments, bodies, sounds) = (
        texts("temperaments", "json"),
        texts("bodies", "json"),
        texts("sounds", "melosound"),
    );
    fn refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    ModalEngine::from_library_text(&library_text(&refs(&temperaments), &refs(&bodies), &refs(&sounds)))
        .expect("library loads")
}

fn engine() -> ModalEngine {
    let mut e = load_library(lib_dir());
    e.set_instrument("Capiano").expect("known instrument");
    e.set_sample_rate(48_000.0).expect("48 kHz is in range");
    e
}

// --- host voices through the front door ------------------------------------

#[test]
fn host_voices_start_query_retune_release_through_the_api() {
    let mut e = engine();
    let te = HostVoiceLatticeDto { nPer: 0, nGen: -4 };
    assert_eq!(
        e.host_voice_start(11, 220.0, 0.8, Some(te)),
        Ok(HostVoiceStartDto::Started)
    );
    assert_eq!(
        e.host_voice_start(11, 220.0, 0.8, None),
        Err(HostVoiceErrorDto::DuplicateActive(11))
    );
    let v = e.host_voice(11).expect("voice");
    assert_eq!(v.lattice, Some(te));
    assert_eq!(v.base_hz, 220.0);
    assert_eq!(v.sounding_hz, 220.0);

    e.host_voice_set_expression_cents(11, 100.0).unwrap();
    let v = e.host_voice(11).unwrap();
    assert!((v.sounding_hz - 220.0 * 2f32.powf(100.0 / 1200.0)).abs() < 1.0e-3);

    e.set_blue_axis(1.0).unwrap();
    let delta = e.blue_axis_delta_cents(-4);
    let v = e.host_voice(11).unwrap();
    let expected = 220.0 * 2f64.powf((100.0 + delta) / 1200.0);
    assert!(
        ((v.sounding_hz as f64) - expected).abs() < 1.0e-2,
        "expression and Blue Axis compose once: {} vs {expected}",
        v.sounding_hz
    );

    assert_eq!(
        e.host_voice_release(12),
        Err(HostVoiceErrorDto::NotFound(12))
    );
    e.host_voice_release(11).unwrap();
    assert!(e.host_voice(11).unwrap().releasing);
    assert_eq!(e.host_voice_count(), 1);
    e.all_voices_reset();
    assert_eq!(e.host_voice_count(), 0);
    assert_eq!(
        e.host_voice_start(
            13,
            220.0,
            0.8,
            Some(HostVoiceLatticeDto { nPer: 0, nGen: 18 })
        ),
        Err(HostVoiceErrorDto::LatticeOutOfScope)
    );
}

// --- lattice transport -------------------------------------------------------

#[test]
fn bounds_come_from_the_kernel_constants() {
    let b = lattice_note_expression_bounds();
    assert_eq!((b.nPer_min, b.nPer_max), (-64, 63));
    assert_eq!((b.nGen_min, b.nGen_max), (-17, 17));
    assert_eq!(b.nPer_step_count(), 127);
    assert_eq!(b.nGen_step_count(), 34);
    assert_eq!(
        lattice_note_expression_default_normalized(b.nGen_min, b.nGen_max),
        Some(0.5)
    );
    assert_eq!(
        lattice_note_expression_default_normalized(b.nPer_min, b.nPer_max),
        Some(64.0 / 127.0)
    );
}

#[test]
fn every_in_range_coordinate_round_trips_and_out_of_range_is_refused() {
    let b = lattice_note_expression_bounds();
    for (min, max) in [(b.nPer_min, b.nPer_max), (b.nGen_min, b.nGen_max)] {
        for coord in min..=max {
            let n = lattice_coordinate_to_normalized(coord, min, max).expect("encodes");
            assert!((0.0..=1.0).contains(&n));
            assert_eq!(normalized_to_lattice_coordinate(n, min, max), Some(coord));
        }
        assert_eq!(lattice_coordinate_to_normalized(min - 1, min, max), None);
        assert_eq!(lattice_coordinate_to_normalized(max + 1, min, max), None);
    }
}

#[test]
fn decode_rejects_non_finite_out_of_interval_and_off_step_values() {
    let b = lattice_note_expression_bounds();
    let (min, max) = (b.nGen_min, b.nGen_max);
    assert_eq!(normalized_to_lattice_coordinate(f64::NAN, min, max), None);
    assert_eq!(
        normalized_to_lattice_coordinate(f64::INFINITY, min, max),
        None
    );
    assert_eq!(normalized_to_lattice_coordinate(-0.01, min, max), None);
    assert_eq!(normalized_to_lattice_coordinate(1.01, min, max), None);
    // Half a step off is refused; a hair inside the tolerance is accepted.
    let step = 1.0 / f64::from(max - min);
    assert_eq!(
        normalized_to_lattice_coordinate(0.5 + step / 2.0, min, max),
        None
    );
    let inside = 0.5 + LATTICE_NOTE_EXPRESSION_STEP_TOLERANCE * step * 0.5;
    assert_eq!(normalized_to_lattice_coordinate(inside, min, max), Some(0));
    let outside = 0.5 + LATTICE_NOTE_EXPRESSION_STEP_TOLERANCE * step * 2.0;
    assert_eq!(normalized_to_lattice_coordinate(outside, min, max), None);
    // Degenerate bounds never decode.
    assert_eq!(normalized_to_lattice_coordinate(0.5, 3, 3), None);
    assert_eq!(lattice_coordinate_to_normalized(3, 3, 3), None);
}

#[test]
fn tracked_conformance_fixture_is_current_and_complete() {
    let tracked_path = format!(
        "{}/../../../../sdk/conformance/melo_lattice_note_expression_v1.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let tracked = std::fs::read_to_string(&tracked_path)
        .unwrap_or_else(|e| panic!("tracked fixture {tracked_path}: {e}"));
    let fresh = lattice_note_expression_fixture_json().expect("fixture");
    assert_eq!(
        tracked.trim_end(),
        fresh.trim_end(),
        "sdk/conformance/melo_lattice_note_expression_v1.json is stale; regenerate with `cargo run -p melo-vst3 --example lattice_note_expression_fixture > sdk/conformance/melo_lattice_note_expression_v1.json`"
    );
    let doc: serde_json::Value = serde_json::from_str(&fresh).expect("json");
    assert_eq!(doc["schema"], "melo.lattice-note-expression.v1");
    assert_eq!(doc["nPer"]["type_id"], 100_000u64);
    assert_eq!(doc["nGen"]["type_id"], 100_001u64);
    for axis in ["nPer", "nGen"] {
        let type_id = doc[axis]["type_id"].as_u64().unwrap();
        assert!(
            (100_000..=200_000).contains(&type_id),
            "{axis} type ID {type_id} is outside Steinberg's custom Note Expression range"
        );
    }
    assert_eq!(doc["nPer"]["step_count"], 127);
    assert_eq!(doc["nGen"]["step_count"], 34);
    assert_eq!(doc["nPer"]["rows"].as_array().unwrap().len(), 128);
    assert_eq!(doc["nGen"]["rows"].as_array().unwrap().len(), 35);
}

#[test]
fn stale_fixture_is_detected() {
    // A negative receipt: a fixture that differs from the generator output is
    // not "current", which is what the comparison above relies on.
    let fresh = lattice_note_expression_fixture_json().expect("fixture");
    let stale = fresh.replace("\"step_count\": 34", "\"step_count\": 35");
    assert_ne!(stale, fresh);
}
