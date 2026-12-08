// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use serde_json::json;
#[test]
fn explicit_legacy_import_preserves_structural_notes_and_source_hash() {
    let source = include_str!("fixtures/song-v2/CMajor_Scale_Drill.melosong");
    assert!(melo_api::parse_song(source).is_err());
    let imported = melo_api::import_v2_song_json(source, "CMajor_Scale_Drill.melosong").unwrap();
    let song = melo_api::parse_song(&imported).unwrap();
    assert_eq!(song.notes.len(), 13);
    assert_eq!(
        (song.notes[0].note.n_per, song.notes[0].note.n_gen),
        (1, -2)
    );
    assert_eq!(song.notes[1].onset_us, 667000);
    assert_eq!(song.provenance[0].sha256.len(), 64);
    assert!(song.state_map[0].notation.configuration.tonic_ambit.is_some());
    let mut broken: serde_json::Value = serde_json::from_str(&imported).unwrap();
    broken["state_map"][0]["notation"]["generator_cents"] = json!(699);
    assert!(melo_api::parse_song(&broken.to_string()).is_err());
}
#[test]
fn legacy_import_supports_authored_chords_non_c_key_and_all_35_classes() {
    let source = include_str!("fixtures/song-v2/CMajor_Scale_Drill.melosong");
    let mut value: serde_json::Value = serde_json::from_str(source).unwrap();
    value["key"] = json!("Eb");
    value["mode"] = json!("La");
    value["difficulty_levels"]["easy"]["notes"]=json!((-17..=17).map(|n|json!({"onset_ms":0,"duration_ms":500,"solfa":melo_api::canonical_note_class_name(n).unwrap(),"octave":0,"velocity":90})).collect::<Vec<_>>());
    let imported =
        melo_api::import_v2_song_json(&value.to_string(), "authored-fixture.melosong").unwrap();
    let song = melo_api::parse_song(&imported).unwrap();
    assert_eq!(song.notes.len(), 35);
    assert_eq!(song.state_map[0].notation.configuration.mode_rotation, 5);
    assert_eq!(song.state_map[0].mode, "La");
    assert!((song.state_map[0].snapshot.tuning.reference_tone_hz - 207.65234878997).abs() < 1e-6);
    value["difficulty_levels"]["easy"]["notes"][0]["invented"] = json!(1);
    assert!(melo_api::import_v2_song_json(&value.to_string(), "bad").is_err());
}
