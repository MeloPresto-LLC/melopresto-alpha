// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

use melo_notation_labels::{
    builtin_pronunciation_profile, builtin_pronunciation_profile_ids, display_label,
    pronunciation_for_n_gen, validate_pronunciation_profile, CanonicalNoteClassName,
    PronunciationError, PronunciationProfile,
};
use serde::Deserialize;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../")
        .canonicalize()
        .expect("repository root")
}

#[derive(Debug, Deserialize)]
struct NegativeFixture {
    id: String,
    mutation: String,
    key: Option<String>,
    expected_reason: String,
}

#[test]
fn canonical_solfa_pronunciation_is_complete_and_independent_of_display_text() {
    let profile = builtin_pronunciation_profile("melo-canonical-solfa").expect("profile");
    assert_eq!(profile.entries.len(), CanonicalNoteClassName::ALL.len());
    for name in CanonicalNoteClassName::ALL {
        let entry = profile.entries.get(name.as_str()).expect("entry");
        assert!(!entry.phoneme_sequence.is_empty());
        assert_ne!(
            entry.phoneme_sequence,
            display_label(name, "melo-canonical-solfa").unwrap()
        );
        assert_eq!(
            pronunciation_for_n_gen(name.note_class().nGen(), "melo-canonical-solfa")
                .expect("dispatch"),
            entry.clone()
        );
    }
    assert!(pronunciation_for_n_gen(-18, "melo-canonical-solfa").is_err());
    assert!(pronunciation_for_n_gen(18, "melo-canonical-solfa").is_err());
}

#[test]
fn tracked_negative_fixtures_fail_for_the_named_reason_without_copying_the_note_table() {
    let path =
        root().join("sdk/notation/note-labels/pronunciations/pronunciation-negative-fixtures.json");
    let fixtures: Vec<NegativeFixture> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("negative fixtures"))
            .expect("fixture JSON");
    let base = builtin_pronunciation_profile("melo-canonical-solfa").expect("base profile");
    for fixture in fixtures {
        let mut profile: PronunciationProfile = base.clone();
        match fixture.mutation.as_str() {
            "remove_entry" => {
                profile.entries.remove(fixture.key.as_deref().expect("key"));
            }
            "use_display_text" => {
                let key = fixture.key.as_deref().expect("key");
                profile
                    .entries
                    .get_mut(key)
                    .expect("entry")
                    .phoneme_sequence = key.to_string();
            }
            "clear_provenance" => profile.provenance.clear(),
            "add_unknown_entry" => {
                let entry = profile.entries.get("Do").expect("Do").clone();
                profile.entries.insert("Unknown".to_string(), entry);
            }
            other => panic!("unknown mutation {other}"),
        }
        let error = validate_pronunciation_profile(&profile).expect_err(&fixture.id);
        let rendered = error.to_string();
        assert!(
            rendered.contains(&fixture.expected_reason),
            "{}: {rendered}",
            fixture.id
        );
    }
}

#[test]
fn standard_chromatic_syllables_are_not_marked_as_melo_extrapolations() {
    // Nomenclature.md "Sharps" table: Fi/Di/Si/Ri/Li are non-bold standard
    // tonic sol-fa chromatic syllables; only My and Ty are MeloPresto-novel.
    // Nomenclature.md "Flats" table: Te/Me/Le/Ra/Se are non-bold standard
    // tonic sol-fa chromatic syllables; only De and Fe are MeloPresto-novel.
    let profile = builtin_pronunciation_profile("melo-canonical-solfa").expect("profile");
    for name in ["Fi", "Di", "Si", "Ri", "Li", "Te", "Me", "Le", "Ra", "Se"] {
        let entry = profile.entries.get(name).expect(name);
        assert!(
            !entry.melo_extrapolation,
            "{name} is standard tonic sol-fa, not a MeloPresto extrapolation"
        );
        assert_eq!(
            entry.source, "English tonic sol-fa chromatic syllable",
            "{name} source"
        );
    }
    for name in ["My", "Ty", "De", "Fe"] {
        let entry = profile.entries.get(name).expect(name);
        assert!(entry.melo_extrapolation, "{name} is MeloPresto-novel");
    }
}

#[test]
fn pronunciation_entries_preserve_saved_extrapolation_key() {
    let profile = builtin_pronunciation_profile("melo-canonical-solfa").unwrap();
    for (name, expected) in [("My", true), ("Fa", false)] {
        let entry = &profile.entries[name];
        let encoded = serde_json::to_value(entry).unwrap();
        assert_eq!(encoded["melo_extrapolation"], expected);
        let restored: melo_notation_labels::PronunciationEntry =
            serde_json::from_value(encoded.clone()).unwrap();
        assert_eq!(&restored, entry);
        // The retired key `jims_extrapolation` is an unknown field like any other.
        let mut retired = encoded;
        let value = retired
            .as_object_mut()
            .unwrap()
            .remove("melo_extrapolation")
            .unwrap();
        retired["jims_extrapolation"] = value;
        assert!(
            serde_json::from_value::<melo_notation_labels::PronunciationEntry>(retired).is_err()
        );
    }
}

#[test]
fn unknown_or_display_only_pack_is_not_selectable_for_singing() {
    assert!(matches!(
        builtin_pronunciation_profile("western-letter"),
        Err(PronunciationError::UnknownProfile(id)) if id == "western-letter"
    ));
}

#[test]
fn every_source_pronunciation_profile_is_embedded() {
    let directory = root().join("sdk/notation/note-labels/pronunciations");
    let mut source_ids = std::fs::read_dir(directory)
        .expect("pronunciation directory")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let stem = path.file_stem()?.to_str()?;
            (path.extension().and_then(|extension| extension.to_str()) == Some("json")
                && stem != "pronunciation-negative-fixtures")
                .then(|| stem.to_string())
        })
        .collect::<Vec<_>>();
    let mut embedded_ids = builtin_pronunciation_profile_ids()
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
    source_ids.sort();
    embedded_ids.sort();
    assert_eq!(source_ids, embedded_ids);
}
