// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Tests of MeloPresto Jammer's output to a hosted AAP (Audio Plugins For
//! Android) synthesizer, against the receiver profiles the app packages.

use super::*;
use crate::continuous_state::{ContinuousState, VOICES};
use melo_api::{ExportEventDto, ExportEventKindDto, SoundingPitchDto};
use melo_realtime_session::{
    aap_plugin_endpoint,
    continuous_midi1::{to_ump, ContinuousMidi1Output},
    receiver_profiles_from_json, select_hosted_plugin, HostedPluginReport,
};

/// The receiver profiles as the app packages them: one JSON array of every profile file.
fn packaged_profiles() -> String {
    let folder =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../realtime-export/profiles");
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "json")
                && path.file_name().unwrap() != "schema.json"
        })
        .collect();
    files.sort();
    let texts: Vec<String> = files
        .iter()
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    format!("[{}]", texts.join(","))
}

const DEXED: (&str, &str, &str, u64) = (
    "org.androidaudioplugin.ports.juce.dexed",
    "juceaap:44657864",
    "1.0.0",
    130,
);
const SURGE_XT: (&str, &str, &str, u64) = (
    "org.androidaudioplugin.ports.juce.surge_xt",
    "aap-juce-surge-xt",
    "1.0.0",
    60,
);
const ODIN2: (&str, &str, &str, u64) = (
    "org.androidaudioplugin.ports.juce.odin2",
    "juceaap:4f44494e",
    "1.0.0",
    90,
);

fn open(plugin: (&str, &str, &str, u64)) -> (JammerHostedSynth, serde_json::Value) {
    JammerHostedSynth::open_aap(
        plugin.0,
        plugin.1,
        plugin.2,
        plugin.3,
        true,
        &packaged_profiles(),
    )
    .unwrap()
}

fn event(kind: ExportEventKindDto, voice: u64, frequency_hz: Option<f64>) -> ExportEventDto {
    ExportEventDto {
        sequence: voice,
        kind,
        voice_token: Some(voice),
        lattice: None,
        sounding_pitch: frequency_hz.map(|frequency_hz| SoundingPitchDto { frequency_hz }),
        strength: frequency_hz.map(|_| 0.8),
        expression: None,
        snapshot_revision: 1,
    }
}

fn words(packets: &[UmpOutputPacket]) -> Vec<(Vec<u32>, bool)> {
    packets
        .iter()
        .map(|packet| (packet.words.clone(), packet.after_note_on))
        .collect()
}

fn take_packets(synth: &mut JammerHostedSynth) -> Vec<UmpOutputPacket> {
    let mut buffer = [0i32; 512];
    let used = synth.take_into(&mut buffer);
    let mut packets = Vec::new();
    let mut cursor = 0;
    while cursor < used {
        let heading = buffer[cursor] as u32;
        let count = (heading & 0xFF) as usize;
        let words = buffer[cursor + 1..cursor + 1 + count]
            .iter()
            .map(|word| *word as u32)
            .collect();
        packets.push(UmpOutputPacket {
            words,
            after_note_on: heading & PACKET_AFTER_NOTE_ON as u32 != 0,
        });
        cursor += count + 1;
    }
    packets
}

/// 440 Hz lowered by 31.2 cents: key 69 with a bend below the centre.
fn flat_a() -> f64 {
    440.0 * 2.0_f64.powf(-31.2 / 1200.0)
}

