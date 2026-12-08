// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! One note's life through `melo_api::RealtimePlatformSession`: the note
//! start, the release, and only the latest of two motion updates leave the
//! bounded queue, in that order.

use melo_api::{OutputModeName, PreparedPlatformVoice, RealtimePlatformSession};

const LIFECYCLE: &str = r#"[{"kind":"NoteStart","voice_id":7,"packets":[[110,111,116,101,45,115,116,97,114,116]],"route":"conformance-route","mode":"NativeOsc","connection_epoch":1},{"kind":"Release","voice_id":7,"packets":[[110,111,116,101,45,114,101,108,101,97,115,101]],"route":"conformance-route","mode":"NativeOsc","connection_epoch":1},{"kind":"Expression","voice_id":null,"packets":[[109,111,116,105,111,110,45,108,97,116,101,115,116]],"route":"conformance-route","mode":"NativeOsc","connection_epoch":1}]"#;

fn lifecycle_json() -> String {
    let mut session = RealtimePlatformSession::new(4, 8).expect("session");
    session
        .connect("conformance-route", OutputModeName::NativeOsc)
        .expect("connect");
    session
        .start_voice(PreparedPlatformVoice {
            voice_id: 7,
            note_on_packets: vec![b"note-start".to_vec()],
            note_off_packets: vec![b"note-release".to_vec()],
        })
        .expect("start voice");
    let note_start = session.take_next().expect("note-start dispatch");
    session
        .update_expression(vec![b"motion-old".to_vec()])
        .expect("first motion");
    session
        .update_expression(vec![b"motion-latest".to_vec()])
        .expect("second motion");
    session.end_voice(7).expect("end voice");
    let release = session.take_next().expect("release dispatch");
    let expression = session.take_next().expect("expression dispatch");
    serde_json::to_string(&vec![note_start, release, expression]).expect("dispatch JSON")
}

#[test]
fn a_note_starts_releases_and_keeps_only_the_latest_motion() {
    assert_eq!(lifecycle_json(), LIFECYCLE);
}
