// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! MTS-ESP is ODDSound's shared tuning table: one program, the master, sets
//! the pitch of each MIDI 1.0 key number, with a table per MIDI channel if it
//! chooses, and synthesizer plug-ins that are clients read it. A hosted
//! plug-in is sent its pitches that way only when it is measured to be a
//! client that reads a table per channel, when the host could register as
//! master, and when no tuning note expression or MPE (MIDI Polyphonic
//! Expression) route is confirmed.

use melo_realtime_session::{
    load_receiver_profiles, projector_policy, select_hosted_plugin, select_output_mode, CapabilityDomain,
    CapabilityProvenance, CapabilityStatus, CapabilityValue, EndpointIdentity, HostedNoteTransport, HostedPluginReport,
    NoteIdentity, OutputCapabilities, OutputModeName, ReceiverCategoryKind, ReceiverProfile, RealtimeProjectorRoute,
};

use CapabilityDomain::{Microtuning, Ordering, Protocols};
use CapabilityProvenance::{ProbeObserved, ReceiverReport};

fn set(capabilities: &mut OutputCapabilities, domain: CapabilityDomain, key: &str, value: bool, provenance: CapabilityProvenance) {
    capabilities
        .merge_fact(domain, key, CapabilityStatus::confirmed(CapabilityValue::Boolean(value), provenance, None))
        .unwrap();
}

/// A hosted VST3 plug-in that is an MTS-ESP client with a table per channel,
/// in a host that could register as master.
fn client() -> OutputCapabilities {
    let mut capabilities = OutputCapabilities::new(EndpointIdentity::new("plug-in", "1.0", "vst3"));
    set(&mut capabilities, Protocols, "vst3_note_events", true, ReceiverReport);
    set(&mut capabilities, Protocols, "vst3_midi_mapping", true, ReceiverReport);
    set(&mut capabilities, Protocols, "mts_esp_master_available", true, ReceiverReport);
    set(&mut capabilities, Microtuning, "mts_esp_client", true, ProbeObserved);
    set(&mut capabilities, Microtuning, "mts_esp_per_channel", true, ProbeObserved);
    capabilities
}

fn mode(capabilities: &OutputCapabilities) -> OutputModeName {
    select_output_mode(capabilities, ReceiverCategoryKind::Legacy, "report").mode.name
}

#[test]
fn mts_esp_master_ranks_after_the_tuning_routes_and_mpe_and_before_key_numbers_alone() {
    for expression in [false, true] {
        for field in [false, true] {
            for mpe in [false, true] {
                let mut capabilities = client();
                set(&mut capabilities, Microtuning, "vst3_tuning_expression", expression, ProbeObserved);
                set(&mut capabilities, Microtuning, "vst3_note_on_tuning", field, ProbeObserved);
                set(&mut capabilities, Microtuning, "mpe", mpe, ProbeObserved);
                let expected = if expression {
                    OutputModeName::Vst3TuningExpression
                } else if field {
                    OutputModeName::Vst3NoteOnTuning
                } else if mpe {
                    OutputModeName::LegacyMidi1Mpe
                } else {
                    OutputModeName::MtsEspMaster
                };
                assert_eq!(mode(&capabilities), expected, "expression {expression}, field {field}, MPE {mpe}");
            }
        }
    }
}

#[test]
fn mts_esp_master_needs_the_client_fact_the_per_channel_fact_and_an_available_master() {
    assert_eq!(mode(&client()), OutputModeName::MtsEspMaster);
    for (domain, key) in [(Microtuning, "mts_esp_client"), (Microtuning, "mts_esp_per_channel"), (Protocols, "mts_esp_master_available")] {
        let mut capabilities = client();
        set(&mut capabilities, domain, key, false, ReceiverReport);
        assert_eq!(mode(&capabilities), OutputModeName::LegacyMidi1Basic, "{key} is false");
    }
    // A MIDI port is not a hosted plug-in: the same facts select nothing new for it.
    let mut port = OutputCapabilities::new(EndpointIdentity::new("port", "1.0", "midi"));
    set(&mut port, Protocols, "midi1", true, ReceiverReport);
    set(&mut port, Protocols, "mts_esp_master_available", true, ReceiverReport);
    set(&mut port, Microtuning, "mts_esp_client", true, ProbeObserved);
    set(&mut port, Microtuning, "mts_esp_per_channel", true, ProbeObserved);
    assert_eq!(mode(&port), OutputModeName::LegacyMidi1Basic);
}