#[test]
fn dexed_is_sent_each_bend_after_its_note_on_and_the_mark_is_kept() {
    let (mut synth, description) = open(DEXED);
    assert_eq!(description["route"], "mpe");
    assert_eq!(description["profile"], "dexed-aap-0-9");
    assert_eq!(
        description["setup"],
        serde_json::json!([]),
        "this build needs no setup"
    );
    // One JR (Jitter Reduction) Timestamp unit: what the app puts before a marked packet.
    assert_eq!(
        description["after_note_on_step"],
        serde_json::json!([0x0020_0001])
    );
    // UMP message type 2, group 0: Note On of key 69 on member channel 2 (velocity 102),
    // then the bend for a 24-key-step range: 8192 - 31.2 / 2400 * 8192 = 8085.5 -> 8086 = 63 * 128 + 22.
    let packets = synth.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(flat_a())));
    assert_eq!(
        words(&packets),
        [
            (vec![0x20D1_4000], false),
            (vec![0x2091_4566], false),
            (vec![0x20E1_163F], true),
        ]
    );
    let released = synth.packets_for(&event(ExportEventKindDto::NoteEnd, 1, None));
    assert_eq!(words(&released), [(vec![0x2081_4500], false)]);
}

#[test]
fn surge_xt_is_first_sent_the_setup_that_switches_mpe_on() {
    let (mut synth, description) = open(SURGE_XT);
    assert_eq!(description["route"], "mpe");
    assert_eq!(description["profile"], "surge-xt-aap-0-9");
    let setup = description["setup"].as_array().unwrap();
    // The MPE configuration message on the manager channel: RPN 6 set to 15 member channels.
    assert_eq!(
        setup[0],
        serde_json::json!({"words": [0x20B0_6500u32], "after_note_on": false})
    );
    assert_eq!(
        setup[1],
        serde_json::json!({"words": [0x20B0_6406u32], "after_note_on": false})
    );
    assert_eq!(
        setup[2],
        serde_json::json!({"words": [0x20B0_060Fu32], "after_note_on": false})
    );
    // This build takes the bend before the Note On, so nothing is marked.
    let packets = synth.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(flat_a())));
    assert_eq!(packets.len(), 3);
    assert!(packets.iter().all(|packet| !packet.after_note_on));
    assert_eq!(
        packets[2].words[0] & 0xFFF0_0000,
        0x2090_0000,
        "the Note On comes second"
    );
}

#[test]
fn odin2_is_sent_key_numbers_alone() {
    let (mut synth, description) = open(ODIN2);
    assert_eq!(description["route"], "key_number_only");
    assert_eq!(description["profile"], "odin2-aap-0-9");
    let packets = synth.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(flat_a())));
    assert_eq!(
        words(&packets),
        [(vec![0x2090_4566], false)],
        "the nearest key, and no bend"
    );
    assert_eq!(words(&synth.release_all()), [(vec![0x2080_4500], false)]);
}

#[test]
fn a_build_that_was_not_measured_is_sent_key_numbers_alone() {
    let later_release = (DEXED.0, DEXED.1, "1.0.1", 131);
    let (mut synth, description) = open(later_release);
    assert_eq!(description["route"], "key_number_only");
    assert_eq!(description["profile"], serde_json::Value::Null);
    assert_eq!(
        synth
            .packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(flat_a())))
            .len(),
        1
    );
}

