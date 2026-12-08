// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use std::path::PathBuf;
/// The three lists as the sound-library text the Kernel reads.
fn library_text(temperaments: &[&str], bodies: &[&str], sounds: &[&str]) -> String {
    let sounds = sounds
        .iter()
        .enumerate()
        .map(|(i, text)| serde_json::json!({"file_name": format!("{i}.melosound"), "text": text}))
        .collect::<Vec<_>>();
    serde_json::json!({"temperaments": temperaments, "bodies": bodies, "sounds": sounds}).to_string()
}


use melo_api::{
    dtf0_note_for_period_generator, validate_realtime_snapshot, DtDefinitionDto, DtSnapshotDto,
    ExportEventKindDto, ModalEngine, TemperamentFingerprintDto,
};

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
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    load_library(root)
}

#[test]
fn motion_semantics_are_snapshotted_from_the_kernel_once() {
    let mut engine = engine();
    engine.set_arousal(0.25).unwrap();
    engine.set_blue_axis(-0.5).unwrap();
    engine.set_motion_vibrato_intensity(0.75).unwrap();
    engine.set_tremolo_intensity(0.125).unwrap();

    let snapshot = engine.realtime_expression_snapshot().unwrap();
    assert_eq!(snapshot.arousal, 0.25);
    assert_eq!(snapshot.blue_axis, -0.5);
    assert_eq!(snapshot.motion_vibrato_intensity, 0.75);
    assert_eq!(snapshot.tremolo_intensity, 0.125);
}

#[test]
fn kernel_emits_protocol_neutral_events_without_duplicate_pitch_or_motion_authority() {
    let note = dtf0_note_for_period_generator(0, 4).expect("Fi exists in the 2032 array");
    let mut baseline = engine();
    let pure = baseline.note_on_2032_auto(note, 0.8).unwrap();

    let mut engine = engine();
    engine.set_arousal(0.25).unwrap();
    engine.set_blue_axis(0.153).unwrap();
    engine.set_motion_vibrato_intensity(0.75).unwrap();
    engine.set_tremolo_intensity(0.125).unwrap();
    let event = engine
        .realtime_note_on_2032(note, 0.8, 41, 9, 7)
        .expect("protocol-neutral note start");

    assert_eq!(event.sequence, 41);
    assert_eq!(event.kind, ExportEventKindDto::NoteStart);
    assert_eq!(event.voice_token, Some(9));
    assert_eq!(event.lattice.unwrap().nPer, 0);
    assert_eq!(event.lattice.unwrap().nGen, 4);
    assert!(event.sounding_pitch.unwrap().frequency_hz > 0.0);
    assert_ne!(event.sounding_pitch.unwrap().frequency_hz, pure.f0_hz);
    assert_eq!(event.strength, Some(0.8));
    assert_eq!(event.expression.unwrap().blue_axis, 0.153);
    assert_eq!(event.snapshot_revision, 7);
}

#[test]
fn note_end_uses_the_same_opaque_voice_identity() {
    let note = dtf0_note_for_period_generator(0, 0).unwrap();
    let mut engine = engine();
    engine.realtime_note_on_2032(note, 0.8, 1, 77, 3).unwrap();
    let end = engine.realtime_note_off_2032(note, 2, 77, 3).unwrap();
    assert_eq!(end.kind, ExportEventKindDto::NoteEnd);
    assert_eq!(end.voice_token, Some(77));
    assert!(end.lattice.is_none());
    assert!(end.sounding_pitch.is_none());
}

#[test]
fn invalid_export_note_values_do_not_start_kernel_voices() {
    let note = dtf0_note_for_period_generator(0, 0).unwrap();
    let mut engine = engine();
    assert!(engine
        .realtime_note_on_2032(note, f32::NAN, 1, 1, 1)
        .is_err());
    assert_eq!(engine.active_voice_count(), 0);
    assert!(engine.realtime_note_on_2032(note, 0.8, 1, 0, 1).is_err());
    assert_eq!(engine.active_voice_count(), 0);
}

#[test]
fn current_tuning_is_snapshotted_from_kernel_state() {
    let mut engine = engine();
    engine.set_tuning_period_cents(1201.25).unwrap();
    engine.set_tuning_generator_cents(701.5).unwrap();
    engine.set_tuning_reference_tone(442.0).unwrap();
    engine.set_tone_diamond(45.0, -20.0).unwrap();

    let tuning = engine.realtime_tuning_snapshot().unwrap();
    assert_eq!(tuning.period_cents, 1201.25);
    assert_eq!(tuning.generator_cents, 701.5);
    assert_eq!(tuning.reference_tone_hz, 442.0);
    assert_eq!(tuning.tone_diamond_x, 45.0);
    assert_eq!(tuning.tone_diamond_y, -20.0);
}

