// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! A synthesizer plug-in that an app hosts is selected for like any other
//! receiver: from its capability facts, in one place.

use melo_realtime_session::{
    projector_policy, select_output_mode, CapabilityDomain, CapabilityProvenance, CapabilityStatus,
    CapabilityValue, EndpointIdentity, MpeEnable, NoteIdentity, OutputCapabilities, OutputModeName,
    ReceiverCategoryKind, RealtimeProjectorRoute,
};

use CapabilityDomain::{Microtuning, Ordering, Protocols};
use CapabilityProvenance::{BuiltInProfile, ConservativeAssumption, ManualOverride, ProbeObserved, ReceiverReport};

fn hosted() -> OutputCapabilities {
    let mut capabilities = OutputCapabilities::new(EndpointIdentity::new("plug-in", "1.0", "vst3:plug-in"));
    set(&mut capabilities, Protocols, "vst3_note_events", true, ReceiverReport);
    set(&mut capabilities, Protocols, "vst3_midi_mapping", true, ReceiverReport);
    capabilities
}

fn set(
    capabilities: &mut OutputCapabilities,
    domain: CapabilityDomain,
    key: &str,
    value: bool,
    provenance: CapabilityProvenance,
) {
    capabilities
        .merge_fact(domain, key, CapabilityStatus::confirmed(CapabilityValue::Boolean(value), provenance, None))
        .unwrap();
}

fn set_text(capabilities: &mut OutputCapabilities, domain: CapabilityDomain, key: &str, value: &str) {
    capabilities
        .merge_fact(
            domain,
            key,
            CapabilityStatus::confirmed(CapabilityValue::Text(value.to_string()), ProbeObserved, None),
        )
        .unwrap();
}

fn set_number(capabilities: &mut OutputCapabilities, domain: CapabilityDomain, key: &str, value: u64) {
    capabilities
        .merge_fact(domain, key, CapabilityStatus::confirmed(CapabilityValue::Unsigned(value), ProbeObserved, None))
        .unwrap();
}

fn mode(capabilities: &OutputCapabilities) -> OutputModeName {
    select_output_mode(capabilities, ReceiverCategoryKind::Legacy, "report").mode.name
}

#[test]
fn hosted_selection_takes_the_first_form_the_plug_in_follows() {
    for expression in [false, true] {
        for field in [false, true] {
            for mpe in [false, true] {
                let mut capabilities = hosted();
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
                    OutputModeName::LegacyMidi1Basic
                };
                assert_eq!(mode(&capabilities), expected, "expression {expression}, field {field}, MPE {mpe}");
            }
        }
    }
}

#[test]
fn hosted_selection_reports_exact_pitch_and_a_key_number_fallback() {
    let mut capabilities = hosted();
    set(&mut capabilities, Microtuning, "vst3_note_on_tuning", true, ProbeObserved);
    let selection = select_output_mode(&capabilities, ReceiverCategoryKind::Legacy, "report");
    assert_eq!(selection.report.pitch_error.maximum_absolute_cents, Some(0.0));
    assert_eq!(selection.report.fallback, Some(OutputModeName::LegacyMidi1Basic));

    let plain = select_output_mode(&hosted(), ReceiverCategoryKind::Legacy, "report");
    assert_eq!(plain.mode.name, OutputModeName::LegacyMidi1Basic);
    assert_eq!(plain.report.pitch_error.maximum_absolute_cents, None, "key numbers alone carry no exact pitch");
}

#[test]
fn hosted_tuning_facts_mean_nothing_without_vst3_note_events() {
    let mut capabilities = OutputCapabilities::new(EndpointIdentity::new("port", "1.0", "coremidi:port"));
    set(&mut capabilities, Microtuning, "vst3_tuning_expression", true, ProbeObserved);
    set(&mut capabilities, Microtuning, "vst3_note_on_tuning", true, ProbeObserved);
    assert_eq!(mode(&capabilities), OutputModeName::Unavailable);
}

#[test]
fn a_melopresto_compatible_plug_in_takes_the_shared_vst3_modes() {
    let mut capabilities = hosted();
    set(&mut capabilities, Microtuning, "vst3_tuning_expression", true, BuiltInProfile);
    set(&mut capabilities, Microtuning, "vst3_note_on_tuning", true, BuiltInProfile);
    let selection = select_output_mode(&capabilities, ReceiverCategoryKind::MeloCompatible, "report");
    assert_eq!(selection.mode.name, OutputModeName::Vst3TuningExpression);

    let bare = select_output_mode(&hosted(), ReceiverCategoryKind::MeloCompatible, "report");
    assert_eq!(bare.mode.name, OutputModeName::Unavailable, "a MeloPresto-compatible receiver is never sent key numbers alone");
}

