// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! MeloPresto Jammer's output to a hosted AAP synthesizer.
//!
//! AAP is Audio Plugins For Android: each synthesizer is its own installed
//! app, which a host app calls across processes and hands UMP (Universal
//! MIDI Packet) words.
//!
//! This file decides nothing. The session crate selects the mode for the
//! plug-in from the receiver profile of its exact build
//! (`select_hosted_plugin_route`), names the plug-in (`aap_plugin_endpoint`)
//! and writes every word: through the shared projector (`UmpOutput`), where
//! the Kernel states each note's key number and offset from the frequency
//! the engine sounded, or, when a measured profile confirms MeloPresto
//! Support, through the Kernel's own port (`melo_api::NativeMidi2Port`),
//! which sends each note's lattice position, the tuning and the expression.
//! What is here is the carrying: the engine's note events in, UMP packets
//! for the app's audio thread out, each packet in its order and with its
//! `after_note_on` mark.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::continuous_state::ContinuousState;
use melo_api::{
    DtSnapshotDto, DtTuningDto, ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto,
    NativeMidi2Port,
};
use melo_realtime_session::continuous_midi1::{to_ump, ContinuousMidi1Output};
use melo_realtime_session::{
    aap_plugin_endpoint, auv3_plugin_endpoint, melo_support_state_words, receiver_profiles_from_json,
    select_hosted_plugin_route, ump_smallest_step_words, HostedNoteTransport, HostedPluginReport,
    HostedPluginRoute, UmpOutputPacket,
};

/// The UMP group every packet is written in. An AAP plug-in has one `midi2` port, which is group 0.
const UMP_GROUP: u8 = 0;

/// In the buffer the app's audio thread reads, each packet is one heading
/// value and then its words. The heading's low eight bits count the words;
/// this bit says the packet is marked `after_note_on`.
pub(crate) const PACKET_AFTER_NOTE_ON: i32 = 1 << 8;

/// The device byte of MeloPresto Support's SysEx8 header, the one MeloPresto
/// Synth's AAP plug-in reads (`melopresto_synth_aap::native::NATIVE_DEVICE`).
const NATIVE_DEVICE: u8 = 0;
/// The per-note pitch bend range MeloPresto Support's port states, in
/// hundreds of cents (`melopresto_synth_aap::native::NATIVE_PITCH_BEND_RANGE`).
const NATIVE_PITCH_BEND_RANGE: u8 = 48;
/// At most one mailbox snapshot per 10 ms, with a 512-byte bounded burst.
const CONTINUOUS_MIN_INTERVAL: Duration = Duration::from_millis(10);
const CONTINUOUS_BYTES_PER_SECOND: u64 = 128 * 1024;
const CONTINUOUS_BURST_BYTES: u64 = 2048;
/// A full native tuning and expression transaction is bounded well below this.
const CONTINUOUS_MAX_BATCH_BYTES: u64 = CONTINUOUS_BURST_BYTES;

/// An open hosted synthesizer: the prepared output and the packets not yet taken.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) struct JammerHostedSynth {
    output: HostedOutput,
    pending: VecDeque<UmpOutputPacket>,
    /// Latest coherent audio-thread state; this is a mailbox target, not an event queue.
    continuous_latest: Option<ContinuousState>,
    continuous_applied_revision: u64,
    continuous_revision_floor: u64,
    continuous_wire_pending: bool,
    last_ordered_sequence: u64,
    continuous_tokens: u64,
    continuous_refill_at: Instant,
    continuous_refill_remainder: u128,
    continuous_clock_origin: Instant,
    #[cfg(test)]
    test_elapsed: Option<std::time::Duration>,
    continuous_last_emit: Option<Instant>,
    /// Ordered state events collapse until a note start or the output queue drains.
    ordered_tuning: Option<DtTuningDto>,
    ordered_expression: Option<ExpressionSnapshotDto>,
    omitted_notes: u64,
    /// How many notes the receiver sounds at once, when its profile states it.
    voice_count: Option<u32>,
}

/// How the notes are written.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
enum HostedOutput {
    /// Through the shared projector: key numbers, and each note's pitch where the mode sends one.
    Projected(ContinuousMidi1Output),
    /// MeloPresto Support.
    MeloPresto(Box<MeloSupportOutput>),
}