#[test]
fn every_word_is_the_session_crates_word_for_the_same_events() {
    // What the session crate's own output type writes for these events is the oracle:
    // this file carries, and adds or changes no word.
    let profiles = receiver_profiles_from_json(&packaged_profiles()).unwrap();
    for plugin in [DEXED, SURGE_XT, ODIN2] {
        let endpoint = aap_plugin_endpoint(plugin.0, plugin.1, plugin.2, plugin.3);
        let selected = select_hosted_plugin(
            &endpoint.stable_id,
            &endpoint.firmware,
            HostedPluginReport::aap(true),
            &profiles,
            "oracle",
        )
        .unwrap();
        let maps = selected
            .selection
            .mode
            .selected_profile
            .as_ref()
            .and_then(|profile_id| {
                profiles
                    .iter()
                    .find(|profile| &profile.profile_id == profile_id)
            })
            .map_or(&[][..], |profile| profile.control_maps.as_slice());
        let mut oracle = ContinuousMidi1Output::new(selected.policy, maps).unwrap();
        let (mut synth, description) = open(plugin);
        let setup: Vec<serde_json::Value> = oracle
            .setup_ump(0)
            .unwrap()
            .into_iter()
            .map(|packet| serde_json::json!({"words": packet.words, "after_note_on": packet.after_note_on}))
            .collect();
        assert_eq!(description["setup"], serde_json::Value::Array(setup));
        let sharp = 440.0 * 2.0_f64.powf(17.0 / 1200.0);
        assert_eq!(
            synth.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(flat_a()))),
            oracle
                .event_ump(&event(ExportEventKindDto::NoteStart, 1, Some(flat_a())), 0)
                .unwrap()
        );
        assert_eq!(
            synth.packets_for(&event(ExportEventKindDto::NoteStart, 2, Some(sharp))),
            oracle
                .event_ump(&event(ExportEventKindDto::NoteStart, 2, Some(sharp)), 0)
                .unwrap()
        );
        assert_eq!(
            synth.packets_for(&event(ExportEventKindDto::NoteEnd, 1, None)),
            oracle
                .event_ump(&event(ExportEventKindDto::NoteEnd, 1, None), 0)
                .unwrap()
        );
        assert_eq!(synth.release_all(), to_ump(&oracle.reset(), 0).unwrap());
    }
}

#[test]
fn a_release_of_a_note_that_began_before_the_synthesizer_was_chosen_sends_nothing() {
    let (mut synth, _) = open(DEXED);
    // Voice 7 began while another synthesizer was chosen; this one never heard its start.
    assert!(synth
        .packets_for(&event(ExportEventKindDto::NoteEnd, 7, None))
        .is_empty());
    assert!(
        synth.release_all().is_empty(),
        "nothing is held, so nothing is released"
    );
}

#[test]
fn a_note_beyond_the_receivers_channels_is_left_out_and_counted() {
    let (mut synth, _) = open(DEXED);
    for voice in 1..=15 {
        assert_eq!(
            synth
                .packets_for(&event(ExportEventKindDto::NoteStart, voice, Some(440.0)))
                .len(),
            3
        );
    }
    assert!(synth
        .packets_for(&event(ExportEventKindDto::NoteStart, 16, Some(440.0)))
        .is_empty());
    assert_eq!(synth.omitted_notes(), 1);
    assert_eq!(synth.release_all().len(), 15);
}

#[test]
fn a_plug_in_that_states_no_ump_port_is_refused_with_the_reason() {
    let refused = JammerHostedSynth::open_aap(
        DEXED.0,
        DEXED.1,
        DEXED.2,
        DEXED.3,
        false,
        &packaged_profiles(),
    )
    .err()
    .unwrap();
    assert!(refused.contains("UMP"), "{refused}");
    assert!(
        JammerHostedSynth::open_aap(DEXED.0, DEXED.1, DEXED.2, DEXED.3, true, "not json").is_err()
    );
}

#[test]
fn auv3_uses_its_own_route_and_returns_ordered_midi1_ump() {
    let (mut synth, description) = JammerHostedSynth::open_auv3_stated(
        "1635085685:1400467060:1298492527",
        0x0001_0000,
        true,
        false,
        "[]",
        || Ok(stated()),
    )
    .unwrap();
    assert_eq!(description["route"], "key_number_only");
    assert_eq!(description["profile"], serde_json::Value::Null);
    assert_eq!(
        words(&synth.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(440.0)))),
        [(vec![0x2090_4566], false)]
    );
    assert_eq!(
        words(&synth.packets_for(&event(ExportEventKindDto::NoteEnd, 1, None))),
        [(vec![0x2080_4500], false)]
    );
}

#[test]
fn auv3_without_a_midi_input_is_rejected_without_an_aap_alias() {
    let error = JammerHostedSynth::open_auv3_stated(
        "1635085685:1400467060:1298492527",
        0x0001_0000,
        false,
        false,
        "[]",
        || Ok(stated()),
    )
    .err()
    .unwrap();
    assert!(error.contains("no MIDI input"));
}