#[test]
fn hosted_facts_obey_the_provenance_order() {
    let mut capabilities = hosted();
    set(&mut capabilities, Microtuning, "vst3_note_on_tuning", true, BuiltInProfile);
    set(&mut capabilities, Microtuning, "vst3_tuning_expression", true, ConservativeAssumption);
    assert_eq!(mode(&capabilities), OutputModeName::Vst3NoteOnTuning, "an assumption selects nothing");

    set(&mut capabilities, Microtuning, "vst3_tuning_expression", true, BuiltInProfile);
    assert_eq!(mode(&capabilities), OutputModeName::Vst3TuningExpression);

    // What the plug-in itself advertises outranks the built-in profile.
    set(&mut capabilities, Microtuning, "vst3_tuning_expression", false, ReceiverReport);
    assert_eq!(mode(&capabilities), OutputModeName::Vst3NoteOnTuning);
    set(&mut capabilities, Microtuning, "vst3_tuning_expression", true, BuiltInProfile);
    assert_eq!(mode(&capabilities), OutputModeName::Vst3NoteOnTuning, "a profile cannot undo a report");

    set(&mut capabilities, Microtuning, "vst3_tuning_expression", true, ManualOverride);
    assert_eq!(mode(&capabilities), OutputModeName::Vst3TuningExpression);
}

#[test]
fn projector_policy_states_each_measured_mpe_behaviour() {
    // Dexed 1.1.0 as measured on 2026-11-23.
    let mut dexed = hosted();
    set(&mut dexed, Microtuning, "mpe", true, ProbeObserved);
    set_number(&mut dexed, Microtuning, "mpe_pitch_bend_range_semitones", 24);
    set_text(&mut dexed, Microtuning, "mpe_enable", "already_on");
    set(&mut dexed, Microtuning, "mpe_pitch_bend_range_settable", false, ProbeObserved);
    set(&mut dexed, Ordering, "mpe_pitch_bend_follows_note_on", true, ProbeObserved);
    set_text(&mut dexed, Ordering, "note_identity", "channel_and_key");
    let policy = projector_policy(&dexed, OutputModeName::LegacyMidi1Mpe).unwrap();
    assert_eq!(policy.identity, NoteIdentity::ChannelAndKey);
    let RealtimeProjectorRoute::Mpe(mpe) = policy.route else {
        panic!("an MPE route");
    };
    assert_eq!(mpe.pitch_bend_range_cents(), 2400);
    assert!(mpe.pitch_bend_follows_note_on());
    assert_eq!(mpe.enable(), MpeEnable::AlreadyOn);
    assert!(!mpe.pitch_bend_range_settable());

    // Surge XT 1.3.4 as measured on 2026-11-23.
    let mut surge = hosted();
    set(&mut surge, Microtuning, "mpe", true, ProbeObserved);
    set_number(&mut surge, Microtuning, "mpe_pitch_bend_range_semitones", 48);
    set_text(&mut surge, Microtuning, "mpe_enable", "configuration_message");
    set(&mut surge, Microtuning, "mpe_pitch_bend_range_settable", true, ProbeObserved);
    set(&mut surge, Ordering, "mpe_pitch_bend_follows_note_on", false, ProbeObserved);
    let RealtimeProjectorRoute::Mpe(mpe) = projector_policy(&surge, OutputModeName::LegacyMidi1Mpe).unwrap().route
    else {
        panic!("an MPE route");
    };
    assert_eq!(mpe.pitch_bend_range_cents(), 4800);
    assert!(!mpe.pitch_bend_follows_note_on());
    assert_eq!(mpe.enable(), MpeEnable::ConfigurationMessage);
    assert!(mpe.pitch_bend_range_settable());
}

