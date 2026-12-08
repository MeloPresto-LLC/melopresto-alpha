// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;

use melo_realtime_session::{
    select_output_mode, select_output_mode_with_profile, CapabilityAddress, CapabilityDomain,
    CapabilityProvenance, CapabilityStatus, CapabilityValue, DiscoveryProtocol, DiscoveryReply,
    DiscoveryRequest, DiscoveryResponderDescription, DiscoverySession, EndpointIdentity,
    LegacyMidi1BasicPolicy, OutputCapabilities, OutputModeName, ReceiverCategoryKind,
    ReceiverProfile, StableModeController, VoiceAllocationPolicy,
};

fn endpoint(firmware: &str) -> EndpointIdentity {
    EndpointIdentity::new("fluidsynth", firmware, "coremidi:fluidsynth")
}

fn known(value: bool, provenance: CapabilityProvenance) -> CapabilityStatus {
    CapabilityStatus::confirmed(CapabilityValue::Boolean(value), provenance, Some(1))
}

fn profiles_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles")
}

#[test]
fn every_built_in_receiver_profile_is_validated_and_evidence_backed() {
    let mut profiles = Vec::new();
    for entry in fs::read_dir(profiles_dir()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|value| value.to_str()) != Some("json")
            || path.file_name().and_then(|value| value.to_str()) == Some("schema.json")
        {
            continue;
        }
        let profile = ReceiverProfile::from_json(&fs::read_to_string(path).unwrap()).unwrap();
        assert!(!profile.source_evidence.is_empty());
        assert!(!profile.facts.is_empty());
        assert_eq!(
            profile.voice_allocation_policy,
            VoiceAllocationPolicy::OmitNewNote
        );
        assert_eq!(
            profile.basic_midi_policy,
            LegacyMidi1BasicPolicy::PolyphonicQuantized
        );
        profiles.push(profile.profile_id);
    }
    profiles.sort();
    assert_eq!(
        profiles,
        [
            "actuate-1",
            "dexed-1",
            "dexed-1-clap",
            "dexed-aap-0-9",
            "fluidsynth-2",
            "js80p-4",
            "melo-musescore-4",
            "melopresto-singer-auv3-0-1",
            "melopresto-singer-in-jammer-0-1",
            "melopresto-synth",
            "melopresto-synth-auv3-0-1",
            "melopresto-synth-in-jammer-0-1",
            "ob-xf-aap-0-9",
            "ob-xf-nightly",
            "ob-xf-nightly-clap",
            "odin2-aap-0-9",
            "six-sines-1",
            "six-sines-1-clap",
            "supercollider-3",
            "surge-xt-1",
            "surge-xt-1-clap",
            "surge-xt-1-midi-port",
            "surge-xt-aap-0-9",
            "uhhyou-envelopedsine-0",
            "uhhyou-iterativesincluster-0",
            "uhhyou-syncsawsynth-0",
        ]
    );
}

#[test]
fn legacy_osc_report_is_generated_from_the_same_profile_maps() {
    let profile = ReceiverProfile::from_json(
        &fs::read_to_string(profiles_dir().join("supercollider-3.json")).unwrap(),
    )
    .unwrap();
    let endpoint = EndpointIdentity::new("supercollider", "3.14.1", "osc:udp:57110");
    let capabilities = profile.apply_to(endpoint).unwrap();
    let selection = select_output_mode_with_profile(
        &capabilities,
        ReceiverCategoryKind::Legacy,
        "r-supercollider",
        Some(&profile),
    )
    .unwrap();
    assert_eq!(selection.mode.name, OutputModeName::LegacyOscMapped);
    assert_eq!(
        selection.mode.selected_profile.as_deref(),
        Some("supercollider-3")
    );
    assert!(selection
        .report
        .control_results
        .iter()
        .all(|result| result.supported && result.detail.contains("map version 1")));
}

