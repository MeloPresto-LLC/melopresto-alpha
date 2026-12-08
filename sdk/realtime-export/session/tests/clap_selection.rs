// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! A CLAP (CLever Audio Plug-in) synthesizer is selected for by the same
//! function as a VST3 one, from its profile and from what the plug-in itself
//! reports: whether its note port takes CLAP note events and MIDI bytes.

use melo_realtime_session::{
    select_hosted_plugin, HostedNoteTransport, HostedPluginReport, MpeEnable, OutputModeName, ReceiverProfile, RealtimeProjectorRoute,
};

fn profile(id: &str, name: &str, facts: &str) -> ReceiverProfile {
    ReceiverProfile::from_json(&format!(
        r#"{{"schema_version": "melo-receiver-profile/v2", "profile_id": "{id}", "display_name": "{id}",
            "profile_kind": "built_in", "category": "legacy", "voice_allocation_policy": "omit_new_note",
            "basic_midi_policy": "polyphonic_quantized",
            "endpoint_match": {{"stable_id_prefix": "{name}", "firmware_prefix": "1.", "route_prefix": "clap"}},
            "facts": [{facts}], "source_evidence": ["test"]}}"#
    ))
    .unwrap()
}

fn profiles() -> Vec<ReceiverProfile> {
    vec![
        profile(
            "follows-tuning-clap",
            "Follows Tuning",
            r#"{"domain": "microtuning", "key": "clap_tuning_expression", "value": true},
               {"domain": "microtuning", "key": "mpe", "value": true}"#,
        ),
        profile(
            "midi-only-clap",
            "Midi Only",
            r#"{"domain": "microtuning", "key": "clap_tuning_expression", "value": false},
               {"domain": "microtuning", "key": "mpe", "value": true},
               {"domain": "microtuning", "key": "mpe_enable", "value": "already_on"},
               {"domain": "microtuning", "key": "mpe_pitch_bend_range_semitones", "value": 24},
               {"domain": "microtuning", "key": "mpe_pitch_bend_range_settable", "value": false},
               {"domain": "ordering", "key": "mpe_pitch_bend_follows_note_on", "value": true}"#,
        ),
        // The same plug-in name as a VST3 build: never applied to the CLAP build.
        ReceiverProfile::from_json(
            r#"{"schema_version": "melo-receiver-profile/v2", "profile_id": "follows-tuning-vst3", "display_name": "v",
                "profile_kind": "built_in", "category": "legacy", "voice_allocation_policy": "omit_new_note",
                "basic_midi_policy": "polyphonic_quantized",
                "endpoint_match": {"stable_id_prefix": "Follows Tuning", "firmware_prefix": "1.", "route_prefix": "vst3"},
                "facts": [{"domain": "protocols", "key": "vst3_note_events", "value": true},
                          {"domain": "microtuning", "key": "vst3_note_on_tuning", "value": true}],
                "source_evidence": ["test"]}"#,
        )
        .unwrap(),
    ]
}

#[test]
fn a_clap_plug_in_takes_the_tuning_expression_first_then_mpe_then_key_numbers() {
    let profiles = profiles();
    let tuned = select_hosted_plugin("Follows Tuning", "1.3.4", HostedPluginReport::clap(true, true), &profiles, "r").unwrap();
    assert_eq!(tuned.selection.mode.name, OutputModeName::ClapTuningExpression);
    assert_eq!(tuned.selection.mode.selected_profile.as_deref(), Some("follows-tuning-clap"));
    assert_eq!(tuned.policy.route, RealtimeProjectorRoute::ClapTuningExpression);
    assert_eq!(tuned.selection.report.pitch_error.maximum_absolute_cents, Some(0.0));
    assert_eq!(tuned.selection.report.fallback, Some(OutputModeName::LegacyMidi1Basic));

    let mpe = select_hosted_plugin("Midi Only", "1.1.0", HostedPluginReport::clap(false, true), &profiles, "r").unwrap();
    assert_eq!(mpe.selection.mode.name, OutputModeName::LegacyMidi1Mpe);
    let RealtimeProjectorRoute::Mpe(policy) = mpe.policy.route else {
        panic!("an MPE route");
    };
    assert_eq!((policy.pitch_bend_range_cents(), policy.enable()), (2400, MpeEnable::AlreadyOn));

    let unknown = select_hosted_plugin("Unprofiled", "2.0", HostedPluginReport::clap(true, true), &profiles, "r").unwrap();
    assert_eq!(unknown.selection.mode.name, OutputModeName::LegacyMidi1Basic, "a CLAP note port is not proof of tuning");
    assert_eq!(unknown.policy.route, RealtimeProjectorRoute::KeyNumberOnly);
}

