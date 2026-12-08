// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_midi::*;
use melo_realtime_export::{
    DtDefinition, DtSnapshot, DtTuning, ExpressionSnapshot, LatticePoint, SoundingPitch, VoiceId,
    PRIME_BASIS_11_LIMIT,
};

fn voice(token: u64) -> VoiceId {
    VoiceId::new(token).expect("nonzero test voice")
}

fn expression() -> ExpressionSnapshot {
    ExpressionSnapshot::new(0.25, -0.5, 0.75, 0.125).expect("valid expression")
}

fn pitch(note: f64) -> SoundingPitch {
    SoundingPitch::from_frequency_hz(440.0 * 2.0_f64.powf((note - 69.0) / 12.0))
        .expect("valid pitch")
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

fn snapshot(revision: u64, effective_sequence: u64) -> DtSnapshot {
    DtSnapshot::new(
        1,
        revision,
        definition(),
        DtTuning::new(1200.0, 700.0, 293.66, 50.0, 0.0).expect("valid tuning"),
        effective_sequence,
    )
    .expect("valid snapshot")
}

#[test]
fn projection_inverses_are_honest_about_totality() {
    let zero = LatticePoint::new(0, 0);
    assert_eq!(
        project_midi1(LatticePoint::new(0, 2), zero)
            .expect("emittable")
            .note_number,
        76
    );
    assert_eq!(
        invert_midi1(76, zero, -3, 8).expect("unique narrow inverse"),
        LatticePoint::new(0, 2)
    );
    assert_eq!(
        invert_midi1(76, zero, -17, 17),
        Err(MidiError::InverseUndefined)
    );
    assert_eq!(
        invert_midi1(69, LatticePoint::new(0, 1), -3, 8).expect("transposed inverse"),
        zero
    );

    for n_per in -12..=12 {
        for n_gen in -17..=17 {
            let lattice = LatticePoint::new(n_per, n_gen);
            if let Ok(projection) = project_midi2(lattice) {
                assert_eq!(
                    invert_midi2(projection.note_number, projection.bank.channel())
                        .expect("MIDI 2 inverse"),
                    lattice
                );
            }
        }
    }
    let sharp = project_midi2(LatticePoint::new(0, 4)).expect("sharp projection");
    assert_eq!((sharp.note_number, sharp.bank.channel()), (89, 2));
    let double_flat = project_midi2(LatticePoint::new(5, -17)).expect("scope edge");
    assert_eq!(
        (double_flat.note_number, double_flat.bank.channel()),
        (5, 3)
    );
    assert_eq!(
        project_midi2(LatticePoint::new(0, 18)),
        Err(MidiError::AccidentalBankOverflow)
    );
    assert_eq!(
        project_midi1(LatticePoint::new(0, -9), zero),
        Err(MidiError::NoteOutOfRange)
    );
}

#[test]
fn basic_midi_preserves_chords_or_declares_monophony() {
    let mut poly = BasicMidi1Encoder::<2>::new(BasicMidi1Policy::PolyphonicQuantized)
        .expect("bounded encoder");
    let first = poly
        .note_on(
            voice(1),
            LatticePoint::new(0, 1),
            LatticePoint::new(0, 0),
            pitch(69.2),
            0.5,
        )
        .expect("first chord note");
    let second = poly
        .note_on(
            voice(2),
            LatticePoint::new(0, 2),
            LatticePoint::new(0, 0),
            pitch(76.1),
            0.7,
        )
        .expect("second chord note");
    assert_eq!(first.as_slice()[0].bytes()[0] & 0xF0, 0x90);
    assert_eq!(second.as_slice()[0].bytes()[1], 76);
    assert_eq!(
        poly.note_on(
            voice(3),
            LatticePoint::new(0, 0),
            LatticePoint::new(0, 0),
            pitch(62.0),
            1.0,
        ),
        Err(MidiError::VoiceCapacityExhausted { max: 2 })
    );
    assert_eq!(
        poly.note_off(voice(1)).expect("matched release").as_slice()[0].bytes()[0] & 0xF0,
        0x80
    );
    assert_eq!(poly.note_off(voice(1)), Err(MidiError::UnmatchedNoteOff));

    let mut mono = BasicMidi1Encoder::<2>::new(BasicMidi1Policy::MonophonicResidualBend {
        pitch_bend_range: 2,
    })
    .expect("bounded encoder");
    let batch = mono
        .note_on(
            voice(10),
            LatticePoint::new(0, 1),
            LatticePoint::new(0, 0),
            pitch(69.25),
            0.5,
        )
        .expect("monophonic bent note");
    assert_eq!(batch.as_slice().len(), 2);
    assert_eq!(batch.as_slice()[0].bytes()[0] & 0xF0, 0xE0);
    assert_eq!(batch.as_slice()[1].bytes()[0] & 0xF0, 0x90);
    assert_eq!(
        mono.note_on(
            voice(11),
            LatticePoint::new(0, 2),
            LatticePoint::new(0, 0),
            pitch(76.0),
            0.5,
        ),
        Err(MidiError::VoiceCapacityExhausted { max: 1 })
    );
}

#[test]
fn mpe_setup_pitch_expression_note_and_release_are_ordered() {
    // A receiver that takes the configuration message and the range message,
    // and loses a bend that does not follow its Note On.
    let policy = MpePolicy::new(2, 4800, true, MpeEnable::ConfigurationMessage, true).expect("valid MPE zone");
    let mut mpe = MpeProjector::new(policy);
    let setup = mpe.setup().expect("bounded setup");
    assert_eq!(&setup.as_slice()[0].bytes()[..3], &[0xB0, 101, 0]);
    assert_eq!(&setup.as_slice()[1].bytes()[..3], &[0xB0, 100, 6]);
    assert_eq!(&setup.as_slice()[2].bytes()[..3], &[0xB0, 6, 2]);
    assert_eq!(&setup.as_slice()[4].bytes()[..3], &[0xB0, 101, 127]);
    assert_eq!(&setup.as_slice()[5].bytes()[..3], &[0xB0, 100, 127]);

    // Key 69 and 50 cents: the Note On alone at the note's instant, then the
    // bend and the expression.
    let first = mpe.note_on(voice(1), 69, 50.0, 0.75, Some(expression())).expect("first MPE note");
    let kinds = |messages: &[Midi1Message]| messages.iter().map(|message| message.bytes()[0] & 0xF0).collect::<Vec<_>>();
    assert_eq!(kinds(first.at_note_on.as_slice()), vec![0x90]);
    assert_eq!(kinds(first.after_note_on.as_slice()), vec![0xE0, 0xB0, 0xD0]);
    assert!(first
        .at_note_on
        .as_slice()
        .iter()
        .chain(first.after_note_on.as_slice())
        .all(|message| message.bytes()[0] & 0x0F == 1));
    let changed = mpe
        .expression_update(voice(1), ExpressionSnapshot::new(-0.25, 0.5, 0.2, 0.9).unwrap())
        .expect("continuous MPE expression");
    assert_eq!(changed.as_slice().len(), 2);
    assert_eq!(changed.as_slice()[0].bytes(), &[0xB1, 74, 95]);
    assert_eq!(changed.as_slice()[1].bytes(), &[0xD1, 48]);
    let vibrato = mpe
        .mapped_control_update(Some(voice(1)), 1, 0.2)
        .expect("profile-mapped per-note vibrato intensity");
    assert_eq!(vibrato.as_slice()[0].bytes(), &[0xB1, 1, 25]);
    let tremolo = mpe
        .mapped_control_update(None, 11, 0.9)
        .expect("profile-mapped global tremolo intensity");
    assert_eq!(tremolo.as_slice()[0].bytes(), &[0xB0, 11, 114]);
    mpe.note_on(voice(2), 76, 0.0, 0.5, Some(expression())).expect("second MPE note");
    assert_eq!(mpe.active_voice_count(), 2);
    assert_eq!(
        mpe.note_on(voice(3), 83, 0.0, 0.5, Some(expression())),
        Err(MidiError::VoiceCapacityExhausted { max: 2 })
    );
    let off = mpe.note_off(voice(1)).expect("matched MPE release");
    assert_eq!(off.as_slice().len(), 1, "the Note Off alone; the dying sound keeps its bend");
    assert_eq!(off.as_slice()[0].bytes(), &[0x81, 69, 0]);
    assert_eq!(mpe.note_off(voice(1)), Err(MidiError::UnmatchedNoteOff));
}

#[test]
fn mts_single_and_bulk_are_exact_and_integrity_checked() {
    let single = MtsSingleNote::encode(0x7F, 2, 69, pitch(69.25)).expect("MTS single note");
    let decoded = MtsSingleNote::decode(single.bytes()).expect("MTS inverse");
    assert_eq!(
        (decoded.device_id, decoded.tuning_program, decoded.key),
        (0x7F, 2, 69)
    );
    assert!((decoded.midi_note_value - 69.25).abs() <= 1.0 / 16384.0);

    let pitches = std::array::from_fn(|index| pitch(index as f64));
    let bulk = MtsBulkDump::encode(0x7F, 3, b"JiMS 12-TET", &pitches).expect("MTS bulk");
    MtsBulkDump::validate(bulk.bytes()).expect("valid MTS checksum");
    let mut corrupt = *bulk.bytes();
    corrupt[100] ^= 1;
    assert_eq!(
        MtsBulkDump::validate(&corrupt),
        Err(MidiError::IntegrityMismatch)
    );
}

#[test]
fn sysex8_matches_the_two_independent_decoder_golden_vector() {
    let payload = [
        0x00, 0x7D, 0x00, 0x4A, 0x01, 0x00, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77,
    ];
    let packets = SysEx8Packets::<2>::encode(0, 0, &payload).expect("SysEx8 packets");
    let words: Vec<[u32; 4]> = packets
        .as_slice()
        .iter()
        .map(|packet| packet.all_words())
        .collect();
    assert_eq!(
        words,
        vec![
            [0x501e0000, 0x7d004a01, 0x00021122, 0x33445566],
            [0x50320077, 0, 0, 0],
        ]
    );
    let mut assembler = SysEx8Assembler::<32>::default();
    assert!(assembler
        .ingest(packets.as_slice()[0])
        .expect("start")
        .is_none());
    assert_eq!(
        assembler
            .ingest(packets.as_slice()[1])
            .expect("end")
            .expect("complete")
            .bytes(),
        payload
    );
}

#[test]
fn native_fast_structures_and_property_definition_round_trip() {
    let identity = OrganizationIdentity::development();
    let source = snapshot(7, 100);
    let property = PropertyExchangeDefinition::encode(identity, 1, source.definition())
        .expect("definition property");
    let recovered = PropertyExchangeDefinition::decode(identity, 1, property.bytes())
        .expect("definition inverse");
    assert_eq!(recovered.fingerprint(), source.definition().fingerprint());

    let tuning_packets = encode_native_tuning(identity, 1, 0, &source).expect("native tuning");
    assert_eq!(tuning_packets.as_slice().len(), 7);
    let tuning_payload = assemble::<128>(tuning_packets.as_slice());
    let NativeFastStructure::Tuning(tuning) =
        decode_native_fast(identity, 1, tuning_payload.bytes()).expect("tuning decode")
    else {
        panic!("wrong native structure");
    };
    assert_eq!((tuning.revision, tuning.effective_sequence), (7, 100));
    assert_eq!(tuning.fingerprint, *source.fingerprint().sha256());

    let note = NativeNoteStart {
        wire_voice_slot: 12,
        event_sequence: 101,
        lattice: LatticePoint::new(0, 4),
        snapshot_revision: 7,
        frequency_hz: pitch(90.0).frequency_hz(),
        strength: 0.75,
    };
    let note_payload = assemble::<64>(
        encode_native_note_start(identity, 1, 0, note)
            .expect("native note")
            .as_slice(),
    );
    assert_eq!(
        decode_native_fast(identity, 1, note_payload.bytes()).expect("note inverse"),
        NativeFastStructure::NoteStart(note)
    );

    let expression_update = NativeExpressionUpdate {
        snapshot_revision: 7,
        expression: expression(),
    };
    let expression_payload = assemble::<64>(
        encode_native_expression(identity, 1, 0, expression_update)
            .expect("native expression")
            .as_slice(),
    );
    assert_eq!(
        decode_native_fast(identity, 1, expression_payload.bytes()).expect("expression inverse"),
        NativeFastStructure::Expression(expression_update)
    );

    assert_eq!(
        NativeMidi2Encoder::<4>::production(None, 1, 0, 48),
        Err(MidiError::OrganizationIdentityMissing)
    );
    assert_eq!(
        NativeMidi2Encoder::<4>::production(Some(identity), 1, 0, 48),
        Err(MidiError::OrganizationIdentityMissing)
    );
}

#[test]
fn midi_ci_discovery_profile_property_and_mcoded7_round_trip() {
    let source = Muid::new(0x0123_4567).expect("source MUID");
    let destination = Muid::new(0x0765_4321).expect("destination MUID");
    let discovery = CiDiscovery {
        kind: CiDiscoveryKind::Inquiry,
        device_id: 0x7F,
        source,
        destination: BROADCAST_MUID,
        manufacturer: [0, 0x21, 0x45],
        family: [0x4A, 0],
        model: [1, 0],
        software_version: [1, 2, 3, 4],
        capability_flags: 0x0C,
        maximum_sysex_size: 4096,
        output_path_id: 0,
        function_block: None,
    };
    assert_eq!(
        CiDiscovery::decode(discovery.encode().expect("CI discovery").bytes())
            .expect("CI discovery inverse"),
        discovery
    );

    let profile = CiProfileMessage {
        operation: ProfileOperation::SetOn,
        device_id: 1,
        source,
        destination,
        profile: Some(ProfileId::new([0x7E, 0x4A, 1, 0, 0]).expect("profile id")),
        channels: 16,
    };
    assert_eq!(
        CiProfileMessage::decode(profile.encode().expect("profile set").bytes())
            .expect("profile inverse"),
        profile
    );
    let profile_reply = CiProfileInquiryReply {
        device_id: 0x7F,
        source: destination,
        destination: source,
        enabled: vec![profile.profile.expect("profile id")],
        disabled: vec![],
    };
    assert_eq!(
        CiProfileInquiryReply::decode(&profile_reply.encode().expect("profile reply"))
            .expect("profile reply inverse"),
        profile_reply
    );
    let pe_capabilities = CiPropertyCapabilities {
        reply: true,
        source: destination,
        destination: source,
        maximum_simultaneous_requests: 2,
        property_exchange_major: 0,
        property_exchange_minor: 0,
    };
    assert_eq!(
        CiPropertyCapabilities::decode(
            pe_capabilities
                .encode()
                .expect("Property Exchange capability reply")
                .bytes()
        )
        .expect("Property Exchange capability inverse"),
        pe_capabilities
    );

    let arbitrary = [0x00, 0x7F, 0x80, 0xFF, 1, 2, 3, 4, 0xAA, 0x55];
    assert_eq!(
        mcode7_decode(&mcode7_encode(&arbitrary)).expect("MCoded7 inverse"),
        arbitrary
    );
    let property = PropertyExchangeChunk {
        device_id: 0x7F,
        source,
        destination,
        request_id: 9,
        chunk_index: 1,
        chunk_count: 1,
        header: br#"{"resource":"melo/dt-definition","mediaType":"application/octet-stream","mutualEncoding":"Mcoded7"}"#.to_vec(),
        body: arbitrary.to_vec(),
    };
    assert_eq!(
        PropertyExchangeChunk::decode(&property.encode().expect("property chunk"))
            .expect("property inverse"),
        property
    );

    let first_chunk = PropertyExchangeChunk {
        chunk_index: 1,
        chunk_count: 2,
        body: arbitrary[..5].to_vec(),
        ..property.clone()
    };
    let second_chunk = PropertyExchangeChunk {
        chunk_index: 2,
        chunk_count: 2,
        body: arbitrary[5..].to_vec(),
        ..property.clone()
    };
    let mut assembler = PropertyExchangeAssembler::<256, 32>::default();
    assert!(assembler
        .ingest(first_chunk.clone())
        .expect("first property chunk")
        .is_none());
    let complete = assembler
        .ingest(second_chunk.clone())
        .expect("second property chunk")
        .expect("complete property");
    assert_eq!(complete.header(), property.header);
    assert_eq!(complete.body(), arbitrary);
    assert_eq!(assembler.ingest(second_chunk), Err(MidiError::SequenceGap));
    assembler
        .ingest(first_chunk.clone())
        .expect("new partial property");
    assert_eq!(assembler.ingest(first_chunk), Err(MidiError::SequenceGap));
    assembler
        .ingest(PropertyExchangeChunk {
            chunk_index: 1,
            chunk_count: 2,
            body: arbitrary[..5].to_vec(),
            ..property
        })
        .expect("partial before timeout");
    assert_eq!(assembler.timeout(), Err(MidiError::Timeout));
}

#[test]
fn receiver_commits_only_complete_current_structures_and_pairs_notes() {
    let identity = OrganizationIdentity::development();
    let source = snapshot(7, 100);
    let mut receiver =
        NativeMidi2ReferenceReceiver::<128, 4>::new(identity, 1).expect("reference receiver");
    assert_eq!(
        receiver.apply_definition(definition()),
        ReceiverCommit::Definition
    );
    let tuning_packets = encode_native_tuning(identity, 1, 0, &source).expect("tuning");
    let mut last = None;
    for packet in tuning_packets.as_slice() {
        last = receiver
            .ingest_sysex8(*packet)
            .expect("complete tuning stream");
    }
    assert_eq!(
        last,
        Some(ReceiverCommit::Tuning {
            revision_gap: false
        })
    );
    assert!(!receiver.refresh_required());

    let mut encoder = NativeMidi2Encoder::<4>::development(1, 0, 48).expect("native sender");
    let bundle = encoder
        .note_on(voice(1), 101, LatticePoint::new(0, 4), pitch(90.0), 0.75, 7)
        .expect("native note bundle");
    for packet in bundle.identity.as_slice() {
        last = receiver.ingest_sysex8(*packet).expect("note identity");
    }
    assert_eq!(last, Some(ReceiverCommit::NoteIdentityStaged));
    assert_eq!(
        receiver
            .ingest_channel_voice(bundle.note_on)
            .expect("matched Note On"),
        ReceiverCommit::NoteStarted
    );
    assert_eq!(
        receiver
            .ingest_channel_voice(bundle.pitch)
            .expect("per-note pitch"),
        ReceiverCommit::Expression
    );
    assert_eq!(receiver.active_voice_count(), 1);
    assert_eq!(
        receiver
            .ingest_channel_voice(encoder.note_off(voice(1)).expect("sender release"))
            .expect("receiver release"),
        ReceiverCommit::NoteEnded
    );
    assert_eq!(receiver.active_voice_count(), 0);
}

#[test]
fn loss_duplicate_reorder_exhaustion_queue_stale_timeout_reconnect_and_partial_are_safe() {
    let identity = OrganizationIdentity::development();
    let source = snapshot(7, 100);
    let packets = encode_native_tuning(identity, 1, 0, &source).expect("tuning");

    let mut reordered = SysEx8Assembler::<128>::default();
    assert_eq!(
        reordered.ingest(*packets.as_slice().last().expect("end packet")),
        Err(MidiError::SequenceGap)
    );

    let mut duplicate = SysEx8Assembler::<128>::default();
    duplicate.ingest(packets.as_slice()[0]).expect("start");
    assert_eq!(
        duplicate.ingest(packets.as_slice()[0]),
        Err(MidiError::SequenceGap)
    );

    let mut lost = SysEx8Assembler::<128>::default();
    lost.ingest(packets.as_slice()[0]).expect("start");
    for packet in &packets.as_slice()[2..] {
        if let Some(payload) = lost
            .ingest(*packet)
            .expect("syntactically complete after loss")
        {
            assert_eq!(
                decode_native_fast(identity, 1, payload.bytes()),
                Err(MidiError::IntegrityMismatch)
            );
        }
    }

    let mut partial = SysEx8Assembler::<128>::default();
    partial
        .ingest(packets.as_slice()[0])
        .expect("partial start");
    assert!(partial.is_partial());
    assert_eq!(partial.timeout(), Err(MidiError::Timeout));
    assert!(!partial.is_partial());

    let mut too_small = SysEx8Assembler::<16>::default();
    too_small
        .ingest(packets.as_slice()[0])
        .expect("first 13 bytes fit");
    assert_eq!(
        too_small.ingest(packets.as_slice()[1]),
        Err(MidiError::QueueFull { max: 16 })
    );

    let mut receiver =
        NativeMidi2ReferenceReceiver::<128, 1>::new(identity, 1).expect("reference receiver");
    receiver.apply_definition(definition());
    for packet in packets.as_slice() {
        receiver.ingest_sysex8(*packet).expect("revision seven");
    }
    let mut result = Ok(None);
    for packet in packets.as_slice() {
        result = receiver.ingest_sysex8(*packet);
    }
    assert_eq!(result, Ok(Some(ReceiverCommit::DuplicateTuning)));

    let conflicting = DtSnapshot::new(
        1,
        7,
        definition(),
        DtTuning::new(1200.0, 701.0, 293.66, 50.0, 0.0).expect("conflicting tuning"),
        100,
    )
    .expect("conflicting same-revision snapshot");
    let conflicting_packets =
        encode_native_tuning(identity, 1, 0, &conflicting).expect("conflicting encoding");
    for packet in conflicting_packets.as_slice() {
        result = receiver.ingest_sysex8(*packet);
    }
    assert_eq!(result, Err(MidiError::IntegrityMismatch));

    let stale = encode_native_tuning(identity, 1, 0, &snapshot(6, 90)).expect("stale encoding");
    for packet in stale.as_slice() {
        result = receiver.ingest_sysex8(*packet);
    }
    assert_eq!(result, Err(MidiError::StaleRevision));

    let mut native = NativeMidi2Encoder::<1>::development(1, 0, 48).expect("one voice sender");
    native
        .note_on(voice(1), 101, LatticePoint::new(0, 0), pitch(62.0), 1.0, 7)
        .expect("first voice");
    assert_eq!(
        native.note_on(voice(2), 102, LatticePoint::new(0, 1), pitch(69.0), 1.0, 7,),
        Err(MidiError::VoiceCapacityExhausted { max: 1 })
    );

    receiver.reconnect();
    assert_eq!(receiver.active_voice_count(), 0);
    assert!(receiver.tuning().is_none());
    assert!(receiver.refresh_required());
}

#[test]
fn recovery_is_bounded_and_requires_a_complete_refresh() {
    let mut recovery = RecoveryMachine::new(3).expect("bounded recovery");
    assert_eq!(
        recovery.connected().as_slice(),
        &[RecoveryCommand::SendDiscovery]
    );
    assert_eq!(
        recovery
            .discovery_confirmed()
            .expect("discovery")
            .as_slice(),
        &[RecoveryCommand::EnableMeloProfile]
    );
    assert_eq!(
        recovery.profile_enabled().expect("profile").as_slice(),
        &[RecoveryCommand::RequestDefinition]
    );
    assert_eq!(
        recovery
            .definition_received()
            .expect("definition")
            .as_slice(),
        &[RecoveryCommand::RequestCompleteState]
    );
    recovery.state_received().expect("complete state");
    assert_eq!(recovery.phase(), RecoveryPhase::Ready);
    assert_eq!(
        recovery.disconnected().as_slice(),
        &[
            RecoveryCommand::AllSoundOff,
            RecoveryCommand::ResetAllControllers
        ]
    );

    recovery.connected();
    for _ in 0..3 {
        assert_eq!(
            recovery.timeout().expect("bounded retry").as_slice(),
            &[RecoveryCommand::SendDiscovery]
        );
    }
    assert_eq!(recovery.timeout(), Err(MidiError::Timeout));
    assert_eq!(recovery.phase(), RecoveryPhase::Unavailable);
}

#[test]
fn midi_modes_are_disjoint_ordered_bounded_and_independently_decodable() {
    let mut mpe = MpeProjector::new(MpePolicy::new(1, 4800, true, MpeEnable::ConfigurationMessage, true).expect("MPE"));
    let mpe_note = mpe.note_on(voice(1), 90, 0.0, 0.5, Some(expression())).expect("MPE note");
    assert_eq!(mpe_note.channel, 1);
    assert_eq!(mpe_note.at_note_on.as_slice()[0].bytes()[0], 0x91, "the Note On opens the note on member channel 1");

    let mut legacy = LegacyMidi2Encoder::<1>::new(0, 48).expect("legacy MIDI 2");
    let legacy_note = legacy
        .note_on(voice(2), pitch(90.0), 0.5)
        .expect("legacy note");
    let legacy_on = decode_midi2_channel_voice(legacy_note.as_slice()[0]).expect("legacy note on");
    let legacy_pitch = decode_midi2_channel_voice(legacy_note.as_slice()[1]).expect("legacy pitch");
    assert_eq!(legacy_on.kind, Midi2ChannelVoiceKind::NoteOn);
    assert_eq!(legacy_pitch.kind, Midi2ChannelVoiceKind::PerNotePitchBend);
    assert_eq!(legacy_on.attribute_type, 0);
    let legacy_expression = legacy
        .expression_update(voice(2), expression())
        .expect("legacy MIDI 2 expression");
    let legacy_pressure =
        decode_midi2_channel_voice(legacy_expression.as_slice()[0]).expect("poly pressure");
    let legacy_blue_axis =
        decode_midi2_channel_voice(legacy_expression.as_slice()[1]).expect("Blue Axis control");
    assert_eq!(legacy_pressure.kind, Midi2ChannelVoiceKind::PolyPressure);
    assert_eq!(legacy_pressure.data, 0x9FFF_FFFF);
    assert_eq!(
        legacy_blue_axis.kind,
        Midi2ChannelVoiceKind::PerNoteAssignableController
    );
    assert_eq!(legacy_blue_axis.attribute_type, 74);
    assert_eq!(legacy_blue_axis.data, 0x4000_0000);

    let mut native = NativeMidi2Encoder::<1>::development(1, 0, 48).expect("native MIDI 2");
    let native_note = native
        .note_on(voice(3), 1, LatticePoint::new(0, 4), pitch(90.0), 0.5, 1)
        .expect("native note");
    let native_on = decode_midi2_channel_voice(native_note.note_on).expect("native note decode");
    assert_eq!(native_on.channel, AccidentalBank::Sharp.channel());
    assert_eq!(native_on.attribute_type, 1);
    assert_ne!(legacy_on.attribute_type, native_on.attribute_type);
    assert_eq!(native_note.identity.as_slice().len(), 4);
    let native_packets = native_note.channel_voice_packets();
    assert_eq!(
        decode_midi2_channel_voice(native_packets[0])
            .expect("ordered native note on")
            .kind,
        Midi2ChannelVoiceKind::NoteOn
    );
    assert_eq!(
        decode_midi2_channel_voice(native_packets[1])
            .expect("ordered native pitch")
            .kind,
        Midi2ChannelVoiceKind::PerNotePitchBend
    );

    sysex8_matches_the_two_independent_decoder_golden_vector();
}

#[test]
fn malformed_decoder_inputs_never_panic_or_publish_state() {
    let identity = OrganizationIdentity::development();
    let mut state = 0xA5A5_1234_u32;
    for len in 0..512_usize {
        let mut bytes = vec![0_u8; len];
        for byte in &mut bytes {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = state as u8;
        }
        let _ = MtsSingleNote::decode(&bytes);
        let _ = MtsBulkDump::validate(&bytes);
        let _ = CiDiscovery::decode(&bytes);
        let _ = CiProfileMessage::decode(&bytes);
        let _ = CiProfileInquiryReply::decode(&bytes);
        let _ = CiPropertyCapabilities::decode(&bytes);
        let _ = PropertyExchangeChunk::decode(&bytes);
        let _ = PropertyExchangeDefinition::decode(identity, 1, &bytes);
        let _ = decode_native_fast(identity, 1, &bytes);
        let _ = mcode7_decode(&bytes);

        let words = std::array::from_fn(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        });
        let packet = UmpPacket::new128(words);
        let _ = decode_sysex8_packet(packet);
        let _ = decode_midi2_channel_voice(packet);
    }
}