#[test]
fn malformed_or_unsupported_profile_documents_are_rejected() {
    assert!(ReceiverProfile::from_json("{}").is_err());
    assert!(ReceiverProfile::from_json(
        r#"{"schema_version":"melo-receiver-profile/v99","profile_id":"bad"}"#
    )
    .is_err());
}

#[test]
fn discovery_timeout_records_unknown_without_erasing_profile_fact() {
    let request = DiscoveryRequest::new(
        7,
        DiscoveryProtocol::MidiCapabilityInquiry,
        endpoint("2.6.0"),
        vec![CapabilityAddress::new(CapabilityDomain::Microtuning, "mts")],
    )
    .unwrap();
    let session = DiscoverySession::new(request);
    let mut capabilities = OutputCapabilities::new(endpoint("2.6.0"));
    capabilities
        .merge_fact(
            CapabilityDomain::Microtuning,
            "mts",
            known(true, CapabilityProvenance::BuiltInProfile),
        )
        .unwrap();
    session.record_timeout(&mut capabilities, 99).unwrap();
    assert!(capabilities.confirmed_bool(CapabilityDomain::Microtuning, "mts"));
    assert_eq!(
        capabilities
            .fact(CapabilityDomain::Microtuning, "mts")
            .unwrap()
            .provenance,
        CapabilityProvenance::BuiltInProfile
    );
}

#[test]
fn discovery_rejects_wrong_request_partial_and_wrong_endpoint_replies() {
    let request = DiscoveryRequest::new(
        8,
        DiscoveryProtocol::Midi1Identity,
        endpoint("2.6.0"),
        vec![CapabilityAddress::new(CapabilityDomain::Protocols, "midi1")],
    )
    .unwrap();
    let session = DiscoverySession::new(request);
    let fact = (
        CapabilityAddress::new(CapabilityDomain::Protocols, "midi1"),
        known(true, CapabilityProvenance::ReceiverReport),
    );
    let mut capabilities = OutputCapabilities::new(endpoint("2.6.0"));
    assert!(session
        .apply_reply(
            DiscoveryReply::new(9, endpoint("2.6.0"), true, vec![fact.clone()]),
            &mut capabilities,
        )
        .is_err());
    assert!(session
        .apply_reply(
            DiscoveryReply::new(8, endpoint("2.6.0"), false, vec![fact.clone()]),
            &mut capabilities,
        )
        .is_err());
    assert!(session
        .apply_reply(
            DiscoveryReply::new(8, endpoint("2.6.1"), true, vec![fact]),
            &mut capabilities,
        )
        .is_err());
    assert!(capabilities.protocols.is_empty());
}

#[test]
fn native_description_responder_returns_one_complete_validated_reply() {
    let address = CapabilityAddress::new(CapabilityDomain::Microtuning, "melo_native_osc");
    let description = DiscoveryResponderDescription::new(
        endpoint("1"),
        vec![(
            address.clone(),
            known(true, CapabilityProvenance::ReceiverReport),
        )],
    )
    .unwrap();
    let request = DiscoveryRequest::new(
        10,
        DiscoveryProtocol::MeloNativeDescription,
        endpoint("1"),
        vec![address],
    )
    .unwrap();
    let reply = description.answer(&request).unwrap();
    assert!(reply.complete);
    assert_eq!(reply.request_id, 10);
    assert_eq!(reply.facts.len(), 1);
}

#[test]
fn capability_cache_is_invalidated_by_firmware_or_route_change() {
    let mut cache = melo_realtime_session::CapabilityCache::new();
    let capabilities = OutputCapabilities::new(endpoint("2.6.0"));
    cache.insert(capabilities.clone());
    assert_eq!(cache.get(&endpoint("2.6.0")), Some(&capabilities));
    assert!(cache.get(&endpoint("2.6.1")).is_none());
    assert!(cache
        .get(&EndpointIdentity::new(
            "fluidsynth",
            "2.6.0",
            "network:fluidsynth"
        ))
        .is_none());
}