#[test]
fn a_clap_route_needs_what_the_plug_in_itself_reports() {
    let profiles = profiles();
    // The profile says the tuning expression is followed, and this build's
    // note port takes only MIDI bytes: the expression cannot be delivered.
    let bytes_only = select_hosted_plugin("Follows Tuning", "1.3.4", HostedPluginReport::clap(false, true), &profiles, "r").unwrap();
    assert_eq!(bytes_only.selection.mode.name, OutputModeName::LegacyMidi1Mpe);
    // MPE travels as MIDI bytes; a note port that takes none cannot receive it.
    let notes_only = select_hosted_plugin("Midi Only", "1.1.0", HostedPluginReport::clap(true, false), &profiles, "r").unwrap();
    assert_eq!(notes_only.selection.mode.name, OutputModeName::LegacyMidi1Basic);
    // A plug-in with no note input at all is refused.
    assert!(select_hosted_plugin("Midi Only", "1.1.0", HostedPluginReport::clap(false, false), &profiles, "r").is_err());
}

#[test]
fn the_selection_says_how_the_notes_travel() {
    let profiles = profiles();
    let notes = |name: &str, version: &str, report| select_hosted_plugin(name, version, report, &profiles, "r").unwrap();
    // A tuning note expression is addressed to a CLAP note event's note id.
    let tuned = notes("Follows Tuning", "1.3.4", HostedPluginReport::clap(true, true));
    assert_eq!(tuned.note_transport, HostedNoteTransport::NoteEvents);
    // MPE is MIDI: it travels as MIDI bytes even when the note port also takes CLAP note events.
    let mpe = notes("Midi Only", "1.1.0", HostedPluginReport::clap(true, true));
    assert_eq!(mpe.selection.mode.name, OutputModeName::LegacyMidi1Mpe);
    assert_eq!(mpe.note_transport, HostedNoteTransport::MidiBytes);
    // Key numbers alone go as the note port takes them.
    assert_eq!(notes("Unprofiled", "2.0", HostedPluginReport::clap(true, true)).note_transport, HostedNoteTransport::NoteEvents);
    assert_eq!(notes("Unprofiled", "2.0", HostedPluginReport::clap(false, true)).note_transport, HostedNoteTransport::MidiBytes);
    // A VST3 plug-in takes VST3 note events on every route.
    assert_eq!(notes("Follows Tuning", "1.3.4", HostedPluginReport::vst3(false, true)).note_transport, HostedNoteTransport::NoteEvents);
}

#[test]
fn a_vst3_build_and_a_clap_build_of_one_plug_in_keep_their_own_profiles() {
    let profiles = profiles();
    let vst3 = select_hosted_plugin("Follows Tuning", "1.3.4", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap();
    assert_eq!(vst3.selection.mode.selected_profile.as_deref(), Some("follows-tuning-vst3"));
    assert_eq!(vst3.selection.mode.name, OutputModeName::Vst3NoteOnTuning);
    assert_eq!(vst3.capabilities.endpoint.route, "vst3");
    let clap = select_hosted_plugin("Follows Tuning", "1.3.4", HostedPluginReport::clap(true, true), &profiles, "r").unwrap();
    assert_eq!(clap.capabilities.endpoint.route, "clap");
}

#[test]
fn every_shipped_clap_profile_selects_the_mode_its_measurements_support() {
    use melo_realtime_session::load_receiver_profiles;
    let folder = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../profiles");
    let profiles = load_receiver_profiles(&folder).unwrap();
    // Name, version, what the build's note port reports, profile, mode.
    let expected = [
        ("Six Sines", "1.2.0.18ecb36", (true, true), "six-sines-1-clap", OutputModeName::ClapTuningExpression),
        ("Surge XT", "1.3.4", (true, true), "surge-xt-1-clap", OutputModeName::ClapTuningExpression),
        ("Dexed", "1.1.0", (false, true), "dexed-1-clap", OutputModeName::LegacyMidi1Mpe),
        ("OB-Xf", "1.1.0.692", (false, true), "ob-xf-nightly-clap", OutputModeName::LegacyMidi1Mpe),
    ];
    for (name, version, (notes, bytes), profile_id, mode) in expected {
        let hosted = select_hosted_plugin(name, version, HostedPluginReport::clap(notes, bytes), &profiles, "r").unwrap();
        assert_eq!(hosted.selection.mode.selected_profile.as_deref(), Some(profile_id), "{name}");
        assert_eq!(hosted.selection.mode.name, mode, "{name}");
    }
    // The VST3 build of Surge XT keeps its own profile and its own mode.
    let vst3 = select_hosted_plugin("Surge XT", "1.3.4", HostedPluginReport::vst3(false, true), &profiles, "r").unwrap();
    assert_eq!(vst3.selection.mode.selected_profile.as_deref(), Some("surge-xt-1"));
    assert_eq!(vst3.selection.mode.name, OutputModeName::LegacyMidi1Mpe);
}
