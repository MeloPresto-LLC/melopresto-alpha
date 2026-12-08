// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! An AAP (Audio Plugins For Android) synthesizer is its own installed app
//! that a host app calls across processes. It is selected for by the same
//! function as a VST3 or CLAP plug-in: from the profile of its own format and
//! from what the plug-in itself states, which is that it has a `midi2` port
//! that takes UMP (Universal MIDI Packets).

use melo_realtime_session::{
    aap_plugin_endpoint, load_receiver_profiles, select_hosted_plugin, select_hosted_plugin_route, select_midi_port, EndpointIdentity,
    HostedNativeTransport, HostedPluginRoute,
    HostedNoteTransport, HostedPluginFormat, HostedPluginReport, MidiPortReport, MpeEnable, NoteIdentity, OutputModeName,
    ReceiverProfile, RealtimeProjectorRoute,
};

const SURGE: &str = "org.example.ports.surge/surge-id";
const BUILD: &str = "1.0.0 (60)";

fn profile(id: &str, name: &str, version: &str, route: &str, facts: &str) -> ReceiverProfile {
    ReceiverProfile::from_json(&format!(
        r#"{{"schema_version": "melo-receiver-profile/v2", "profile_id": "{id}", "display_name": "{id}",
            "profile_kind": "built_in", "category": "legacy", "voice_allocation_policy": "omit_new_note",
            "basic_midi_policy": "polyphonic_quantized",
            "endpoint_match": {{"stable_id_prefix": "{name}", "firmware_prefix": "{version}", "route_prefix": {route}}},
            "facts": [{facts}], "source_evidence": ["test"]}}"#
    ))
    .unwrap()
}

const MPE_FACTS: &str = r#"{"domain": "protocols", "key": "aap_midi_ump", "value": true},
    {"domain": "microtuning", "key": "mpe", "value": true},
    {"domain": "microtuning", "key": "mpe_enable", "value": "configuration_message"},
    {"domain": "microtuning", "key": "mpe_pitch_bend_range_semitones", "value": 48},
    {"domain": "ordering", "key": "mpe_pitch_bend_follows_note_on", "value": false},
    {"domain": "ordering", "key": "note_identity", "value": "channel_and_key"}"#;

const KEY_FACTS: &str = r#"{"domain": "protocols", "key": "aap_midi_ump", "value": true},
    {"domain": "microtuning", "key": "mpe", "value": false},
    {"domain": "ordering", "key": "note_identity", "value": "key"}"#;

fn profiles() -> Vec<ReceiverProfile> {
    vec![
        profile("surge-aap", SURGE, BUILD, "\"aap\"", MPE_FACTS),
        profile("odin-aap", "org.example.ports.odin/odin-id", "1.0.0 (90)", "\"aap\"", KEY_FACTS),
    ]
}

fn aap(name: &str, version: &str, profiles: &[ReceiverProfile]) -> melo_realtime_session::HostedPluginSelection {
    select_hosted_plugin(name, version, HostedPluginReport::aap(true), profiles, "r").unwrap()
}

#[test]
fn the_aap_format_has_the_route_word_aap() {
    assert_eq!(HostedPluginFormat::Aap.route(), "aap");
    assert_eq!(HostedPluginFormat::of_route("aap"), Some(HostedPluginFormat::Aap));
    assert_eq!(HostedPluginFormat::of_route("vst3"), Some(HostedPluginFormat::Vst3));
    assert_eq!(HostedPluginFormat::of_route("clap"), Some(HostedPluginFormat::Clap));
    assert_eq!(HostedPluginFormat::of_route("android-midi:7:MIDI1_BYTES"), None);
    // Every format is in the one list, with its own route word.
    let routes: Vec<&str> = HostedPluginFormat::ALL.iter().map(|format| format.route()).collect();
    assert_eq!(routes, ["vst3", "clap", "aap", "auv3"]);
}