#[test]
fn packets_are_written_whole_into_the_carrying_buffer_with_their_marks() {
    let packets = vec![
        UmpOutputPacket {
            words: vec![0x2091_4566],
            after_note_on: false,
        },
        UmpOutputPacket {
            words: vec![0x20E1_163F],
            after_note_on: true,
        },
        UmpOutputPacket {
            words: vec![0x2081_4500],
            after_note_on: false,
        },
    ];
    let mut pending: std::collections::VecDeque<UmpOutputPacket> = packets.into();
    // Room for two packets and one more value: the third packet waits whole for the next call.
    let mut buffer = [0i32; 5];
    assert_eq!(write_packets(&mut pending, &mut buffer), 4);
    assert_eq!(
        buffer[..4],
        [1, 0x2091_4566, 1 | PACKET_AFTER_NOTE_ON, 0x20E1_163F]
    );
    assert_eq!(pending.len(), 1);
    assert_eq!(write_packets(&mut pending, &mut buffer), 2);
    assert_eq!(buffer[..2], [1, 0x2081_4500]);
    assert_eq!(write_packets(&mut pending, &mut buffer), 0);
}

// --- MeloPresto Support -------------------------------------------------------

const MELOPRESTO_SYNTH: (&str, &str, &str, u64) = (
    "com.melopresto.jammer",
    "urn:org.melopresto/synth",
    "0.1.0",
    1,
);

/// A measured profile of MeloPresto Synth's AAP plug-in, in MeloPresto Jammer's package, that confirms
/// MeloPresto Support (category `melo_compatible`).
fn melo_compatible_profile() -> String {
    r#"[{"schema_version": "melo-receiver-profile/v2", "profile_id": "melopresto-synth-in-jammer-test", "display_name": "MeloPresto Synth (test)",
        "profile_kind": "built_in", "category": "melo_compatible", "voice_allocation_policy": "omit_new_note",
        "basic_midi_policy": "polyphonic_quantized",
        "endpoint_match": {"stable_id_prefix": "com.melopresto.jammer/urn:org.melopresto/synth", "firmware_prefix": "0.1.0 (1)", "route_prefix": "aap"},
        "facts": [{"domain": "protocols", "key": "aap_midi_ump", "value": true},
                  {"domain": "protocols", "key": "midi2", "value": true},
                  {"domain": "microtuning", "key": "melo_native_midi2", "value": true}],
        "source_evidence": ["test"]}]"#
        .to_string()
}

/// The stated state the engine was prepared from: the Kernel's syntonic
/// definition at its 11-limit, the Reference Pitch D4.
fn stated() -> melo_api::DtSnapshotDto {
    melo_api::syntonic_realtime_snapshot(sounding(696.578), 4, 11).unwrap()
}

fn sounding(generator_cents: f64) -> melo_api::DtTuningDto {
    melo_api::DtTuningDto {
        period_cents: 1200.0,
        generator_cents,
        reference_tone_hz: 293.664_767_917_407_6,
        tone_diamond_x: 50.0,
        tone_diamond_y: 40.0,
    }
}

fn open_melopresto_synth() -> (JammerHostedSynth, serde_json::Value) {
    let p = MELOPRESTO_SYNTH;
    JammerHostedSynth::open_aap_stated(p.0, p.1, p.2, p.3, true, &melo_compatible_profile(), || {
        Ok(stated())
    })
    .unwrap()
}

fn snapshot_event() -> ExportEventDto {
    ExportEventDto {
        sequence: 0,
        kind: ExportEventKindDto::Snapshot,
        voice_token: None,
        lattice: None,
        sounding_pitch: None,
        strength: None,
        expression: None,
        snapshot_revision: 0,
    }
}

fn expression(blue_axis: f32) -> melo_api::ExpressionSnapshotDto {
    melo_api::ExpressionSnapshotDto {
        arousal: 0.5,
        blue_axis,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    }
}

