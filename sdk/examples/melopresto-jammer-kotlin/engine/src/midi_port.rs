// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! MeloPresto Jammer's output to a MIDI port.
//!
//! This file decides nothing. The session crate selects the mode for the port
//! from what the jammist states about the receiver behind it, or else from
//! the receiver profile its name matches. The Kernel resolves each note's pitch;
//! the selected session adapter encodes MIDI 1.0 bytes or native MIDI 2.0 words.
//! What is here is the carrying: the engine's note events and continuous state in,
//! packets for the Android MIDI port out,
//! each packet in the projector's order and with its `after_note_on` mark.

use melo_api::{ExportEventDto, ExportEventKindDto};
use melo_realtime_session::continuous_midi1::ContinuousMidi1Output;
use melo_realtime_session::continuous_midi2::ContinuousMidi2Output;
use melo_realtime_session::{
    midi_port_receiver_choices, midi_port_route_choices, receiver_profiles_from_json, select_midi_port_for_receiver, EndpointIdentity,
    MidiPortPacket, MidiPortReport, ReceiverStatement, RealtimeProjectorRoute,
};

/// The selected route as one word for the app, which says it on the screen in
/// its own words and decides nothing from it: `mpe` when each note goes on
/// its own channel with its own pitch, `key_number_only` when the receiver
/// sounds each key's 12-TET pitch, and `other` for a route the app has no
/// words for (it then shows the mode and the reason as they are).
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn route_word(route: &RealtimeProjectorRoute) -> &'static str {
    match route {
        RealtimeProjectorRoute::Mpe(_) => "mpe",
        RealtimeProjectorRoute::KeyNumberOnly => "key_number_only",
        _ => "other",
    }
}

/// An open MIDI port destination: the prepared projector and what was selected.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) struct JammerMidiPort {
    output: MidiOutput,
    omitted_notes: u64,
    continuous_revision_floor: u64,
    preceding_packets: Vec<MidiPortPacket>,
}

// This dispatch keeps MIDI 1's projector and the native MIDI 2 codec separate.
enum MidiOutput { Midi1(ContinuousMidi1Output), Midi2(ContinuousMidi2Output) }
impl MidiOutput {
    fn event(&mut self,e:&ExportEventDto)->Result<Vec<MidiPortPacket>,String>{match self{Self::Midi1(o)=>o.event(e),Self::Midi2(o)=>o.event(e)}}
    fn offer(&mut self,r:u64,s:u64,e:melo_api::ExpressionSnapshotDto,p:&[(u64,f64)])->Result<(),String>{match self{Self::Midi1(o)=>o.offer(r,s,e,p),Self::Midi2(o)=>o.offer(r,s,e,p)}}
    fn drain(&mut self,n:u64)->Vec<MidiPortPacket>{match self{Self::Midi1(o)=>o.drain(n),Self::Midi2(o)=>o.drain(n)}}
    fn reset(&mut self)->Vec<MidiPortPacket>{match self{Self::Midi1(o)=>o.reset(),Self::Midi2(o)=>o.reset()}}
    fn begin_performance(&mut self)->Vec<MidiPortPacket>{match self{Self::Midi1(o)=>o.begin_performance(),Self::Midi2(o)=>o.begin_performance()}}
}

/// A statement as the text the app stores and hands back: its JSON.
fn statement_text(statement: &ReceiverStatement) -> String {
    serde_json::to_string(statement).expect("a receiver statement is plain data")
}

/// Routes for one selected destination, with the receiver statement to store
/// and a recommendation from the shared session selector.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn route_choices_json(
    device_name: &str, device_version: &str, route: &str, transport: &str, profiles_json: &str,
) -> Result<String, String> {
    let report = match transport {
        "MIDI1_BYTES" => MidiPortReport::midi1_bytes(),
        "UMP" => MidiPortReport::universal_midi_packets(),
        other => return Err(format!("unknown MIDI transport {other}")),
    };
    let profiles = receiver_profiles_from_json(profiles_json)?;
    let endpoint = EndpointIdentity::new(device_name, device_version, route);
    let listed: Vec<serde_json::Value> = midi_port_route_choices(endpoint, report, &profiles)
        .iter()
        .map(|choice| serde_json::json!({
            "receiver": statement_text(&choice.receiver),
            "label": choice.label,
            "mode": format!("{:?}", choice.mode),
            "recommended": choice.recommended,
            "profile": choice.profile_id,
            "synth": choice.synth_name,
        }))
        .collect();
    Ok(serde_json::Value::from(listed).to_string())
}

