// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_osc::*;
use melo_realtime_export::{
    DtDefinition, DtSnapshot, DtTuning, ExpressionSnapshot, LatticePoint, SoundingPitch, VoiceId,
    PRIME_BASIS_11_LIMIT,
};

fn voice(token: u64) -> VoiceId {
    VoiceId::new(token).expect("nonzero voice")
}

fn definition() -> DtDefinition {
    DtDefinition::new(
        "Syntonic",
        PRIME_BASIS_11_LIMIT,
        [1, 0, 0, 0, 0],
        [-1, 1, 0, 0, 0],
        vec![[-4, 4, -1, 0, 0]],
        vec![
            [1, 0, 0, 0, 0],
            [0, 1, 0, 0, 0],
            [0, 0, 1, 0, 0],
            [0, 0, 0, 1, 0],
            [0, 0, 0, 0, 1],
        ],
        "[[1,1,0,-3,11];[0,1,4,10,-13]]",
        11,
    )
    .expect("valid definition")
}

fn snapshot(revision: u64) -> DtSnapshot {
    DtSnapshot::new(
        1,
        revision,
        definition(),
        DtTuning::new(1200.0, 700.0, 293.66, 50.0, 0.0).expect("valid tuning"),
        revision * 10,
    )
    .expect("valid snapshot")
}

fn expression() -> ExpressionSnapshot {
    ExpressionSnapshot::new(0.25, -0.5, 0.75, 0.125).expect("valid expression")
}

#[test]
fn osc_1_packet_round_trip_matches_the_independent_supercollider_probe() {
    let message = OscMessage::new(
        "/melo/proof",
        vec![
            OscValue::Int(42),
            OscValue::Float(0.625),
            OscValue::String("phase-zero".to_owned()),
        ],
    )
    .expect("valid proof message");
    assert_eq!(message.type_tags(), ",ifs");
    let bytes = message.encode().expect("OSC encoding");
    assert_eq!(
        bytes,
        [
            b"/melo/proof\0".as_slice(),
            b",ifs\0\0\0\0".as_slice(),
            &[0, 0, 0, 42],
            &[0x3F, 0x20, 0, 0],
            b"phase-zero\0\0"
        ]
        .concat()
    );
    assert_eq!(OscMessage::decode(&bytes).expect("OSC inverse"), message);
}

#[test]
fn native_complete_state_round_trips_with_declared_float32_quantization() {
    let source = snapshot(7);
    let message = encode_tuning_state(&source).expect("complete state");
    assert_eq!(message.address, TUNING_STATE_ADDRESS);
    assert_eq!(message.type_tags(), ",issssssssifffffss");
    let wire = message.encode().expect("state packet");
    let parsed = OscMessage::decode(&wire).expect("independent packet inverse");
    let recovered = decode_tuning_state(&parsed).expect("state inverse");
    assert_eq!(recovered.revision(), 7);
    assert_eq!(recovered.definition(), source.definition());
    assert_eq!(recovered.fingerprint(), source.fingerprint());
    assert_eq!(
        recovered.tuning().reference_tone_hz(),
        f64::from(source.tuning().reference_tone_hz() as f32)
    );
    assert_eq!(
        encode_tuning_state(&recovered)
            .expect("stable re-encode")
            .encode()
            .expect("stable packet"),
        wire
    );

    let mut tampered = parsed.clone();
    tampered.arguments[16] = OscValue::String("0".repeat(64));
    assert_eq!(
        decode_tuning_state(&tampered),
        Err(OscError::FingerprintMismatch)
    );
    let mut noncanonical = parsed;
    noncanonical.arguments[1] = OscValue::String("07".to_owned());
    assert_eq!(
        decode_tuning_state(&noncanonical),
        Err(OscError::InvalidString)
    );
}

