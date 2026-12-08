// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use serde_json::{json,Value};

fn source()->String {
    melo_api::import_v2_song_json(include_str!("fixtures/song-v2/CMajor_Scale_Drill.melosong"),"scale").unwrap()
}

#[test]
fn excerpt_clips_time_but_preserves_structural_identity_parts_and_source() {
    let input=source();let original=melo_api::parse_song(&input).unwrap();
    let start=original.notes[1].onset_us+100_000;
    let end=original.notes[4].onset_us+100_000;
    let output=melo_api::song_excerpt_json(&input,start,end).unwrap();
    let excerpt=melo_api::parse_song(&output).unwrap();
    assert_eq!(excerpt.duration_us,end-start);
    assert_eq!(excerpt.parts,original.parts);
    assert_eq!(excerpt.state_map[0].snapshot,original.state_at(start).snapshot);
    assert_eq!(excerpt.notes[0].onset_us,0);
    for note in &excerpt.notes {
        let old=original.notes.iter().find(|n|n.id==note.id).unwrap();
        assert_eq!(note.note,old.note);assert_eq!(note.part_id,old.part_id);
        assert_eq!(note.onset_us,old.onset_us.max(start)-start);
        assert_eq!(note.duration_us,(old.onset_us+old.duration_us).min(end)-old.onset_us.max(start));
    }
    assert_eq!(excerpt.provenance.len(),original.provenance.len()+1);
    assert_eq!(excerpt.provenance.last().unwrap().sha256.len(),64);
    assert_eq!(melo_api::parse_song(&input).unwrap(),original);
}

#[test]
fn excerpt_keeps_active_state_tempo_and_backing_offsets_at_seek() {
    let mut song:Value=serde_json::from_str(&source()).unwrap();
    let mut state=song["state_map"][0].clone();state["at_us"]=json!(1000000);state["revision"]=json!(2);state["source_at"]=json!({"numerator":1,"denominator":4});
    song["state_map"].as_array_mut().unwrap().push(state);
    song["tempo_map"].as_array_mut().unwrap().push(json!({"at_us":1000000,"bpm":80.,"numerator":3,"denominator":4}));
    song["backing"]=json!([{"relative_path":"backing.wav","sha256":"0".repeat(64),"offset_us":-500000,"license":"CC0-1.0","part_ids":["instrument"]}]);
    let excerpt=melo_api::parse_song(&melo_api::song_excerpt_json(&song.to_string(),1200000,3000000).unwrap()).unwrap();
    assert_eq!(excerpt.state_map.len(),1);assert_eq!(excerpt.state_map[0].revision,2);assert_eq!(excerpt.state_map[0].at_us,0);
    assert_eq!(excerpt.tempo_map[0].bpm,80.);assert_eq!(excerpt.tempo_map[0].at_us,0);
    assert_eq!(excerpt.backing[0].offset_us,-1700000);
    assert!(melo_api::song_excerpt_json(&song.to_string(),-1,1000000).is_err());
    assert!(melo_api::song_excerpt_json(&song.to_string(),1000000,1000000).is_err());
    song["backing"][0]["offset_us"]=json!(i64::MIN);
    assert!(melo_api::song_excerpt_json(&song.to_string(),1200000,3000000).is_err());
}