/// Which receiver statement is in effect for an opened port,
/// as its `receiver` text, and who decided it: `user` when the jammist stated
/// the receiver, `port_name` when nothing was stated. With nothing stated the
/// entry in effect is the profile the port's name matched, or "Key numbers
/// alone" when the name matched none; it is `None` only when the matched
/// profile is not one the list offers.
fn receiver_facts(
    statement: &ReceiverStatement,
    matched_profile: Option<&str>,
    profiles: &[melo_realtime_session::ReceiverProfile],
) -> (Option<String>, &'static str) {
    if *statement != ReceiverStatement::Nothing {
        return (Some(statement_text(statement)), "user");
    }
    let in_effect = match matched_profile {
        None => Some(ReceiverStatement::KeyNumbersAlone),
        Some(profile_id) => {
            let named = ReceiverStatement::Profile { profile_id: profile_id.to_string() };
            midi_port_receiver_choices(profiles).into_iter().any(|choice| choice.receiver == named).then_some(named)
        }
    };
    (in_effect.as_ref().map(statement_text), "port_name")
}

/// The packets as the app reads them: a list in order, each packet its
/// bytes and whether it must follow the Note On of the same note.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn packets_json(packets: &[MidiPortPacket]) -> serde_json::Value {
    packets
        .iter()
        .map(|packet| serde_json::json!({"bytes": packet.bytes, "after_note_on": packet.after_note_on}))
        .collect()
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
impl JammerMidiPort {
    /// Selects for a port and prepares its output. `transport` is the
    /// Android transport of the port: `MIDI1_BYTES` or `UMP` (Universal MIDI
    /// Packets). `receiver_json` is what the jammist states about the
    /// receiver behind the port, as one entry's `receiver` text from
    /// [`route_choices_json`]; an empty text states nothing. Returns the
    /// port and a description for the app: the mode, the profile in use, the
    /// reason, the bytes that prepare the receiver, the entry in effect and
    /// who decided it (see [`receiver_facts`]), `receiver_stated`: the entry
    /// the port was opened with, as its `receiver` text, which is the entry
    /// that states nothing when nothing was stated, and `stored_receiver_not_used`:
    /// why a stored statement that cannot be read or that the selection
    /// refuses was not used, in words the app shows the jammist, or null. Such
    /// a statement opens the port with nothing stated. A port for which the
    /// shared projector has no route is refused, in words the app shows.
    pub(crate) fn open(
        device_name: &str,
        device_version: &str,
        route: &str,
        transport: &str,
        profiles_json: &str,
        receiver_json: &str,
    ) -> Result<(Self, serde_json::Value), String> {
        let report = match transport {
            "MIDI1_BYTES" => MidiPortReport::midi1_bytes(),
            "UMP" => MidiPortReport::universal_midi_packets(),
            other => return Err(format!("unknown MIDI transport {other}")),
        };
        let profiles = receiver_profiles_from_json(profiles_json)?;
        let endpoint = EndpointIdentity::new(device_name, device_version, route);
        let select = |statement: &ReceiverStatement| {
            select_midi_port_for_receiver(endpoint.clone(), report, statement, &profiles, "melopresto-jammer-midi-port")
        };
        // A stored statement that cannot be read, or that the selection refuses (a profile no
        // longer shipped among them), is not used: the port opens with nothing stated, and the
        // app is told why. A port that cannot be opened with nothing stated is refused.
        let stored = if receiver_json.trim().is_empty() {
            Ok(ReceiverStatement::Nothing)
        } else {
            serde_json::from_str::<ReceiverStatement>(receiver_json)
                .map_err(|error| format!("the stored receiver cannot be read ({error})"))
        };
        let (statement, selected, not_used) = match stored.and_then(|statement| select(&statement).map(|selected| (statement, selected))) {
            Ok((statement, selected)) => (statement, selected, None),
            Err(why) => (ReceiverStatement::Nothing, select(&ReceiverStatement::Nothing)?, Some(why)),
        };
        let (in_effect, decided_by) =
            receiver_facts(&statement, selected.selection.mode.selected_profile.as_deref(), &profiles);
        let mode = format!("{:?}", selected.selection.mode.name);
        // The app shows this to the jammist as it is, so it is in plain words.
        let maps = profiles.iter()
            .find(|p| Some(p.profile_id.as_str()) == selected.selection.mode.selected_profile.as_deref())
            .map_or(&[][..], |p| p.control_maps.as_slice());
        let (output, route, setup, unsupported, tuning_fields, control_maps) = if selected.midi2_absolute_pitch {
            for map in maps {
                if selected.capabilities.fact(map.required_capability.domain, &map.required_capability.key)
                    .and_then(melo_realtime_session::CapabilityStatus::confirmed_boolean) != Some(map.required_capability.expected) {
                    return Err(format!("MIDI 2.0 control map for {:?} lacks its required capability", map.source_semantic));
                }
            }
            let mut output = ContinuousMidi2Output::new(maps)?;
            let setup = output.setup()?;
            let fields = output.unsupported_tuning_fields();
            let maps = serde_json::to_value(output.control_maps()).map_err(|e|e.to_string())?;
            (MidiOutput::Midi2(output), "midi2_absolute_pitch", setup, Vec::<String>::new(), fields, maps)
        } else {
            let policy = selected.policy.ok_or_else(||
                "no MIDI 1.0 route or confirmed MIDI 2.0 absolute-pitch route for this port; choose a receiver and its supported transport".to_string())?;
            let route = route_word(&policy.route);
            let mut output = ContinuousMidi1Output::new(policy, maps)?;
            let setup = output.setup()?;
            let unsupported = output.unsupported_controls().iter().map(|v|format!("{v:?}")).collect();
            let fields = output.unsupported_tuning_fields();
            (MidiOutput::Midi1(output), route, setup, unsupported, fields, serde_json::Value::Null)
        };
        let description = serde_json::json!({
            "mode": mode,
            "route": route,
            "profile": selected.selection.mode.selected_profile,
            "reason": selected.selection.mode.reason,
            "setup": packets_json(&setup),
            "unsupported_continuous_controls": unsupported,
            "unsupported_tuning_fields": tuning_fields,
            "continuous_control_maps": control_maps,
            "receiver_in_effect": in_effect,
            "receiver_decided_by": decided_by,
            "receiver_stated": statement_text(&statement),
            "stored_receiver_not_used": not_used,
        });
        Ok((Self { output, omitted_notes: 0, continuous_revision_floor: 0, preceding_packets: Vec::new() }, description))
    }