#[test]
fn snapshot_dto_recomputes_definition_identity_before_acceptance() {
    let definition = DtDefinitionDto {
        informative_name: "Syntonic".to_string(),
        prime_basis: [2, 3, 5, 7, 11],
        period_monzo: [1, 0, 0, 0, 0],
        generator_monzo: [-1, 1, 0, 0, 0],
        comma_monzos: vec![[-4, 4, -1, 0, 0]],
        subgroup_basis_monzos: Vec::new(),
        canonical_mapping: "[[1,1,0,-3,11];[0,1,4,10,-13]]".to_string(),
        prime_limit: 11,
    };
    let domain_definition =
        melo_realtime_export::DtDefinition::try_from(definition.clone()).unwrap();
    let fingerprint = TemperamentFingerprintDto {
        algorithm_version: domain_definition.fingerprint().algorithm_version(),
        canonical_identity: domain_definition
            .fingerprint()
            .canonical_identity()
            .to_string(),
        sha256: *domain_definition.fingerprint().sha256(),
    };
    let mut snapshot = DtSnapshotDto {
        schema_version: 1,
        revision: 1,
        definition,
        tuning: engine().realtime_tuning_snapshot().unwrap(),
        fingerprint,
        effective_sequence: 1,
    };
    assert_eq!(
        validate_realtime_snapshot(snapshot.clone()).unwrap(),
        snapshot
    );

    snapshot.fingerprint.sha256[0] ^= 0xff;
    let refusal = validate_realtime_snapshot(snapshot).unwrap_err();
    assert_eq!(refusal.code_text(), "realtime.fingerprint.mismatch");
    assert_eq!(
        refusal.message(),
        "transmitted temperament fingerprint does not match the exact definition"
    );
}

/// Each refusal of the real-time export has its own code, with the values
/// that differ as fields (owner's rule, 2026-11-19: two refusals share a code
/// only when an app would write the same sentence for both).
#[test]
fn each_real_time_export_refusal_has_its_own_code() {
    let definition = DtDefinitionDto {
        informative_name: "Syntonic".to_string(),
        prime_basis: [2, 3, 5, 7, 11],
        period_monzo: [1, 0, 0, 0, 0],
        generator_monzo: [-1, 1, 0, 0, 0],
        comma_monzos: vec![[-4, 4, -1, 0, 0]],
        subgroup_basis_monzos: Vec::new(),
        canonical_mapping: "[[1,1,0,-3,11];[0,1,4,10,-13]]".to_string(),
        prime_limit: 11,
    };
    let refused = |change: &dyn Fn(&mut DtDefinitionDto)| {
        let mut definition = definition.clone();
        change(&mut definition);
        melo_realtime_export::DtDefinition::try_from(definition).map(|_| ()).unwrap_err()
    };
    let empty_name = refused(&|d| d.informative_name = " ".into());
    assert_eq!(empty_name.code_text(), "realtime.definition.name_empty");
    assert_eq!(empty_name.message(), "informative name must not be empty");
    let no_comma = refused(&|d| d.comma_monzos.clear());
    assert_eq!(no_comma.code_text(), "realtime.definition.comma_missing");
    let prime_limit = refused(&|d| d.prime_limit = 13);
    assert_eq!(prime_limit.code_text(), "realtime.prime_limit.out_of_domain");
    assert_eq!(prime_limit.field("value"), Some(&serde_json::Value::from(13)));

    let tuning = melo_api::DtTuningDto {
        period_cents: 1200.0,
        generator_cents: 700.0,
        reference_tone_hz: f64::NAN,
        tone_diamond_x: 0.0,
        tone_diamond_y: 0.0,
    };
    let refused_tuning = melo_realtime_export::DtTuning::try_from(tuning).unwrap_err();
    assert_eq!(refused_tuning.code_text(), "tuning.reference.not_positive");

    let note = dtf0_note_for_period_generator(0, 0).unwrap();
    let mut engine = engine();
    let strength = engine.realtime_note_on_2032(note, 2.0, 1, 1, 1).unwrap_err();
    assert_eq!(strength.code_text(), "realtime.note_strength.out_of_range");
    assert_eq!(strength.message(), "note strength must be finite and normalized");
    assert_eq!(strength.field("value"), Some(&serde_json::Value::from(2.0)));
    assert_eq!(strength.field("max"), Some(&serde_json::Value::from(1.0)));
    let zero_voice = engine.realtime_note_on_2032(note, 0.5, 1, 0, 1).unwrap_err();
    assert_eq!(zero_voice.code_text(), "realtime.voice_token.zero");
}