#[test]
fn mode_and_destination_change_waits_for_all_matched_releases() {
    let current_caps = basic_midi_capabilities("current", "route:a");
    let next_caps = basic_midi_capabilities("next", "route:b");
    let current = select_output_mode(&current_caps, ReceiverCategoryKind::Legacy, "r-current");
    let next = select_output_mode(&next_caps, ReceiverCategoryKind::Legacy, "r-next");
    let mut controller = StableModeController::new(current);
    controller.note_started().unwrap();
    assert!(!controller.request_change(next.clone()));
    assert_eq!(controller.current().report.endpoint.route, "route:a");
    assert!(controller.note_ended().unwrap());
    assert_eq!(controller.current(), &next);
}

fn basic_midi_capabilities(stable_id: &str, route: &str) -> OutputCapabilities {
    let mut capabilities = OutputCapabilities::new(EndpointIdentity::new(stable_id, "1", route));
    capabilities
        .merge_fact(
            CapabilityDomain::Protocols,
            "midi1",
            known(true, CapabilityProvenance::ReceiverReport),
        )
        .unwrap();
    capabilities
}

#[test]
fn every_output_mode_branch_requires_its_confirmed_facts() {
    let cases = [
        (
            ReceiverCategoryKind::MeloCompatible,
            vec![
                (CapabilityDomain::Protocols, "midi2"),
                (CapabilityDomain::Microtuning, "melo_native_midi2"),
            ],
            OutputModeName::NativeMidi2,
        ),
        (
            ReceiverCategoryKind::MeloCompatible,
            vec![
                (CapabilityDomain::Protocols, "osc"),
                (CapabilityDomain::Microtuning, "melo_native_osc"),
            ],
            OutputModeName::NativeOsc,
        ),
        (
            ReceiverCategoryKind::Legacy,
            vec![
                (CapabilityDomain::Protocols, "midi2"),
                (CapabilityDomain::Microtuning, "midi2_per_note_pitch"),
            ],
            OutputModeName::LegacyMidi2,
        ),
        (
            ReceiverCategoryKind::Legacy,
            vec![
                (CapabilityDomain::Protocols, "midi1"),
                (CapabilityDomain::Microtuning, "mpe"),
            ],
            OutputModeName::LegacyMidi1Mpe,
        ),
        (
            ReceiverCategoryKind::Legacy,
            vec![
                (CapabilityDomain::Protocols, "midi1"),
                (CapabilityDomain::Microtuning, "mts"),
            ],
            OutputModeName::LegacyMidi1Mts,
        ),
        (
            ReceiverCategoryKind::Legacy,
            vec![(CapabilityDomain::Protocols, "midi1")],
            OutputModeName::LegacyMidi1Basic,
        ),
        (
            ReceiverCategoryKind::Legacy,
            vec![
                (CapabilityDomain::Protocols, "osc"),
                (CapabilityDomain::Controls, "legacy_osc_map"),
            ],
            OutputModeName::LegacyOscMapped,
        ),
    ];
    for (index, (category, facts, expected)) in cases.into_iter().enumerate() {
        let mut capabilities = OutputCapabilities::new(EndpointIdentity::new(
            format!("case-{index}"),
            "1",
            format!("route:{index}"),
        ));
        for (domain, key) in facts {
            capabilities
                .merge_fact(
                    domain,
                    key,
                    known(true, CapabilityProvenance::ReceiverReport),
                )
                .unwrap();
        }
        assert_eq!(
            select_output_mode(&capabilities, category, format!("r-{index}"))
                .mode
                .name,
            expected
        );
    }
}