    /// The byte packets for one of the engine's note events, in the order
    /// they are to be sent, each with its `after_note_on` mark. A note the
    /// receiver has no free channel for is left out and counted; its release
    /// then sends nothing.
    pub(crate) fn packets_for(&mut self, event: &ExportEventDto) -> Vec<MidiPortPacket> {
        match self.output.event(event) {
            Ok(packets) => packets,
            Err(_) => {
                if event.kind == ExportEventKindDto::NoteStart { self.omitted_notes += 1; }
                Vec::new()
            }
        }
    }

    /// The latest continuous state is offered once per publication. Pending
    /// wire values are paced on the existing output pump, never a new timer.
    pub(crate) fn continuous_at(&mut self, state: Option<&crate::continuous_state::ContinuousState>, now_ns: u64) -> Vec<MidiPortPacket> {
        if let Some(state) = state.filter(|s| s.revision > self.continuous_revision_floor) {
            let mut pitches = [(0, 0.0); crate::continuous_state::VOICES];
            let mut count = 0;
            for pitch in state.voices.iter().flatten() {
                pitches[count] = (pitch.voice, pitch.frequency_hz);
                count += 1;
            }
            let _ = self.output.offer(state.revision, state.effective_sequence, state.expression, &pitches[..count]);
        }
        self.output.drain(now_ns)
    }

