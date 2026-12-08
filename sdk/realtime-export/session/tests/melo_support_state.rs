// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The stated state a MeloPresto Support receiver is prepared from, carried
//! one way to a hosted plug-in as one System Exclusive 8 (SysEx8) message on
//! its own stream, ahead of the notes.

use melo_api::{syntonic_realtime_snapshot, DtTuningDto, MidiSysex8Decoder};
use melo_realtime_session::{
    melo_support_state_words, read_melo_support_state, MELO_SUPPORT_STATE_STREAM,
};

fn state() -> melo_api::DtSnapshotDto {
    syntonic_realtime_snapshot(
        DtTuningDto {
            period_cents: 1200.0,
            generator_cents: 696.578,
            reference_tone_hz: 293.664_767_917_407_6,
            tone_diamond_x: 50.0,
            tone_diamond_y: 40.0,
        },
        3,
        11,
    )
    .unwrap()
}

#[test]
fn the_state_travels_as_sysex8_on_its_own_stream_and_reads_back_whole() {
    let words = melo_support_state_words(&state(), 0).unwrap();
    assert_eq!(words.len() % 4, 0, "whole SysEx8 packets");
    assert!(words.len() >= 8, "more than one packet");
    for packet in words.chunks(4) {
        assert_eq!(packet[0] >> 28, 5, "message type 5 (SysEx8)");
        assert_eq!((packet[0] >> 24) & 0xF, 0, "group 0");
        assert_eq!(
            (packet[0] >> 8) & 0xFF,
            u32::from(MELO_SUPPORT_STATE_STREAM),
            "its own stream"
        );
    }
    assert_eq!(
        MELO_SUPPORT_STATE_STREAM, 1,
        "stream 0 carries the native structures"
    );
    // Big-endian bytes of the words, as a receiver hands them to the decoder.
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
    let payloads = MidiSysex8Decoder::default().receive(&bytes).unwrap();
    assert_eq!(payloads.len(), 1);
    assert_eq!(read_melo_support_state(&payloads[0]).unwrap(), state());
}

#[test]
fn a_payload_that_is_not_a_stated_state_is_refused() {
    assert_eq!(
        read_melo_support_state(b"not a state").unwrap_err(),
        "a SysEx8 payload on the MeloPresto Support state stream that is not a stated state"
    );
    let mut text = b"MeloPresto state 1\n".to_vec();
    text.extend_from_slice(b"{}");
    assert!(read_melo_support_state(&text).is_err());
}

/// A MeloPresto Sound's own tuning gives the Kernel's syntonic definition at
/// the sound's prime limit; version 1 supports only the syntonic
/// temperament, so a sound of any other temperament is refused with the
/// reason, as is a prime-limit code that names no prime limit.
#[test]
fn an_unprepared_state_is_stated_only_for_a_syntonic_sound() {
    let tuning = |temperament: &str, prime_limit: i32| melo_api::MeloSoundTuningDto {
        temperament: temperament.to_string(),
        generator_cents: 700.0,
        period_cents: 1200.0,
        prime_limit,
        reference_tone: 293.66,
        tone_diamond: melo_api::ToneDiamondDto { x: 0.0, y: 0.0 },
    };
    let stated = melo_realtime_session::melo_support_unprepared_state(&tuning("syntonic", 2)).unwrap();
    assert_eq!(stated.definition.prime_limit, 11);
    assert_eq!(stated.tuning.reference_tone_hz, f64::from(293.66_f32));
    assert_eq!(melo_realtime_session::melo_support_unprepared_state(&tuning("Syntonic", 0)).unwrap().definition.prime_limit, 5);
    for other in ["magic", "hanson", "mavila"] {
        let refused = melo_realtime_session::melo_support_unprepared_state(&tuning(other, 2)).unwrap_err();
        assert!(refused.contains(other) && refused.contains("syntonic"), "{refused}");
    }
    assert!(melo_realtime_session::melo_support_unprepared_state(&tuning("syntonic", 3)).is_err());
}