fn continuous_state(
    revision: u64,
    effective_sequence: u64,
    tuning: DtTuningDto,
    expression: ExpressionSnapshotDto,
) -> ContinuousState {
    ContinuousState {
        revision,
        effective_sequence,
        tuning,
        expression,
        voices: [None; VOICES],
    }
}

/// A note start as the engine records it: its lattice position, its pitch,
/// its strength and the motion values it began with; numbered by the
/// engine, not by the port.
fn lattice_note(voice: u64, n_per: i32, n_gen: i32, blue_axis: f32) -> ExportEventDto {
    ExportEventDto {
        sequence: 900 + voice,
        kind: ExportEventKindDto::NoteStart,
        voice_token: Some(voice),
        lattice: Some(melo_api::LatticePointDto {
            nPer: n_per,
            nGen: n_gen,
        }),
        sounding_pitch: Some(SoundingPitchDto {
            frequency_hz: 311.0,
        }),
        strength: Some(0.9),
        expression: Some(expression(blue_axis)),
        snapshot_revision: 77,
    }
}

/// Every packet taken, as the receiving end reads them: the stated state
/// from stream 1, and the events the receiving port reads from the rest.
struct Receiver {
    port: Option<melo_api::NativeMidi2Port>,
    states: Vec<melo_api::DtSnapshotDto>,
    state_decoder: melo_api::MidiSysex8Decoder,
}

impl Receiver {
    fn new() -> Self {
        Self {
            port: None,
            states: Vec::new(),
            state_decoder: melo_api::MidiSysex8Decoder::default(),
        }
    }

    fn read(&mut self, synth: &mut JammerHostedSynth) -> Vec<melo_api::NativeMidiEventDto> {
        let mut buffer = [0i32; 4096];
        let n = synth.take_into(&mut buffer);
        self.read_buffer(&buffer[..n])
    }

    fn read_buffer(&mut self, buffer: &[i32]) -> Vec<melo_api::NativeMidiEventDto> {
        let mut values = buffer.iter().map(|v| *v as u32);
        let (mut state, mut native) = (Vec::new(), Vec::new());
        while let Some(heading) = values.next() {
            let words: Vec<u32> = (0..(heading & 0xFF))
                .map(|_| values.next().unwrap())
                .collect();
            let stream = (words[0] >> 8) & 0xFF;
            let bytes = words.iter().flat_map(|w| w.to_be_bytes());
            if words[0] >> 28 == 5
                && stream == u32::from(melo_realtime_session::MELO_SUPPORT_STATE_STREAM)
            {
                state.extend(bytes);
            } else {
                native.extend(bytes);
            }
        }
        if !state.is_empty() {
            for payload in self.state_decoder.receive(&state).unwrap() {
                let snapshot = melo_realtime_session::read_melo_support_state(&payload).unwrap();
                let mut port = melo_api::NativeMidi2Port::new(None, true, 0, 0, 48).unwrap();
                port.prepare(snapshot.clone()).unwrap();
                self.port = Some(port);
                self.states.push(snapshot);
            }
        }
        let mut events = vec![melo_api::NativeMidiEventDto::NoteOff { voice: 0 }; 64];
        let count = match self.port.as_mut() {
            Some(port) => port.receive(&native, &mut events).unwrap(),
            None => {
                assert!(native.is_empty(), "native words before the stated state");
                0
            }
        };
        events.truncate(count);
        events
    }
}

#[test]
fn a_melo_compatible_profile_opens_melopresto_support_with_no_setup() {
    let (_, description) = open_melopresto_synth();
    assert_eq!(description["mode"], "NativeMidi2");
    assert_eq!(description["route"], "melopresto_support");
    assert_eq!(description["profile"], "melopresto-synth-in-jammer-test");
    assert_eq!(
        description["reason"],
        "MIDI 2 and the complete MeloPresto-native MIDI contract are confirmed"
    );
    assert_eq!(description["setup"], serde_json::json!([]));
}