#[test]
fn native_notes_expression_and_diagnostics_are_versioned_and_inverse_decodable() {
    let note = NativeOscNoteStart {
        wire_voice_slot: 4,
        lattice: LatticePoint::new(6, 0),
        strength: 0.75,
        snapshot_revision: 1,
        frequency_hz: 440.0,
    };
    let note_on = encode_note_start(1, note).expect("native note");
    assert_eq!(note_on.address, "/melo/v1/player_01/note/on");
    assert_eq!(note_on.type_tags(), ",iiifsf");
    assert_eq!(
        OscMessage::decode(&note_on.encode().expect("note packet")).expect("note inverse"),
        note_on
    );
    assert_eq!(
        encode_note_start(
            1,
            NativeOscNoteStart {
                lattice: LatticePoint::new(0, 30),
                ..note
            }
        ),
        Err(OscError::LatticeOutOfScope)
    );
    assert_eq!(
        encode_note_end(1, 4).expect("note end").address,
        "/melo/v1/player_01/note/off"
    );
    assert_eq!(
        encode_expression(1, 1, expression())
            .expect("expression")
            .type_tags(),
        ",sffff"
    );
    assert_eq!(
        encode_diagnostic(3, "warning", "quantized")
            .expect("diagnostic")
            .address,
        DIAGNOSTIC_ADDRESS
    );
}

#[test]
fn receiver_handles_udp_loss_duplicate_reorder_conflict_and_reconnect() {
    let mut receiver = NativeOscReferenceReceiver::<2>::new().expect("receiver");
    let state_1 = encode_tuning_state(&snapshot(1)).expect("state one");
    assert_eq!(
        receiver.ingest_message(&state_1).expect("first state"),
        OscReceiverCommit::Tuning {
            revision_gap: false
        }
    );
    assert_eq!(
        receiver.ingest_message(&state_1).expect("duplicate state"),
        OscReceiverCommit::DuplicateTuning
    );

    let state_3 = encode_tuning_state(&snapshot(3)).expect("state after loss");
    assert_eq!(
        receiver
            .ingest_message(&state_3)
            .expect("complete state heals loss"),
        OscReceiverCommit::Tuning { revision_gap: true }
    );
    assert!(receiver.refresh_required());
    assert_eq!(
        receiver.ingest_message(&encode_tuning_state(&snapshot(2)).expect("reordered old state")),
        Err(OscError::StaleRevision)
    );

    let conflicting = DtSnapshot::new(
        1,
        3,
        definition(),
        DtTuning::new(1200.0, 701.0, 293.66, 50.0, 0.0).expect("conflicting tuning"),
        30,
    )
    .expect("same revision conflict");
    assert_eq!(
        receiver.ingest_message(&encode_tuning_state(&conflicting).expect("conflict packet")),
        Err(OscError::ConflictingRevision)
    );

    let before = receiver.snapshot().expect("current state").revision();
    let mut partial = state_3.encode().expect("state bytes");
    partial.truncate(partial.len() - 3);
    assert!(receiver.ingest_datagram(&partial).is_err());
    assert_eq!(
        receiver
            .snapshot()
            .expect("unchanged after partial")
            .revision(),
        before
    );
    receiver.reconnect();
    assert!(receiver.snapshot().is_none());
    assert!(receiver.refresh_required());
}

#[test]
fn receiver_pairs_native_notes_and_rejects_wrong_state_or_exhaustion() {
    let mut receiver = NativeOscReferenceReceiver::<1>::new().expect("receiver");
    receiver
        .ingest_message(&encode_tuning_state(&snapshot(1)).expect("state"))
        .expect("apply state");
    let note = NativeOscNoteStart {
        wire_voice_slot: 4,
        lattice: LatticePoint::new(0, 1),
        strength: 0.75,
        snapshot_revision: 1,
        frequency_hz: 440.0,
    };
    assert_eq!(
        receiver
            .ingest_message(&encode_note_start(1, note).expect("note"))
            .expect("note start"),
        OscReceiverCommit::NoteStarted
    );
    assert_eq!(receiver.active_voice_count(), 1);
    assert_eq!(
        receiver.ingest_message(
            &encode_note_start(
                1,
                NativeOscNoteStart {
                    wire_voice_slot: 5,
                    ..note
                }
            )
            .expect("second note")
        ),
        Err(OscError::VoiceCapacityExhausted { max: 1 })
    );
    assert_eq!(
        receiver
            .ingest_message(&encode_expression(1, 1, expression()).expect("expression"))
            .expect("expression apply"),
        OscReceiverCommit::Expression
    );
    assert_eq!(
        receiver
            .ingest_message(&encode_note_end(1, 4).expect("note end"))
            .expect("matched end"),
        OscReceiverCommit::NoteEnded
    );
    assert_eq!(
        receiver.ingest_message(&encode_note_end(1, 4).expect("duplicate end")),
        Err(OscError::UnmatchedNoteOff)
    );
    assert_eq!(
        receiver.ingest_message(&encode_expression(1, 2, expression()).expect("stale expression")),
        Err(OscError::StaleRevision)
    );
}

