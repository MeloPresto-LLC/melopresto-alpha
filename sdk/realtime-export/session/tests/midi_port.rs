// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! A MIDI port is fed by the same selection and the same projector as a
//! hosted plug-in. The bytes expected here are written out by hand from the
//! MIDI 1.0 and MPE (MIDI Polyphonic Expression) specifications.

use melo_realtime_session::{
    midi_port_route_choices, select_midi_port, select_midi_port_for_receiver, EndpointIdentity, MidiPortOutput, MidiPortReport,
    MpeEnable, MpePolicy, NoteIdentity, OutputModeName, ReceiverProfile, ReceiverStatement, RealtimeProjectorPolicy,
    RealtimeProjectorRoute,
};

fn profile(id: &str, name: &str, route: &str, facts: &str) -> ReceiverProfile {
    ReceiverProfile::from_json(&format!(
        r#"{{"schema_version": "melo-receiver-profile/v2", "profile_id": "{id}", "display_name": "{id}",
            "profile_kind": "built_in", "category": "legacy", "voice_allocation_policy": "omit_new_note",
            "basic_midi_policy": "polyphonic_quantized",
            "endpoint_match": {{"stable_id_prefix": "{name}", "firmware_prefix": null, "route_prefix": {route}}},
            "facts": [{facts}], "source_evidence": ["test"]}}"#
    ))
    .unwrap()
}

fn profiles() -> Vec<ReceiverProfile> {
    vec![
        profile(
            "mpe-port",
            "MPE Synth",
            "null",
            r#"{"domain": "protocols", "key": "midi1", "value": true},
               {"domain": "microtuning", "key": "mpe", "value": true},
               {"domain": "microtuning", "key": "mpe_pitch_bend_range_semitones", "value": 24},
               {"domain": "microtuning", "key": "mpe_enable", "value": "already_on"},
               {"domain": "microtuning", "key": "mpe_pitch_bend_range_settable", "value": false}"#,
        ),
        // A hosted-plug-in profile of the same name never applies to a port.
        profile(
            "mpe-vst3",
            "MPE Synth",
            "\"vst3\"",
            r#"{"domain": "protocols", "key": "vst3_note_events", "value": true},
               {"domain": "microtuning", "key": "vst3_note_on_tuning", "value": true}"#,
        ),
    ]
}

fn port(name: &str) -> EndpointIdentity {
    EndpointIdentity::new(name, "1.0", "android-midi:7:MIDI1_BYTES")
}

fn bytes(packets: &[melo_realtime_session::MidiPortPacket]) -> Vec<Vec<u8>> {
    packets.iter().map(|packet| packet.bytes.clone()).collect()
}

#[test]
fn a_port_with_a_profile_takes_mpe_and_a_port_without_one_takes_key_numbers() {
    let profiles = profiles();
    let mpe = select_midi_port(port("MPE Synth"), MidiPortReport::midi1_bytes(), &profiles, "r").unwrap();
    assert_eq!(mpe.selection.mode.name, OutputModeName::LegacyMidi1Mpe, "MIDI+MPE Support");
    assert_eq!(mpe.selection.mode.selected_profile.as_deref(), Some("mpe-port"));
    let Some(RealtimeProjectorPolicy { route: RealtimeProjectorRoute::Mpe(policy), .. }) = mpe.policy else {
        panic!("an MPE route");
    };
    assert_eq!((policy.pitch_bend_range_cents(), policy.enable()), (2400, MpeEnable::AlreadyOn));
    assert!(policy.pitch_bend_follows_note_on(), "not measured for this port: the order every measured receiver accepts");

    let plain = select_midi_port(port("Unknown Synth"), MidiPortReport::midi1_bytes(), &profiles, "r").unwrap();
    assert_eq!(plain.selection.mode.name, OutputModeName::LegacyMidi1Basic, "MIDI 1 Only Support");
    assert_eq!(plain.selection.mode.selected_profile, None);
    assert_eq!(plain.policy.map(|policy| policy.route), Some(RealtimeProjectorRoute::KeyNumberOnly));
}

