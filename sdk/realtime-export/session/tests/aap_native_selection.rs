// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! MeloPresto Support for a hosted AAP (Audio Plugins For Android)
//! synthesizer: the specification's `NativeMidi2` mode, in which the
//! receiver is sent each note's lattice position, the stated tuning state
//! and the expression as MeloPresto's own System Exclusive 8 messages with
//! MIDI 2.0 Note On and Note Off on its `midi2` port. It is selected only
//! when a measured profile of category `melo_compatible` confirms it; the
//! shared projector has no route for it, so the selection says so by its
//! own kind and every other hosted selection is unchanged.

use melo_realtime_session::{
    select_hosted_plugin, select_hosted_plugin_route, HostedNativeTransport, HostedPluginReport,
    HostedPluginRoute, OutputModeName, ReceiverProfile,
};

const SYNTH: &str = "org.example.synth/synth-id";
const BUILD: &str = "0.1.0 (1)";

fn profile(id: &str, category: &str, facts: &str) -> ReceiverProfile {
    ReceiverProfile::from_json(&format!(
        r#"{{"schema_version": "melo-receiver-profile/v2", "profile_id": "{id}", "display_name": "{id}",
            "profile_kind": "built_in", "category": "{category}", "voice_allocation_policy": "omit_new_note",
            "basic_midi_policy": "polyphonic_quantized",
            "endpoint_match": {{"stable_id_prefix": "{SYNTH}", "firmware_prefix": "{BUILD}", "route_prefix": "aap"}},
            "facts": [{facts}], "source_evidence": ["test"]}}"#
    ))
    .unwrap()
}

const NATIVE_FACTS: &str = r#"{"domain": "protocols", "key": "aap_midi_ump", "value": true},
    {"domain": "protocols", "key": "midi2", "value": true},
    {"domain": "microtuning", "key": "melo_native_midi2", "value": true},
    {"domain": "microtuning", "key": "mpe", "value": true},
    {"domain": "microtuning", "key": "mpe_enable", "value": "configuration_message"},
    {"domain": "microtuning", "key": "mpe_pitch_bend_range_semitones", "value": 48},
    {"domain": "ordering", "key": "note_identity", "value": "channel_and_key"}"#;

const MPE_ONLY_FACTS: &str = r#"{"domain": "protocols", "key": "aap_midi_ump", "value": true},
    {"domain": "microtuning", "key": "mpe", "value": true},
    {"domain": "microtuning", "key": "mpe_enable", "value": "configuration_message"},
    {"domain": "microtuning", "key": "mpe_pitch_bend_range_semitones", "value": 48},
    {"domain": "ordering", "key": "note_identity", "value": "channel_and_key"}"#;

#[test]
fn a_melo_compatible_aap_profile_selects_melopresto_support() {
    let profiles = [profile("synth-native", "melo_compatible", NATIVE_FACTS)];
    let route =
        select_hosted_plugin_route(SYNTH, BUILD, HostedPluginReport::aap(true), &profiles, "r")
            .unwrap();
    let HostedPluginRoute::MeloPrestoSupport(native) = route else {
        panic!("expected MeloPresto Support, got {route:?}");
    };
    assert_eq!(native.selection.mode.name, OutputModeName::NativeMidi2);
    assert_eq!(
        native.selection.mode.selected_profile.as_deref(),
        Some("synth-native")
    );
    assert_eq!(
        native.selection.mode.reason,
        "MIDI 2 and the complete MeloPresto-native MIDI contract are confirmed"
    );
    assert_eq!(
        native.selection.report.setup.required,
        vec!["validate MeloPresto identity and native schema".to_string()]
    );
    assert_eq!(
        native.transport,
        HostedNativeTransport::NativeUniversalMidiPackets
    );
    // Every motion value is carried by the native mode.
    assert!(native
        .selection
        .report
        .control_results
        .iter()
        .all(|control| control.supported));
}

#[test]
fn melopresto_support_needs_the_plug_ins_midi2_port() {
    let profiles = [profile("synth-native", "melo_compatible", NATIVE_FACTS)];
    let refused =
        select_hosted_plugin_route(SYNTH, BUILD, HostedPluginReport::aap(false), &profiles, "r");
    assert_eq!(
        refused.unwrap_err(),
        "MeloPresto Support is sent on the plug-in's midi2 port, and this plug-in states none"
    );
}