#[test]
fn supercollider_mapping_is_direct_complete_paced_and_lifecycle_safe() {
    let mut encoder = SuperColliderEncoder::<1>::new(1000, 1).expect("bounded mapping");
    let on = encoder
        .note_on(
            voice(1),
            "melo_voice",
            SoundingPitch::from_frequency_hz(432.1).expect("pitch"),
            0.6,
        )
        .expect("direct note");
    assert_eq!(on.address, "/s_new");
    assert_eq!(on.type_tags(), ",siiisfsf");
    assert_eq!(
        encoder.note_on(
            voice(2),
            "melo_voice",
            SoundingPitch::from_frequency_hz(440.0).expect("pitch"),
            0.5,
        ),
        Err(OscError::VoiceCapacityExhausted { max: 1 })
    );
    let controls = supercollider_expression(1, expression()).expect("direct controls");
    assert_eq!(controls.address, "/n_set");
    assert_eq!(controls.type_tags(), ",isfsfsfsf");
    for name in [
        "arousal",
        "blue_axis",
        "motion_vibrato_intensity",
        "tremolo_intensity",
    ] {
        assert!(controls
            .arguments
            .iter()
            .any(|value| value == &OscValue::String(name.to_owned())));
    }
    assert_eq!(
        encoder.note_off(voice(1)).expect("direct free").address,
        "/n_free"
    );
    assert_eq!(encoder.note_off(voice(1)), Err(OscError::UnmatchedNoteOff));

    let mut pacer = LegacyExpressionPacer::new(120.0, 0.001).expect("profile pacing");
    assert!(pacer
        .project(0, 1, expression())
        .expect("first control")
        .is_some());
    assert!(pacer
        .project(1_000, 1, expression())
        .expect("unchanged control")
        .is_none());
    let changed = ExpressionSnapshot::new(0.5, -0.5, 0.75, 0.125).expect("changed expression");
    assert!(pacer
        .project(2_000, 1, changed)
        .expect("coalesced control")
        .is_none());
    assert_eq!(pacer.counters(), (1, 1));
    assert!(pacer
        .project(9_000, 1, changed)
        .expect("latest coalesced control")
        .is_some());
}

#[test]
fn oscquery_tree_and_host_info_are_strictly_validated() {
    let tree = native_oscquery_tree();
    assert_eq!(
        validate_native_oscquery_tree(&tree).expect("native OSCQuery tree"),
        OscQueryCapabilities {
            native_tuning_state: true,
            native_notes: true,
            native_expression: true,
            diagnostics: true,
        }
    );
    let host = native_oscquery_host_info("127.0.0.1", 9000, false).expect("host info");
    let parsed: OscQueryHostInfo = serde_json::from_str(&host).expect("host inverse");
    assert_eq!(
        (parsed.osc_port, parsed.osc_transport.as_str()),
        (9000, "UDP")
    );
    assert_eq!(
        validate_native_oscquery_tree("{}"),
        Err(OscError::InvalidString)
    );
}

#[test]
fn datagram_bounds_and_backpressure_are_explicit() {
    let small = OscMessage::new("/x", vec![OscValue::Int(1)]).expect("small message");
    let datagram = OscDatagram::<32>::from_message(&small).expect("safe datagram");
    let mut queue = OscDatagramQueue::<1, 32>::default();
    queue.push(datagram).expect("first queue slot");
    assert_eq!(queue.push(datagram), Err(OscError::Backpressure));
    assert_eq!(
        queue.pop().expect("queued datagram").bytes(),
        datagram.bytes()
    );
    assert!(queue.pop().is_none());
    assert_eq!(
        OscDatagram::<8>::from_message(&small),
        Err(OscError::MessageTooLarge)
    );
}