#[test]
fn mts_esp_master_reports_exact_pitch_its_setup_and_a_key_number_fallback() {
    let selection = select_output_mode(&client(), ReceiverCategoryKind::Legacy, "report");
    assert_eq!(selection.report.pitch_error.maximum_absolute_cents, Some(0.0));
    assert_eq!(selection.report.fallback, Some(OutputModeName::LegacyMidi1Basic));
    assert_eq!(selection.report.setup.required.len(), 1);
    assert!(selection.report.setup.required[0].contains("MTS-ESP master"));
}

#[test]
fn the_projector_policy_for_mts_esp_master_is_the_key_table_route() {
    let mut capabilities = client();
    let policy = projector_policy(&capabilities, OutputModeName::MtsEspMaster).unwrap();
    assert_eq!(policy.route, RealtimeProjectorRoute::KeyTablePerAccidentalClass { held_notes_follow: false }, "not known: a held note is not moved");
    assert_eq!(policy.identity, NoteIdentity::Unknown);
    set(&mut capabilities, Microtuning, "mts_esp_held_note_follows", true, ProbeObserved);
    capabilities
        .merge_fact(Ordering, "note_identity", CapabilityStatus::confirmed(CapabilityValue::Text("channel_and_key".to_string()), ProbeObserved, None))
        .unwrap();
    let policy = projector_policy(&capabilities, OutputModeName::MtsEspMaster).unwrap();
    assert_eq!(policy.route, RealtimeProjectorRoute::KeyTablePerAccidentalClass { held_notes_follow: true });
    assert_eq!(policy.identity, NoteIdentity::ChannelAndKey);
}

fn profile(id: &str, name: &str, route: &str, facts: &[&str]) -> ReceiverProfile {
    ReceiverProfile::from_json(&format!(
        r#"{{"schema_version":"melo-receiver-profile/v2","profile_id":"{id}","display_name":"{name}","profile_kind":"built_in","category":"legacy",
            "voice_allocation_policy":"omit_new_note","basic_midi_policy":"polyphonic_quantized",
            "endpoint_match":{{"stable_id_prefix":"{name}","firmware_prefix":"1.","route_prefix":"{route}"}},
            "facts":[{}],"source_evidence":["test"]}}"#,
        facts.join(",")
    ))
    .unwrap()
}

const CLIENT_FACTS: [&str; 4] = [
    r#"{"domain":"microtuning","key":"mts_esp_client","value":true}"#,
    r#"{"domain":"microtuning","key":"mts_esp_per_channel","value":true}"#,
    r#"{"domain":"microtuning","key":"mts_esp_held_note_follows","value":true}"#,
    r#"{"domain":"ordering","key":"note_identity","value":"channel_and_key"}"#,
];

#[test]
fn a_hosted_client_is_selected_for_only_when_the_host_reports_that_it_could_register_as_master() {
    let profiles = [profile("table-reader", "Table Reader", "vst3", &CLIENT_FACTS), profile("table-reader-clap", "Table Reader", "clap", &CLIENT_FACTS)];
    let select = |report| select_hosted_plugin("Table Reader", "1.0", report, &profiles, "r").unwrap();

    let without = select(HostedPluginReport::vst3(false, false));
    assert_eq!(without.selection.mode.name, OutputModeName::LegacyMidi1Basic, "no master, no table");

    let with = select(HostedPluginReport::vst3(false, false).with_mts_esp_master(true));
    assert_eq!(with.selection.mode.name, OutputModeName::MtsEspMaster);
    assert_eq!(with.selection.mode.selected_profile.as_deref(), Some("table-reader"));
    assert_eq!(with.policy.route, RealtimeProjectorRoute::KeyTablePerAccidentalClass { held_notes_follow: true });
    assert_eq!(with.policy.identity, NoteIdentity::ChannelAndKey);
    assert_eq!(with.note_transport, HostedNoteTransport::NoteEvents);

    // A CLAP build: its notes go as its note port takes them; the table is not MIDI.
    let clap = select(HostedPluginReport::clap(true, true).with_mts_esp_master(true));
    assert_eq!(clap.selection.mode.name, OutputModeName::MtsEspMaster);
    assert_eq!(clap.note_transport, HostedNoteTransport::NoteEvents);
    let bytes = select(HostedPluginReport::clap(false, true).with_mts_esp_master(true));
    assert_eq!(bytes.selection.mode.name, OutputModeName::MtsEspMaster);
    assert_eq!(bytes.note_transport, HostedNoteTransport::MidiBytes);

    // A plug-in with no profile is not known to be a client.
    let unknown = select_hosted_plugin("Unprofiled", "2.0", HostedPluginReport::vst3(false, false).with_mts_esp_master(true), &profiles, "r").unwrap();
    assert_eq!(unknown.selection.mode.name, OutputModeName::LegacyMidi1Basic);
}

