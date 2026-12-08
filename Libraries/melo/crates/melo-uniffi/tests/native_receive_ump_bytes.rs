// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! What `NativeMidiPort::receive_ump` hands to Kotlin stays byte for byte
//! what it handed before `melo_api::NativeMidi2Port::receive` wrote into
//! storage the caller supplies. The expected texts were recorded from the
//! function before that change, for the same messages (2026-11-24).
use melo_uniffi::*;

type Expected = Result<&'static str, (&'static str, &'static str, &'static str)>;

#[test]
fn receive_ump_hands_kotlin_the_same_bytes() {
    let mut s: melo_api::DtSnapshotDto = (&melo_api::realtime_export_conformance_snapshot(1, false).unwrap()).into();
    s.effective_sequence = 1;
    let snap = serde_json::to_string(&s).unwrap();
    let mut n = s.clone(); n.revision = 2; n.effective_sequence = 2; n.tuning.reference_tone_hz *= 1.5; n.tuning.tone_diamond_x = 55.0;
    let next = serde_json::to_string(&n).unwrap();
    let a = NativeMidiPort::new(None, true, 0x7f, 0, 96).unwrap();
    let b = NativeMidiPort::new(None, true, 0x7f, 0, 96).unwrap();
    let stale = a.prepare_snapshot(snap.clone()).unwrap(); b.prepare_snapshot(snap).unwrap();
    let start = r#"{"sequence":1,"kind":"NoteStart","voice_token":7,"lattice":{"nPer":0,"nGen":1},"sounding_pitch":{"frequency_hz":440.0},"strength":0.8,"expression":null,"snapshot_revision":1}"#;
    let expr = r#"{"sequence":3,"kind":"Expression","voice_token":null,"lattice":null,"sounding_pitch":null,"strength":null,"expression":{"arousal":0.25,"blue_axis":-0.5,"motion_vibrato_intensity":0.75,"tremolo_intensity":0.125},"snapshot_revision":2}"#;
    let end = r#"{"sequence":4,"kind":"NoteEnd","voice_token":7,"lattice":null,"sounding_pitch":null,"strength":null,"expression":null,"snapshot_revision":2}"#;
    let start = a.encode_event(start.into()).unwrap();
    let tuning = a.update_snapshot(next).unwrap();
    let expr = a.encode_event(expr.into()).unwrap();
    let end = a.encode_event(end.into()).unwrap();
    let inputs: [(&str, Vec<u8>); 9] = [("start", start.clone()), ("tuning", tuning), ("expression", expr), ("end", end.clone()), ("all_again_start_end", [start.clone(), end.clone()].concat()), ("truncated", start[..4].to_vec()), ("type", vec![0x10,0,0,0]), ("stale", stale), ("empty", vec![])];
    let expected: [(&str, Expected); 9] = [
        ("start", Ok(r#"[{"kind":"note_on","voice":1,"n_per":0,"n_gen":1,"frequency_hz":440.0,"state_revision":1}]"#)),
        ("tuning", Ok(r#"[{"kind":"tuning","state_revision":2,"snapshot":{"schema_version":1,"revision":2,"definition":{"informative_name":"Syntonic","prime_basis":[2,3,5,7,11],"period_monzo":[1,0,0,0,0],"generator_monzo":[-1,1,0,0,0],"comma_monzos":[[-4,4,-1,0,0]],"subgroup_basis_monzos":[[1,0,0,0,0],[0,1,0,0,0],[0,0,1,0,0],[0,0,0,1,0],[0,0,0,0,1]],"canonical_mapping":"[[1,1,0,-3,11];[0,1,4,10,-13]]","prime_limit":11},"tuning":{"period_cents":1200.0,"generator_cents":700.0,"reference_tone_hz":440.49,"tone_diamond_x":55.0,"tone_diamond_y":0.0},"fingerprint":{"algorithm_version":1,"canonical_identity":"melo-dt-definition/v1|basis=2,3,5,7,11|period=1,0,0,0,0|generator=-1,1,0,0,0|commas=-4,4,-1,0,0|subgroup=1,0,0,0,0;0,1,0,0,0;0,0,1,0,0;0,0,0,1,0;0,0,0,0,1|mapping=[[1,1,0,-3,11];[0,1,4,10,-13]]|prime_limit=11","sha256":[171,32,213,144,187,174,49,126,211,204,224,48,145,96,237,208,209,125,104,252,5,151,28,55,198,7,90,48,222,21,171,75]},"effective_sequence":2}}]"#)),
        ("expression", Ok(r#"[]"#)),
        ("end", Ok(r#"[{"kind":"note_off","voice":1}]"#)),
        ("all_again_start_end", Err((r#"realtime.revision.stale"#, r#"{"protocol":"midi"}"#, r#"the MIDI message carries a stale state revision"#))),
        ("truncated", Err((r#"midi.ump.truncated"#, r#"{"offset":0}"#, r#"Truncated UMP"#))),
        ("type", Err((r#"midi.ump.type_unsupported"#, r#"{"message_type":1}"#, r#"Native MIDI receiver expected MIDI 2 channel voice or SysEx8"#))),
        ("stale", Err((r#"realtime.revision.stale"#, r#"{"protocol":"midi"}"#, r#"the MIDI message carries a stale state revision"#))),
        ("empty", Ok(r#"[]"#)),
    ];
    for ((name, bytes), (expected_name, expected)) in inputs.into_iter().zip(expected) {
        assert_eq!(name, expected_name);
        let actual = match b.receive_ump(bytes) {
            Ok(json) => Ok(json),
            Err(MeloApiError::Api { code, fields_json, text }) => Err((code, fields_json, text)),
        };
        match expected {
            Ok(json) => assert_eq!(actual, Ok(json.to_string()), "{name}"),
            Err((code, fields, text)) => {
                assert_eq!(actual, Err((code.to_string(), fields.to_string(), text.to_string())), "{name}")
            }
        }
    }
}