#[test]
fn melopresto_support_is_refused_without_the_stated_state() {
    let p = MELOPRESTO_SYNTH;
    let refused = JammerHostedSynth::open_aap(p.0, p.1, p.2, p.3, true, &melo_compatible_profile())
        .err()
        .unwrap();
    assert_eq!(
        refused,
        "MeloPresto Support needs the stated state, and none was given"
    );
}

#[test]
fn the_stated_state_goes_first_and_each_note_is_sent_its_lattice_position() {
    let (mut synth, _) = open_melopresto_synth();
    let mut receiver = Receiver::new();
    // A note before the audio thread stated its tuning cannot be sent: it is left out and counted.
    synth.queue_recorded(&lattice_note(1, 0, 0, 0.0), None);
    assert!(receiver.read(&mut synth).is_empty());
    assert_eq!(synth.omitted_notes(), 1);
    // The tuning the engine states: the whole stated state, with that tuning.
    synth.queue_recorded(&snapshot_event(), Some(sounding(696.578)));
    assert!(receiver.read(&mut synth).is_empty());
    assert_eq!(receiver.states.len(), 1);
    assert_eq!(receiver.states[0].definition, stated().definition);
    assert_eq!(receiver.states[0].tuning, sounding(696.578));
    // A Blue Note (Me, at (3, -5)) begun with the Blue Axis at 0.8: the motion values, then the note.
    synth.queue_recorded(&lattice_note(2, 3, -5, 0.8), None);
    let events = receiver.read(&mut synth);
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(
        events[0],
        melo_api::NativeMidiEventDto::Expression {
            state_revision: 4,
            expression: expression(0.8)
        }
    );
    let melo_api::NativeMidiEventDto::NoteOn { n_per, n_gen, .. } = events[1] else {
        panic!("{events:?}")
    };
    assert_eq!((n_per, n_gen), (3, -5));
    // The same motion values are not sent again.
    synth.queue_recorded(&lattice_note(3, 0, 1, 0.8), None);
    let events = receiver.read(&mut synth);
    assert!(
        matches!(
            events[..],
            [melo_api::NativeMidiEventDto::NoteOn {
                n_per: 0,
                n_gen: 1,
                ..
            }]
        ),
        "{events:?}"
    );
}

#[test]
fn a_held_note_is_sent_the_blue_axis_and_the_key_change_as_they_happen() {
    let (mut synth, _) = open_melopresto_synth();
    let mut receiver = Receiver::new();
    synth.queue_recorded(&snapshot_event(), Some(sounding(696.578)));
    synth.queue_recorded(&lattice_note(1, 3, -5, 0.0), None);
    receiver.read(&mut synth);
    // The jammist rolls the phone: the Blue Axis to 1.0 while the note is held.
    let moved = ExportEventDto {
        kind: ExportEventKindDto::Expression,
        expression: Some(expression(1.0)),
        ..snapshot_event()
    };
    synth.queue_recorded(&moved, None);
    std::thread::sleep(Duration::from_millis(11));
    assert_eq!(
        receiver.read(&mut synth),
        [melo_api::NativeMidiEventDto::Expression {
            state_revision: 4,
            expression: expression(1.0)
        }]
    );
    // A key change: the Reference Pitch up one generator; the held note follows.
    let up = melo_api::DtTuningDto {
        reference_tone_hz: 293.664_767_917_407_6 * 2f64.powf(696.578 / 1200.0),
        ..sounding(696.578)
    };
    synth.queue_recorded(&snapshot_event(), Some(up));
    std::thread::sleep(Duration::from_millis(11));
    let events = receiver.read(&mut synth);
    let [melo_api::NativeMidiEventDto::Tuning {
        state_revision,
        tuning,
        ..
    }] = events[..]
    else {
        panic!("{events:?}")
    };
    assert_eq!((state_revision, tuning), (5, up));
    // The release, numbered after the update.
    let end = ExportEventDto {
        kind: ExportEventKindDto::NoteEnd,
        voice_token: Some(1),
        ..snapshot_event()
    };
    synth.queue_recorded(&end, None);
    assert!(matches!(
        receiver.read(&mut synth)[..],
        [melo_api::NativeMidiEventDto::NoteOff { .. }]
    ));
}