#[test]
fn a_plug_in_that_tells_notes_apart_otherwise_as_an_mts_esp_client_says_so() {
    // Measured with MPE switched on, this plug-in tells notes apart by channel and key; as an MTS-ESP client, with MPE off, it sounds one key once.
    let mut facts = CLIENT_FACTS.to_vec();
    facts.push(r#"{"domain":"ordering","key":"mts_esp_note_identity","value":"key"}"#);
    let profiles = [profile("one-key-once", "Table Reader", "vst3", &facts)];
    let hosted =
        select_hosted_plugin("Table Reader", "1.0", HostedPluginReport::vst3(false, false).with_mts_esp_master(true), &profiles, "r").unwrap();
    assert_eq!(hosted.selection.mode.name, OutputModeName::MtsEspMaster);
    assert_eq!(hosted.policy.identity, NoteIdentity::Key);
    // Every other mode reads `note_identity`, as before.
    assert_eq!(projector_policy(&hosted.capabilities, OutputModeName::LegacyMidi1Basic).unwrap().identity, NoteIdentity::ChannelAndKey);
    // The word is one of the three that `note_identity` takes.
    facts.pop();
    facts.push(r#"{"domain":"ordering","key":"mts_esp_note_identity","value":"sometimes"}"#);
    let text = format!(
        r#"{{"schema_version":"melo-receiver-profile/v2","profile_id":"p","display_name":"P","profile_kind":"built_in","category":"legacy",
            "voice_allocation_policy":"omit_new_note","basic_midi_policy":"polyphonic_quantized",
            "endpoint_match":{{"stable_id_prefix":"P","firmware_prefix":"1.","route_prefix":"vst3"}},
            "facts":[{}],"source_evidence":["test"]}}"#,
        facts.join(",")
    );
    assert!(ReceiverProfile::from_json(&text).unwrap_err().contains("wrong kind"));
}

#[test]
fn a_profile_cannot_state_that_the_host_could_register_as_master() {
    let mut facts = CLIENT_FACTS.to_vec();
    facts.push(r#"{"domain":"protocols","key":"mts_esp_master_available","value":true}"#);
    let profiles = [profile("claims-a-master", "Table Reader", "vst3", &facts)];
    let hosted = select_hosted_plugin("Table Reader", "1.0", HostedPluginReport::vst3(false, false), &profiles, "r").unwrap();
    assert_eq!(hosted.selection.mode.name, OutputModeName::LegacyMidi1Basic, "the host's own report decides");
}

#[test]
fn the_three_mts_esp_facts_are_true_or_false() {
    for key in ["mts_esp_client", "mts_esp_per_channel", "mts_esp_held_note_follows"] {
        let text = format!(
            r#"{{"schema_version":"melo-receiver-profile/v2","profile_id":"p","display_name":"P","profile_kind":"built_in","category":"legacy",
                "voice_allocation_policy":"omit_new_note","basic_midi_policy":"polyphonic_quantized",
                "endpoint_match":{{"stable_id_prefix":"P","firmware_prefix":"1.","route_prefix":"vst3"}},
                "facts":[{{"domain":"microtuning","key":"{key}","value":"yes"}}],"source_evidence":["test"]}}"#
        );
        assert!(ReceiverProfile::from_json(&text).unwrap_err().contains("wrong kind"), "{key}");
    }
    let schema = std::fs::read_to_string(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles/schema.json")).unwrap();
    for key in ["mts_esp_client", "mts_esp_per_channel", "mts_esp_held_note_follows"] {
        assert!(schema.contains(&format!("\"{key}\"")), "schema.json types {key}");
    }
}