#[test]
fn routes_for_a_selected_synth_default_to_its_strongest_confirmed_executable_route() {
    let profiles = profiles();
    let choices = midi_port_route_choices(port("MPE Synth"), MidiPortReport::midi1_bytes(), &profiles);
    assert_eq!(choices.first().map(|choice| choice.mode), Some(OutputModeName::LegacyMidi1Mpe));
    assert!(choices.first().is_some_and(|choice| choice.recommended));
    let basic = choices.iter().find(|choice| choice.receiver == ReceiverStatement::ProfileRoute {
        profile_id: "mpe-port".into(), mode: OutputModeName::LegacyMidi1Basic,
    }).expect("the same synth also supports key numbers");
    let selected = select_midi_port_for_receiver(port("MPE Synth"), MidiPortReport::midi1_bytes(), &basic.receiver, &profiles, "r").unwrap();
    assert_eq!(selected.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    assert_eq!(selected.policy.map(|policy| policy.route), Some(RealtimeProjectorRoute::KeyNumberOnly));
    assert!(choices.iter().all(|choice| choice.mode != OutputModeName::LegacyMidi2));
    assert!(choices.iter().all(|choice| !choice.label.contains("vst3")));
}

#[test]
fn a_port_that_takes_only_universal_midi_packets_is_not_given_midi_1_bytes() {
    let selection = select_midi_port(port("MPE Synth"), MidiPortReport::universal_midi_packets(), &[], "r").unwrap();
    assert_eq!(selection.selection.mode.name, OutputModeName::Unavailable, "no MIDI 2 fact is confirmed");
    assert_eq!(selection.policy, None, "the projector has no route for this port");
}

#[test]
fn key_number_bytes_are_one_note_on_and_one_note_off_on_the_first_channel() {
    let mut output = MidiPortOutput::new(RealtimeProjectorPolicy {
        route: RealtimeProjectorRoute::KeyNumberOnly,
        identity: NoteIdentity::Unknown,
    });
    assert!(output.setup().unwrap().is_empty());
    // Key 69 (A4), strength 0.8 -> velocity 102; the offset of 31.2 cents is not sent.
    assert_eq!(bytes(&output.note_start(1, 69, 31.2, 0.8).unwrap()), [[0x90, 69, 102]]);
    assert_eq!(bytes(&output.note_end(1).unwrap()), [[0x80, 69, 0]]);
}

#[test]
fn mpe_bytes_put_each_note_on_its_own_channel_with_the_bend_after_the_note_on() {
    let policy = MpePolicy::new(15, 2400, true, MpeEnable::AlreadyOn, false).unwrap();
    let mut output =
        MidiPortOutput::new(RealtimeProjectorPolicy { route: RealtimeProjectorRoute::Mpe(policy), identity: NoteIdentity::ChannelAndKey });
    assert!(output.setup().unwrap().is_empty(), "MPE is on as loaded and the range is not settable");

    // Member channel 2 is status nibble 1. 50 cents of 2,400: 8192 + 171 = 8363 = 65 * 128 + 43.
    let first = output.note_start(1, 69, 50.0, 0.8).unwrap();
    assert_eq!(bytes(&first), [vec![0x91, 69, 102], vec![0xE1, 43, 65]]);
    assert_eq!(first.iter().map(|packet| packet.after_note_on).collect::<Vec<_>>(), [false, true]);
    // A second note with the same key number: member channel 3, bend at centre (8192 = 64 * 128).
    assert_eq!(bytes(&output.note_start(2, 69, 0.0, 0.8).unwrap()), [vec![0x92, 69, 102], vec![0xE2, 0, 64]]);
    // The Note Off alone: the dying sound keeps its bend.
    assert_eq!(bytes(&output.note_end(1).unwrap()), [[0x81, 69, 0]]);
}

#[test]
fn mpe_setup_bytes_are_the_configuration_message_then_each_member_channels_range() {
    let policy = MpePolicy::new(15, 1200, false, MpeEnable::ConfigurationMessage, true).unwrap();
    let mut output =
        MidiPortOutput::new(RealtimeProjectorPolicy { route: RealtimeProjectorRoute::Mpe(policy), identity: NoteIdentity::ChannelAndKey });
    let setup = bytes(&output.setup().unwrap());
    assert_eq!(setup.len(), 96);
    // Registered parameter 0/6 on the manager channel, data entry 15 member channels, then the reset to "none".
    assert_eq!(&setup[..6], &[[0xB0, 101, 0], [0xB0, 100, 6], [0xB0, 6, 15], [0xB0, 38, 0], [0xB0, 101, 127], [0xB0, 100, 127]]);
    // Registered parameter 0/0 (pitch-bend sensitivity) on member channel 2: 12 twelve-equal steps, 0 cents.
    assert_eq!(&setup[6..10], &[[0xB1, 101, 0], [0xB1, 100, 0], [0xB1, 6, 12], [0xB1, 38, 0]]);
    // This receiver takes the bend before the Note On: 50 cents of 1,200 = 8192 + 341 = 8533 = 66 * 128 + 85.
    assert_eq!(bytes(&output.note_start(1, 69, 50.0, 0.8).unwrap()), [vec![0xE1, 85, 66], vec![0x91, 69, 102]]);
}

#[test]
fn a_note_stated_by_its_frequency_takes_the_nearest_key_and_the_offset_from_it() {
    let policy = MpePolicy::new(15, 2400, true, MpeEnable::AlreadyOn, false).unwrap();
    let mut output =
        MidiPortOutput::new(RealtimeProjectorPolicy { route: RealtimeProjectorRoute::Mpe(policy), identity: NoteIdentity::ChannelAndKey });
    // 440 Hz raised by 50.5 cents is nearer key 70 (A sharp 4) than key 69.
    let above = output.note_start_at_frequency(1, 440.0 * 2.0_f64.powf(50.5 / 1200.0), 0.8).unwrap();
    assert_eq!(above[0].bytes, [0x91, 70, 102]);
    // 440 Hz lowered by 31.2 cents: key 69, bend 8192 - round(31.2 / 2400 * 8192) = 8192 - 106 = 8086 = 63 * 128 + 22.
    let flat = output.note_start_at_frequency(2, 440.0 * 2.0_f64.powf(-31.2 / 1200.0), 0.8).unwrap();
    assert_eq!(bytes(&flat), [vec![0x92, 69, 102], vec![0xE2, 22, 63]]);
    assert!(output.note_start_at_frequency(3, f64::NAN, 0.8).is_err());
}

#[test]
fn reset_releases_every_held_note_and_forgets_it() {
    let mut output = MidiPortOutput::new(RealtimeProjectorPolicy {
        route: RealtimeProjectorRoute::KeyNumberOnly,
        identity: NoteIdentity::Unknown,
    });
    output.note_start(1, 69, 0.0, 0.8).unwrap();
    output.note_start(2, 71, 0.0, 0.8).unwrap();
    assert_eq!(bytes(&output.reset()), [[0x80, 69, 0], [0x80, 71, 0]]);
    assert!(output.reset().is_empty());
    assert!(output.note_end(1).is_err(), "a released note cannot be ended twice");
}

#[test]
fn a_refused_note_sends_nothing_and_a_tuning_route_is_not_a_port_route() {
    let policy = MpePolicy::new(1, 2400, true, MpeEnable::AlreadyOn, false).unwrap();
    let mut output =
        MidiPortOutput::new(RealtimeProjectorPolicy { route: RealtimeProjectorRoute::Mpe(policy), identity: NoteIdentity::ChannelAndKey });
    output.note_start(1, 69, 0.0, 0.8).unwrap();
    assert!(output.note_start(2, 70, 0.0, 0.8).is_err(), "the one member channel is sounding");
    assert_eq!(bytes(&output.reset()), [[0x81, 69, 0]], "only the accepted note is held");

    let mut tuned = MidiPortOutput::new(RealtimeProjectorPolicy {
        route: RealtimeProjectorRoute::Vst3TuningExpression,
        identity: NoteIdentity::NoteId,
    });
    assert!(tuned.note_start(1, 69, 10.0, 0.8).is_err(), "a tuning note expression is not a MIDI 1.0 message");
    assert!(tuned.reset().is_empty(), "the refused note is not held");
}