#[test]
fn the_projector_selection_still_refuses_a_mode_it_has_no_route_for() {
    let profiles = [profile("synth-native", "melo_compatible", NATIVE_FACTS)];
    let refused = select_hosted_plugin(SYNTH, BUILD, HostedPluginReport::aap(true), &profiles, "r");
    assert_eq!(
        refused.unwrap_err(),
        "the shared projector has no route for the selected mode \
         (MIDI 2 and the complete MeloPresto-native MIDI contract are confirmed)"
    );
}

#[test]
fn every_other_aap_selection_is_the_projector_selection() {
    let profiles = [profile("synth-mpe", "legacy", MPE_ONLY_FACTS)];
    let route =
        select_hosted_plugin_route(SYNTH, BUILD, HostedPluginReport::aap(true), &profiles, "r")
            .unwrap();
    let projected =
        select_hosted_plugin(SYNTH, BUILD, HostedPluginReport::aap(true), &profiles, "r").unwrap();
    assert_eq!(route, HostedPluginRoute::Projected(projected));
    // With no profile at all, too.
    let route =
        select_hosted_plugin_route(SYNTH, BUILD, HostedPluginReport::aap(true), &[], "r").unwrap();
    let projected =
        select_hosted_plugin(SYNTH, BUILD, HostedPluginReport::aap(true), &[], "r").unwrap();
    assert_eq!(route, HostedPluginRoute::Projected(projected));
}

#[test]
fn a_desktop_plug_in_is_never_sent_melopresto_support_by_an_aap_profile() {
    let profiles = [profile("synth-native", "melo_compatible", NATIVE_FACTS)];
    let route = select_hosted_plugin_route(
        SYNTH,
        BUILD,
        HostedPluginReport::vst3(false, true),
        &profiles,
        "r",
    )
    .unwrap();
    let HostedPluginRoute::Projected(projected) = route else {
        panic!("a VST3 plug-in matched an AAP profile: {route:?}");
    };
    assert_eq!(projected.selection.mode.selected_profile, None);
}

/// A profile may state how many notes its receiver sounds at once: the
/// limit a sender ends its oldest held note at. A profile that states none
/// leaves the limit to the sender.
#[test]
fn a_profile_may_state_how_many_notes_its_receiver_sounds_at_once() {
    let stating = |count: &str| {
        ReceiverProfile::from_json(&format!(
            r#"{{"schema_version": "melo-receiver-profile/v2", "profile_id": "p", "display_name": "p",
                "profile_kind": "built_in", "category": "melo_compatible", "voice_allocation_policy": "omit_new_note",
                "voice_count": {count}, "basic_midi_policy": "polyphonic_quantized",
                "endpoint_match": {{"stable_id_prefix": "{SYNTH}", "firmware_prefix": "{BUILD}", "route_prefix": "aap"}},
                "facts": [{NATIVE_FACTS}], "source_evidence": ["test"]}}"#
        ))
    };
    assert_eq!(stating("32").unwrap().voice_count, Some(32));
    assert_eq!(stating("1").unwrap().voice_count, Some(1));
    assert_eq!(stating("64").unwrap().voice_count, Some(64));
    assert_eq!(profile("unstated", "melo_compatible", NATIVE_FACTS).voice_count, None);
    for refused in ["0", "65", "-1", "1.5", "\"16\"", "null"] {
        assert!(stating(refused).is_err(), "a voice count of {refused} is read");
    }
    // A profile written back states the count only when it has one.
    let written = serde_json::to_string(&stating("32").unwrap()).unwrap();
    assert!(written.contains(r#""voice_count":32"#), "{written}");
    let unstated = serde_json::to_string(&profile("unstated", "melo_compatible", NATIVE_FACTS)).unwrap();
    assert!(!unstated.contains("voice_count"), "{unstated}");
    // The schema states the same bounds: the voices MeloPresto Support numbers.
    assert_eq!(melo_realtime_session::RECEIVER_VOICE_COUNT_MAX as usize, melo_api::NativeMidi2Port::new(None, true, 0, 0, 48).unwrap().voice_capacity() as usize);
    let schema: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles/schema.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        schema["properties"]["voice_count"],
        serde_json::json!({"type": "integer", "minimum": 1, "maximum": 64})
    );
    assert!(!schema["required"].as_array().unwrap().iter().any(|name| name == "voice_count"));
}