#[test]
fn capabilities_merge_with_provenance_and_select_one_stable_mode() {
    let profile = ReceiverProfile::from_json(
        &fs::read_to_string(profiles_dir().join("surge-xt-1-midi-port.json")).unwrap(),
    )
    .unwrap();
    let endpoint = EndpointIdentity::new("surge-xt", "1.3.4", "coremidi:surge");
    let mut capabilities = profile.apply_to(endpoint.clone()).unwrap();
    let mpe_selection = select_output_mode_with_profile(
        &capabilities,
        ReceiverCategoryKind::Legacy,
        "r-mpe",
        Some(&profile),
    )
    .unwrap();
    assert_eq!(mpe_selection.mode.name, OutputModeName::LegacyMidi1Mpe);
    assert!(mpe_selection.report.control_results.iter().all(|result| {
        result.supported == matches!(result.semantic.as_str(), "arousal" | "blue_axis")
    }));

    let address = CapabilityAddress::new(CapabilityDomain::Microtuning, "mpe");
    let session = DiscoverySession::new(
        DiscoveryRequest::new(
            12,
            DiscoveryProtocol::MidiCapabilityInquiry,
            endpoint.clone(),
            vec![address.clone()],
        )
        .unwrap(),
    );
    session
        .apply_reply(
            DiscoveryReply::new(
                12,
                endpoint,
                true,
                vec![(address, known(false, CapabilityProvenance::ReceiverReport))],
            ),
            &mut capabilities,
        )
        .unwrap();
    assert_eq!(
        capabilities
            .fact(CapabilityDomain::Microtuning, "mpe")
            .unwrap()
            .provenance,
        CapabilityProvenance::ReceiverReport
    );
    let basic_selection =
        select_output_mode(&capabilities, ReceiverCategoryKind::Legacy, "r-basic");
    assert_eq!(basic_selection.mode.name, OutputModeName::LegacyMidi1Basic);

    let mut controller = StableModeController::new(mpe_selection.clone());
    controller.note_started().unwrap();
    assert!(!controller.request_change(basic_selection.clone()));
    assert_eq!(controller.current(), &mpe_selection);
    assert!(controller.note_ended().unwrap());
    assert_eq!(controller.current(), &basic_selection);
    assert!(controller.pending().is_none());
}

#[test]
fn melo_js80p_profile_reports_all_four_expression_semantics() {
    let profile = ReceiverProfile::from_json(
        &fs::read_to_string(profiles_dir().join("js80p-4.json")).unwrap(),
    )
    .unwrap();
    let capabilities = profile
        .apply_to(EndpointIdentity::new("js80p", "4.1.1", "coremidi:js80p"))
        .unwrap();
    let selection = select_output_mode_with_profile(
        &capabilities,
        ReceiverCategoryKind::Legacy,
        "r-js80p",
        Some(&profile),
    )
    .unwrap();
    assert_eq!(selection.mode.name, OutputModeName::LegacyMidi1Mpe);
    assert!(selection
        .report
        .control_results
        .iter()
        .all(|result| result.supported));
}

#[test]
fn user_profile_facts_are_manual_overrides() {
    let profile = ReceiverProfile::from_json(
        r#"{
          "schema_version":"melo-receiver-profile/v2",
          "profile_id":"user-one",
          "display_name":"User receiver",
          "profile_kind":"user",
          "category":"legacy",
          "voice_allocation_policy":"omit_new_note",
          "basic_midi_policy":"polyphonic_quantized",
          "endpoint_match":{"stable_id_prefix":"user-one","firmware_prefix":null,"route_prefix":null},
          "facts":[{"domain":"protocols","key":"midi1","value":true}],
          "control_maps":[],
          "source_evidence":["owner configuration"]
        }"#,
    )
    .unwrap();
    let capabilities = profile
        .apply_to(EndpointIdentity::new("user-one", "1", "manual:1"))
        .unwrap();
    assert_eq!(
        capabilities
            .fact(CapabilityDomain::Protocols, "midi1")
            .unwrap()
            .provenance,
        CapabilityProvenance::ManualOverride
    );
}
