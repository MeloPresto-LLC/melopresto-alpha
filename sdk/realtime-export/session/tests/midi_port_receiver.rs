// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Over a cable an app learns a MIDI port's name, not the synthesizer behind
//! it, so the user may state which receiver listens behind a port. The bytes
//! expected here are written out by hand from the MIDI 1.0 and MPE (MIDI
//! Polyphonic Expression) specifications.

use melo_realtime_session::{
    load_receiver_profiles, midi_port_receiver_choices, select_midi_port, select_midi_port_for_receiver,
    CapabilityDomain, CapabilityProvenance, EndpointIdentity, MidiPortOutput, MidiPortReport, MidiPortSelection,
    OutputModeName, ReceiverProfile, ReceiverStatement, RealtimeProjectorRoute, SelectionConfidence,
};

fn shipped() -> Vec<ReceiverProfile> {
    load_receiver_profiles(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles")).unwrap()
}

/// A phone joined to a computer by USB: the port is named after the phone.
fn phone_port() -> EndpointIdentity {
    EndpointIdentity::new("Pixel 8", "1.0", "android-midi:3:MIDI1_BYTES")
}

fn select(endpoint: EndpointIdentity, statement: &ReceiverStatement) -> Result<MidiPortSelection, String> {
    select_midi_port_for_receiver(endpoint, MidiPortReport::midi1_bytes(), statement, &shipped(), "r")
}

fn stated_profile(id: &str) -> ReceiverStatement {
    ReceiverStatement::Profile { profile_id: id.to_string() }
}

fn bytes(packets: &[melo_realtime_session::MidiPortPacket]) -> Vec<Vec<u8>> {
    packets.iter().map(|packet| packet.bytes.clone()).collect()
}

#[test]
fn an_unnamed_port_with_nothing_stated_still_gets_key_numbers_alone() {
    let stated = select(phone_port(), &ReceiverStatement::Nothing).unwrap();
    let plain = select_midi_port(phone_port(), MidiPortReport::midi1_bytes(), &shipped(), "r").unwrap();
    assert_eq!(stated, plain, "stating nothing is the selection by the port's own name");
    assert_eq!(stated.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    assert_eq!(stated.selection.mode.selected_profile, None);
    assert_eq!(stated.selection.mode.reason, "MIDI 1 is confirmed; no richer tuning facility is confirmed");
    assert_eq!(stated.receiver_statement, ReceiverStatement::Nothing);
}

#[test]
fn a_port_stated_as_an_mpe_synthesizer_is_set_up_and_sent_the_bend_before_each_note_on() {
    let stated = select(phone_port(), &ReceiverStatement::MpeSynthesizer).unwrap();
    assert_eq!(stated.selection.mode.name, OutputModeName::LegacyMidi1Mpe);
    assert_eq!(stated.selection.mode.selected_profile, None, "no measured profile is used");
    assert_eq!(stated.selection.mode.confidence, SelectionConfidence::ManuallyForced);
    assert_eq!(
        stated.selection.mode.reason,
        "the user states that the receiver is a conforming MPE synthesizer; MIDI 1 and MPE are confirmed"
    );
    // The MPE facts are recorded as stated by the user; that the port takes MIDI 1.0 bytes is the port's own report.
    let provenance = |domain, key| stated.capabilities.fact(domain, key).map(|fact| fact.provenance);
    assert_eq!(provenance(CapabilityDomain::Microtuning, "mpe"), Some(CapabilityProvenance::ManualOverride));
    assert_eq!(
        provenance(CapabilityDomain::Ordering, "mpe_pitch_bend_follows_note_on"),
        Some(CapabilityProvenance::ManualOverride)
    );
    assert_eq!(provenance(CapabilityDomain::Protocols, "midi1"), Some(CapabilityProvenance::ReceiverReport));

    let policy = stated.policy.expect("a projector route");
    let RealtimeProjectorRoute::Mpe(mpe) = policy.route else { panic!("an MPE route") };
    assert_eq!(mpe.pitch_bend_range_cents(), 4800);
    assert!(!mpe.pitch_bend_follows_note_on());

    let mut output = MidiPortOutput::new(policy);
    let setup = bytes(&output.setup().unwrap());
    // The MPE Configuration Message: registered parameter 0/6 on the manager channel (channel 1, status 0xB0),
    // data entry 15 member channels and 0, then registered parameter "none" (127/127).
    assert_eq!(&setup[..6], &[[0xB0, 101, 0], [0xB0, 100, 6], [0xB0, 6, 15], [0xB0, 38, 0], [0xB0, 101, 127], [0xB0, 100, 127]]);
    // Then on each member channel, 2 through 16 (status 0xB1 through 0xBF): registered parameter 0/0, pitch-bend
    // sensitivity, 48 twelve-equal steps and 0 cents, then registered parameter "none".
    assert_eq!(setup.len(), 6 + 15 * 6);
    for (member, messages) in setup[6..].chunks(6).enumerate() {
        let status = 0xB1 + u8::try_from(member).unwrap();
        assert_eq!(
            messages,
            &[[status, 101, 0], [status, 100, 0], [status, 6, 48], [status, 38, 0], [status, 101, 127], [status, 100, 127]]
        );
    }
    // Key 69 (A4) raised 50 cents, strength 0.8: 50 cents of 4,800 is round(8192 * 50 / 4800) = 85 above the
    // centre 8192, so 8277 = 64 * 128 + 85, sent least significant byte first on member channel 2 (0xE1), and
    // before the Note On (0x91, velocity round(0.8 * 127) = 102).
    let first = output.note_start(1, 69, 50.0, 0.8).unwrap();
    assert_eq!(bytes(&first), [vec![0xE1, 85, 64], vec![0x91, 69, 102]]);
    assert!(first.iter().all(|packet| !packet.after_note_on));
    // A second note lowered 31.2 cents: round(8192 * 31.2 / 4800) = 53 below the centre, 8139 = 63 * 128 + 75,
    // on member channel 3 (0xE2), again before its Note On.
    assert_eq!(bytes(&output.note_start(2, 69, -31.2, 0.8).unwrap()), [vec![0xE2, 75, 63], vec![0x92, 69, 102]]);
}

#[test]
fn a_port_stated_as_a_profile_gets_what_a_port_named_for_that_profile_gets() {
    let named = select(EndpointIdentity::new("surge-xt", "1.3.4", "coremidi:surge-xt"), &ReceiverStatement::Nothing).unwrap();
    assert_eq!(named.selection.mode.selected_profile.as_deref(), Some("surge-xt-1-midi-port"));
    let stated = select(phone_port(), &stated_profile("surge-xt-1-midi-port")).unwrap();
    assert_eq!(stated.selection.mode.name, named.selection.mode.name);
    assert_eq!(stated.selection.mode.selected_profile, named.selection.mode.selected_profile);
    assert_eq!(stated.selection.mode.confidence, named.selection.mode.confidence);
    assert_eq!(stated.selection.mode.category, named.selection.mode.category);
    assert_eq!(stated.policy, named.policy);
    for domain in [
        CapabilityDomain::Protocols,
        CapabilityDomain::Profiles,
        CapabilityDomain::Microtuning,
        CapabilityDomain::Controls,
        CapabilityDomain::Resolution,
        CapabilityDomain::Pacing,
        CapabilityDomain::Ordering,
    ] {
        let map = |selection: &MidiPortSelection| match domain {
            CapabilityDomain::Protocols => selection.capabilities.protocols.clone(),
            CapabilityDomain::Profiles => selection.capabilities.profiles.clone(),
            CapabilityDomain::Microtuning => selection.capabilities.microtuning.clone(),
            CapabilityDomain::Controls => selection.capabilities.controls.clone(),
            CapabilityDomain::Resolution => selection.capabilities.resolution.clone(),
            CapabilityDomain::Pacing => selection.capabilities.pacing.clone(),
            CapabilityDomain::Ordering => selection.capabilities.ordering.clone(),
        };
        assert_eq!(map(&stated), map(&named), "{domain:?}: the measured facts keep their measured provenance");
    }
    assert_eq!(stated.capabilities.endpoint, phone_port(), "the port is still the port it is");
    assert_eq!(
        stated.selection.mode.reason,
        format!("the user states that the receiver is Surge XT 1 on a MIDI port (receiver profile surge-xt-1-midi-port); {}", named.selection.mode.reason)
    );
    assert_eq!(stated.receiver_statement, stated_profile("surge-xt-1-midi-port"));
    let mut stated_output = MidiPortOutput::new(stated.policy.unwrap());
    let mut named_output = MidiPortOutput::new(named.policy.unwrap());
    assert_eq!(stated_output.setup().unwrap(), named_output.setup().unwrap());
    assert_eq!(stated_output.note_start(1, 69, 50.0, 0.8).unwrap(), named_output.note_start(1, 69, 50.0, 0.8).unwrap());
}

#[test]
fn key_numbers_alone_stated_for_a_port_whose_name_matches_a_profile_outranks_the_profile() {
    let surge = EndpointIdentity::new("surge-xt", "1.3.4", "coremidi:surge-xt");
    let stated = select(surge, &ReceiverStatement::KeyNumbersAlone).unwrap();
    assert_eq!(stated.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    assert_eq!(stated.selection.mode.selected_profile, None);
    assert_eq!(stated.policy.map(|policy| policy.route), Some(RealtimeProjectorRoute::KeyNumberOnly));
    assert_eq!(
        stated.selection.mode.reason,
        "the user states that the receiver follows key numbers alone; MIDI 1 is confirmed; no richer tuning facility is confirmed"
    );
    let mpe = stated.capabilities.fact(CapabilityDomain::Microtuning, "mpe").unwrap();
    assert_eq!((mpe.confirmed_boolean(), mpe.provenance), (Some(false), CapabilityProvenance::ManualOverride));
}

#[test]
fn a_hosted_plug_in_s_profile_or_an_unknown_profile_stated_for_a_port_is_refused() {
    for hosted in ["surge-xt-1", "surge-xt-1-clap", "surge-xt-aap-0-9"] {
        let error = select(phone_port(), &stated_profile(hosted)).unwrap_err();
        assert!(error.contains("hosted") && error.contains(hosted), "{hosted}: {error}");
    }
    // A profile for a receiver that takes no MIDI 1.0 messages does not describe a synthesizer behind a MIDI port.
    let error = select(phone_port(), &stated_profile("supercollider-3")).unwrap_err();
    assert!(error.contains("supercollider-3"), "{error}");
    let error = select(phone_port(), &stated_profile("no-such-profile")).unwrap_err();
    assert!(error.contains("no-such-profile"), "{error}");
}

#[test]
fn the_receiver_choices_are_the_name_deciding_one_the_three_general_ones_then_each_profile_for_a_port() {
    let profiles = shipped();
    let choices = midi_port_receiver_choices(&profiles);
    // The first entry states nothing, so that a user who stated a receiver can let the port's name decide again.
    assert_eq!(choices[0].receiver, ReceiverStatement::Nothing);
    assert_eq!(choices[0].label, "The destination's name decides");
    assert_eq!(choices.iter().filter(|choice| choice.receiver == ReceiverStatement::Nothing).count(), 1);
    assert_eq!(choices[1].receiver, ReceiverStatement::KeyNumbersAlone);
    assert_eq!(choices[1].label, "Key numbers alone");
    assert_eq!(choices[2].receiver, ReceiverStatement::MpeSynthesizer);
    assert_eq!(choices[2].label, "MPE synthesizer");
    let surge = choices.iter().find(|choice| choice.receiver == stated_profile("surge-xt-1-midi-port")).expect("Surge XT on a port");
    assert_eq!(surge.label, "Surge XT 1 on a MIDI port");
    assert_eq!(choices[3].receiver, ReceiverStatement::Midi2AbsolutePitch);
    for choice in &choices[4..] {
        let ReceiverStatement::Profile { profile_id } = &choice.receiver else { panic!("{choice:?}") };
        let profile = profiles.iter().find(|profile| &profile.profile_id == profile_id).unwrap();
        assert_eq!(choice.label, profile.display_name);
        let route = profile.endpoint_match.route_prefix.as_deref();
        assert!(route.and_then(melo_realtime_session::HostedPluginFormat::of_route).is_none(), "{profile_id} is a hosted plug-in's");
    }
    // Every listed choice is one the selection accepts.
    for choice in &choices {
        let transport=if choice.receiver==ReceiverStatement::Midi2AbsolutePitch {MidiPortReport::universal_midi_packets()}else{MidiPortReport::midi1_bytes()};
        assert!(select_midi_port_for_receiver(phone_port(),transport,&choice.receiver,&profiles,"r").is_ok(), "{choice:?}");
    }
    assert!(!choices.iter().any(|choice| choice.receiver == stated_profile("supercollider-3")));
}

#[test]
fn choosing_the_name_deciding_entry_after_a_statement_lets_the_port_s_name_decide_again() {
    let surge = || EndpointIdentity::new("surge-xt", "1.3.4", "coremidi:surge-xt");
    let named = select(surge(), &ReceiverStatement::Nothing).unwrap();
    let stated = select(surge(), &ReceiverStatement::KeyNumbersAlone).unwrap();
    assert_ne!(stated.selection.mode.selected_profile, named.selection.mode.selected_profile);
    let entry = midi_port_receiver_choices(&shipped()).remove(0);
    let again = select(surge(), &entry.receiver).unwrap();
    assert_eq!(again, named, "the entry gives exactly the selection by the port's own name");
    assert_eq!(again.selection.mode.selected_profile.as_deref(), Some("surge-xt-1-midi-port"));
    assert_eq!(again.receiver_statement, ReceiverStatement::Nothing);
}

#[test]
fn a_statement_is_stored_as_plain_json() {
    for (statement, json) in [
        (ReceiverStatement::Nothing, r#"{"kind":"nothing"}"#),
        (ReceiverStatement::KeyNumbersAlone, r#"{"kind":"key_numbers_alone"}"#),
        (ReceiverStatement::MpeSynthesizer, r#"{"kind":"mpe_synthesizer"}"#),
        (stated_profile("surge-xt-1-midi-port"), r#"{"kind":"profile","profile_id":"surge-xt-1-midi-port"}"#),
    ] {
        assert_eq!(serde_json::to_string(&statement).unwrap(), json);
        assert_eq!(serde_json::from_str::<ReceiverStatement>(json).unwrap(), statement);
    }
}

#[test]
fn midi2_requires_both_ump_transport_and_explicit_absolute_pitch_support() {
    let select = |transport, statement| select_midi_port_for_receiver(phone_port(),transport,&statement,&[],"r");
    assert!(select(MidiPortReport::midi1_bytes(),ReceiverStatement::Midi2AbsolutePitch).is_err());
    let unstated=select(MidiPortReport::universal_midi_packets(),ReceiverStatement::Nothing).unwrap();assert!(!unstated.midi2_absolute_pitch);
    let stated=select(MidiPortReport::universal_midi_packets(),ReceiverStatement::Midi2AbsolutePitch).unwrap();
    assert!(stated.midi2_absolute_pitch);assert_eq!(stated.selection.mode.name,OutputModeName::LegacyMidi2);assert!(stated.policy.is_none());
}