#[test]
fn another_prepared_state_ends_every_note_and_is_sent_whole() {
    let (mut synth, _) = open_melopresto_synth();
    let mut receiver = Receiver::new();
    synth.queue_recorded(&snapshot_event(), Some(sounding(696.578)));
    synth.queue_recorded(&lattice_note(1, 0, 0, 0.0), None);
    synth.queue_recorded(&lattice_note(2, 1, 1, 0.0), None);
    receiver.read(&mut synth);
    let song = melo_api::syntonic_realtime_snapshot(sounding(697.0), 9, 7).unwrap();
    synth.restate(song.clone()).unwrap();
    let ends = receiver.read(&mut synth);
    assert_eq!(ends.len(), 2);
    assert!(ends
        .iter()
        .all(|e| matches!(e, melo_api::NativeMidiEventDto::NoteOff { .. })));
    synth.queue_recorded(&snapshot_event(), Some(sounding(697.0)));
    receiver.read(&mut synth);
    assert_eq!(receiver.states.len(), 2);
    assert_eq!(receiver.states[1].definition, song.definition);
    // A reset ends the notes held under the new state.
    synth.queue_recorded(&lattice_note(3, 0, 0, 0.0), None);
    receiver.read(&mut synth);
    synth.queue_recorded(
        &ExportEventDto {
            kind: ExportEventKindDto::Reset,
            ..snapshot_event()
        },
        None,
    );
    assert!(matches!(
        receiver.read(&mut synth)[..],
        [melo_api::NativeMidiEventDto::NoteOff { .. }]
    ));
}

#[test]
fn native_continuous_offers_coalesce_to_one_coherent_final_target() {
    let (mut synth, _) = open_melopresto_synth();
    let mut receiver = Receiver::new();
    assert!(!synth.has_pending_continuous());
    assert_eq!(
        synth.take_into(&mut [0; 256]),
        0,
        "no output thread or state is created while idle"
    );

    for revision in 1..=128 {
        let value = 696.0 + revision as f64 / 128.0;
        synth.offer_continuous(&continuous_state(
            revision,
            0,
            DtTuningDto {
                generator_cents: value,
                ..sounding(696.578)
            },
            expression(revision as f32 / 128.0),
        ));
    }
    assert!(synth.has_pending_continuous());
    let events = receiver.read(&mut synth);
    assert_eq!(
        receiver.states.len(),
        1,
        "the first native state remains whole"
    );
    assert_eq!(receiver.states[0].tuning.generator_cents, 697.0);
    assert!(events.contains(&melo_api::NativeMidiEventDto::Expression {
        state_revision: receiver.states[0].revision,
        expression: expression(1.0),
    }));
    assert!(!synth.has_pending_continuous());
    assert!(
        receiver.read(&mut synth).is_empty(),
        "the same target is not resent"
    );
}

#[test]
fn native_noteoff_drains_before_pending_continuous_state() {
    let (mut synth, _) = open_melopresto_synth();
    let mut receiver = Receiver::new();
    synth.queue_recorded(&snapshot_event(), Some(sounding(696.578)));
    synth.queue_recorded(&lattice_note(1, 0, 0, 0.0), None);
    assert_eq!(receiver.read(&mut synth).len(), 2);

    let noteoff = ExportEventDto {
        sequence: 902,
        kind: ExportEventKindDto::NoteEnd,
        voice_token: Some(1),
        ..snapshot_event()
    };
    synth.queue_recorded(&noteoff, None);
    synth.offer_continuous(&continuous_state(1, 902, sounding(700.0), expression(0.7)));
    assert!(matches!(
        receiver.read(&mut synth).as_slice(),
        [melo_api::NativeMidiEventDto::NoteOff { .. }]
    ));
    // Continuous state is still pending and is produced only after the ordered Note Off.
    assert!(synth.has_pending_continuous());
    std::thread::sleep(Duration::from_millis(11));
    let events = receiver.read(&mut synth);
    assert!(
        events.iter().any(|event| matches!(
            event,
            melo_api::NativeMidiEventDto::Tuning { tuning, .. } if *tuning == sounding(700.0)
        )),
        "{events:?}"
    );
    assert!(!synth.has_pending_continuous());
}

