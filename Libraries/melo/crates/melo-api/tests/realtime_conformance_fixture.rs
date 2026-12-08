// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The real-time export conformance kit under `sdk/conformance/realtime-export/`:
//! the example program `realtime_conformance` prints the checked fixture
//! `fixtures/golden-v1.json` byte for byte (`KERN-015`: the fixture generator
//! is an example program), and the reference receivers in `melo-midi` and
//! `melo-osc` refuse every case of `fixtures/negative-v1.json` with the error
//! it names.

use melo_midi::{
    encode_native_tuning, midi2_note_off, project_midi2, NativeMidi2ReferenceReceiver,
    OrganizationIdentity,
};
use melo_osc::{
    encode_note_end, encode_tuning_state, NativeOscReferenceReceiver, OscMessage, OscValue,
};
use std::collections::BTreeMap;

#[path = "../examples/realtime_conformance.rs"]
#[allow(dead_code)]
mod generator;

#[test]
fn the_example_prints_the_checked_golden_fixture() {
    let fixture = include_str!("../../../../../sdk/conformance/realtime-export/fixtures/golden-v1.json");
    assert_eq!(generator::conformance_bytes_json(), fixture.trim());
}

#[test]
fn reference_receivers_reject_every_negative_fixture() {
    let expected: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../sdk/conformance/realtime-export/fixtures/negative-v1.json"
    ))
    .expect("negative fixture document");
    let expected_errors = expected["fixtures"]
        .as_array()
        .expect("negative fixtures")
        .iter()
        .map(|fixture| {
            (
                fixture["id"].as_str().expect("fixture id").to_owned(),
                fixture["expected_error"]
                    .as_str()
                    .expect("fixture error")
                    .to_owned(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(negative_fixture_results(), expected_errors);
}

fn negative_fixture_results() -> BTreeMap<String, String> {
    let snapshot_1 =
        melo_api::realtime_export_conformance_snapshot(1, false).expect("snapshot one");
    let snapshot_2 =
        melo_api::realtime_export_conformance_snapshot(2, false).expect("snapshot two");
    let other_snapshot =
        melo_api::realtime_export_conformance_snapshot(1, true).expect("other snapshot");
    let identity = OrganizationIdentity::development();
    let mut observed = BTreeMap::new();

    let mut midi_wrong =
        NativeMidi2ReferenceReceiver::<128, 1>::new(identity, 0x7F).expect("MIDI receiver");
    midi_wrong.apply_definition(other_snapshot.definition().clone());
    let wrong_packets =
        encode_native_tuning(identity, 0x7F, 0, &snapshot_1).expect("wrong-fingerprint tuning");
    let wrong_error = wrong_packets
        .as_slice()
        .iter()
        .copied()
        .find_map(|packet| midi_wrong.ingest_sysex8(packet).err())
        .expect("MIDI wrong fingerprint rejected");
    observed.insert(
        "midi2-wrong-fingerprint".to_owned(),
        format!("{wrong_error:?}"),
    );
    assert!(midi_wrong.tuning().is_none());

    let mut midi_truncated =
        NativeMidi2ReferenceReceiver::<128, 1>::new(identity, 0x7F).expect("MIDI receiver");
    midi_truncated.apply_definition(snapshot_1.definition().clone());
    let tuning_packets =
        encode_native_tuning(identity, 0x7F, 0, &snapshot_1).expect("MIDI tuning");
    assert!(midi_truncated
        .ingest_sysex8(tuning_packets.as_slice()[0])
        .expect("partial MIDI packet")
        .is_none());
    let truncated_error = midi_truncated.timeout().expect_err("MIDI timeout");
    observed.insert("midi2-truncated".to_owned(), format!("{truncated_error:?}"));
    assert!(midi_truncated.tuning().is_none());

    let mut midi_stale =
        NativeMidi2ReferenceReceiver::<128, 1>::new(identity, 0x7F).expect("MIDI receiver");
    midi_stale.apply_definition(snapshot_1.definition().clone());
    for packet in encode_native_tuning(identity, 0x7F, 0, &snapshot_2)
        .expect("current MIDI tuning")
        .as_slice()
        .iter()
        .copied()
    {
        midi_stale
            .ingest_sysex8(packet)
            .expect("current MIDI state");
    }
    let stale_packets =
        encode_native_tuning(identity, 0x7F, 0, &snapshot_1).expect("stale MIDI tuning");
    let stale_error = stale_packets
        .as_slice()
        .iter()
        .copied()
        .find_map(|packet| midi_stale.ingest_sysex8(packet).err())
        .expect("stale MIDI state rejected");
    observed.insert("midi2-stale".to_owned(), format!("{stale_error:?}"));
    assert_eq!(midi_stale.tuning().expect("current state").revision, 2);

    let scope_error = project_midi2(melo_realtime_export::LatticePoint::new(0, 18))
        .expect_err("MIDI scope overflow rejected");
    observed.insert("midi2-out-of-scope".to_owned(), format!("{scope_error:?}"));

    let mut midi_unmatched =
        NativeMidi2ReferenceReceiver::<128, 1>::new(identity, 0x7F).expect("MIDI receiver");
    let unmatched_error = midi_unmatched
        .ingest_channel_voice(midi2_note_off(0, 0, 62, 0, 0x01, 1).expect("MIDI note off"))
        .expect_err("unmatched MIDI release rejected");
    observed.insert(
        "midi2-unmatched-note-off".to_owned(),
        format!("{unmatched_error:?}"),
    );
    assert_eq!(midi_unmatched.active_voice_count(), 0);

    let mut osc_wrong = NativeOscReferenceReceiver::<1>::new().expect("OSC receiver");
    let mut wrong_message = encode_tuning_state(&snapshot_1).expect("OSC tuning");
    wrong_message.arguments[16] = OscValue::String("0".repeat(64));
    let wrong_error = osc_wrong
        .ingest_message(&wrong_message)
        .expect_err("OSC wrong fingerprint rejected");
    observed.insert(
        "osc-wrong-fingerprint".to_owned(),
        format!("{wrong_error:?}"),
    );
    assert!(osc_wrong.snapshot().is_none());

    let mut osc_truncated = NativeOscReferenceReceiver::<1>::new().expect("OSC receiver");
    let mut truncated = encode_tuning_state(&snapshot_1)
        .expect("OSC tuning")
        .encode()
        .expect("OSC bytes");
    truncated.truncate(truncated.len() - 1);
    let truncated_error = osc_truncated
        .ingest_datagram(&truncated)
        .expect_err("truncated OSC rejected");
    observed.insert("osc-truncated".to_owned(), format!("{truncated_error:?}"));
    assert!(osc_truncated.snapshot().is_none());

    let mut osc_stale = NativeOscReferenceReceiver::<1>::new().expect("OSC receiver");
    osc_stale
        .ingest_message(&encode_tuning_state(&snapshot_2).expect("current OSC tuning"))
        .expect("current OSC state");
    let stale_error = osc_stale
        .ingest_message(&encode_tuning_state(&snapshot_1).expect("stale OSC tuning"))
        .expect_err("stale OSC rejected");
    observed.insert("osc-stale".to_owned(), format!("{stale_error:?}"));
    assert_eq!(osc_stale.snapshot().expect("current state").revision(), 2);

    let out_of_scope = OscMessage::new(
        "/melo/v1/player_01/note/on",
        vec![
            OscValue::Int(1),
            OscValue::Int(0),
            OscValue::Int(18),
            OscValue::Float(0.5),
            OscValue::String("2".to_owned()),
            OscValue::Float(293.66),
        ],
    )
    .expect("raw OSC scope fixture");
    let scope_error = osc_stale
        .ingest_message(&out_of_scope)
        .expect_err("OSC scope overflow rejected");
    observed.insert("osc-out-of-scope".to_owned(), format!("{scope_error:?}"));
    assert_eq!(osc_stale.active_voice_count(), 0);

    let unmatched_error = osc_stale
        .ingest_message(&encode_note_end(1, 1).expect("OSC note off"))
        .expect_err("unmatched OSC release rejected");
    observed.insert(
        "osc-unmatched-note-off".to_owned(),
        format!("{unmatched_error:?}"),
    );
    assert_eq!(osc_stale.active_voice_count(), 0);

    observed
}