fn assemble<const B: usize>(packets: &[UmpPacket]) -> AssembledPayload<B> {
    let mut assembler = SysEx8Assembler::<B>::default();
    let mut completed = None;
    for packet in packets {
        if let Some(payload) = assembler.ingest(*packet).expect("valid SysEx8 packet") {
            completed = Some(payload);
        }
    }
    completed.expect("complete SysEx8 structure")
}

#[test]
fn the_native_link_limits_are_named_and_a_full_queue_names_its_bound() {
    assert_eq!(NATIVE_VOICE_CAPACITY, 64);
    assert_eq!(NATIVE_RECEIVER_PAYLOAD_CAPACITY, 128);
    assert_eq!(SYSEX8_SESSION_PACKET_CAPACITY, 4_096);
    assert_eq!(SYSEX8_SESSION_PAYLOAD_CAPACITY, 53_248);
    assert_eq!(SYSEX8_SESSION_PAYLOAD_CAPACITY, SYSEX8_SESSION_PACKET_CAPACITY * 13);
    assert_eq!(
        SysEx8Packets::<2>::encode(0, 0, &[1; 27]),
        Err(MidiError::QueueFull { max: 2 })
    );
    assert!(SysEx8Packets::<2>::encode(0, 0, &[1; 26]).is_ok());
}

