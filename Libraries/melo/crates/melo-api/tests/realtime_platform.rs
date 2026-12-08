// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_api::{
    OutputModeName, PlatformDispatchKind, PreparedPlatformVoice, RealtimePlatformSession,
};

fn packets(values: &[&[u8]]) -> Vec<Vec<u8>> {
    values.iter().map(|value| value.to_vec()).collect()
}

#[test]
fn lifecycle_reset_releases_every_voice_and_discards_stale_motion() {
    let mut session = RealtimePlatformSession::new(4, 8).expect("bounded session");
    session
        .connect("route-a", OutputModeName::NativeOsc)
        .expect("connect");
    session
        .start_voice(PreparedPlatformVoice {
            voice_id: 1,
            note_on_packets: packets(&[b"on-1"]),
            note_off_packets: packets(&[b"off-1"]),
        })
        .expect("first voice");
    session
        .update_expression(packets(&[b"motion-old"]))
        .expect("old motion");

    let reset = session.reset().expect("pause reset");
    assert_eq!(reset.len(), 1);
    assert_eq!(reset[0].kind, PlatformDispatchKind::Release);
    assert_eq!(reset[0].packets, packets(&[b"off-1"]));
    assert_eq!(session.active_voice_count(), 0);
    assert!(!session.has_pending_expression());

    session.disconnect();
    session
        .connect("route-a", OutputModeName::NativeOsc)
        .expect("reconnect");
    assert!(session.take_next().is_none());
    assert!(!session.has_pending_expression());
}

#[test]
fn route_and_mode_changes_wait_for_matched_release_and_queue_pressure_is_visible() {
    let mut session = RealtimePlatformSession::new(2, 2).expect("bounded session");
    session
        .connect("route-a", OutputModeName::LegacyMidi1Basic)
        .expect("connect");
    session
        .start_voice(PreparedPlatformVoice {
            voice_id: 1,
            note_on_packets: packets(&[b"on-1"]),
            note_off_packets: packets(&[b"off-1"]),
        })
        .expect("voice");
    assert!(!session
        .request_route("route-b", OutputModeName::NativeMidi2)
        .expect("deferred route"));
    assert_eq!(session.route(), Some("route-a"));

    let refusal = session
        .start_voice(PreparedPlatformVoice {
            voice_id: 2,
            note_on_packets: packets(&[b"on-2"]),
            note_off_packets: packets(&[b"off-2"]),
        })
        .unwrap_err();
    assert_eq!(refusal.code_text(), "realtime.platform_queue.release_unreservable");
    assert_eq!(refusal.field("capacity"), Some(&serde_json::Value::from(2)));
    assert_eq!(session.active_voice_count(), 1);

    assert_eq!(
        session.take_next().expect("note start").kind,
        PlatformDispatchKind::NoteStart
    );
    session.end_voice(1).expect("matched release");
    let release = session.take_next().expect("release");
    assert_eq!(release.kind, PlatformDispatchKind::Release);
    assert_eq!(release.route, "route-a");
    assert!(session.take_next().is_none());
    assert_eq!(session.route(), Some("route-b"));
    assert_eq!(session.mode(), Some(OutputModeName::NativeMidi2));
}

#[test]
fn continuous_updates_coalesce_and_never_starve_release() {
    let mut session = RealtimePlatformSession::new(2, 3).expect("bounded session");
    session
        .connect("route", OutputModeName::NativeOsc)
        .expect("connect");
    session
        .start_voice(PreparedPlatformVoice {
            voice_id: 1,
            note_on_packets: packets(&[b"on"]),
            note_off_packets: packets(&[b"off"]),
        })
        .expect("voice");
    assert_eq!(
        session.take_next().expect("start").kind,
        PlatformDispatchKind::NoteStart
    );
    session
        .update_expression(packets(&[b"motion-1"]))
        .expect("first motion");
    session
        .update_expression(packets(&[b"motion-2"]))
        .expect("coalesced motion");
    session.end_voice(1).expect("release");
    assert_eq!(
        session.take_next().expect("release").kind,
        PlatformDispatchKind::Release
    );
    assert_eq!(
        session.take_next().expect("latest motion").packets,
        packets(&[b"motion-2"])
    );
    assert_eq!(session.coalesced_expression_count(), 1);
}

#[test]
fn release_before_start_dispatch_cancels_both_without_late_note_start() {
    let mut session = RealtimePlatformSession::new(2, 3).expect("bounded session");
    session
        .connect("route", OutputModeName::LegacyMidi1Basic)
        .expect("connect");
    session
        .start_voice(PreparedPlatformVoice {
            voice_id: 1,
            note_on_packets: packets(&[b"on"]),
            note_off_packets: packets(&[b"off"]),
        })
        .expect("voice");
    session.end_voice(1).expect("release before drain");

    assert!(session.take_next().is_none());
    assert_eq!(session.active_voice_count(), 0);
}
