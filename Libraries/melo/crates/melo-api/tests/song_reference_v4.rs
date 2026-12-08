// SPDX-License-Identifier: Apache-2.0
use serde_json::{json, Value};

fn authored_song() -> Value {
    serde_json::from_str(&melo_api::import_v2_song_json(
        include_str!("fixtures/song-v2/CMajor_Scale_Drill.melosong"), "explicit-spelling-source"
    ).unwrap()).unwrap()
}

#[test]
fn song_storage_has_one_spelled_reference_and_no_absolute_state_authorities() {
    let song = authored_song();
    assert_eq!(song["format_version"], 4);
    assert_eq!(song["reference_timeline"]["initial"], json!({"step":"D","alter":0,"octave":4}));
    assert_eq!(song["configuration_history"][0]["configuration"]["schema"], "melostaff-v3");
    assert_eq!(song["state_map"][0]["source_at"], json!({"numerator":0,"denominator":1}));
    assert_eq!(song["source_origin_us"], 0);
    let encoded = song.to_string();
    for forbidden in ["key_number", "reference_tone_hz", "reference-pitch", "snapshot", "notation"] {
        assert!(!encoded.contains(forbidden), "{forbidden}");
    }
    assert_eq!(melo_api::song_validate_json(&encoded).unwrap(), melo_api::song_validate_json(&encoded).unwrap());
}

#[test]
fn song_refuses_disposable_or_numeric_reference_records() {
    let song = authored_song();
    for field in ["snapshot", "notation"] {
        let mut invalid = song.clone();
        invalid["state_map"][0][field] = json!({});
        assert!(melo_api::parse_song(&invalid.to_string()).is_err());
    }
    let mut invalid = song.clone();
    invalid["reference_timeline"]["initial"] = json!({"key_number":62});
    assert!(melo_api::parse_song(&invalid.to_string()).is_err());
}

#[test]
fn excerpts_preserve_complete_relative_and_tuning_history_in_all_three_tunings() {
    for generator in [700.0, 4800.0 / 7.0, 720.0] {
        let mut song = authored_song();
        song["configuration_history"][0]["configuration"]["generator_cents"] = json!(generator);
        let mut changed = song["configuration_history"][0].clone();
        changed["at"] = json!({"numerator":1,"denominator":4});
        changed["configuration"]["generator_cents"] = json!(generator + 2.0);
        song["configuration_history"].as_array_mut().unwrap().push(changed);
        song["reference_timeline"]["events"] = json!([
            {"at":{"numerator":1,"denominator":4},"interval":{"nPer":-1,"nGen":3}},
            {"at":{"numerator":3,"denominator":4},"interval":{"nPer":-4,"nGen":7}}
        ]);
        for (at_us, n, revision) in [(1_000_000,1,2), (2_000_000,2,3), (3_000_000,3,4)] {
            let mut state = song["state_map"][0].clone();
            state["at_us"] = json!(at_us);
            state["source_at"] = json!({"numerator":n,"denominator":4});
            state["revision"] = json!(revision);
            song["state_map"].as_array_mut().unwrap().push(state);
        }
        // Normalize equivalent exact fractions at the authoring boundary.
        song = serde_json::from_str(&melo_api::song_validate_json(&song.to_string()).unwrap()).unwrap();
        let source = song.to_string();
        let original = melo_api::parse_song(&source).unwrap();
        let output = melo_api::song_excerpt_json(&source, 2_200_000, 4_000_000).unwrap();
        let excerpt = melo_api::parse_song(&output).unwrap();
        let storage: Value = serde_json::from_str(&output).unwrap();
        for field in ["reference_timeline", "configuration_history", "state_map", "source_duration_us"] {
            assert_eq!(storage[field], song[field], "{field}");
        }
        assert_eq!(storage["source_origin_us"], 2_200_000);
        assert_eq!(excerpt.state_map.len(), 2);
        assert_eq!(excerpt.state_map[0].snapshot, original.state_at(2_200_000).snapshot);
        assert_eq!(excerpt.state_map[1].snapshot, original.state_at(3_000_000).snapshot);
        assert_eq!(excerpt.state_map[1].at_us, 800_000);
        let initial_hz = 440.0 * 2.0_f64.powf(-700.0 / 1200.0);
        let first = initial_hz * 2.0_f64.powf((-1200.0 + 3.0 * (generator + 2.0)) / 1200.0);
        let second = first * 2.0_f64.powf((-4800.0 + 7.0 * (generator + 2.0)) / 1200.0);
        assert!((excerpt.state_map[0].snapshot.tuning.reference_tone_hz - first).abs() < 1e-9);
        assert!((excerpt.state_map[1].snapshot.tuning.reference_tone_hz - second).abs() < 1e-9);
        let nested = melo_api::song_excerpt_json(&output, 900_000, 1_700_000).unwrap();
        let nested_storage: Value = serde_json::from_str(&nested).unwrap();
        assert_eq!(nested_storage["source_origin_us"], 3_100_000);
        assert_eq!(nested_storage["state_map"], song["state_map"]);
        assert!((melo_api::parse_song(&nested).unwrap().state_map[0].snapshot.tuning.reference_tone_hz - second).abs() < 1e-9);
        let melody = nested_storage["parts"][0]["id"].as_str().unwrap();
        let reanalyzed:Value = serde_json::from_str(&melo_api::song_reanalyze_json(&nested,melody).unwrap()).unwrap();
        assert_eq!(reanalyzed["reference_timeline"],song["reference_timeline"]);
        assert_eq!(reanalyzed["state_map"],song["state_map"]);
        assert_eq!(reanalyzed["configuration_history"][0],song["configuration_history"][0]);
        assert_eq!(reanalyzed["source_origin_us"],nested_storage["source_origin_us"]);
        assert!((melo_api::parse_song(&reanalyzed.to_string()).unwrap().state_map[0].snapshot.tuning.reference_tone_hz-second).abs()<1e-9);
        let mut missing = storage;
        missing["state_map"].as_array_mut().unwrap().remove(1);
        assert!(melo_api::parse_song(&missing.to_string()).is_err(), "an excerpt cannot lose a preceding source event");
    }
}