#[test]
fn native_initial_state_fragments_finish_before_a_newer_target_is_applied() {
    let (mut synth, _) = open_melopresto_synth();
    let first_tuning = DtTuningDto {
        generator_cents: 696.6,
        ..sounding(696.578)
    };
    synth.offer_continuous(&continuous_state(1, 0, first_tuning, expression(0.2)));
    let mut short_buffer = [0i32; 8];
    let first_chunk = synth.take_into(&mut short_buffer);
    assert!(first_chunk > 0);
    assert!(
        synth.has_pending_continuous(),
        "the complete first state packet batch remains pending"
    );

    let mut receiver = Receiver::new();
    assert!(receiver
        .read_buffer(&short_buffer[..first_chunk])
        .is_empty());
    synth.offer_continuous(&continuous_state(2, 0, sounding(697.0), expression(0.8)));
    let first_events = receiver.read(&mut synth);
    assert!(first_events.iter().any(|event| matches!(
        event,
        melo_api::NativeMidiEventDto::Expression { expression: value, .. } if *value == expression(0.2)
    )), "{first_events:?}");
    assert_eq!(receiver.states.len(), 1);
    assert_eq!(receiver.states[0].tuning, first_tuning);
    assert!(
        synth.has_pending_continuous(),
        "the newer complete target waits behind the state batch"
    );
    std::thread::sleep(Duration::from_millis(11));
    let latest_events = receiver.read(&mut synth);
    assert!(
        latest_events.iter().any(|event| matches!(
            event,
            melo_api::NativeMidiEventDto::Tuning { tuning, .. } if *tuning == sounding(697.0)
        )),
        "{latest_events:?}"
    );
    assert!(!synth.has_pending_continuous());
}

#[test]
fn projected_continuous_state_coalesces_and_drains_as_ump_after_the_note() {
    let (mut synth, _) = open(DEXED);
    let start = event(ExportEventKindDto::NoteStart, 1, Some(flat_a()));
    synth.queue(&start);
    assert!(take_packets(&mut synth)
        .iter()
        .any(|packet| { packet.words[0] & 0x00F0_0000 == 0x0090_0000 }));

    for revision in 1..=128 {
        let state = continuous_state(
            revision,
            start.sequence,
            sounding(696.578),
            ExpressionSnapshotDto {
                arousal: revision as f32 / 128.0,
                blue_axis: 0.0,
                motion_vibrato_intensity: 0.0,
                tremolo_intensity: 0.0,
            },
        );
        let mut state = state;
        state.voices[0] = Some(crate::continuous_state::VoicePitch {
            voice: 1,
            frequency_hz: 442.0 + revision as f64 / 128.0,
        });
        synth.offer_continuous(&state);
    }
    assert!(synth.has_pending_continuous());
    std::thread::sleep(Duration::from_millis(11));
    let packets = take_packets(&mut synth);
    assert!(packets.iter().all(|packet| packet.words[0] >> 28 == 2));
    assert!(packets
        .iter()
        .any(|packet| packet.words[0] & 0x00F0_0000 == 0x00D0_0000));
    assert!(packets
        .iter()
        .any(|packet| packet.words[0] & 0x00F0_0000 == 0x00E0_0000));
    assert!(!synth.has_pending_continuous());
    assert!(take_packets(&mut synth).is_empty());
}
