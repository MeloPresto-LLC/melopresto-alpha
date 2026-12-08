// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
#[test]
fn canonical_song_and_exact_snapshot_prepare_through_browser_boundary() {
    let original=include_str!("../../../../../Songs/CMajor_Scale_Drill.melosong");
    let canonical=melo_wasm::song_validate_json(original).unwrap();
    let song=melo_api::parse_song(&canonical).unwrap();
    assert_eq!(song.notes.len(),13);
    let snapshot=&song.state_map[0].snapshot;
    assert_eq!(snapshot.definition.prime_limit,11);
    let mut engine=melo_wasm::WasmModalEngine::new(&library_json()).unwrap();
    let actual: melo_api::DtSnapshotDto=serde_json::from_str(&engine.prepare_realtime_snapshot_json(&serde_json::to_string(snapshot).unwrap()).unwrap()).unwrap();
    melo_api::verify_prepared_realtime_snapshot(snapshot,&actual).unwrap();
    let point=song.notes[0].note;
    engine.note_on_2032(melo_wasm::dtf0_note_for_period_generator(point.n_per.try_into().unwrap(),point.n_gen.try_into().unwrap()).unwrap(),0.8).unwrap();
    let output=engine.render_interleaved(8192);
    assert!(output.iter().any(|sample|sample.abs()>0.000001));
    assert!(engine.prepare_realtime_snapshot_json(&serde_json::to_string(snapshot).unwrap()).is_err());
    engine.all_off();
    let mut invalid=snapshot.clone();invalid.definition.canonical_mapping="invalid".into();
    assert!(engine.prepare_realtime_snapshot_json(&serde_json::to_string(&invalid).unwrap()).is_err());
}

/// The library text read from `Sounds/library`, files in file-name order within each kind.
fn library_json() -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    let files = |kind: &str| {
        let mut names = std::fs::read_dir(root.join(kind))
            .expect("library directory")
            .map(|entry| entry.expect("directory entry").file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with('.'))
            .collect::<Vec<_>>();
        names.sort();
        names
            .into_iter()
            .map(|name| {
                let text = std::fs::read_to_string(root.join(kind).join(&name)).expect("library file");
                (name, text)
            })
            .collect::<Vec<_>>()
    };
    let texts = |kind: &str| files(kind).into_iter().map(|(_, text)| text).collect::<Vec<_>>();
    let sounds = files("sounds")
        .into_iter()
        .map(|(file_name, text)| serde_json::json!({"file_name": file_name, "text": text}))
        .collect::<Vec<_>>();
    serde_json::json!({"temperaments": texts("temperaments"), "bodies": texts("bodies"), "sounds": sounds}).to_string()
}