#[test]
fn disposable_song_snapshot_is_kernel_derived_and_cannot_be_saved_as_source() {
    let source=authored_song().to_string();
    let snapshot:Value=serde_json::from_str(&melo_api::song_state_snapshot_json(&source,0).unwrap()).unwrap();
    let expected=440.0*2.0_f64.powf(-700.0/1200.0);
    assert!((snapshot["tuning"]["reference_tone_hz"].as_f64().unwrap()-expected).abs()<1e-9);
    assert!(melo_api::song_state_snapshot_json(&source,1).is_err());
    assert!(melo_api::song_validate_json(&snapshot.to_string()).is_err());
}

#[test]
fn source_windows_and_unmapped_history_are_rejected_even_outside_an_excerpt() {
    let source=authored_song();
    for (origin,duration) in [(i64::MAX,1),(-1,1),(1,source["duration_us"].as_i64().unwrap())] {
        let mut bad=source.clone();bad["source_origin_us"]=json!(origin);bad["duration_us"]=json!(duration);
        assert!(melo_api::song_validate_json(&bad.to_string()).is_err());
    }
    for change in [true,false] {
        let mut bad:Value=serde_json::from_str(&melo_api::song_excerpt_json(&source.to_string(),0,1_000_000).unwrap()).unwrap();
        let at=json!({"numerator":3,"denominator":4});
        if change {bad["reference_timeline"]["events"]=json!([{"at":at,"interval":{"nPer":-1,"nGen":3}}]);}
        else {let mut config=bad["configuration_history"][0].clone();config["at"]=at;bad["configuration_history"].as_array_mut().unwrap().push(config);}
        assert!(melo_api::song_validate_json(&bad.to_string()).is_err());
    }
    let mut bad=source.clone();let mut state=bad["state_map"][0].clone();
    state["at_us"]=source["source_duration_us"].clone();state["source_at"]=json!({"numerator":100,"denominator":1});state["revision"]=json!(2);
    bad["state_map"].as_array_mut().unwrap().push(state);
    assert!(melo_api::song_validate_json(&bad.to_string()).is_err());
}
