// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Regenerates the checked real-time export conformance fixture (`GEN-003`,
//! `KERN-015`), from `Libraries/melo`:
//! `cargo run -q -p melo-api --example realtime_conformance > ../../sdk/conformance/realtime-export/fixtures/golden-v1.json`
//!
//! The packets come from the Kernel's own encoders in `melo-midi` and
//! `melo-osc` and from `melo_api::realtime_export_conformance_snapshot`. The
//! test `realtime_conformance_fixture` checks that this program prints the
//! fixture byte for byte.

use melo_midi::{
    encode_native_tuning, BasicMidi1Encoder, BasicMidi1Policy, LegacyMidi2Encoder,
    NativeMidi2Encoder, OrganizationIdentity, UmpPacket,
};
use melo_osc::{
    encode_expression, encode_note_end, encode_note_start, encode_tuning_state,
    supercollider_expression, NativeOscNoteStart, SuperColliderEncoder,
};
use melo_realtime_export::{ExpressionSnapshot, LatticePoint, SoundingPitch, VoiceId};
use serde::Serialize;
use serde_json::{json, Value};

fn main() {
    println!("{}", conformance_bytes_json());
}

/// The fixture text, or a panic naming the encoder that refused.
pub fn conformance_bytes_json() -> String {
    match conformance_bytes() {
        Ok(text) => text,
        Err(Failure(reason)) => panic!("real-time conformance fixture generation: {reason}"),
    }
}

/// Any refusal on the way, as its debug text.
struct Failure(String);

impl<E: std::fmt::Debug> From<E> for Failure {
    fn from(error: E) -> Self {
        Self(format!("{error:?}"))
    }
}

fn must<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("real-time conformance fixture generation: {error:?}"),
    }
}

#[derive(Serialize)]
struct ConformanceBytes {
    schema_version: &'static str,
    development_identity_is_not_publishable: bool,
    vectors: Vec<WireVector>,
}

#[derive(Serialize)]
struct WireVector {
    id: &'static str,
    protocol: &'static str,
    wire_format: &'static str,
    packets_hex: Vec<String>,
    expected_decoded_state: Value,
}

