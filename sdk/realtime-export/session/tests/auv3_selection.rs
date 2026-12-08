// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_realtime_session::{
    auv3_plugin_endpoint, select_hosted_plugin, select_hosted_plugin_route, EndpointIdentity,
    HostedNoteTransport, HostedPluginFormat, HostedPluginReport, HostedPluginRoute,
    HostedNativeTransport, OutputModeName, ReceiverProfile,
};

const COMPONENT: &str = "1635085685:1400467060:1298492527";
const VERSION: u32 = 0x0001_0000;
const VERSION_TEXT: &str = "0x00010000";

fn profile(id: &str, category: &str, facts: &str) -> ReceiverProfile {
    ReceiverProfile::from_json(&format!(
        r#"{{"schema_version":"melo-receiver-profile/v2","profile_id":"{id}","display_name":"{id}",
        "profile_kind":"built_in","category":"{category}","voice_allocation_policy":"omit_new_note",
        "basic_midi_policy":"polyphonic_quantized","endpoint_match":{{"stable_id_prefix":"{COMPONENT}","firmware_prefix":"{VERSION_TEXT}","route_prefix":"auv3"}},
        "facts":[{facts}],"source_evidence":["test"]}}"#
    ))
    .unwrap()
}

#[test]
fn an_auv3_component_uses_its_component_tuple_and_hex_version() {
    let endpoint = auv3_plugin_endpoint(COMPONENT, VERSION);
    assert_eq!(endpoint, EndpointIdentity::new(COMPONENT, VERSION_TEXT, "auv3"));
    assert_eq!(HostedPluginFormat::of_route("auv3"), Some(HostedPluginFormat::AuV3));
    let other_version = auv3_plugin_endpoint(COMPONENT, 0x0001_0001);
    let selection = select_hosted_plugin(
        &other_version.stable_id,
        &other_version.firmware,
        HostedPluginReport::auv3(true, true),
        &[profile("measured-mpe", "legacy", r#"{"domain":"microtuning","key":"mpe","value":true},{"domain":"microtuning","key":"mpe_enable","value":"already_on"},{"domain":"microtuning","key":"mpe_pitch_bend_range_semitones","value":48}"#)],
        "test",
    ).unwrap();
    assert_eq!(selection.selection.mode.name, OutputModeName::LegacyMidi1Basic, "a profile for another component version must not apply");
}

#[test]
fn auv3_midi1_or_ump_input_is_returned_as_ordered_ump() {
    let mpe = profile(
        "measured-mpe",
        "legacy",
        r#"{"domain":"microtuning","key":"mpe","value":true},{"domain":"microtuning","key":"mpe_enable","value":"already_on"},{"domain":"microtuning","key":"mpe_pitch_bend_range_semitones","value":48}"#,
    );
    for report in [HostedPluginReport::auv3(true, false), HostedPluginReport::auv3(false, true)] {
        let selection = select_hosted_plugin(COMPONENT, VERSION_TEXT, report, std::slice::from_ref(&mpe), "test").unwrap();
        assert_eq!(selection.selection.mode.name, OutputModeName::LegacyMidi1Mpe);
        assert_eq!(selection.note_transport, HostedNoteTransport::UniversalMidiPackets);
    }
    assert!(select_hosted_plugin(COMPONENT, VERSION_TEXT, HostedPluginReport::auv3(false, false), &[], "test").is_err());
}

#[test]
fn measured_melo_native_auv3_route_uses_the_native_ump_transport() {
    let native = profile(
        "measured-native",
        "melo_compatible",
        r#"{"domain":"protocols","key":"auv3_midi_ump","value":true},{"domain":"protocols","key":"midi2","value":true},{"domain":"microtuning","key":"melo_native_midi2","value":true}"#,
    );
    let route = select_hosted_plugin_route(
        COMPONENT,
        VERSION_TEXT,
        HostedPluginReport::auv3(true, true),
        &[native],
        "test",
    ).unwrap();
    assert!(matches!(route, HostedPluginRoute::MeloPrestoSupport(value) if value.transport == HostedNativeTransport::NativeUniversalMidiPackets));
}

#[test]
fn bundled_ios_instruments_match_their_own_auv3_receiver_profiles() {
    for (file, component) in [
        ("melopresto-singer-auv3-0-1.json", "1635085685:1399418471:1298492527"),
        ("melopresto-synth-auv3-0-1.json", "1635085685:1400467060:1298492527"),
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../profiles")
            .join(file);
        let text = std::fs::read_to_string(path).unwrap();
        let receiver = ReceiverProfile::from_json(&text).unwrap();
        let route = select_hosted_plugin_route(
            component,
            VERSION_TEXT,
            HostedPluginReport::auv3(true, true),
            &[receiver],
            "bundled-ios-test",
        ).unwrap();
        assert!(matches!(route, HostedPluginRoute::MeloPrestoSupport(value) if value.transport == HostedNativeTransport::NativeUniversalMidiPackets));
    }
}