#[test]
fn no_shipped_profile_selects_mts_esp_master_even_when_the_host_could_register() {
    let folder = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles");
    let profiles = load_receiver_profiles(&folder).unwrap();
    let confirmed = |shipped: &ReceiverProfile, key: &str| {
        shipped.facts.iter().any(|fact| fact.key == key && fact.value == CapabilityValue::Boolean(true))
    };
    let (mut hosted_profiles, mut clients, mut per_channel, mut selections) = (0, Vec::new(), Vec::new(), 0);
    for shipped in &profiles {
        let (Some(name), Some(version), Some(route)) = (
            shipped.endpoint_match.stable_id_prefix.as_deref(),
            shipped.endpoint_match.firmware_prefix.as_deref(),
            shipped.endpoint_match.route_prefix.as_deref(),
        ) else {
            continue;
        };
        // Every report a build of that format could give, each with a master available.
        let reports: Vec<HostedPluginReport> = match route {
            "vst3" => [(false, false), (false, true), (true, false), (true, true)].into_iter().map(|(lists, maps)| HostedPluginReport::vst3(lists, maps)).collect(),
            "clap" => [(true, false), (false, true), (true, true)].into_iter().map(|(notes, bytes)| HostedPluginReport::clap(notes, bytes)).collect(),
            _ => continue,
        };
        hosted_profiles += 1;
        if confirmed(shipped, "mts_esp_client") {
            clients.push(shipped.profile_id.as_str());
        }
        if confirmed(shipped, "mts_esp_per_channel") {
            per_channel.push(shipped.profile_id.as_str());
        }
        for report in reports {
            let hosted = select_hosted_plugin(name, version, report.with_mts_esp_master(true), &profiles, "r").unwrap();
            if hosted.selection.mode.selected_profile.as_deref() != Some(shipped.profile_id.as_str()) {
                continue;
            }
            selections += 1;
            // Dexed 1.1.0 and OB-Xf 1.1 are reached by MPE through the parameters they map to MIDI pitch bend, and each
            // measured build reports that mapping. A build of either that reported none would be sent its pitches this way.
            let mpe_unreachable = route == "vst3" && confirmed(shipped, "mpe") && !report.maps_midi_pitch_bend;
            if mpe_unreachable && confirmed(shipped, "mts_esp_per_channel") {
                assert_eq!(hosted.selection.mode.name, OutputModeName::MtsEspMaster, "{} with {report:?}", shipped.profile_id);
            } else {
                assert_ne!(hosted.selection.mode.name, OutputModeName::MtsEspMaster, "{} with {report:?}", shipped.profile_id);
            }
        }
    }
    assert!(hosted_profiles >= 13 && selections >= 40, "the hosted profiles were found and selected for: {hosted_profiles}, {selections}");
    // The measurement of 23 November 2026 on the VST3 builds.
    assert_eq!(clients, ["dexed-1", "ob-xf-nightly", "six-sines-1", "surge-xt-1"]);
    assert_eq!(per_channel, ["dexed-1", "ob-xf-nightly", "six-sines-1"]);
}

#[test]
fn the_measured_builds_keep_their_modes_when_the_host_could_register_as_master() {
    let folder = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles");
    let profiles = load_receiver_profiles(&folder).unwrap();
    // The four MTS-ESP clients as their VST3 builds report themselves: none lists the tuning note expression
    // but Six Sines, and each maps a parameter to MIDI pitch bend.
    for (name, version, lists, mode) in [
        ("Six Sines", "1.2.0.18ecb36", true, OutputModeName::Vst3TuningExpression),
        ("Dexed", "1.1.0", false, OutputModeName::LegacyMidi1Mpe),
        ("Surge XT", "1.3.4", false, OutputModeName::LegacyMidi1Mpe),
        ("OB-Xf", "1.1.0.692", false, OutputModeName::LegacyMidi1Mpe),
    ] {
        let hosted = select_hosted_plugin(name, version, HostedPluginReport::vst3(lists, true).with_mts_esp_master(true), &profiles, "r").unwrap();
        assert_eq!(hosted.selection.mode.name, mode, "{name}");
    }
    // OB-Xf sounds one key once as an MTS-ESP client, whatever the channel.
    let ob_xf = select_hosted_plugin("OB-Xf", "1.1.0.692", HostedPluginReport::vst3(false, false).with_mts_esp_master(true), &profiles, "r").unwrap();
    assert_eq!(ob_xf.selection.mode.name, OutputModeName::MtsEspMaster);
    assert_eq!(ob_xf.policy.identity, NoteIdentity::Key);
    assert_eq!(ob_xf.policy.route, RealtimeProjectorRoute::KeyTablePerAccidentalClass { held_notes_follow: false });
}
