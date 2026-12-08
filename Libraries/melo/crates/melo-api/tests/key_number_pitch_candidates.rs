// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
#[test]
fn key_number_import_preserves_every_matching_structural_spelling() {
    let state = melo_api::diatonic_import_state_json("C".into(), 0, 4, 0).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&state).unwrap()["tonic_ambit"].is_null());
    for key in 0..=127 {
        let values: Vec<serde_json::Value> = serde_json::from_str(
            &melo_api::melo_staff_key_number_pitch_candidates_json(&state, key).unwrap(),
        )
        .unwrap();
        assert!(!values.is_empty(), "key {key}");
        for candidate in values {
            assert_eq!(candidate["key_number"], key);
            assert!((-17..=17).contains(&candidate["nGen"].as_i64().unwrap()));
            let forward: serde_json::Value = serde_json::from_str(
                &melo_api::melo_staff_state_v1_note_sounding_pitch_json(
                    &state,
                    candidate["nPer"].as_i64().unwrap() as i32,
                    candidate["nGen"].as_i64().unwrap() as i32,
                )
                .unwrap(),
            )
            .unwrap();
            assert_eq!(candidate, forward);
        }
    }
    let collisions: Vec<serde_json::Value> =
        serde_json::from_str(&melo_api::melo_staff_key_number_pitch_candidates_json(&state, 60).unwrap())
            .unwrap();
    assert!(
        collisions.len() > 1,
        "a key number does not carry enharmonic spelling"
    );
    // A key number has no lower or upper limit (`KERN-022`).
    for key in [-1, 128] {
        let values: Vec<serde_json::Value> =
            serde_json::from_str(&melo_api::melo_staff_key_number_pitch_candidates_json(&state, key).unwrap()).unwrap();
        assert!(!values.is_empty(), "key {key}");
    }
}

#[test]
fn correction_entry_and_melody_reanalysis_remain_kernel_owned() {
    for class in -17..=17 {
        for octave in -5..=5 {
            let point: serde_json::Value =
                serde_json::from_str(&melo_api::note_for_class_octave_json(class, octave).unwrap())
                    .unwrap();
            assert_eq!(
                melo_api::octave_number(point["nPer"].as_i64().unwrap() as i32, class).unwrap(),
                octave
            );
            assert_eq!(point["nGen"], class);
        }
    }
    assert!(melo_api::note_for_class_octave_json(18, 0).is_err());
    let mut source: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../Songs/CMajor_Scale_Drill.melosong"
    ))
    .unwrap();
    source["notes"][0]["note"] = serde_json::json!({"n_per":3,"n_gen":-2});
    let corrected = melo_api::parse_song(
        &melo_api::song_reanalyze_json(&source.to_string(), "instrument").unwrap(),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(corrected.state_map[0].notation.configuration.tonic_ambit).unwrap(),
        "tonic-centered"
    );
    source["notes"][0]["note"]["n_per"] = serde_json::json!(12);
    let wide = melo_api::song_reanalyze_json(&source.to_string(), "instrument").unwrap();
    let wide: serde_json::Value = serde_json::from_str(&wide).unwrap();
    assert_eq!(wide["notes"][0]["note"]["n_per"], 12);
    let parsed = melo_api::parse_song(&wide.to_string()).unwrap();
    assert_eq!(
        serde_json::to_value(parsed.state_map[0].notation.configuration.tonic_ambit).unwrap(),
        "tonic-centered"
    );
}