#[test]
fn malformed_packets_addresses_strings_and_type_tags_never_publish() {
    for address in [
        "melo/v1",
        "/melo/v1/",
        "/melo//v1",
        "/melo/v1/tone diamond/set",
        "/melo/v1/*",
    ] {
        assert_eq!(validate_osc_address(address), Err(OscError::InvalidAddress));
    }
    let valid = OscMessage::new("/x", vec![OscValue::Int(1)])
        .expect("valid")
        .encode()
        .expect("encoded");
    for length in 0..valid.len() {
        assert!(OscMessage::decode(&valid[..length]).is_err());
    }
    let mut bad_padding = valid.clone();
    bad_padding[3] = 1;
    assert_eq!(
        OscMessage::decode(&bad_padding),
        Err(OscError::InvalidPacket)
    );

    let mut state = 0x5A17_0C5C_u32;
    for length in 0..512 {
        let mut bytes = vec![0; length];
        for byte in &mut bytes {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = state as u8;
        }
        let _ = OscMessage::decode(&bytes);
        let text = String::from_utf8_lossy(&bytes);
        let _ = validate_native_oscquery_tree(&text);
    }
}

#[test]
fn osc_native_state_commits_whole_and_legacy_maps_drive_receivers_directly() {
    let state = encode_tuning_state(&snapshot(1)).expect("native state");
    assert_eq!(state.address, "/melo/v1/tuning/state");
    assert_eq!(state.type_tags(), ",issssssssifffffss");
    assert_eq!(
        decode_tuning_state(&OscMessage::decode(&state.encode().expect("wire")).expect("packet"))
            .expect("whole state")
            .revision(),
        1
    );

    let mut legacy = SuperColliderEncoder::<1>::new(1000, 1).expect("legacy map");
    assert_eq!(
        legacy
            .note_on(
                voice(1),
                "melo_voice",
                SoundingPitch::from_frequency_hz(440.0).expect("pitch"),
                0.5,
            )
            .expect("direct start")
            .address,
        "/s_new"
    );
    assert_eq!(
        supercollider_expression(1, expression())
            .expect("direct mapped controls")
            .address,
        "/n_set"
    );
    assert_eq!(
        legacy.note_off(voice(1)).expect("direct end").address,
        "/n_free"
    );
}

#[test]
fn oscquery_ranges_do_not_claim_inclusive_zero_for_strictly_positive_fields() {
    let tree: serde_json::Value =
        serde_json::from_str(&native_oscquery_tree()).expect("tree parses");
    let state_range = &tree["CONTENTS"]["melo"]["CONTENTS"]["v1"]["CONTENTS"]["tuning"]["CONTENTS"]
        ["state"]["RANGE"];
    assert_eq!(
        state_range[10],
        serde_json::json!({}),
        "period_cents is strictly positive"
    );
    assert_eq!(
        state_range[11],
        serde_json::json!({"MIN": 0}),
        "generator_cents admits 0"
    );
    assert_eq!(
        state_range[12],
        serde_json::json!({}),
        "reference_tone_hz is strictly positive"
    );
    let note_on_range = &tree["CONTENTS"]["melo"]["CONTENTS"]["v1"]["CONTENTS"]["player_01"]
        ["CONTENTS"]["note"]["CONTENTS"]["on"]["RANGE"];
    assert_eq!(
        note_on_range[5],
        serde_json::json!({}),
        "frequency_hz is strictly positive"
    );
}

/// A SuperCollider voice whose node identifier would pass the largest OSC
/// integer is refused with the number of node identifiers the encoder has.
#[test]
fn a_supercollider_node_identifier_past_the_largest_integer_is_refused_with_its_limit() {
    let mut encoder = SuperColliderEncoder::<2>::new(i32::MAX, 1).expect("bounded mapping");
    let pitch = SoundingPitch::from_frequency_hz(440.0).expect("pitch");
    encoder.note_on(voice(1), "melo_voice", pitch, 0.5).expect("the last node identifier");
    assert_eq!(
        encoder.note_on(voice(2), "melo_voice", pitch, 0.5),
        Err(OscError::VoiceCapacityExhausted { max: 1 })
    );
}