/// Every voice-capacity refusal carries the limit it reached: the encoder's or
/// receiver's voice table, the 16 channels one note number can sound on in a
/// group, or the one voice of a monophonic encoder.
#[test]
fn every_voice_capacity_refusal_carries_its_limit() {
    let mut legacy = LegacyMidi2Encoder::<1>::new(0, 48).expect("legacy MIDI 2");
    legacy.note_on(voice(1), pitch(60.0), 0.5).expect("first voice");
    assert_eq!(
        legacy.note_on(voice(2), pitch(62.0), 0.5),
        Err(MidiError::VoiceCapacityExhausted { max: 1 })
    );

    let mut same_note = LegacyMidi2Encoder::<17>::new(0, 48).expect("legacy MIDI 2");
    for token in 1..=16 {
        same_note.note_on(voice(token), pitch(60.0), 0.5).expect("a free channel");
    }
    assert_eq!(
        same_note.note_on(voice(17), pitch(60.0), 0.5),
        Err(MidiError::VoiceCapacityExhausted { max: 16 })
    );

    let identity = OrganizationIdentity::development();
    let receiver_with_tuning = || {
        let mut receiver =
            NativeMidi2ReferenceReceiver::<128, 1>::new(identity, 1).expect("reference receiver");
        receiver.apply_definition(definition());
        for packet in encode_native_tuning(identity, 1, 0, &snapshot(7, 100)).expect("tuning").as_slice() {
            receiver.ingest_sysex8(*packet).expect("tuning stream");
        }
        receiver
    };
    let mut encoder = NativeMidi2Encoder::<4>::development(1, 0, 48).expect("native sender");
    let first = encoder
        .note_on(voice(1), 101, LatticePoint::new(0, 0), pitch(62.0), 0.75, 7)
        .expect("first bundle");
    let second = encoder
        .note_on(voice(2), 102, LatticePoint::new(0, 1), pitch(69.0), 0.75, 7)
        .expect("second bundle");
    let stage = |receiver: &mut NativeMidi2ReferenceReceiver<128, 1>, bundle: &NativeNoteOnBundle| {
        let mut last = Ok(None);
        for packet in bundle.identity.as_slice() {
            last = receiver.ingest_sysex8(*packet);
        }
        last
    };

    let mut pending_full = receiver_with_tuning();
    assert_eq!(stage(&mut pending_full, &first), Ok(Some(ReceiverCommit::NoteIdentityStaged)));
    assert_eq!(stage(&mut pending_full, &second), Err(MidiError::VoiceCapacityExhausted { max: 1 }));

    let mut active_full = receiver_with_tuning();
    stage(&mut active_full, &first).expect("first identity");
    active_full.ingest_channel_voice(first.note_on).expect("first Note On");
    assert_eq!(stage(&mut active_full, &second), Ok(Some(ReceiverCommit::NoteIdentityStaged)));
    assert_eq!(
        active_full.ingest_channel_voice(second.note_on),
        Err(MidiError::VoiceCapacityExhausted { max: 1 })
    );
}