fn conformance_bytes() -> Result<String, Failure> {
    let snapshot = melo_api::realtime_export_conformance_snapshot(1, false)?;
    let expression = ExpressionSnapshot::new(0.25, -0.5, 0.75, 0.125)?;
    let voice = VoiceId::new(1).expect("voice identifier 1 is nonzero");
    let lattice = LatticePoint::new(0, 0);
    let pitch = SoundingPitch::from_frequency_hz(293.66)?;

    let mut midi1 =
        BasicMidi1Encoder::<1>::new(BasicMidi1Policy::PolyphonicQuantized)?;
    let midi1_on = midi1
        .note_on(voice, lattice, lattice, pitch, 0.5)?;
    let midi1_off = midi1.note_off(voice)?;
    let mut midi1_packets = midi1_on
        .as_slice()
        .iter()
        .map(|message| hex(message.bytes()))
        .collect::<Vec<_>>();
    midi1_packets.extend(
        midi1_off
            .as_slice()
            .iter()
            .map(|message| hex(message.bytes())),
    );

    let mut midi2 = NativeMidi2Encoder::<1>::development(0x7F, 0, 2)?;
    let midi2_tuning_packets =
        encode_native_tuning(OrganizationIdentity::development(), 0x7F, 0, &snapshot)?
            .as_slice()
            .iter()
            .copied()
            .map(ump_hex)
            .collect::<Vec<_>>();
    let midi2_on = midi2
        .note_on(voice, 1, lattice, pitch, 0.5, snapshot.revision())?;
    let midi2_off = midi2.note_off(voice)?;
    let mut midi2_packets = midi2_on
        .identity
        .as_slice()
        .iter()
        .copied()
        .map(ump_hex)
        .collect::<Vec<_>>();
    midi2_packets.extend(
        midi2_on
            .channel_voice_packets()
            .into_iter()
            .chain([midi2_off])
            .map(ump_hex),
    );

    let midi2_pitch_frequency = 440.0 * 2.0_f64.powf((62.0 + 40.0 / 100.0 - 69.0) / 12.0);
    let midi2_pitch =
        SoundingPitch::from_frequency_hz(midi2_pitch_frequency)?;
    let mut midi2_pitch_encoder =
        NativeMidi2Encoder::<1>::development(0x7F, 0, 2)?;
    let midi2_pitch_on = midi2_pitch_encoder
        .note_on(voice, 2, lattice, midi2_pitch, 0.5, snapshot.revision())?;
    let midi2_pitch_off = midi2_pitch_encoder.note_off(voice)?;
    let mut midi2_pitch_packets = midi2_pitch_on
        .identity
        .as_slice()
        .iter()
        .copied()
        .map(ump_hex)
        .collect::<Vec<_>>();
    midi2_pitch_packets.extend(
        midi2_pitch_on
            .channel_voice_packets()
            .into_iter()
            .chain([midi2_pitch_off])
            .map(ump_hex),
    );

    let mut legacy_midi2 = LegacyMidi2Encoder::<1>::new(0, 2)?;
    let legacy_midi2_on = legacy_midi2
        .note_on(voice, midi2_pitch, 0.5)?;
    let legacy_midi2_neutral = legacy_midi2
        .expression_update(
            voice,
            ExpressionSnapshot::new(-1.0, -1.0, 0.0, 0.0)?,
        )?;
    let legacy_midi2_high = legacy_midi2
        .expression_update(
            voice,
            ExpressionSnapshot::new(1.0, 1.0, 0.0, 0.0)?,
        )?;
    let legacy_midi2_off = legacy_midi2.note_off(voice)?;
    let legacy_midi2_packets = legacy_midi2_on
        .as_slice()
        .iter()
        .chain(legacy_midi2_neutral.as_slice())
        .chain(legacy_midi2_high.as_slice())
        .copied()
        .chain([legacy_midi2_off])
        .map(ump_hex)
        .collect::<Vec<_>>();

    let osc_packets = [
        encode_tuning_state(&snapshot)?,
        encode_note_start(
            1,
            NativeOscNoteStart {
                wire_voice_slot: 1,
                lattice,
                strength: 0.5,
                snapshot_revision: snapshot.revision(),
                frequency_hz: pitch.frequency_hz() as f32,
            },
        )?,
        encode_expression(1, snapshot.revision(), expression)?,
        encode_note_end(1, 1)?,
    ]
    .into_iter()
    .map(|message| hex(&must(message.encode())))
    .collect::<Vec<_>>();

    let mut supercollider = SuperColliderEncoder::<1>::new(2000, 1)?;
    let supercollider_packets = [
        supercollider
            .note_on(voice, "melo_voice", pitch, 0.5)?,
        supercollider_expression(2000, expression)?,
        supercollider.note_off(voice)?,
    ]
    .into_iter()
    .map(|message| hex(&must(message.encode())))
    .collect::<Vec<_>>();

    let envelope = ConformanceBytes {
        schema_version: "1.0.0",
        development_identity_is_not_publishable: true,
        vectors: vec![
            WireVector {
                id: "midi1-basic-note-lifecycle",
                protocol: "MIDI 1.0",
                wire_format: "byte messages",
                packets_hex: midi1_packets,
                expected_decoded_state: json!({
                    "active_voices_after_sequence": 0,
                    "lattice": {"n_per": 0, "n_gen": 0},
                    "note_number": 62,
                    "strength_7bit": 64
                }),
            },
            WireVector {
                id: "midi2-native-complete-tuning",
                protocol: "MIDI 2.0",
                wire_format: "System Exclusive 8 Universal MIDI Packet bytes in network order",
                packets_hex: midi2_tuning_packets,
                expected_decoded_state: json!({
                    "development_identity": "007d",
                    "effective_sequence": 10,
                    "fingerprint": hex(snapshot.fingerprint().sha256()),
                    "generator_cents": 700.0,
                    "period_cents": 1200.0,
                    "reference_tone_hz": 293.66,
                    "snapshot_revision": 1,
                    "tone_diamond_x": 50.0,
                    "tone_diamond_y": 0.0
                }),
            },
            WireVector {
                id: "midi2-native-note-lifecycle",
                protocol: "MIDI 2.0",
                wire_format: "Universal MIDI Packet bytes in network order",
                packets_hex: midi2_packets,
                expected_decoded_state: json!({
                    "active_voices_after_sequence": 0,
                    "development_identity": "007d",
                    "frequency_hz": 293.66,
                    "lattice": {"n_per": 0, "n_gen": 0},
                    "snapshot_revision": 1,
                    "wire_voice_slot": 1
                }),
            },
            WireVector {
                id: "midi2-native-pitch-offset-lifecycle",
                protocol: "MIDI 2.0",
                wire_format: "Universal MIDI Packet bytes in network order",
                packets_hex: midi2_pitch_packets,
                expected_decoded_state: json!({
                    "active_voices_after_sequence": 0,
                    "development_identity": "007d",
                    "frequency_hz": midi2_pitch_frequency,
                    "lattice": {"n_per": 0, "n_gen": 0},
                    "pitch_offset_cents": 40.0,
                    "snapshot_revision": 1,
                    "wire_voice_slot": 1
                }),
            },
            WireVector {
                id: "midi2-legacy-pitch-expression-lifecycle",
                protocol: "MIDI 2.0",
                wire_format: "Universal MIDI Packet bytes in network order",
                packets_hex: legacy_midi2_packets,
                expected_decoded_state: json!({
                    "active_voices_after_sequence": 0,
                    "arousal_mapping": "poly_pressure",
                    "blue_axis_mapping": "per_note_assignable_controller_74",
                    "frequency_hz": midi2_pitch_frequency,
                    "pitch_offset_cents": 40.0
                }),
            },
            WireVector {
                id: "osc-native-complete-state-note-expression-lifecycle",
                protocol: "OSC 1.0",
                wire_format: "datagrams",
                packets_hex: osc_packets,
                expected_decoded_state: json!({
                    "active_voices_after_sequence": 0,
                    "expression": {
                        "arousal": 0.25,
                        "blue_axis": -0.5,
                        "motion_vibrato_intensity": 0.75,
                        "tremolo_intensity": 0.125
                    },
                    "frequency_hz": 293.66,
                    "lattice": {"n_per": 0, "n_gen": 0},
                    "snapshot_revision": 1,
                    "wire_voice_slot": 1
                }),
            },
            WireVector {
                id: "osc-supercollider-direct-legacy-lifecycle",
                protocol: "OSC 1.0",
                wire_format: "SuperCollider datagrams",
                packets_hex: supercollider_packets,
                expected_decoded_state: json!({
                    "active_voices_after_sequence": 0,
                    "addresses": ["/s_new", "/n_set", "/n_free"],
                    "frequency_hz": 293.66,
                    "mapped_expression_fields": [
                        "arousal",
                        "blue_axis",
                        "motion_vibrato_intensity",
                        "tremolo_intensity"
                    ],
                    "node_id": 2000
                }),
            },
        ],
    };
    Ok(serde_json::to_string(&envelope)?)
}


fn ump_hex(packet: UmpPacket) -> String {
    let bytes = packet
        .words()
        .iter()
        .flat_map(|word| word.to_be_bytes())
        .collect::<Vec<_>>();
    hex(&bytes)
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(char::from(HEX[usize::from(byte >> 4)]));
        result.push(char::from(HEX[usize::from(byte & 0x0F)]));
    }
    result
}