#[test]
fn an_aap_plug_in_is_known_by_its_package_its_plug_in_identifier_and_the_packages_version() {
    // Android states the package, its version name and its version code; the AAP host library states the
    // plug-in identifier. One package may hold several plug-ins, so both names are needed.
    let endpoint = aap_plugin_endpoint("org.example.ports.surge", "surge-id", "1.0.0", 60);
    assert_eq!(endpoint, EndpointIdentity::new(SURGE, BUILD, "aap"));
    // The version code closes the text, so build 60 is not a prefix of build 600.
    let later = aap_plugin_endpoint("org.example.ports.surge", "surge-id", "1.0.0", 600);
    let selected = aap(&later.stable_id, &later.firmware, &profiles());
    assert_eq!(selected.selection.mode.selected_profile, None);
}

#[test]
fn an_aap_plug_in_takes_mpe_when_its_profile_confirms_it_and_key_numbers_otherwise() {
    let profiles = profiles();
    let mpe = aap(SURGE, BUILD, &profiles);
    assert_eq!(mpe.selection.mode.name, OutputModeName::LegacyMidi1Mpe);
    assert_eq!(mpe.selection.mode.selected_profile.as_deref(), Some("surge-aap"));
    assert_eq!(mpe.selection.report.fallback, Some(OutputModeName::LegacyMidi1Basic));
    assert_eq!(mpe.capabilities.endpoint.route, "aap");
    let RealtimeProjectorRoute::Mpe(policy) = mpe.policy.route else {
        panic!("an MPE route");
    };
    assert_eq!((policy.pitch_bend_range_cents(), policy.enable()), (4800, MpeEnable::ConfigurationMessage));
    assert!(!policy.pitch_bend_follows_note_on());
    assert_eq!(mpe.policy.identity, NoteIdentity::ChannelAndKey);

    let keys = aap("org.example.ports.odin/odin-id", "1.0.0 (90)", &profiles);
    assert_eq!(keys.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    assert_eq!(keys.selection.mode.selected_profile.as_deref(), Some("odin-aap"));
    assert_eq!(keys.policy.route, RealtimeProjectorRoute::KeyNumberOnly);
    assert_eq!(keys.policy.identity, NoteIdentity::Key);
    assert_eq!(keys.selection.report.pitch_error.maximum_absolute_cents, None, "key numbers alone state no exact pitch");

    // No profile: nothing is assumed about what the synthesizer follows.
    let unknown = aap("org.example.other/other-id", "2.0 (7)", &profiles);
    assert_eq!(unknown.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    assert_eq!(unknown.selection.mode.selected_profile, None);
    assert_eq!(unknown.policy.route, RealtimeProjectorRoute::KeyNumberOnly);
    assert_eq!(unknown.policy.identity, NoteIdentity::Unknown);
}

#[test]
fn a_port_that_takes_universal_midi_packets_is_no_proof_of_per_note_pitch() {
    // A profile of another build of the same plug-in does not apply, so only the plug-in's own statement is known.
    let other_build = aap(SURGE, "1.0.0 (61)", &profiles());
    assert_eq!(other_build.selection.mode.selected_profile, None);
    assert_eq!(other_build.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    // A profile that states only that MIDI 2.0 per-note pitch is not followed selects nothing but key numbers.
    let measured = [profile(
        "no-per-note-pitch",
        SURGE,
        BUILD,
        "\"aap\"",
        r#"{"domain": "protocols", "key": "aap_midi_ump", "value": true},
           {"domain": "microtuning", "key": "midi2_per_note_pitch_bend", "value": false}"#,
    )];
    assert_eq!(aap(SURGE, BUILD, &measured).selection.mode.name, OutputModeName::LegacyMidi1Basic);
}

#[test]
fn an_aap_route_needs_the_midi2_port_the_plug_in_itself_states() {
    // The profile says MPE is followed, and this plug-in states no `midi2` port: nothing can be delivered.
    let refused = select_hosted_plugin(SURGE, BUILD, HostedPluginReport::aap(false), &profiles(), "r");
    assert!(refused.is_err());
}

#[test]
fn an_aap_plug_in_is_never_selected_the_mts_esp_mode() {
    // MTS-ESP is ODDSound's shared tuning table. No AAP plug-in was measured as its client, and its table
    // writes are not Universal MIDI Packets: even a profile and a host that state every MTS-ESP fact
    // select MPE or key numbers for an AAP plug-in.
    let client = [profile(
        "client-aap",
        SURGE,
        BUILD,
        "\"aap\"",
        r#"{"domain": "protocols", "key": "aap_midi_ump", "value": true},
           {"domain": "microtuning", "key": "mts_esp_client", "value": true},
           {"domain": "microtuning", "key": "mts_esp_per_channel", "value": true}"#,
    )];
    let report = HostedPluginReport::aap(true).with_mts_esp_master(true);
    let hosted = select_hosted_plugin(SURGE, BUILD, report, &client, "r").unwrap();
    assert_eq!(hosted.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    assert_eq!(hosted.note_transport, HostedNoteTransport::UniversalMidiPackets);
}

#[test]
fn an_aap_host_is_told_to_send_universal_midi_packets_on_every_route() {
    let profiles = profiles();
    assert_eq!(aap(SURGE, BUILD, &profiles).note_transport, HostedNoteTransport::UniversalMidiPackets);
    assert_eq!(
        aap("org.example.ports.odin/odin-id", "1.0.0 (90)", &profiles).note_transport,
        HostedNoteTransport::UniversalMidiPackets
    );
    assert_eq!(aap("org.example.other/other-id", "2.0 (7)", &profiles).note_transport, HostedNoteTransport::UniversalMidiPackets);
}

#[test]
fn the_facts_measured_for_an_aap_plug_in_are_true_or_false() {
    // That its port takes Universal MIDI Packets, and whether it follows each MIDI 2.0 form of pitch.
    let facts = [
        ("protocols", "aap_midi_ump"),
        ("microtuning", "mpe_as_midi2_channel_voice"),
        ("microtuning", "midi2_note_on_pitch"),
        ("microtuning", "midi2_per_note_pitch_bend"),
        ("microtuning", "midi2_registered_per_note_pitch"),
    ];
    let schema = std::fs::read_to_string(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles/schema.json")).unwrap();
    for (domain, key) in facts {
        let worded = ReceiverProfile::from_json(&format!(
            r#"{{"schema_version": "melo-receiver-profile/v2", "profile_id": "p", "display_name": "p",
                "profile_kind": "built_in", "category": "legacy", "voice_allocation_policy": "omit_new_note",
                "basic_midi_policy": "polyphonic_quantized",
                "endpoint_match": {{"stable_id_prefix": "p", "firmware_prefix": null, "route_prefix": "aap"}},
                "facts": [{{"domain": "{domain}", "key": "{key}", "value": "yes"}}], "source_evidence": ["test"]}}"#
        ));
        assert!(worded.unwrap_err().contains("wrong kind"), "{key}");
        assert!(schema.contains(&format!("\"{key}\"")), "schema.json types {key}");
    }
}

/// One synthesizer name with a profile in every hosted format, each stating
/// the facts of its own format, and a profile for a MIDI port of that name.
fn one_name_in_every_format(name: &str) -> Vec<ReceiverProfile> {
    vec![
        profile(
            "same-vst3",
            name,
            "1.",
            "\"vst3\"",
            r#"{"domain": "protocols", "key": "vst3_note_events", "value": true},
               {"domain": "microtuning", "key": "vst3_note_on_tuning", "value": true}"#,
        ),
        profile("same-clap", name, "1.", "\"clap\"", r#"{"domain": "microtuning", "key": "clap_tuning_expression", "value": true}"#),
        profile("same-aap", name, "1.", "\"aap\"", MPE_FACTS),
    ]
}

#[test]
fn a_profile_of_one_hosted_format_never_matches_another_format() {
    let profiles = one_name_in_every_format("Same Synth");
    let select = |report| select_hosted_plugin("Same Synth", "1.3.4", report, &profiles, "r").unwrap();
    let vst3 = select(HostedPluginReport::vst3(false, true));
    assert_eq!(vst3.selection.mode.selected_profile.as_deref(), Some("same-vst3"));
    assert_eq!(vst3.selection.mode.name, OutputModeName::Vst3NoteOnTuning);
    let clap = select(HostedPluginReport::clap(true, true));
    assert_eq!(clap.selection.mode.selected_profile.as_deref(), Some("same-clap"));
    assert_eq!(clap.selection.mode.name, OutputModeName::ClapTuningExpression);
    let aap = select(HostedPluginReport::aap(true));
    assert_eq!(aap.selection.mode.selected_profile.as_deref(), Some("same-aap"));
    assert_eq!(aap.selection.mode.name, OutputModeName::LegacyMidi1Mpe);

    // With only the desktop profiles, the AAP build of that name has no profile: key numbers alone.
    let desktop_only = &profiles[..2];
    let aap = select_hosted_plugin("Same Synth", "1.3.4", HostedPluginReport::aap(true), desktop_only, "r").unwrap();
    assert_eq!(aap.selection.mode.selected_profile, None);
    assert_eq!(aap.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    // With only the AAP profile, the desktop builds of that name have no profile, and MPE is not assumed for them.
    let aap_only = &profiles[2..];
    for report in [HostedPluginReport::vst3(false, true), HostedPluginReport::clap(true, true)] {
        let desktop = select_hosted_plugin("Same Synth", "1.3.4", report, aap_only, "r").unwrap();
        assert_eq!(desktop.selection.mode.selected_profile, None);
        assert_eq!(desktop.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    }
}

#[test]
fn no_hosted_format_s_profile_matches_a_midi_port() {
    // The rule is general: it is tried on every format the crate has, so a format added later is tried too.
    for format in HostedPluginFormat::ALL {
        let hosted = profile(
            "hosted",
            "Same Synth",
            "1.",
            &format!("\"{}\"", format.route()),
            r#"{"domain": "protocols", "key": "midi1", "value": true}, {"domain": "microtuning", "key": "mpe", "value": true}"#,
        );
        // A port whose route begins with the format's word is still a port, and the profile still does not apply.
        for route in ["android-midi:7:MIDI1_BYTES".to_string(), format.route().to_string(), format!("{}:7", format.route())] {
            let port = EndpointIdentity::new("Same Synth", "1.0", route.clone());
            let selected = select_midi_port(port, MidiPortReport::midi1_bytes(), std::slice::from_ref(&hosted), "r").unwrap();
            assert_eq!(selected.selection.mode.selected_profile, None, "{} profile on port route {route}", format.route());
            assert_eq!(selected.selection.mode.name, OutputModeName::LegacyMidi1Basic);
        }
    }
    // A port profile of the same name applies to the port, and to no hosted plug-in.
    let port_profile = profile(
        "same-port",
        "Same Synth",
        "1.",
        "null",
        r#"{"domain": "protocols", "key": "midi1", "value": true}, {"domain": "microtuning", "key": "mpe", "value": true}"#,
    );
    let port = EndpointIdentity::new("Same Synth", "1.0", "android-midi:7:MIDI1_BYTES");
    let selected = select_midi_port(port, MidiPortReport::midi1_bytes(), std::slice::from_ref(&port_profile), "r").unwrap();
    assert_eq!(selected.selection.mode.selected_profile.as_deref(), Some("same-port"));
    let aap = select_hosted_plugin("Same Synth", "1.0", HostedPluginReport::aap(true), std::slice::from_ref(&port_profile), "r").unwrap();
    assert_eq!(aap.selection.mode.selected_profile, None, "a MIDI port's profile is not an AAP plug-in's");
    assert_eq!(aap.selection.mode.name, OutputModeName::LegacyMidi1Basic);
}

fn shipped() -> Vec<ReceiverProfile> {
    load_receiver_profiles(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles")).unwrap()
}

/// The measured builds as the Part 1 claims file names them: package,
/// plug-in identifier, version name and version code.
fn measured_builds() -> Vec<(String, EndpointIdentity)> {
    let claims = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance/realtime-export/android-aap/part1-claims.json");
    let claims: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(claims).unwrap()).unwrap();
    claims["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|claim| {
            let plugin = &claim["plugin"];
            let text = |key: &str| plugin[key].as_str().unwrap();
            (
                claim["profile_id"].as_str().unwrap().to_string(),
                aap_plugin_endpoint(text("package"), text("plugin_id"), text("version_name"), plugin["version_code"].as_u64().unwrap()),
            )
        })
        .collect()
}

#[test]
fn every_shipped_aap_profile_selects_the_mode_its_measurements_support() {
    let profiles = shipped();
    let builds = measured_builds();
    // Profile, mode, and for MPE: range in cents, how MPE is switched on, bend after the Note On, range settable.
    let mpe = |range, enable, follows, settable| Some((range, enable, follows, settable));
    let expected = [
        ("surge-xt-aap-0-9", OutputModeName::LegacyMidi1Mpe, mpe(4800, MpeEnable::ConfigurationMessage, false, true), NoteIdentity::ChannelAndKey),
        ("dexed-aap-0-9", OutputModeName::LegacyMidi1Mpe, mpe(2400, MpeEnable::AlreadyOn, true, false), NoteIdentity::ChannelAndKey),
        ("odin2-aap-0-9", OutputModeName::LegacyMidi1Basic, None, NoteIdentity::Key),
        ("ob-xf-aap-0-9", OutputModeName::LegacyMidi1Basic, None, NoteIdentity::Key),
    ];
    assert_eq!(builds.len(), expected.len() + 2);
    // MeloPresto Synth, the AAP plug-in inside MeloPresto Jammer's package, is measured to read MeloPresto
    // Support: its own route, not the projector's. Its identity is Jammer's package and version.
    let (_, endpoint) = builds.iter().find(|(id, _)| id == "melopresto-synth-in-jammer-0-1").expect("MeloPresto Synth");
    assert!(endpoint.stable_id == "com.melopresto.jammer/urn:org.melopresto/synth", "{}", endpoint.stable_id);
    let route = select_hosted_plugin_route(&endpoint.stable_id, &endpoint.firmware, HostedPluginReport::aap(true), &profiles, "r").unwrap();
    let HostedPluginRoute::MeloPrestoSupport(native) = route else { panic!("MeloPresto Synth: {route:?}") };
    assert_eq!(native.selection.mode.name, OutputModeName::NativeMidi2);
    assert_eq!(native.selection.mode.selected_profile.as_deref(), Some("melopresto-synth-in-jammer-0-1"));
    assert_eq!(native.transport, HostedNativeTransport::NativeUniversalMidiPackets);
    // MeloPresto Singer, the second plug-in of the same library and package, reads MeloPresto Support too,
    // and each of the two is known by its own plug-in identifier.
    let (_, endpoint) = builds.iter().find(|(id, _)| id == "melopresto-singer-in-jammer-0-1").expect("MeloPresto Singer");
    assert!(endpoint.stable_id == "com.melopresto.jammer/urn:org.melopresto/singer", "{}", endpoint.stable_id);
    let route = select_hosted_plugin_route(&endpoint.stable_id, &endpoint.firmware, HostedPluginReport::aap(true), &profiles, "r").unwrap();
    let HostedPluginRoute::MeloPrestoSupport(native) = route else { panic!("MeloPresto Singer: {route:?}") };
    assert_eq!(native.selection.mode.name, OutputModeName::NativeMidi2);
    assert_eq!(native.selection.mode.selected_profile.as_deref(), Some("melopresto-singer-in-jammer-0-1"));
    for (profile_id, mode, mpe_facts, identity) in expected {
        let (_, endpoint) = builds.iter().find(|(id, _)| id == profile_id).expect(profile_id);
        let hosted = aap(&endpoint.stable_id, &endpoint.firmware, &profiles);
        assert_eq!(hosted.selection.mode.selected_profile.as_deref(), Some(profile_id));
        assert_eq!(hosted.selection.mode.name, mode, "{profile_id}");
        assert_eq!(hosted.policy.identity, identity, "{profile_id}");
        assert_eq!(hosted.note_transport, HostedNoteTransport::UniversalMidiPackets);
        match (hosted.policy.route, mpe_facts) {
            (RealtimeProjectorRoute::Mpe(policy), Some(facts)) => assert_eq!(
                (policy.pitch_bend_range_cents(), policy.enable(), policy.pitch_bend_follows_note_on(), policy.pitch_bend_range_settable()),
                facts,
                "{profile_id}"
            ),
            (RealtimeProjectorRoute::KeyNumberOnly, None) => {}
            (route, _) => panic!("{profile_id} has the route {route:?}"),
        }
    }
}

#[test]
fn the_shipped_aap_profiles_match_no_desktop_plug_in_and_no_midi_port() {
    let profiles = shipped();
    let aap_ids: Vec<&str> = profiles
        .iter()
        .filter(|profile| profile.endpoint_match.route_prefix.as_deref() == Some("aap"))
        .map(|profile| profile.profile_id.as_str())
        .collect();
    assert_eq!(aap_ids.len(), 6);
    for (_, endpoint) in measured_builds() {
        // The AAP build's own identity, stated by a desktop plug-in or by a port, finds no AAP profile.
        for report in [HostedPluginReport::vst3(false, true), HostedPluginReport::clap(true, true)] {
            let desktop = select_hosted_plugin(&endpoint.stable_id, &endpoint.firmware, report, &profiles, "r").unwrap();
            assert_eq!(desktop.selection.mode.selected_profile, None);
        }
        let port = EndpointIdentity::new(endpoint.stable_id.clone(), endpoint.firmware.clone(), "android-midi:7:MIDI1_BYTES");
        let on_a_port = select_midi_port(port, MidiPortReport::midi1_bytes(), &profiles, "r").unwrap();
        assert_eq!(on_a_port.selection.mode.selected_profile, None);
    }
    // The desktop builds and the MIDI port of the same synthesizers keep their own profiles.
    let surge_vst3 = select_hosted_plugin("Surge XT", "1.3.4", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap();
    assert_eq!(surge_vst3.selection.mode.selected_profile.as_deref(), Some("surge-xt-1"));
    let dexed_clap = select_hosted_plugin("Dexed", "1.1.0", HostedPluginReport::clap(false, true), &profiles, "r").unwrap();
    assert_eq!(dexed_clap.selection.mode.selected_profile.as_deref(), Some("dexed-1-clap"));
    let port = EndpointIdentity::new("surge-xt", "1.3.4", "coremidi:surge-xt");
    let surge_port = select_midi_port(port, MidiPortReport::midi1_bytes(), &profiles, "r").unwrap();
    assert_eq!(surge_port.selection.mode.selected_profile.as_deref(), Some("surge-xt-1-midi-port"));
    // And the desktop names, stated by an AAP plug-in, find no desktop profile.
    for (name, version) in [("Surge XT", "1.3.4"), ("Dexed", "1.1.0"), ("OB-Xf", "1.1.0.692"), ("surge-xt", "1.3.4")] {
        assert_eq!(aap(name, version, &profiles).selection.mode.selected_profile, None, "{name}");
    }
}