#[test]
fn projector_policy_falls_back_to_what_the_mpe_specification_states() {
    let mut unknown = hosted();
    set(&mut unknown, Microtuning, "mpe", true, ManualOverride);
    let policy = projector_policy(&unknown, OutputModeName::LegacyMidi1Mpe).unwrap();
    assert_eq!(policy.identity, NoteIdentity::Unknown);
    let RealtimeProjectorRoute::Mpe(mpe) = policy.route else {
        panic!("an MPE route");
    };
    assert_eq!(mpe.enable(), MpeEnable::ConfigurationMessage, "the specification's way to switch MPE on");
    assert_eq!(mpe.pitch_bend_range_cents(), 4800, "the specification's member-channel range");
    assert!(mpe.pitch_bend_range_settable());
    assert!(mpe.pitch_bend_follows_note_on(), "the order every measured plug-in accepts");
}

#[test]
fn projector_policy_names_the_vst3_and_key_number_routes() {
    let mut capabilities = hosted();
    set_text(&mut capabilities, Ordering, "note_identity", "note_id");
    let policy = projector_policy(&capabilities, OutputModeName::Vst3TuningExpression).unwrap();
    assert_eq!((policy.route, policy.identity), (RealtimeProjectorRoute::Vst3TuningExpression, NoteIdentity::NoteId));
    assert_eq!(
        projector_policy(&capabilities, OutputModeName::Vst3NoteOnTuning).unwrap().route,
        RealtimeProjectorRoute::Vst3NoteOnTuning
    );
    assert_eq!(
        projector_policy(&capabilities, OutputModeName::LegacyMidi1Basic).unwrap().route,
        RealtimeProjectorRoute::KeyNumberOnly
    );
}

#[test]
fn projector_policy_refuses_what_it_cannot_read() {
    let mut capabilities = hosted();
    set_text(&mut capabilities, Ordering, "note_identity", "pitch");
    assert!(projector_policy(&capabilities, OutputModeName::Vst3NoteOnTuning).is_err(), "an unknown word");

    let mut capabilities = hosted();
    set_text(&mut capabilities, Microtuning, "mpe_enable", "always");
    assert!(projector_policy(&capabilities, OutputModeName::LegacyMidi1Mpe).is_err(), "an unknown word");

    assert!(projector_policy(&hosted(), OutputModeName::NativeOsc).is_err(), "not a hosted plug-in route");
    let port = OutputCapabilities::new(EndpointIdentity::new("port", "1.0", "coremidi:port"));
    assert!(projector_policy(&port, OutputModeName::LegacyMidi1Basic).is_err(), "not a hosted plug-in");
}

fn profile(id: &str, name_prefix: &str, version_prefix: &str, facts: &str) -> melo_realtime_session::ReceiverProfile {
    melo_realtime_session::ReceiverProfile::from_json(&format!(
        r#"{{"schema_version": "melo-receiver-profile/v2", "profile_id": "{id}", "display_name": "{id}",
            "profile_kind": "built_in", "category": "legacy", "voice_allocation_policy": "omit_new_note",
            "basic_midi_policy": "polyphonic_quantized",
            "endpoint_match": {{"stable_id_prefix": "{name_prefix}", "firmware_prefix": "{version_prefix}", "route_prefix": "vst3"}},
            "facts": [{{"domain": "protocols", "key": "vst3_note_events", "value": true}}{facts}],
            "source_evidence": ["test"]}}"#
    ))
    .unwrap()
}