    pub(crate) fn prepare_performance(&mut self, through_revision: u64, events: impl Iterator<Item = ExportEventDto>) {
        for event in events {
            let packets = self.packets_for(&event);
            self.preceding_packets.extend(packets);
        }
        self.preceding_packets.extend(self.output.begin_performance());
        self.continuous_revision_floor = through_revision;
    }

    pub(crate) fn take_preceding_packets(&mut self) -> Vec<MidiPortPacket> {
        std::mem::take(&mut self.preceding_packets)
    }

    /// The Note Offs for every held note.
    pub(crate) fn release_all(&mut self) -> Vec<MidiPortPacket> {
        self.output.reset()
    }

    pub(crate) fn omitted_notes(&self) -> u64 {
        self.omitted_notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use melo_api::SoundingPitchDto;

    const PROFILES: &str = r#"[{"schema_version": "melo-receiver-profile/v2", "profile_id": "mpe-port", "display_name": "MPE port",
        "profile_kind": "built_in", "category": "legacy", "voice_allocation_policy": "omit_new_note",
        "basic_midi_policy": "polyphonic_quantized",
        "endpoint_match": {"stable_id_prefix": "MPE Synth", "firmware_prefix": null, "route_prefix": null},
        "facts": [{"domain": "protocols", "key": "midi1", "value": true},
                  {"domain": "microtuning", "key": "mpe", "value": true},
                  {"domain": "microtuning", "key": "mpe_enable", "value": "already_on"},
                  {"domain": "microtuning", "key": "mpe_pitch_bend_range_semitones", "value": 24},
                  {"domain": "microtuning", "key": "mpe_pitch_bend_range_settable", "value": false}],
        "source_evidence": ["test"]}]"#;

    fn plain(bytes: &[u8]) -> MidiPortPacket {
        MidiPortPacket { bytes: bytes.to_vec(), after_note_on: false }
    }

    fn marked(bytes: &[u8]) -> MidiPortPacket {
        MidiPortPacket { bytes: bytes.to_vec(), after_note_on: true }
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

    #[test]
    fn a_stated_midi2_receiver_gets_native_packets_and_held_pitch_updates() {
        use crate::continuous_state::{ContinuousState, VoicePitch};
        let (mut port, description)=JammerMidiPort::open("Mac", "", "r", "UMP", "[]", r#"{"kind":"midi2_absolute_pitch"}"#).unwrap();
        assert_eq!(description["route"],"midi2_absolute_pitch");
        assert_eq!(description["continuous_control_maps"].as_array().unwrap().len(),4);
        let packets=port.packets_for(&event(ExportEventKindDto::NoteStart,1,Some(440.0)));
        assert!(packets.iter().all(|p|p.bytes.len()==8&&p.bytes[0]>>4==4));
        assert!(packets.iter().any(|p|p.bytes[1]>>4==9));
        let state=ContinuousState{revision:1,effective_sequence:1,tuning:melo_api::DtTuningDto{period_cents:1200.0,generator_cents:702.0,reference_tone_hz:293.66,tone_diamond_x:0.0,tone_diamond_y:0.0},expression:melo_api::ExpressionSnapshotDto{arousal:0.5,blue_axis:0.0,motion_vibrato_intensity:0.3,tremolo_intensity:0.4},voices:std::array::from_fn(|i|(i==0).then_some(VoicePitch{voice:1,frequency_hz:450.0}))};
        let updates=port.continuous_at(Some(&state),1_000_000_000);
        assert!(updates.iter().any(|p|p.bytes[1]>>4==0&&p.bytes[3]==3));
        assert!(updates.iter().all(|p|p.bytes[1]>>4!=9));
        port.prepare_performance(1,std::iter::empty());assert_eq!(port.take_preceding_packets().len(),1);
        assert!(port.continuous_at(Some(&state),2_000_000_000).is_empty());
    }

    #[test]
    fn a_profiled_port_is_sent_each_note_on_its_own_channel_with_its_bend() {
        let (mut port, description) =
            JammerMidiPort::open("MPE Synth", "2.0", "android-midi:7:MIDI1_BYTES", "MIDI1_BYTES", PROFILES, "").unwrap();
        assert_eq!(description["mode"], "LegacyMidi1Mpe");
        assert_eq!(description["route"], "mpe");
        assert_eq!(description["profile"], "mpe-port");
        assert_eq!(description["setup"], serde_json::json!([]), "MPE is on as loaded and the range is not settable");

        // 440 Hz lowered by 31.2 cents: key 69 on member channel 2, then the bend 8086 = 63 * 128 + 22.
        let flat = 440.0 * 2.0_f64.powf(-31.2 / 1200.0);
        assert_eq!(port.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(flat))), [plain(&[0xD1, 64]), plain(&[0x91, 69, 102]), marked(&[0xE1, 22, 63])]);
        // 440 Hz exactly on member channel 3: bend at centre.
        assert_eq!(port.packets_for(&event(ExportEventKindDto::NoteStart, 2, Some(440.0))), [plain(&[0xD2, 64]), plain(&[0x92, 69, 102]), marked(&[0xE2, 0, 64])]);
        assert_eq!(port.packets_for(&event(ExportEventKindDto::NoteEnd, 1, None)), [plain(&[0x81, 69, 0])]);
        assert_eq!(port.release_all(), [plain(&[0x82, 69, 0])]);
        assert!(port.release_all().is_empty());
    }

    #[test]
    fn preparing_a_new_performance_releases_old_notes_and_refuses_old_continuous_state() {
        use crate::continuous_state::{ContinuousState, VoicePitch};
        let (mut port, _) = JammerMidiPort::open("MPE Synth", "2.0", "r", "MIDI1_BYTES", PROFILES, "").unwrap();
        port.packets_for(&event(ExportEventKindDto::NoteStart, 90, Some(440.0)));
        let mut state = ContinuousState {
            revision: 10, effective_sequence: 90,
            tuning: melo_api::DtTuningDto { period_cents: 1200.0, generator_cents: 700.0, reference_tone_hz: 293.66, tone_diamond_x: 0.0, tone_diamond_y: 0.0 },
            expression: melo_api::ExpressionSnapshotDto { arousal: 0.8, blue_axis: 0.0, motion_vibrato_intensity: 0.0, tremolo_intensity: 0.0 },
            voices: std::array::from_fn(|i| (i == 0).then_some(VoicePitch { voice: 90, frequency_hz: 450.0 })),
        };
        port.prepare_performance(10, std::iter::empty());
        assert_eq!(port.take_preceding_packets(), [plain(&[0x81, 69, 0])]);
        assert!(port.continuous_at(Some(&state), 1_000_000_000).is_empty());
        port.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(440.0)));
        assert!(port.continuous_at(Some(&state), 2_000_000_000).is_empty());
        state.revision = 11;
        state.effective_sequence = 1;
        state.voices[0] = Some(VoicePitch { voice: 1, frequency_hz: 450.0 });
        let packets = port.continuous_at(Some(&state), 3_000_000_000);
        assert!(packets.iter().any(|p| p.bytes[0] & 0xf0 == 0xe0));
        assert!(packets.iter().any(|p| p.bytes[0] & 0xf0 == 0xd0));
        assert_eq!(port.release_all().len(), 1);
        assert!(port.continuous_at(None, 4_000_000_000).is_empty());
    }

    #[test]
    fn a_bend_that_must_follow_its_note_on_keeps_that_mark_in_what_the_app_is_handed() {
        let (mut port, _) = JammerMidiPort::open("MPE Synth", "2.0", "r", "MIDI1_BYTES", PROFILES, "").unwrap();
        let packets = port.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(440.0)));
        // The order is the projector's, and the mark travels with its packet into the text the app reads.
        assert_eq!(
            packets_json(&packets),
            serde_json::json!([{"bytes": [0xD1, 64], "after_note_on": false}, {"bytes": [0x91, 69, 102], "after_note_on": false}, {"bytes": [0xE1, 0, 64], "after_note_on": true}])
        );
    }

    #[test]
    fn a_port_with_no_profile_is_sent_key_numbers_alone() {
        let (mut port, description) =
            JammerMidiPort::open("Unknown Synth", "", "android-midi:3:MIDI1_BYTES", "MIDI1_BYTES", PROFILES, "").unwrap();
        assert_eq!(description["mode"], "LegacyMidi1Basic");
        assert_eq!(description["route"], "key_number_only");
        assert_eq!(description["profile"], serde_json::Value::Null);
        let sharp = 440.0 * 2.0_f64.powf(20.0 / 1200.0);
        assert_eq!(port.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(sharp))), [plain(&[0x90, 69, 102])]);
        assert_eq!(port.packets_for(&event(ExportEventKindDto::Reset, 9, None)), [plain(&[0x80, 69, 0])]);
    }

    #[test]
    fn a_note_beyond_the_receivers_channels_is_left_out_and_its_release_sends_nothing() {
        let (mut port, _) = JammerMidiPort::open("MPE Synth", "2.0", "r", "MIDI1_BYTES", PROFILES, "").unwrap();
        for voice in 1..=15 {
            assert_eq!(port.packets_for(&event(ExportEventKindDto::NoteStart, voice, Some(440.0))).len(), 3);
        }
        assert!(port.packets_for(&event(ExportEventKindDto::NoteStart, 16, Some(440.0))).is_empty());
        assert_eq!(port.omitted_notes(), 1);
        assert!(port.packets_for(&event(ExportEventKindDto::NoteEnd, 16, None)).is_empty());
        assert_eq!(port.release_all().len(), 15);
    }

    #[test]
    fn a_port_the_projector_has_no_route_for_is_refused_with_the_reason() {
        let refused = JammerMidiPort::open("MPE Synth", "2.0", "r", "UMP", PROFILES, "").err().unwrap();
        assert!(refused.contains("no MIDI 1.0 route"), "{refused}");
        assert!(JammerMidiPort::open("MPE Synth", "2.0", "r", "SERIAL", PROFILES, "").is_err());
        assert!(JammerMidiPort::open("MPE Synth", "2.0", "r", "MIDI1_BYTES", "not json", "").is_err());
    }

    /// The test profiles and a hosted plug-in's profile of the same synthesizer.
    fn with_hosted() -> String {
        let mut profiles: Vec<serde_json::Value> = serde_json::from_str(PROFILES).unwrap();
        let mut hosted = profiles[0].clone();
        hosted["profile_id"] = "mpe-vst3".into();
        hosted["display_name"] = "MPE Synth as a VST3 plug-in".into();
        hosted["endpoint_match"]["route_prefix"] = "vst3".into();
        profiles.push(hosted);
        serde_json::Value::from(profiles).to_string()
    }

    const NOTHING: &str = r#"{"kind":"nothing"}"#;
    const KEY_NUMBERS: &str = r#"{"kind":"key_numbers_alone"}"#;
    const MPE: &str = r#"{"kind":"mpe_synthesizer"}"#;
    const MPE_PORT: &str = r#"{"kind":"profile","profile_id":"mpe-port"}"#;

    #[test]
    fn route_menu_is_for_the_selected_port_and_marks_its_strongest_route() {
        let listed: serde_json::Value = serde_json::from_str(&route_choices_json(
            "MPE Synth", "2.0", "android-midi:3:MIDI1_BYTES", "MIDI1_BYTES", &with_hosted(),
        ).unwrap()).unwrap();
        let entries = listed.as_array().unwrap();
        assert_eq!(entries[0]["mode"], "LegacyMidi1Mpe");
        assert_eq!(entries[0]["recommended"], true);
        assert_eq!(entries[0]["profile"], "mpe-port");
        assert_eq!(entries[0]["synth"], "MPE port");
        assert!(entries.iter().any(|entry| entry["receiver"].as_str().unwrap().contains("profile_route")
            && entry["mode"] == "LegacyMidi1Basic"));
        assert!(entries.iter().all(|entry| entry["mode"] != "LegacyMidi2"));
        assert!(entries.iter().all(|entry| !entry["label"].as_str().unwrap().contains("VST3")));
        let ump: serde_json::Value = serde_json::from_str(&route_choices_json(
            "Unknown", "", "android-midi:4:UMP", "UMP", &with_hosted(),
        ).unwrap()).unwrap();
        assert!(ump.as_array().unwrap().iter().all(|entry| entry["mode"] != "LegacyMidi1Mpe"));
        assert!(ump.as_array().unwrap().iter().any(|entry| entry["mode"] == "LegacyMidi2"));
    }

    fn open(name: &str, receiver: &str) -> Result<(JammerMidiPort, serde_json::Value), String> {
        JammerMidiPort::open(name, "2.0", "android-midi:3:MIDI1_BYTES", "MIDI1_BYTES", &with_hosted(), receiver)
    }

    #[test]
    fn with_nothing_stated_the_port_s_name_decides_and_the_entry_in_effect_is_named() {
        let (_, unnamed) = open("Pixel 8", "").unwrap();
        assert_eq!(unnamed["route"], "key_number_only");
        assert_eq!(unnamed["receiver_in_effect"], KEY_NUMBERS);
        assert_eq!(unnamed["receiver_decided_by"], "port_name");
        assert_eq!(unnamed["receiver_stated"], NOTHING, "the entry the menu marks is the one that states nothing");
        assert_eq!(unnamed["stored_receiver_not_used"], serde_json::Value::Null);
        assert_eq!(unnamed["reason"], "MIDI 1 is confirmed; no richer tuning facility is confirmed");

        let (_, named) = open("MPE Synth", r#"{"kind":"nothing"}"#).unwrap();
        assert_eq!(named["route"], "mpe");
        assert_eq!(named["profile"], "mpe-port");
        assert_eq!(named["receiver_in_effect"], MPE_PORT);
        assert_eq!(named["receiver_decided_by"], "port_name");
    }

    #[test]
    fn the_entry_that_states_nothing_lets_the_port_s_name_decide_again_after_a_statement() {
        let (_, stated) = open("MPE Synth", KEY_NUMBERS).unwrap();
        assert_eq!(stated["route"], "key_number_only");
        assert_eq!(stated["receiver_stated"], KEY_NUMBERS);
        let (_, again) = open("MPE Synth", NOTHING).unwrap();
        let (_, never_stated) = open("MPE Synth", "").unwrap();
        assert_eq!(again, never_stated, "choosing the entry is stating nothing");
        assert_eq!(again["route"], "mpe");
        assert_eq!(again["profile"], "mpe-port");
        assert_eq!(again["receiver_stated"], NOTHING);
        assert_eq!(again["receiver_in_effect"], MPE_PORT, "the receiver in effect is still named");
        assert_eq!(again["receiver_decided_by"], "port_name");
    }

    #[test]
    fn a_port_stated_as_an_mpe_synthesizer_is_set_up_and_sent_each_bend_before_its_note_on() {
        let (mut port, description) = open("Pixel 8", MPE).unwrap();
        assert_eq!(description["route"], "mpe");
        assert_eq!(description["profile"], serde_json::Value::Null);
        assert_eq!(description["receiver_in_effect"], MPE);
        assert_eq!(description["receiver_decided_by"], "user");
        assert_eq!(description["receiver_stated"], MPE);
        assert_eq!(description["reason"], "the user states that the receiver is a conforming MPE synthesizer; MIDI 1 and MPE are confirmed");
        // The MPE Configuration Message, then Registered Parameter Number 0 on each of the 15 member channels.
        let setup = description["setup"].as_array().unwrap();
        assert_eq!(setup.len(), 6 + 15 * 6);
        assert_eq!(setup[2]["bytes"], serde_json::json!([0xB0, 6, 15]));
        assert_eq!(setup[8]["bytes"], serde_json::json!([0xB1, 6, 48]), "48 twelve-equal steps on member channel 2");
        // 440 Hz lowered by 31.2 cents: round(8192 * 31.2 / 4800) = 53 below the centre, 8139 = 63 * 128 + 75,
        // sent on member channel 2 before the Note On.
        let flat = 440.0 * 2.0_f64.powf(-31.2 / 1200.0);
        assert_eq!(port.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(flat))), [plain(&[0xD1, 64]), plain(&[0xE1, 75, 63]), plain(&[0x91, 69, 102])]);
    }

    #[test]
    fn a_statement_outranks_the_profile_the_port_s_name_matches() {
        let (mut port, description) = open("MPE Synth", KEY_NUMBERS).unwrap();
        assert_eq!(description["route"], "key_number_only");
        assert_eq!(description["profile"], serde_json::Value::Null);
        assert_eq!(description["receiver_in_effect"], KEY_NUMBERS);
        assert_eq!(description["receiver_decided_by"], "user");
        assert_eq!(port.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(440.0))), [plain(&[0x90, 69, 102])]);

        let (_, named) = open("MPE Synth", "").unwrap();
        let (_, stated) = open("Pixel 8", MPE_PORT).unwrap();
        for field in ["mode", "route", "profile", "setup"] {
            assert_eq!(stated[field], named[field], "{field}: a stated profile gives what the port's name gives");
        }
        assert_eq!(stated["receiver_in_effect"], MPE_PORT);
        assert_eq!(stated["receiver_decided_by"], "user");
    }

    #[test]
    fn a_stored_profile_that_is_no_longer_shipped_opens_the_port_with_nothing_stated_and_says_why() {
        let (_, description) = open("MPE Synth", r#"{"kind":"profile","profile_id":"gone-port"}"#).unwrap();
        assert_eq!(description["stored_receiver_not_used"], "there is no receiver profile gone-port");
        assert_eq!(description["receiver_decided_by"], "port_name");
        assert_eq!(description["receiver_stated"], NOTHING, "the port opened with nothing stated");
        assert_eq!(description["receiver_in_effect"], MPE_PORT, "the port's name decided");
        assert_eq!(description["route"], "mpe");
    }

    #[test]
    fn a_stored_statement_the_selection_refuses_opens_the_port_with_nothing_stated_and_says_why() {
        let (mut port, description) = open("Pixel 8", r#"{"kind":"profile","profile_id":"mpe-vst3"}"#).unwrap();
        assert_eq!(
            description["stored_receiver_not_used"],
            "receiver profile mpe-vst3 describes a hosted vst3 plug-in, not a receiver behind a MIDI port"
        );
        assert_eq!(description["receiver_decided_by"], "port_name");
        assert_eq!(description["receiver_in_effect"], KEY_NUMBERS);
        assert_eq!(port.packets_for(&event(ExportEventKindDto::NoteStart, 1, Some(440.0))), [plain(&[0x90, 69, 102])]);
        // An unreadable stored text is the same case.
        let (_, unreadable) = open("Pixel 8", "not json").unwrap();
        let why = unreadable["stored_receiver_not_used"].as_str().unwrap();
        assert!(why.starts_with("the stored receiver cannot be read ("), "{why}");
        assert_eq!(unreadable["receiver_decided_by"], "port_name");
        // A statement that is used leaves nothing to say.
        let (_, used) = open("Pixel 8", MPE).unwrap();
        assert_eq!(used["stored_receiver_not_used"], serde_json::Value::Null);
        // A port that truly cannot be opened is still refused, whatever is stated.
        let refused = JammerMidiPort::open("Pixel 8", "2.0", "r", "UMP", &with_hosted(), MPE).err().unwrap();
        assert!(refused.contains("no MIDI 1.0 route"), "{refused}");
    }
}