/// MeloPresto Support's sending end. The stated state goes first, as one
/// SysEx8 message on its own stream (`melo_support_state_words`); the
/// receiver is prepared from it. The numeric tuning comes from the audio thread, which states the
/// tuning it sounds when the synthesizer opens and after each key change or
/// change of prepared state. The port numbers its own events and state
/// revisions.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
struct MeloSupportOutput {
    port: NativeMidi2Port,
    /// The definition the receiver is prepared from; its tuning is replaced by the sounding one.
    definition: DtSnapshotDto,
    /// The state the receiver was sent, once the audio thread stated its tuning.
    stated: Option<DtSnapshotDto>,
    sequence: u64,
    expression: Option<ExpressionSnapshotDto>,
    /// The voices whose note start was sent and whose note end was not.
    held: Vec<u64>,
}

fn native_port() -> Result<NativeMidi2Port, String> {
    NativeMidi2Port::new(
        None,
        true,
        NATIVE_DEVICE,
        UMP_GROUP,
        NATIVE_PITCH_BEND_RANGE,
    )
    .map_err(|error| error.to_string())
}

/// UMP packets from the port's packets, each its words as big-endian bytes.
fn packets_of(bytes: Vec<Vec<u8>>) -> Vec<UmpOutputPacket> {
    bytes
        .into_iter()
        .map(|packet| UmpOutputPacket {
            words: packet
                .chunks(4)
                .map(|w| u32::from_be_bytes([w[0], w[1], w[2], w[3]]))
                .collect(),
            after_note_on: false,
        })
        .collect()
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
impl MeloSupportOutput {
    fn new(definition: DtSnapshotDto) -> Result<Self, String> {
        let definition =
            melo_api::validate_realtime_snapshot(definition).map_err(|error| error.to_string())?;
        Ok(Self {
            port: native_port()?,
            definition,
            stated: None,
            sequence: 0,
            expression: None,
            held: Vec::new(),
        })
    }

    fn next(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    /// The tuning the engine states: the whole stated state the
    /// first time, then a tuning update the held notes follow.
    fn tuning(&mut self, tuning: DtTuningDto) -> Result<Vec<UmpOutputPacket>, String> {
        let Some(current) = self.stated.clone() else {
            let mut state = self.definition.clone();
            state.tuning = tuning;
            let state =
                melo_api::validate_realtime_snapshot(state).map_err(|error| error.to_string())?;
            self.port
                .prepare(state.clone())
                .map_err(|error| error.to_string())?;
            self.sequence = state.effective_sequence;
            let words = melo_support_state_words(&state, UMP_GROUP)?;
            self.stated = Some(state);
            self.expression = None;
            return Ok(words
                .chunks(4)
                .map(|w| UmpOutputPacket {
                    words: w.to_vec(),
                    after_note_on: false,
                })
                .collect());
        };
        let sequence = self.next();
        let next = melo_api::captured_realtime_snapshot(
            current.clone(),
            tuning,
            current.revision + 1,
            sequence,
        )
        .map_err(|error| error.to_string())?;
        let packets = self
            .port
            .update(next.clone())
            .map_err(|error| error.to_string())?;
        self.stated = Some(next);
        Ok(packets_of(packets))
    }

    /// The motion values, when they differ from those last sent.
    fn expression(&mut self, expression: ExpressionSnapshotDto) -> Vec<UmpOutputPacket> {
        let Some(stated) = self.stated.as_ref() else {
            return Vec::new();
        };
        if self.expression == Some(expression) {
            return Vec::new();
        }
        let revision = stated.revision;
        let event = ExportEventDto {
            sequence: self.next(),
            kind: ExportEventKindDto::Expression,
            voice_token: None,
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: Some(expression),
            snapshot_revision: revision,
        };
        match self.port.encode(event) {
            Ok(packets) => {
                self.expression = Some(expression);
                packets_of(packets)
            }
            Err(_) => Vec::new(),
        }
    }

    /// A note start (after the motion values it began with) or a note end,
    /// numbered by this port. None when the note cannot be sent.
    fn note(&mut self, event: &ExportEventDto) -> Option<Vec<UmpOutputPacket>> {
        let revision = self.stated.as_ref()?.revision;
        let voice = event.voice_token?;
        let mut packets = Vec::new();
        if event.kind == ExportEventKindDto::NoteStart {
            if let Some(expression) = event.expression {
                packets.extend(self.expression(expression));
            }
        } else if !self.held.contains(&voice) {
            return Some(packets);
        }
        let numbered = ExportEventDto {
            sequence: self.next(),
            snapshot_revision: revision,
            ..*event
        };
        let sent = packets_of(self.port.encode(numbered).ok()?);
        match event.kind {
            ExportEventKindDto::NoteStart => self.held.push(voice),
            _ => self.held.retain(|held| *held != voice),
        }
        packets.extend(sent);
        Some(packets)
    }

    fn release_all(&mut self) -> Vec<UmpOutputPacket> {
        let mut packets = Vec::new();
        for voice in std::mem::take(&mut self.held) {
            let end = ExportEventDto {
                sequence: 0,
                kind: ExportEventKindDto::NoteEnd,
                voice_token: Some(voice),
                lattice: None,
                sounding_pitch: None,
                strength: None,
                expression: None,
                snapshot_revision: 0,
            };
            self.held.push(voice);
            packets.extend(self.note(&end).unwrap_or_default());
        }
        packets
    }

    /// Another stated state was prepared: every note ends, and the receiver
    /// is sent the new state when the audio thread states its tuning.
    fn restate(&mut self, definition: DtSnapshotDto) -> Result<Vec<UmpOutputPacket>, String> {
        let packets = self.release_all();
        self.definition =
            melo_api::validate_realtime_snapshot(definition).map_err(|error| error.to_string())?;
        self.port = native_port()?;
        self.stated = None;
        Ok(packets)
    }
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn packets_json(packets: &[UmpOutputPacket]) -> serde_json::Value {
    packets
        .iter()
        .map(|packet| serde_json::json!({"words": packet.words, "after_note_on": packet.after_note_on}))
        .collect()
}

/// Moves whole packets from `pending` into `buffer`, in order, until the
/// next one would not fit. Returns how many values of `buffer` it wrote.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn write_packets(pending: &mut VecDeque<UmpOutputPacket>, buffer: &mut [i32]) -> usize {
    let mut written = 0;
    while let Some(packet) = pending.front() {
        let length = packet.words.len();
        if length > 0xFF || written + 1 + length > buffer.len() {
            break;
        }
        buffer[written] = length as i32
            | if packet.after_note_on {
                PACKET_AFTER_NOTE_ON
            } else {
                0
            };
        for (slot, word) in buffer[written + 1..written + 1 + length]
            .iter_mut()
            .zip(&packet.words)
        {
            *slot = *word as i32;
        }
        written += 1 + length;
        pending.pop_front();
    }
    written
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
impl JammerHostedSynth {
    /// Selects for one installed AAP plug-in and prepares its output. The
    /// app passes what Android and the AAP host library state about the
    /// plug-in: its package, its plug-in identifier, the package's version
    /// name and version code, and whether it states an input port that
    /// takes UMP. Returns the output and a description for the app: the
    /// mode, the route as one word (`midi_port::route_word`), the matching
    /// profile, the reason, the packets that prepare the
    /// receiver, and the words that place a packet marked `after_note_on`
    /// after its Note On. A plug-in that cannot be handed UMP is refused
    /// with the reason. MeloPresto Support is refused here: it needs the
    /// stated state ([`Self::open_aap_stated`]). The app opens with the
    /// stated state; this form serves the tests.
    #[cfg(test)]
    pub(crate) fn open_aap(
        package: &str,
        plugin_id: &str,
        version_name: &str,
        version_code: u64,
        has_midi2_port: bool,
        profiles_json: &str,
    ) -> Result<(Self, serde_json::Value), String> {
        Self::open_aap_stated(
            package,
            plugin_id,
            version_name,
            version_code,
            has_midi2_port,
            profiles_json,
            || Err("MeloPresto Support needs the stated state, and none was given".to_string()),
        )
    }

    /// As [`Self::open_aap`]; when the selection is MeloPresto Support,
    /// `stated` gives the stated state the engine was prepared from (or free
    /// play's), and the description's route is
    /// `melopresto_support`, with no setup: the stated state is sent through
    /// the packets taken, once the audio thread states the tuning it sounds.
    pub(crate) fn open_aap_stated(
        package: &str,
        plugin_id: &str,
        version_name: &str,
        version_code: u64,
        has_midi2_port: bool,
        profiles_json: &str,
        stated: impl FnOnce() -> Result<DtSnapshotDto, String>,
    ) -> Result<(Self, serde_json::Value), String> {
        if !has_midi2_port {
            return Err("this plug-in states no input port that takes UMP (Universal MIDI Packets), so it cannot be sent notes".to_string());
        }
        let profiles = receiver_profiles_from_json(profiles_json)?;
        // The voice count of the profile the selection names, when that profile states one.
        let voices_of = |selected: &Option<String>| {
            profiles
                .iter()
                .find(|profile| Some(&profile.profile_id) == selected.as_ref())
                .and_then(|profile| profile.voice_count)
        };
        let endpoint = aap_plugin_endpoint(package, plugin_id, version_name, version_code);
        let selected = match select_hosted_plugin_route(
            &endpoint.stable_id,
            &endpoint.firmware,
            HostedPluginReport::aap(has_midi2_port),
            &profiles,
            "melopresto-jammer-hosted-synth",
        )? {
            HostedPluginRoute::Projected(selected) => selected,
            HostedPluginRoute::MeloPrestoSupport(native) => {
                let output = MeloSupportOutput::new(stated()?)?;
                let description = serde_json::json!({
                    "mode": format!("{:?}", native.selection.mode.name),
                    "route": "melopresto_support",
                    "profile": native.selection.mode.selected_profile,
                    "reason": native.selection.mode.reason,
                    "setup": [],
                    "after_note_on_step": ump_smallest_step_words(),
                });
                let voice_count = voices_of(&native.selection.mode.selected_profile);
                let synth = Self::new(HostedOutput::MeloPresto(Box::new(output)), voice_count);
                return Ok((synth, description));
            }
        };
        let mode = format!("{:?}", selected.selection.mode.name);
        let voice_count = voices_of(&selected.selection.mode.selected_profile);
        if selected.note_transport != HostedNoteTransport::UniversalMidiPackets {
            return Err(format!(
                "no UMP route for this plug-in (mode {mode}): {}",
                selected.selection.mode.reason
            ));
        }
        let profile_maps = selected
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
        let route = crate::midi_port::route_word(&selected.policy.route);
        let mut output = ContinuousMidi1Output::new(selected.policy, profile_maps)?;
        let setup = output.setup_ump(UMP_GROUP)?;
        let description = serde_json::json!({
            "mode": mode,
            "route": route,
            "profile": selected.selection.mode.selected_profile,
            "reason": selected.selection.mode.reason,
            "setup": packets_json(&setup),
            // An AAP plug-in is handed one buffer of words for each audio
            // block and places them by JR Timestamp words (measured on Dexed
            // and Surge XT, 2026-11-23). The app puts these words before a
            // packet marked `after_note_on`.
            "after_note_on_step": ump_smallest_step_words(),
        });
        Ok((
            Self::new(HostedOutput::Projected(output), voice_count),
            description,
        ))
    }

    /// Selects for an AUv3 component using its stable AudioComponent tuple,
    /// numeric component version and the MIDI input blocks the host found.
    /// The host receives only ordered UMP packets; an AUv3 instrument that
    /// exposes MIDI 1.0 bytes receives their MIDI 1.0 UMP representation.
    pub(crate) fn open_auv3_stated(
        component_id: &str,
        component_version: u32,
        takes_midi_bytes: bool,
        takes_universal_midi_packets: bool,
        profiles_json: &str,
        stated: impl FnOnce() -> Result<DtSnapshotDto, String>,
    ) -> Result<(Self, serde_json::Value), String> {
        if !takes_midi_bytes && !takes_universal_midi_packets {
            return Err("this AUv3 instrument exposes no MIDI input".to_string());
        }
        let profiles = receiver_profiles_from_json(profiles_json)?;
        let voices_of = |selected: &Option<String>| {
            profiles
                .iter()
                .find(|profile| Some(&profile.profile_id) == selected.as_ref())
                .and_then(|profile| profile.voice_count)
        };
        let endpoint = auv3_plugin_endpoint(component_id, component_version);
        let selected = match select_hosted_plugin_route(
            &endpoint.stable_id,
            &endpoint.firmware,
            HostedPluginReport::auv3(takes_midi_bytes, takes_universal_midi_packets),
            &profiles,
            "melopresto-jammer-hosted-auv3",
        )? {
            HostedPluginRoute::Projected(selected) => selected,
            HostedPluginRoute::MeloPrestoSupport(native) => {
                let output = MeloSupportOutput::new(stated()?)?;
                let description = serde_json::json!({
                    "mode": format!("{:?}", native.selection.mode.name),
                    "route": "melopresto_support",
                    "profile": native.selection.mode.selected_profile,
                    "reason": native.selection.mode.reason,
                    "setup": [],
                    "after_note_on_step": ump_smallest_step_words(),
                });
                let voice_count = voices_of(&native.selection.mode.selected_profile);
                return Ok((Self::new(HostedOutput::MeloPresto(Box::new(output)), voice_count), description));
            }
        };
        let mode = format!("{:?}", selected.selection.mode.name);
        let voice_count = voices_of(&selected.selection.mode.selected_profile);
        if selected.note_transport != HostedNoteTransport::UniversalMidiPackets {
            return Err(format!(
                "no UMP route for this AUv3 instrument (mode {mode}): {}",
                selected.selection.mode.reason
            ));
        }
        let profile_maps = selected
            .selection
            .mode
            .selected_profile
            .as_ref()
            .and_then(|profile_id| profiles.iter().find(|profile| &profile.profile_id == profile_id))
            .map_or(&[][..], |profile| profile.control_maps.as_slice());
        let route = crate::midi_port::route_word(&selected.policy.route);
        let mut output = ContinuousMidi1Output::new(selected.policy, profile_maps)?;
        let setup = output.setup_ump(UMP_GROUP)?;
        let description = serde_json::json!({
            "mode": mode,
            "route": route,
            "profile": selected.selection.mode.selected_profile,
            "reason": selected.selection.mode.reason,
            "setup": packets_json(&setup),
            "after_note_on_step": ump_smallest_step_words(),
        });
        Ok((Self::new(HostedOutput::Projected(output), voice_count), description))
    }

    fn new(output: HostedOutput, voice_count: Option<u32>) -> Self {
        let now = Instant::now();
        Self {
            output,
            pending: VecDeque::new(),
            continuous_latest: None,
            continuous_applied_revision: 0,
            continuous_revision_floor: 0,
            continuous_wire_pending: false,
            last_ordered_sequence: 0,
            continuous_tokens: CONTINUOUS_BURST_BYTES,
            continuous_refill_at: now,
            continuous_refill_remainder: 0,
            continuous_clock_origin: now,
            #[cfg(test)]
            test_elapsed: None,
            continuous_last_emit: None,
            ordered_tuning: None,
            ordered_expression: None,
            omitted_notes: 0,
            voice_count,
        }
    }

    /// The packets for one of the engine's note events, in the order they
    /// are to be handed over. A note the receiver has no free channel for is
    /// left out and counted; its release then sends nothing, as does the
    /// release of a note that began before this synthesizer was chosen.
    pub(crate) fn packets_for(&mut self, event: &ExportEventDto) -> Vec<UmpOutputPacket> {
        if let HostedOutput::Projected(output) = &mut self.output {
            return match output.event_ump(event, UMP_GROUP) {
                Ok(packets) => packets,
                Err(_) => {
                    if event.kind == ExportEventKindDto::NoteStart {
                        self.omitted_notes += 1;
                    }
                    Vec::new()
                }
            };
        }
        let HostedOutput::MeloPresto(native) = &mut self.output else {
            return Vec::new();
        };
        match event.kind {
            ExportEventKindDto::NoteStart | ExportEventKindDto::NoteEnd => match native.note(event)
            {
                Some(packets) => packets,
                None => {
                    if event.kind == ExportEventKindDto::NoteStart {
                        self.omitted_notes += 1;
                    }
                    Vec::new()
                }
            },
            ExportEventKindDto::Reset | ExportEventKindDto::Panic => native.release_all(),
            ExportEventKindDto::Expression | ExportEventKindDto::Snapshot => Vec::new(),
        }
    }

    /// The Note Offs for every held note.
    pub(crate) fn release_all(&mut self) -> Vec<UmpOutputPacket> {
        let packets = match &mut self.output {
            HostedOutput::Projected(output) => {
                to_ump(&output.reset(), UMP_GROUP).unwrap_or_default()
            }
            HostedOutput::MeloPresto(native) => native.release_all(),
        };
        self.cancel_continuous();
        packets
    }

    /// Queues the packets for one note event behind those not yet taken.
    pub(crate) fn queue(&mut self, event: &ExportEventDto) {
        self.last_ordered_sequence = self.last_ordered_sequence.max(event.sequence);
        if self.continuous_latest.is_some_and(|state| state.effective_sequence < self.last_ordered_sequence) {
            self.continuous_latest = None;
        }
        if event.kind == ExportEventKindDto::NoteStart {
            self.ordered_expression = event.expression.or(self.ordered_expression);
            self.flush_ordered_state(true);
        }
        let packets = self.packets_for(event);
        self.pending.extend(packets);
        if matches!(
            event.kind,
            ExportEventKindDto::Reset | ExportEventKindDto::Panic
        ) {
            self.cancel_continuous();
        }
    }

    /// Queues one recorded event: a note event, the tuning the engine
    /// states, or the motion values (arousal, Blue Axis, motion vibrato,
    /// tremolo) it states. MeloPresto Support sends the stated
    /// state the first time and a tuning update after, and the motion values
    /// when they changed since they were last sent; a held note follows
    /// both. The shared projector's modes send each note's pitch and need
    /// neither.
    pub(crate) fn queue_recorded(&mut self, event: &ExportEventDto, tuning: Option<DtTuningDto>) {
        self.last_ordered_sequence = self.last_ordered_sequence.max(event.sequence);
        if self.continuous_latest.is_some_and(|state| state.effective_sequence < self.last_ordered_sequence) {
            self.continuous_latest = None;
        }
        if matches!(&self.output, HostedOutput::MeloPresto(_)) {
            match (event.kind, tuning, event.expression) {
                // Keep the latest tuning until a note needs it or the ordered queue drains.
                (ExportEventKindDto::Snapshot, Some(tuning), _) => {
                    self.ordered_tuning = Some(tuning)
                }
                (ExportEventKindDto::Expression, _, Some(expression)) => {
                    self.ordered_expression = Some(expression)
                }
                _ => {
                    if event.kind == ExportEventKindDto::NoteStart {
                        if let Some(expression) = event.expression {
                            self.ordered_expression = Some(expression);
                        }
                        self.flush_ordered_state(true);
                    }
                    let packets = if let HostedOutput::MeloPresto(native) = &mut self.output {
                        match event.kind {
                            ExportEventKindDto::NoteStart | ExportEventKindDto::NoteEnd => {
                                match native.note(event) {
                                    Some(packets) => packets,
                                    None => {
                                        if event.kind == ExportEventKindDto::NoteStart {
                                            self.omitted_notes += 1;
                                        }
                                        Vec::new()
                                    }
                                }
                            }
                            ExportEventKindDto::Reset | ExportEventKindDto::Panic => {
                                native.release_all()
                            }
                            ExportEventKindDto::Expression | ExportEventKindDto::Snapshot => {
                                Vec::new()
                            }
                        }
                    } else {
                        Vec::new()
                    };
                    self.pending.extend(packets);
                    if matches!(
                        event.kind,
                        ExportEventKindDto::Reset | ExportEventKindDto::Panic
                    ) {
                        self.cancel_continuous();
                    }
                }
            }
            return;
        }
        self.queue(event);
    }

    /// Offers one complete latest audio-thread state. Older publications and
    /// snapshots behind the ordered event barrier are ignored and can be retried.
    pub(crate) fn offer_continuous(&mut self, state: &ContinuousState) {
        if state.revision <= self.continuous_revision_floor
            || state.revision <= self.continuous_latest.map_or(0, |latest| latest.revision)
            || state.effective_sequence < self.last_ordered_sequence
        {
            return;
        }
        self.continuous_latest = Some(*state);
        // On the first state, expression belongs to the same initialization
        // transaction, before any note. No second paced batch is needed.
        if matches!(&self.output, HostedOutput::MeloPresto(native) if native.stated.is_none())
            && self.ordered_tuning == Some(state.tuning)
        {
            self.ordered_expression = Some(state.expression);
        }
        let mut pitches = [(0u64, 0.0f64); 64];
        let mut count = 0;
        for voice in state.voices.iter().flatten() {
            pitches[count] = (voice.voice, voice.frequency_hz);
            count += 1;
        }
        if let HostedOutput::Projected(output) = &mut self.output {
            if output
                .offer(
                    state.revision,
                    state.effective_sequence,
                    state.expression,
                    &pitches[..count],
                )
                .is_ok()
            {
                self.continuous_applied_revision = state.revision;
            }
        }
    }

    /// True while a mailbox snapshot or deferred ordered state still needs a
    /// later output block. The host uses this to keep its bounded wake path live.
    pub(crate) fn has_pending_continuous(&self) -> bool {
        self.ordered_tuning.is_some()
            || self.ordered_expression.is_some()
            || self.continuous_wire_pending
            || self
                .continuous_latest
                .is_some_and(|state| state.revision > self.continuous_applied_revision)
            || matches!(&self.output, HostedOutput::Projected(output) if output.has_pending())
    }

    /// MeloPresto Support has not stated its state yet: nothing but the
    /// state can be sent, and the motion values wait for it.
    pub(crate) fn awaits_state(&self) -> bool {
        matches!(&self.output, HostedOutput::MeloPresto(native) if native.stated.is_none())
    }

    /// How many notes the receiver sounds at once, when its profile states it.
    pub(crate) fn voice_count(&self) -> Option<u32> {
        self.voice_count
    }

    /// Another stated state was prepared: with
    /// MeloPresto Support every held note ends and the receiver is sent the
    /// new state with the tuning the audio thread states next.
    pub(crate) fn discard_continuous_through(&mut self, revision: u64) {
        self.continuous_revision_floor = self.continuous_revision_floor.max(revision);
        self.continuous_latest = None;
        self.last_ordered_sequence = 0;
    }

    pub(crate) fn restate(&mut self, stated: DtSnapshotDto) -> Result<(), String> {
        // Finish the preceding definition's ordered state before changing it.
        self.flush_ordered_state(true);
        if let HostedOutput::MeloPresto(native) = &mut self.output {
            let packets = native.restate(stated)?;
            self.pending.extend(packets);
            self.ordered_tuning = None;
            self.ordered_expression = None;
            self.continuous_latest = None;
            self.continuous_applied_revision = 0;
        } else if let HostedOutput::Projected(output) = &mut self.output {
            self.pending.extend(to_ump(&output.begin_performance(), UMP_GROUP)?);
            self.cancel_continuous();
        }
        Ok(())
    }

    /// Queues the Note Offs for every held note.
    pub(crate) fn queue_release_all(&mut self) {
        let packets = self.release_all();
        self.pending.extend(packets);
    }

    /// A scripted comparison must advance both receivers on the same clock.
    #[cfg(test)]
    pub(crate) fn set_test_elapsed_ns(&mut self, elapsed: u64) {
        self.test_elapsed = Some(std::time::Duration::from_nanos(elapsed));
    }

    /// Writes the queued packets into `buffer`; see [`write_packets`].
    pub(crate) fn take_into(&mut self, buffer: &mut [i32]) -> usize {
        if self.pending.is_empty() {
            self.flush_ordered_state(false);
            if self.pending.is_empty()
                && self.ordered_tuning.is_none()
                && self.ordered_expression.is_none()
            {
                self.flush_continuous();
                if self.pending.is_empty() {
                    if let HostedOutput::Projected(output) = &mut self.output {
                        let now_ns = self
                            .continuous_clock_origin
                            .elapsed()
                            .as_nanos()
                            .min(u128::from(u64::MAX)) as u64;
                        #[cfg(test)]
                        let now_ns = self.test_elapsed.map_or(now_ns, |d| d.as_nanos() as u64);
                        if let Ok(packets) = output.drain_ump(now_ns, UMP_GROUP) {
                            self.continuous_wire_pending = !packets.is_empty();
                            self.pending.extend(packets);
                        }
                    }
                }
            }
        }
        let written = write_packets(&mut self.pending, buffer);
        if self.pending.is_empty() {
            self.continuous_wire_pending = false;
        }
        written
    }

    fn flush_ordered_state(&mut self, force_for_note: bool) {
        if let HostedOutput::MeloPresto(native) = &self.output {
            if self.ordered_tuning.is_some_and(|tuning| {
                native.stated.as_ref().is_some_and(|stated| stated.tuning == tuning)
            }) {
                self.ordered_tuning = None;
            }
            if self.ordered_expression.is_some_and(|expression| native.expression == Some(expression)) {
                self.ordered_expression = None;
            }
        }
        if self.ordered_tuning.is_none() && self.ordered_expression.is_none() {
            return;
        }
        let initial_state =
            matches!(&self.output, HostedOutput::MeloPresto(native) if native.stated.is_none());
        let now = Instant::now();
        #[cfg(test)]
        let now = self.test_elapsed.map_or(now, |d| self.continuous_clock_origin + d);
        if !initial_state && !force_for_note && !self.continuous_ready(now) {
            return;
        }
        let tuning = self.ordered_tuning.take();
        let expression = self.ordered_expression.take();
        let mut emitted = Vec::new();
        if let HostedOutput::MeloPresto(native) = &mut self.output {
            if let Some(tuning) = tuning {
                emitted.extend(native.tuning(tuning).unwrap_or_default());
            }
            if let Some(expression) = expression {
                emitted.extend(native.expression(expression));
            }
        }
        self.queue_continuous_packets(emitted, now);
    }

    fn flush_continuous(&mut self) {
        if matches!(&self.output, HostedOutput::Projected(_)) {
            return;
        }
        let Some(state) = self.continuous_latest else {
            return;
        };
        if state.revision <= self.continuous_applied_revision
            || state.effective_sequence < self.last_ordered_sequence
        {
            return;
        }
        if matches!(&self.output, HostedOutput::MeloPresto(native)
            if native.stated.as_ref().is_some_and(|s| s.tuning == state.tuning)
                && native.expression == Some(state.expression))
        {
            self.continuous_applied_revision = state.revision;
            return;
        }
        let now = Instant::now();
        #[cfg(test)]
        let now = self.test_elapsed.map_or(now, |d| self.continuous_clock_origin + d);
        if !self.continuous_ready(now) {
            return;
        }
        let mut emitted = Vec::new();
        if let HostedOutput::MeloPresto(native) = &mut self.output {
            if native.stated.as_ref().map(|stated| stated.tuning) != Some(state.tuning)
                || native.stated.is_none()
            {
                emitted.extend(native.tuning(state.tuning).unwrap_or_default());
            }
            if native.stated.is_some() && native.expression != Some(state.expression) {
                emitted.extend(native.expression(state.expression));
            }
        }
        self.continuous_applied_revision = state.revision;
        self.queue_continuous_packets(emitted, now);
    }

    fn continuous_ready(&mut self, now: Instant) -> bool {
        self.refill_continuous_budget(now);
        self.continuous_tokens >= CONTINUOUS_MAX_BATCH_BYTES
            && self
                .continuous_last_emit
                .is_none_or(|last| now.duration_since(last) >= CONTINUOUS_MIN_INTERVAL)
    }

    fn queue_continuous_packets(&mut self, packets: Vec<UmpOutputPacket>, now: Instant) {
        if packets.is_empty() {
            return;
        }
        let cost = packets
            .iter()
            .map(|packet| packet.words.len() as u64 * 4)
            .sum::<u64>();
        // The native tuning/expression protocol is fixed-size; keep this
        // pending batch within the configured bounded burst.
        if cost <= CONTINUOUS_MAX_BATCH_BYTES {
            self.continuous_tokens = self.continuous_tokens.saturating_sub(cost);
            self.continuous_last_emit = Some(now);
            self.pending.extend(packets);
            self.continuous_wire_pending = true;
        }
    }

    fn refill_continuous_budget(&mut self, now: Instant) {
        let elapsed = now.duration_since(self.continuous_refill_at).as_nanos();
        let refill = elapsed * u128::from(CONTINUOUS_BYTES_PER_SECOND) + self.continuous_refill_remainder;
        let added = refill / 1_000_000_000;
        self.continuous_refill_remainder = refill % 1_000_000_000;
        self.continuous_tokens = self
            .continuous_tokens
            .saturating_add(added.min(u128::from(u64::MAX)) as u64)
            .min(CONTINUOUS_BURST_BYTES);
        self.continuous_refill_at = now;
    }

    fn cancel_continuous(&mut self) {
        self.continuous_latest = None;
        self.continuous_applied_revision = 0;
        self.ordered_tuning = None;
        self.ordered_expression = None;
    }

    pub(crate) fn omitted_notes(&self) -> u64 {
        self.omitted_notes
    }
}

#[cfg(test)]
#[path = "hosted_synth_tests.rs"]
mod tests;