#[test]
fn a_hosted_plug_in_is_selected_for_from_its_profile_and_its_own_report() {
    use melo_realtime_session::{select_hosted_plugin, HostedPluginReport};
    let profiles = [
        profile("field-1", "Field Synth", "1.", r#", {"domain": "microtuning", "key": "vst3_note_on_tuning", "value": true}"#),
        profile(
            "field-1-2",
            "Field Synth",
            "1.2",
            r#", {"domain": "microtuning", "key": "mpe", "value": true}, {"domain": "microtuning", "key": "mpe_enable", "value": "already_on"}"#,
        ),
    ];

    let by_profile = select_hosted_plugin("Field Synth", "1.0.3", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap();
    assert_eq!(by_profile.selection.mode.name, OutputModeName::Vst3NoteOnTuning);
    assert_eq!(by_profile.selection.mode.selected_profile.as_deref(), Some("field-1"));
    assert_eq!(by_profile.policy.route, RealtimeProjectorRoute::Vst3NoteOnTuning);

    // The profile that names more of the version is the one that applies.
    let narrower = select_hosted_plugin("Field Synth", "1.2.0", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap();
    assert_eq!(narrower.selection.mode.selected_profile.as_deref(), Some("field-1-2"));
    assert_eq!(narrower.selection.mode.name, OutputModeName::LegacyMidi1Mpe);

    // No profile: the plug-in's own report decides.
    let advertised = select_hosted_plugin("Unknown Synth", "3.0", HostedPluginReport::vst3(true, true), &profiles, "r").unwrap();
    assert_eq!(advertised.selection.mode.name, OutputModeName::Vst3TuningExpression);
    assert_eq!(advertised.selection.mode.selected_profile, None);
    let silent = select_hosted_plugin("Unknown Synth", "3.0", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap();
    assert_eq!(silent.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    assert_eq!(silent.policy.route, RealtimeProjectorRoute::KeyNumberOnly);

    // A profile's measured fact outranks the plug-in's own listing.
    let lists_but_ignores = [profile(
        "ignores-1",
        "Ignores",
        "1.",
        r#", {"domain": "microtuning", "key": "vst3_tuning_expression", "value": false}"#,
    )];
    let measured = select_hosted_plugin("Ignores", "1.4.5", HostedPluginReport::vst3(true, true), &lists_but_ignores, "r").unwrap();
    assert_eq!(measured.selection.mode.name, OutputModeName::LegacyMidi1Basic);

    // A profile for a MIDI port never applies to a hosted plug-in of the same name.
    let port_profile = melo_realtime_session::ReceiverProfile::from_json(
        r#"{"schema_version": "melo-receiver-profile/v2", "profile_id": "port", "display_name": "port",
            "profile_kind": "built_in", "category": "legacy", "voice_allocation_policy": "omit_new_note",
            "basic_midi_policy": "polyphonic_quantized",
            "endpoint_match": {"stable_id_prefix": "Unknown", "firmware_prefix": null, "route_prefix": null},
            "facts": [{"domain": "protocols", "key": "midi1", "value": true}, {"domain": "microtuning", "key": "mpe", "value": true}],
            "source_evidence": ["test"]}"#,
    )
    .unwrap();
    let unaffected = select_hosted_plugin("Unknown Synth", "3.0", HostedPluginReport::vst3(false, true), &[port_profile], "r").unwrap();
    assert_eq!(unaffected.selection.mode.name, OutputModeName::LegacyMidi1Basic);
}

#[test]
fn mpe_reaches_a_vst3_plug_in_only_through_a_parameter_it_maps_to_pitch_bend() {
    use melo_realtime_session::{select_hosted_plugin, HostedPluginReport};
    let profiles = [profile(
        "mpe-1",
        "Bend Synth",
        "1.",
        r#", {"domain": "microtuning", "key": "mpe", "value": true}, {"domain": "microtuning", "key": "mpe_enable", "value": "already_on"}"#,
    )];
    let mapped = select_hosted_plugin("Bend Synth", "1.0", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap();
    assert_eq!(mapped.selection.mode.name, OutputModeName::LegacyMidi1Mpe);
    // The profile confirms MPE, and this build maps no parameter to MIDI
    // pitch bend: a VST3 host has no other way to deliver a bend.
    let unmapped = select_hosted_plugin("Bend Synth", "1.0", HostedPluginReport::vst3(false, false), &profiles, "r").unwrap();
    assert_eq!(unmapped.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    assert_eq!(unmapped.selection.mode.selected_profile.as_deref(), Some("mpe-1"));
    assert_eq!(unmapped.policy.route, RealtimeProjectorRoute::KeyNumberOnly);
    // A tuning note expression needs no mapping.
    let expression = select_hosted_plugin("Unknown Synth", "3.0", HostedPluginReport::vst3(true, false), &profiles, "r").unwrap();
    assert_eq!(expression.selection.mode.name, OutputModeName::Vst3TuningExpression);
}

#[test]
fn only_the_current_profile_format_is_read_and_hosted_facts_are_typed() {
    use melo_realtime_session::ReceiverProfile;
    let document = |version: &str, fact: &str| {
        format!(
            r#"{{"schema_version": "{version}", "profile_id": "p", "display_name": "p", "profile_kind": "built_in",
                "category": "legacy", "voice_allocation_policy": "omit_new_note", "basic_midi_policy": "polyphonic_quantized",
                "endpoint_match": {{"stable_id_prefix": "P", "firmware_prefix": null, "route_prefix": "vst3"}},
                "facts": [{fact}], "source_evidence": ["test"]}}"#
        )
    };
    let events = r#"{"domain": "protocols", "key": "vst3_note_events", "value": true, "evidence": "file#test"}"#;
    assert!(ReceiverProfile::from_json(&document("melo-receiver-profile/v2", events)).is_ok());
    let refused = ReceiverProfile::from_json(&document("melo-receiver-profile/v1", events)).unwrap_err();
    assert!(refused.contains("only melo-receiver-profile/v2 is read"), "{refused}");
    for wrong in [
        r#"{"domain": "protocols", "key": "vst3_note_events", "value": "yes"}"#,
        r#"{"domain": "microtuning", "key": "mpe_enable", "value": "always"}"#,
        r#"{"domain": "microtuning", "key": "mpe_enable", "value": true}"#,
        r#"{"domain": "ordering", "key": "note_identity", "value": "pitch"}"#,
        r#"{"domain": "ordering", "key": "mpe_pitch_bend_follows_note_on", "value": 1}"#,
        r#"{"domain": "protocols", "key": "vst3_note_events", "value": true, "evidence": " "}"#,
    ] {
        assert!(ReceiverProfile::from_json(&document("melo-receiver-profile/v2", wrong)).is_err(), "{wrong}");
    }
}

#[test]
fn every_shipped_hosted_profile_selects_the_mode_its_measurements_support() {
    use melo_realtime_session::{load_receiver_profiles, select_hosted_plugin, HostedPluginReport};
    let folder = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles");
    let profiles = load_receiver_profiles(&folder).unwrap();
    let expected = [
        ("Six Sines", "1.2.0.18ecb36", "six-sines-1", OutputModeName::Vst3TuningExpression),
        ("EnvelopedSine", "0.1.29.29", "uhhyou-envelopedsine-0", OutputModeName::Vst3NoteOnTuning),
        ("SyncSawSynth", "0.1.33.33", "uhhyou-syncsawsynth-0", OutputModeName::Vst3NoteOnTuning),
        ("IterativeSinCluster", "0.1.31.31", "uhhyou-iterativesincluster-0", OutputModeName::Vst3NoteOnTuning),
        ("Surge XT", "1.3.4", "surge-xt-1", OutputModeName::LegacyMidi1Mpe),
        ("Dexed", "1.1.0", "dexed-1", OutputModeName::LegacyMidi1Mpe),
        ("OB-Xf", "1.1.0.692", "ob-xf-nightly", OutputModeName::LegacyMidi1Mpe),
        ("MeloPresto Synth", "0.1.0", "melopresto-synth", OutputModeName::Vst3TuningExpression),
        ("Actuate", "1.4.5", "actuate-1", OutputModeName::LegacyMidi1Basic),
    ];
    for (name, version, profile_id, mode) in expected {
        // Actuate lists the tuning note expression; Six Sines and MeloPresto Synth do too.
        let lists = matches!(name, "Six Sines" | "MeloPresto Synth" | "Actuate");
        let hosted = select_hosted_plugin(name, version, HostedPluginReport::vst3(lists, true), &profiles, "r").unwrap();
        assert_eq!(hosted.selection.mode.selected_profile.as_deref(), Some(profile_id), "{name}");
        assert_eq!(hosted.selection.mode.name, mode, "{name}");
    }
    // OB-Xf 1.0.3 was measured not to follow MPE; the nightly's profile does not reach it.
    let release = select_hosted_plugin("OB-Xf", "1.0.3", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap();
    assert_eq!(release.selection.mode.selected_profile, None);
    assert_eq!(release.selection.mode.name, OutputModeName::LegacyMidi1Basic);

    let RealtimeProjectorRoute::Mpe(dexed) =
        select_hosted_plugin("Dexed", "1.1.0", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap().policy.route
    else {
        panic!("Dexed takes the MPE route");
    };
    assert_eq!((dexed.pitch_bend_range_cents(), dexed.enable(), dexed.pitch_bend_follows_note_on()), (2400, MpeEnable::AlreadyOn, true));
    let RealtimeProjectorRoute::Mpe(surge) =
        select_hosted_plugin("Surge XT", "1.3.4", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap().policy.route
    else {
        panic!("Surge XT takes the MPE route");
    };
    assert_eq!((surge.pitch_bend_range_cents(), surge.enable(), surge.pitch_bend_range_settable()), (1200, MpeEnable::ConfigurationMessage, true));
}
