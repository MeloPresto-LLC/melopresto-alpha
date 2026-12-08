// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0
use melo_song::{SongDocument, StructuralNote};
use serde_json::{json, Value};

fn document() -> Value {
    json!({"format_version":4,"song_id":"structural-chord","title":"Structural chord","artist":"MeloPresto","license":"CC0-1.0","duration_us":4000000,
      "parts":[{"id":"piano","name":"Piano","role":"harmony"}],
      "notes":[{"id":"a","part_id":"piano","onset_us":0,"duration_us":1000000,"note":{"n_per":1,"n_gen":-2},"strength":0.8},
               {"id":"b","part_id":"piano","onset_us":0,"duration_us":1000000,"note":{"n_per":-1,"n_gen":2},"strength":0.8}],
      "sections":[{"id":"phrase","name":"Phrase","start_us":0,"end_us":4000000}],
      "arrangements":[{"id":"complete","name":"Complete","level":"hard","event_ids":["a","b"]}],
      "tempo_map":[{"at_us":0,"bpm":90.0,"numerator":4,"denominator":4}],
      "state_map":[{"at_us":0,"revision":1,"tonic":{"n_per":1,"n_gen":-2},"mode":"Do","require_gesture":false,"snapshot":{},"notation":null}],
      "provenance":[]})
}

#[test]
fn chords_and_full_structural_note_domain_round_trip() {
    let song = SongDocument::<Value>::parse(&document().to_string()).unwrap();
    assert_eq!(song.notes.len(), 2);
    assert_ne!(song.notes[0].note, song.notes[1].note);
    for n_gen in -17..=17 {
        assert!(StructuralNote::new(0, n_gen).is_ok());
    }
    assert!(StructuralNote::new(0, 18).is_err());
    assert_eq!(
        SongDocument::<Value>::parse(&serde_json::to_string(&song).unwrap()).unwrap(),
        song
    );
}

#[test]
fn rejects_missing_references_duplicate_ids_and_out_of_duration_notes() {
    for mutation in 0..4 {
        let mut d = document();
        match mutation {
            0 => d["notes"][1]["id"] = json!("a"),
            1 => d["arrangements"][0]["event_ids"][1] = json!("missing"),
            2 => d["notes"][0]["duration_us"] = json!(4000001),
            _ => d["notes"][0]["note"]["n_gen"] = json!(18),
        }
        assert!(
            SongDocument::<Value>::parse(&d.to_string()).is_err(),
            "mutation {mutation}"
        );
    }
}

#[test]
fn refuses_unknown_fields_versions_unsorted_maps_and_partial_metadata() {
    for mutation in 0..5 {
        let mut d = document();
        match mutation {
            0 => d["format_version"] = json!(2),
            1 => d["guessed_key"] = json!("C"),
            2 => d["tempo_map"][0]["at_us"] = json!(100),
            3 => d["tempo_map"][0]["bpm"] = json!(0),
            _ => d["notes"][0]["strength"] = json!(1.1),
        }
        assert!(
            SongDocument::<Value>::parse(&d.to_string()).is_err(),
            "mutation {mutation}"
        );
    }
}
