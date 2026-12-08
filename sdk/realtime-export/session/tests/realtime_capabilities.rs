// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_realtime_session::{
    select_output_mode, CapabilityDomain, CapabilityKnowledge, CapabilityProvenance,
    CapabilityStatus, CapabilityValue, EndpointIdentity, OutputCapabilities, OutputModeName,
    ReceiverCategoryKind,
};

#[test]
fn receiver_category_preserves_existing_wire_spelling() {
    let encoded = serde_json::to_string(&ReceiverCategoryKind::MeloCompatible).unwrap();
    assert_eq!(encoded, "\"melo_compatible\"");
    assert_eq!(
        serde_json::from_str::<ReceiverCategoryKind>(&encoded).unwrap(),
        ReceiverCategoryKind::MeloCompatible
    );
    assert_eq!(
        serde_json::to_string(&ReceiverCategoryKind::Legacy).unwrap(),
        "\"legacy\""
    );
}

fn endpoint() -> EndpointIdentity {
    EndpointIdentity::new("receiver-1", "1.2.3", "coremidi:destination-7")
}

fn known(value: bool, provenance: CapabilityProvenance, observed_at: u64) -> CapabilityStatus {
    CapabilityStatus::confirmed(
        CapabilityValue::Boolean(value),
        provenance,
        Some(observed_at),
    )
}

#[test]
fn capabilities_merge_per_fact_without_timeout_erasing_evidence() {
    let mut capabilities = OutputCapabilities::new(endpoint());
    capabilities
        .merge_fact(
            CapabilityDomain::Protocols,
            "midi1",
            known(true, CapabilityProvenance::BuiltInProfile, 10),
        )
        .unwrap();
    capabilities
        .merge_fact(
            CapabilityDomain::Microtuning,
            "mpe",
            known(true, CapabilityProvenance::BuiltInProfile, 10),
        )
        .unwrap();

    capabilities
        .merge_fact(
            CapabilityDomain::Protocols,
            "midi1",
            CapabilityStatus::unknown(CapabilityProvenance::ProbeObserved, Some(20)),
        )
        .unwrap();
    assert_eq!(
        capabilities
            .fact(CapabilityDomain::Protocols, "midi1")
            .unwrap()
            .knowledge,
        CapabilityKnowledge::Confirmed
    );
    assert!(capabilities.confirmed_bool(CapabilityDomain::Protocols, "midi1"));

    capabilities
        .merge_fact(
            CapabilityDomain::Microtuning,
            "mpe",
            known(false, CapabilityProvenance::ReceiverReport, 30),
        )
        .unwrap();
    assert!(!capabilities.confirmed_bool(CapabilityDomain::Microtuning, "mpe"));

    capabilities
        .merge_fact(
            CapabilityDomain::Protocols,
            "midi1",
            known(true, CapabilityProvenance::ManualOverride, 40),
        )
        .unwrap();
    capabilities
        .merge_fact(
            CapabilityDomain::Protocols,
            "midi1",
            known(false, CapabilityProvenance::ReceiverReport, 50),
        )
        .unwrap();
    assert!(capabilities.confirmed_bool(CapabilityDomain::Protocols, "midi1"));
}

#[test]
fn unknown_native_facilities_never_select_a_native_mode() {
    let mut capabilities = OutputCapabilities::new(endpoint());
    capabilities
        .merge_fact(
            CapabilityDomain::Protocols,
            "midi2",
            known(true, CapabilityProvenance::ReceiverReport, 1),
        )
        .unwrap();
    capabilities
        .merge_fact(
            CapabilityDomain::Microtuning,
            "melo_native_midi2",
            CapabilityStatus::unknown(CapabilityProvenance::ProbeObserved, Some(2)),
        )
        .unwrap();

    let selection = select_output_mode(&capabilities, ReceiverCategoryKind::MeloCompatible, "r-1");
    assert_eq!(selection.mode.name, OutputModeName::Unavailable);
    assert_eq!(selection.report.selected_mode, OutputModeName::Unavailable);
    assert_eq!(selection.mode.report_id, selection.report.report_id);
}

#[test]
fn legacy_mpe_selection_and_report_come_from_the_same_capabilities() {
    let mut capabilities = OutputCapabilities::new(endpoint());
    for (domain, key) in [
        (CapabilityDomain::Protocols, "midi1"),
        (CapabilityDomain::Microtuning, "mpe"),
    ] {
        capabilities
            .merge_fact(
                domain,
                key,
                known(true, CapabilityProvenance::ReceiverReport, 1),
            )
            .unwrap();
    }

    let selection = select_output_mode(&capabilities, ReceiverCategoryKind::Legacy, "r-mpe");
    assert_eq!(selection.mode.name, OutputModeName::LegacyMidi1Mpe);
    assert_eq!(selection.report.selected_mode, selection.mode.name);
    assert_eq!(selection.report.endpoint, capabilities.endpoint);
    assert_eq!(selection.report.control_results.len(), 4);
    for result in &selection.report.control_results {
        assert_eq!(
            result.supported,
            matches!(result.semantic.as_str(), "arousal" | "blue_axis"),
            "unexpected MPE support result for {}",
            result.semantic
        );
    }
}
