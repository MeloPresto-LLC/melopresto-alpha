// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! MIDI 1.0 projection of current continuous performance state.
//!
//! Discrete note and reset events stay ordered at the call site. Continuous
//! pitch and controller state is quantized to its MIDI wire value before it
//! enters the bounded scheduler, then emitted only when `drain` is called.

use crate::continuous::{
    ContinuousScheduler, ControlDescriptor, ControlScope as SchedulerScope, OutputBudget,
    StateEntry, StateSnapshot,
};
use crate::{
    ControlCurve, ControlDestination, ControlScope, ExpressionSemantic, LegacyControlMap,
    MidiPortOutput, MidiPortPacket, RealtimeProjectorPolicy, RealtimeProjectorRoute,
    UmpOutputPacket,
};
use melo_api::{ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto, RealtimeProjectorInput};

const MIDI1_VOICE_CAPACITY: usize = 15;
const MAX_CONTINUOUS_HZ: f64 = 100.0;
const PITCH_CONTROL_ID: u32 = 0;
const DEFAULT_AROUSAL_CONTROL_ID: u32 = 1;
const FIRST_MAP_CONTROL_ID: u32 = 2;
const DEFAULT_BYTES_PER_SECOND: u64 = 2_000;
const DEFAULT_BURST_BYTES: u64 = 24;
const NOTE_EVENT_WIRE_COST: u32 = 3;

/// The application default for continuous controller traffic.
pub const MIDI1_DEFAULT_BUDGET: OutputBudget = OutputBudget {
    bytes_per_second: DEFAULT_BYTES_PER_SECOND,
    burst_bytes: DEFAULT_BURST_BYTES,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BindingKind {
    Pitch,
    StandardArousal,
    ProfileMap(usize),
}

#[derive(Debug, Clone)]
struct Binding {
    control_id: u32,
    scope: SchedulerScope,
    kind: BindingKind,
    last_source: Option<f64>,
    last_wire_value: Option<u8>,
    target_value: Option<f64>,
    current_value: Option<f64>,
    ramp_start_value: Option<f64>,
    ramp_start_ns: Option<u64>,
    ramp_target_value: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default)]
struct VoiceSlot {
    active: bool,
    voice: u64,
    scheduler_voice: u64,
    key_number: u8,
    channel: u8,
    start_sequence: u64,
    needs_rebind: bool,
}

/// Bounded MIDI 1.0 output for a current expression snapshot and held pitches.
///
/// `maps` must be capability-qualified MIDI-control maps selected for this
/// endpoint. Maps to OSC destinations, unsupported per-note destinations,
/// and controller 129 (pitch bend) are refused explicitly.
pub struct ContinuousMidi1Output {
    output: MidiPortOutput,
    policy: RealtimeProjectorPolicy,
    maps: Vec<LegacyControlMap>,
    scheduler: ContinuousScheduler,
    bindings: Vec<Binding>,
    voices: [VoiceSlot; MIDI1_VOICE_CAPACITY],
    next_scheduler_voice: u64,
    last_revision: Option<u64>,
    last_effective_sequence: u64,
    max_ordered_sequence: u64,
    scheduler_revision: u64,
    dirty: bool,
    latest_expression: Option<ExpressionSnapshotDto>,
}

impl ContinuousMidi1Output {
    /// Creates an output with a 2,000-byte/second budget, a 24-byte burst,
    /// and at most 100 updates/second/control. The scheduler clock begins at
    /// zero; `drain` uses the caller's monotonic nanosecond clock.
    pub fn new(policy: RealtimeProjectorPolicy, maps: &[LegacyControlMap]) -> Result<Self, String> {
        Self::with_budget(policy, maps, MIDI1_DEFAULT_BUDGET, 0)
    }

    /// Creates an output with a caller-selected, bounded byte budget. The
    /// `now_ns` value establishes the scheduler's monotonic clock origin.
    pub fn with_budget(
        policy: RealtimeProjectorPolicy,
        maps: &[LegacyControlMap],
        budget: OutputBudget,
        now_ns: u64,
    ) -> Result<Self, String> {
        let maps = prepare_maps(policy, maps)?;
        let member_count = match policy.route {
            RealtimeProjectorRoute::Mpe(mpe) => usize::from(mpe.member_count()),
            _ => 0,
        };
        let mut descriptors = Vec::new();
        let mut bindings = Vec::new();

        if matches!(policy.route, RealtimeProjectorRoute::Mpe(_)) {
            for slot in 0..member_count {
                let scheduler_voice = slot as u64 + 1;
                push_binding(
                    &mut descriptors,
                    &mut bindings,
                    ControlDescriptor {
                        control_id: PITCH_CONTROL_ID,
                        scope: SchedulerScope::Voice(scheduler_voice),
                        min: 0.0,
                        max: 16_383.0,
                        quantum: 1.0,
                        min_interval_ns: minimum_interval_ns(MAX_CONTINUOUS_HZ),
                        wire_cost: NOTE_EVENT_WIRE_COST,
                    },
                    BindingKind::Pitch,
                );
            }
        }

        let has_arousal_map = maps
            .iter()
            .any(|map| map.source_semantic == ExpressionSemantic::Arousal);
        if member_count > 0 && !has_arousal_map {
            for slot in 0..member_count {
                let scheduler_voice = slot as u64 + 1;
                push_binding(
                    &mut descriptors,
                    &mut bindings,
                    ControlDescriptor {
                        control_id: DEFAULT_AROUSAL_CONTROL_ID,
                        scope: SchedulerScope::Voice(scheduler_voice),
                        min: 0.0,
                        max: 127.0,
                        quantum: 1.0,
                        min_interval_ns: minimum_interval_ns(MAX_CONTINUOUS_HZ),
                        wire_cost: 2,
                    },
                    BindingKind::StandardArousal,
                );
            }
        }

        for (map_index, map) in maps.iter().enumerate() {
            match map.scope {
                ControlScope::Global => push_binding(
                    &mut descriptors,
                    &mut bindings,
                    map_descriptor(
                        map,
                        FIRST_MAP_CONTROL_ID + map_index as u32,
                        SchedulerScope::Global,
                    )?,
                    BindingKind::ProfileMap(map_index),
                ),
                ControlScope::PerNote if member_count > 0 => {
                    for slot in 0..member_count {
                        let scheduler_voice = slot as u64 + 1;
                        push_binding(
                            &mut descriptors,
                            &mut bindings,
                            map_descriptor(
                                map,
                                FIRST_MAP_CONTROL_ID + map_index as u32,
                                SchedulerScope::Voice(scheduler_voice),
                            )?,
                            BindingKind::ProfileMap(map_index),
                        );
                    }
                }
                ControlScope::PerNote => {}
            }
        }

        let scheduler = ContinuousScheduler::new(descriptors, budget, now_ns)
            .map_err(|error| format!("invalid MIDI continuous scheduler: {error:?}"))?;
        let mut voices = [VoiceSlot::default(); MIDI1_VOICE_CAPACITY];
        for (slot, voice) in voices.iter_mut().enumerate() {
            voice.scheduler_voice = slot as u64 + 1;
        }
        Ok(Self {
            output: MidiPortOutput::new(policy),
            policy,
            maps,
            scheduler,
            bindings,
            voices,
            next_scheduler_voice: MIDI1_VOICE_CAPACITY as u64 + 1,
            last_revision: None,
            last_effective_sequence: 0,
            max_ordered_sequence: 0,
            scheduler_revision: 0,
            dirty: false,
            latest_expression: None,
        })
    }

    /// Reports the expression dimensions this output cannot represent.
    /// MPE carries arousal as channel pressure and Blue Axis as each note's
    /// pitch. Vibrato and tremolo need explicit profile maps.
    pub fn unsupported_controls(&self) -> Vec<ExpressionSemantic> {
        [
            ExpressionSemantic::Arousal,
            ExpressionSemantic::BlueAxis,
            ExpressionSemantic::MotionVibratoIntensity,
            ExpressionSemantic::TremoloIntensity,
        ]
        .into_iter()
        .filter(|semantic| !self.supports(*semantic))
        .collect()
    }

    /// Tuning fields this route cannot update on held notes. MPE pitch bend
    /// can follow resolved fundamental-frequency changes, while ordinary
    /// MIDI 1 key numbers cannot; neither route carries Tone Diamond timbre.
    pub const fn unsupported_tuning_fields(&self) -> &'static [&'static str] {
        match self.policy.route {
            RealtimeProjectorRoute::Mpe(_) => &["tone_diamond_x", "tone_diamond_y"],
            _ => &[
                "period",
                "generator",
                "reference_pitch",
                "tone_diamond_x",
                "tone_diamond_y",
            ],
        }
    }

    /// Whether the pull scheduler has a desired wire value waiting to emit.
    pub fn has_pending(&self) -> bool {
        self.dirty
            || self.scheduler.has_pending()
            || self
                .bindings
                .iter()
                .any(|binding| binding.ramp_start_ns.is_some())
    }

    /// Whether a semantic expression value has a wire representation on the
    /// selected route.
    pub fn supports(&self, semantic: ExpressionSemantic) -> bool {
        match semantic {
            ExpressionSemantic::Arousal => {
                matches!(self.policy.route, RealtimeProjectorRoute::Mpe(_))
                    || self.maps.iter().any(|map| {
                        map.source_semantic == semantic && map_is_active(map, self.policy)
                    })
            }
            ExpressionSemantic::BlueAxis => {
                matches!(self.policy.route, RealtimeProjectorRoute::Mpe(_))
                    || self.maps.iter().any(|map| {
                        map.source_semantic == semantic && map_is_active(map, self.policy)
                    })
            }
            ExpressionSemantic::MotionVibratoIntensity | ExpressionSemantic::TremoloIntensity => {
                self.maps
                    .iter()
                    .any(|map| map.source_semantic == semantic && map_is_active(map, self.policy))
            }
        }
    }

    /// Sends receiver setup and initializes profile-defined global controls to
    /// their stated neutral values.
    pub fn setup(&mut self) -> Result<Vec<MidiPortPacket>, String> {
        let mut packets = self.output.setup()?;
        for (index, map) in self.maps.iter().enumerate() {
            if map.scope == ControlScope::Global {
                let wire = target_wire_value(map, f64::from(map.neutral_value))?;
                packets.push(map_packet(map, 0, wire)?);
                if let Some(binding_index) = self.bindings.iter().position(|binding| {
                    binding.kind == BindingKind::ProfileMap(index)
                        && binding.scope == SchedulerScope::Global
                }) {
                    self.bindings[binding_index].last_wire_value = Some(wire);
                    let control_id = self.bindings[binding_index].control_id;
                    self.scheduler
                        .seed_emitted(control_id, SchedulerScope::Global, f64::from(wire))
                        .map_err(|error| format!("cannot seed global control state: {error:?}"))?;
                }
            }
        }
        Ok(packets)
    }

    /// Projects one ordered event. Snapshots and expressions advance the
    /// ordering fence; continuous values themselves arrive through `offer`.
    pub fn event(&mut self, event: &ExportEventDto) -> Result<Vec<MidiPortPacket>, String> {
        let packets = match event.kind {
            ExportEventKindDto::NoteStart => self.note_start_event(event)?,
            ExportEventKindDto::NoteEnd => self.note_end_event(event)?,
            ExportEventKindDto::Reset | ExportEventKindDto::Panic => self.reset(),
            ExportEventKindDto::Expression => {
                if let Some(expression) = event.expression {
                    validate_expression(expression)?;
                    self.latest_expression = Some(expression);
                }
                Vec::new()
            }
            ExportEventKindDto::Snapshot => Vec::new(),
        };
        self.max_ordered_sequence = self.max_ordered_sequence.max(event.sequence);
        Ok(packets)
    }

    /// Offers one current expression and the Kernel-resolved frequencies of
    /// held voices. A snapshot older than the latest ordered event, or older
    /// than an individual note's start sequence, is ignored.
    pub fn offer(
        &mut self,
        revision: u64,
        effective_sequence: u64,
        expression: ExpressionSnapshotDto,
        pitches: &[(u64, f64)],
    ) -> Result<(), String> {
        validate_expression(expression)?;
        if let Some(last) = self.last_revision {
            if revision == last {
                return Ok(());
            }
            if revision < last {
                return Err(format!(
                    "continuous snapshot revision {revision} is not newer than {last}"
                ));
            }
        }
        if effective_sequence < self.max_ordered_sequence
            || effective_sequence < self.last_effective_sequence
        {
            return Ok(());
        }
        for (index, (voice, frequency)) in pitches.iter().enumerate() {
            if pitches[..index].iter().any(|(prior, _)| prior == voice) {
                return Err(format!("continuous snapshot repeats voice {voice}"));
            }
            if !frequency.is_finite() || *frequency <= 0.0 {
                return Err(format!(
                    "continuous snapshot has an invalid frequency for voice {voice}"
                ));
            }
        }

        for binding_index in 0..self.bindings.len() {
            let (scope, kind) = {
                let binding = &self.bindings[binding_index];
                (binding.scope, binding.kind)
            };
            match kind {
                BindingKind::Pitch => {
                    let Some(slot) = self.voice_for_scheduler_scope(scope) else {
                        continue;
                    };
                    if effective_sequence < slot.start_sequence {
                        continue;
                    }
                    let Some((_, frequency)) =
                        pitches.iter().find(|(voice, _)| *voice == slot.voice)
                    else {
                        continue;
                    };
                    let value = self.quantized_pitch(slot, *frequency)?;
                    self.bindings[binding_index].target_value = Some(value);
                }
                BindingKind::StandardArousal => {
                    let Some(slot) = self.voice_for_scheduler_scope(scope) else {
                        continue;
                    };
                    if effective_sequence < slot.start_sequence {
                        continue;
                    }
                    self.bindings[binding_index].target_value =
                        Some((f64::from(expression.arousal).clamp(-1.0, 1.0) * 0.5 + 0.5) * 127.0);
                }
                BindingKind::ProfileMap(map_index) => {
                    let map = &self.maps[map_index];
                    let active_scope = match scope {
                        SchedulerScope::Global => true,
                        SchedulerScope::Voice(_) => self
                            .voice_for_scheduler_scope(scope)
                            .is_some_and(|slot| effective_sequence >= slot.start_sequence),
                    };
                    if !active_scope {
                        continue;
                    }
                    let source = expression_value(expression, map.source_semantic);
                    let binding = &mut self.bindings[binding_index];
                    if binding.last_source.is_some_and(|last| {
                        (source - last).abs() <= f64::from(map.unchanged_threshold)
                    }) {
                    } else {
                        binding.last_source = Some(source);
                        binding.target_value = Some(map_wire_value(map, source)?);
                    }
                }
            }
        }
        self.last_revision = Some(revision);
        self.last_effective_sequence = effective_sequence;
        self.latest_expression = Some(expression);
        self.dirty = true;
        Ok(())
    }

    /// Emits currently eligible continuous packets. Calling this method is
    /// the only pacing clock; the adapter starts no timer and emits nothing
    /// while idle.
    pub fn drain(&mut self, now_ns: u64) -> Vec<MidiPortPacket> {
        if !self.has_pending() {
            return Vec::new();
        }
        let mut entries = Vec::with_capacity(self.bindings.len());
        for binding in &mut self.bindings {
            let Some(target) = binding.target_value else {
                continue;
            };
            if let SchedulerScope::Voice(scheduler_voice) = binding.scope {
                if !self
                    .voices
                    .iter()
                    .any(|slot| slot.active && slot.scheduler_voice == scheduler_voice)
                {
                    continue;
                }
            }
            let value = if let BindingKind::ProfileMap(map_index) = binding.kind {
                let map = &self.maps[map_index];
                let duration_ns = (f64::from(map.smoothing.time_ms) * 1_000_000.0).ceil() as u64;
                if duration_ns == 0 || binding.current_value == Some(target) {
                    binding.ramp_start_ns = None;
                    binding.ramp_start_value = Some(target);
                    binding.ramp_target_value = Some(target);
                    binding.current_value = Some(target);
                    target
                } else {
                    if binding.ramp_target_value != Some(target) {
                        binding.ramp_start_value = binding.current_value;
                        binding.ramp_start_ns = None;
                        binding.ramp_target_value = Some(target);
                    }
                    let start_value = *binding
                        .ramp_start_value
                        .get_or_insert_with(|| binding.current_value.unwrap_or(target));
                    let start_ns = *binding.ramp_start_ns.get_or_insert(now_ns);
                    let fraction = (now_ns.saturating_sub(start_ns) as f64 / duration_ns as f64)
                        .clamp(0.0, 1.0);
                    let smoothed = start_value + (target - start_value) * fraction;
                    binding.current_value = Some(smoothed);
                    if fraction >= 1.0 {
                        binding.ramp_start_ns = None;
                        binding.ramp_start_value = Some(target);
                        binding.ramp_target_value = Some(target);
                    }
                    smoothed
                }
            } else {
                binding.current_value = Some(target);
                target
            };
            entries.push(StateEntry {
                control_id: binding.control_id,
                scope: binding.scope,
                value,
            });
        }
        let Some(next_revision) = self.scheduler_revision.checked_add(1) else {
            return Vec::new();
        };
        if self
            .scheduler
            .offer(&StateSnapshot {
                revision: next_revision,
                entries,
            })
            .is_err()
        {
            return Vec::new();
        }
        self.scheduler_revision = next_revision;
        let updates = self.scheduler.drain(now_ns);
        self.dirty = self.scheduler.has_pending()
            || self
                .bindings
                .iter()
                .any(|binding| binding.ramp_start_ns.is_some());
        let mut packets = Vec::with_capacity(updates.len());
        for update in updates {
            let binding_index = self.bindings.iter().position(|binding| {
                binding.control_id == update.control_id && binding.scope == update.scope
            });
            let Some(binding_index) = binding_index else {
                continue;
            };
            let kind = self.bindings[binding_index].kind;
            let (channel, voice) = match update.scope {
                SchedulerScope::Global => (0, None),
                SchedulerScope::Voice(scheduler_voice) => {
                    let Some(slot) = self
                        .voices
                        .iter()
                        .find(|slot| slot.active && slot.scheduler_voice == scheduler_voice)
                    else {
                        continue;
                    };
                    (slot.channel, Some(slot.voice))
                }
            };
            match kind {
                BindingKind::Pitch => {
                    if voice.is_none() {
                        continue;
                    }
                    let bend = update.value.round().clamp(0.0, 16_383.0) as u16;
                    packets.push(MidiPortPacket {
                        bytes: vec![0xE0 | channel, bend as u8 & 0x7F, (bend >> 7) as u8 & 0x7F],
                        after_note_on: false,
                    });
                }
                BindingKind::StandardArousal => {
                    let wire = update.value.round().clamp(0.0, 127.0) as u8;
                    if self.bindings[binding_index].last_wire_value != Some(wire) {
                        if let Ok(packet) = controller_packet(channel, 128, wire) {
                            packets.push(packet);
                            self.bindings[binding_index].last_wire_value = Some(wire);
                        }
                    }
                }
                BindingKind::ProfileMap(map_index) => {
                    let map = &self.maps[map_index];
                    let wire = update.value.round().clamp(0.0, 127.0) as u8;
                    if self.bindings[binding_index].last_wire_value != Some(wire) {
                        if let Ok(packet) = map_packet(map, channel, wire) {
                            packets.push(packet);
                            self.bindings[binding_index].last_wire_value = Some(wire);
                        }
                    }
                }
            }
        }
        packets
    }

    /// A new performance may restart its event numbering. The caller must
    /// fence out snapshots from the preceding performance before using this.
    pub fn begin_performance(&mut self) -> Vec<MidiPortPacket> {
        let packets = self.reset();
        self.max_ordered_sequence = 0;
        self.last_effective_sequence = 0;
        self.last_revision = None;
        packets
    }

    /// Sends all held-note releases and clears pending per-voice updates.
    pub fn reset(&mut self) -> Vec<MidiPortPacket> {
        let packets = self.output.reset();
        for slot in &mut self.voices {
            if slot.active {
                self.scheduler.purge_voice(slot.scheduler_voice);
                slot.active = false;
                slot.voice = 0;
                slot.start_sequence = 0;
                slot.needs_rebind = true;
            }
        }
        self.scheduler.clear_pending();
        for binding in &mut self.bindings {
            binding.last_source = None;
            binding.last_wire_value = None;
            binding.target_value = None;
            binding.current_value = None;
            binding.ramp_start_value = None;
            binding.ramp_start_ns = None;
            binding.ramp_target_value = None;
        }
        self.latest_expression = None;
        self.dirty = false;
        packets
    }

    /// Converts an event's projected MIDI 1 packets into MIDI 1.0 Channel
    /// Voice UMP packets for a UMP port (group 0 through 15).
    pub fn event_ump(
        &mut self,
        event: &ExportEventDto,
        group: u8,
    ) -> Result<Vec<UmpOutputPacket>, String> {
        validate_ump_group(group)?;
        to_ump(&self.event(event)?, group)
    }

    /// Sends setup packets as MIDI 1.0 Channel Voice UMP packets.
    pub fn setup_ump(&mut self, group: u8) -> Result<Vec<UmpOutputPacket>, String> {
        validate_ump_group(group)?;
        to_ump(&self.setup()?, group)
    }

    /// Drains eligible continuous updates as MIDI 1.0 Channel Voice UMP packets.
    pub fn drain_ump(&mut self, now_ns: u64, group: u8) -> Result<Vec<UmpOutputPacket>, String> {
        validate_ump_group(group)?;
        to_ump(&self.drain(now_ns), group)
    }

    fn note_start_event(&mut self, event: &ExportEventDto) -> Result<Vec<MidiPortPacket>, String> {
        let (Some(voice), Some(pitch), Some(strength)) =
            (event.voice_token, event.sounding_pitch, event.strength)
        else {
            return Err("note start lacks voice, sounding pitch, or strength".into());
        };
        if let Some(expression) = event.expression {
            validate_expression(expression)?;
        }
        if !matches!(self.policy.route, RealtimeProjectorRoute::Mpe(_)) {
            let projected =
                self.output
                    .note_start_at_frequency(voice, pitch.frequency_hz, strength)?;
            if let Some(expression) = event.expression {
                self.latest_expression = Some(expression);
            }
            let mut initial = self.initial_global_controls()?;
            initial.extend(projected);
            self.max_ordered_sequence = self.max_ordered_sequence.max(event.sequence);
            return Ok(initial);
        }
        if self
            .voices
            .iter()
            .any(|slot| slot.active && slot.voice == voice)
        {
            return Err(format!(
                "voice {voice} is already active in the MIDI continuous adapter"
            ));
        }
        let RealtimeProjectorRoute::Mpe(mpe) = self.policy.route else {
            unreachable!()
        };
        let voice_capacity = usize::from(mpe.member_count());
        let index = self.voices[..voice_capacity]
            .iter()
            .position(|slot| !slot.active)
            .ok_or("MIDI continuous adapter voice capacity is full")?;
        let old_scheduler_voice = self.voices[index].scheduler_voice;
        if self.voices[index].needs_rebind {
            let new_scheduler_voice = self.next_scheduler_voice;
            self.next_scheduler_voice = self
                .next_scheduler_voice
                .checked_add(1)
                .ok_or("scheduler voice token exhausted")?;
            self.scheduler
                .rebind_voice(old_scheduler_voice, new_scheduler_voice)
                .map_err(|error| format!("cannot recycle continuous MIDI voice slot: {error:?}"))?;
            for binding in &mut self.bindings {
                if binding.scope == SchedulerScope::Voice(old_scheduler_voice) {
                    binding.scope = SchedulerScope::Voice(new_scheduler_voice);
                }
            }
            self.voices[index].scheduler_voice = new_scheduler_voice;
            self.voices[index].needs_rebind = false;
        }

        let projected = self
            .output
            .note_start_at_frequency(voice, pitch.frequency_hz, strength)?;
        let (channel, key_number) =
            note_on_fields(&projected).ok_or("MIDI projector returned no Note On")?;
        if let Some(expression) = event.expression {
            self.latest_expression = Some(expression);
        }
        self.voices[index] = VoiceSlot {
            active: true,
            voice,
            scheduler_voice: self.voices[index].scheduler_voice,
            key_number,
            channel,
            start_sequence: event.sequence,
            needs_rebind: false,
        };
        let initial_bend = pitch_bend_fields(&projected, channel)
            .ok_or("MIDI projector returned no initial pitch bend")?;
        self.scheduler
            .seed_emitted(
                PITCH_CONTROL_ID,
                SchedulerScope::Voice(self.voices[index].scheduler_voice),
                f64::from(initial_bend),
            )
            .map_err(|error| format!("cannot seed initial pitch bend: {error:?}"))?;
        let mut initial = self.initial_global_controls()?;
        initial.extend(self.initial_voice_controls(index, channel)?);
        let note_on_index = projected
            .iter()
            .position(|packet| is_note_on(&packet.bytes))
            .unwrap_or(0);
        initial.extend(projected[..note_on_index].iter().cloned());
        initial.extend(projected[note_on_index..].iter().cloned());
        self.max_ordered_sequence = self.max_ordered_sequence.max(event.sequence);
        Ok(initial)
    }

    fn note_end_event(&mut self, event: &ExportEventDto) -> Result<Vec<MidiPortPacket>, String> {
        let voice = event.voice_token.ok_or("note end lacks a voice token")?;
        let Some(slot_index) = self
            .voices
            .iter()
            .position(|slot| slot.active && slot.voice == voice)
        else {
            if matches!(self.policy.route, RealtimeProjectorRoute::Mpe(_)) {
                return Err(format!(
                    "voice {voice} is not active in the MIDI continuous adapter"
                ));
            }
            let packets = self.output.note_end(voice)?;
            self.max_ordered_sequence = self.max_ordered_sequence.max(event.sequence);
            return Ok(packets);
        };
        let packets = self.output.note_end(voice)?;
        let scheduler_voice = self.voices[slot_index].scheduler_voice;
        self.scheduler.purge_voice(scheduler_voice);
        self.voices[slot_index].active = false;
        self.voices[slot_index].voice = 0;
        self.voices[slot_index].start_sequence = 0;
        for binding in &mut self.bindings {
            if binding.scope == SchedulerScope::Voice(scheduler_voice) {
                binding.last_source = None;
                binding.last_wire_value = None;
                binding.target_value = None;
                binding.current_value = None;
                binding.ramp_start_value = None;
                binding.ramp_start_ns = None;
                binding.ramp_target_value = None;
            }
        }
        self.voices[slot_index].needs_rebind = true;
        self.max_ordered_sequence = self.max_ordered_sequence.max(event.sequence);
        Ok(packets)
    }

    fn initial_voice_controls(
        &mut self,
        slot_index: usize,
        channel: u8,
    ) -> Result<Vec<MidiPortPacket>, String> {
        let scheduler_voice = self.voices[slot_index].scheduler_voice;
        let mut packets = Vec::new();
        if matches!(self.policy.route, RealtimeProjectorRoute::Mpe(_))
            && !self
                .maps
                .iter()
                .any(|map| map.source_semantic == ExpressionSemantic::Arousal)
        {
            let current = self.latest_expression.map(|expression| {
                (f64::from(expression.arousal).clamp(-1.0, 1.0) * 0.5 + 0.5) * 127.0
            });
            // Reset the reused member channel first, then set its current
            // value, both before the Note On.
            packets.push(controller_packet(channel, 128, 64)?);
            let wire = current.map_or(64, |value| value.round().clamp(0.0, 127.0) as u8);
            if wire != 64 {
                packets.push(controller_packet(channel, 128, wire)?);
            }
            if let Some(binding) = self.bindings.iter_mut().find(|binding| {
                binding.kind == BindingKind::StandardArousal
                    && binding.scope == SchedulerScope::Voice(scheduler_voice)
            }) {
                binding.last_wire_value = Some(wire);
                binding.target_value = Some(f64::from(wire));
                binding.current_value = Some(f64::from(wire));
            }
            if let Some(binding) = self.bindings.iter().find(|binding| {
                binding.kind == BindingKind::StandardArousal
                    && binding.scope == SchedulerScope::Voice(scheduler_voice)
            }) {
                self.scheduler
                    .seed_emitted(binding.control_id, binding.scope, f64::from(wire))
                    .map_err(|error| format!("cannot seed initial arousal: {error:?}"))?;
            }
        }
        for map_index in 0..self.maps.len() {
            let map = &self.maps[map_index];
            if map.scope != ControlScope::PerNote {
                continue;
            }
            let neutral = target_wire_value(map, f64::from(map.neutral_value))?;
            packets.push(map_packet(map, channel, neutral)?);
            let current = self
                .latest_expression
                .map(|expression| {
                    map_wire_value(map, expression_value(expression, map.source_semantic))
                        .map(|value| value.round().clamp(0.0, 127.0) as u8)
                })
                .transpose()?;
            let wire = current.unwrap_or(neutral);
            if wire != neutral {
                packets.push(map_packet(map, channel, wire)?);
            }
            if let Some(binding) = self.bindings.iter_mut().find(|binding| {
                binding.kind == BindingKind::ProfileMap(map_index)
                    && binding.scope == SchedulerScope::Voice(scheduler_voice)
            }) {
                binding.last_wire_value = Some(wire);
                binding.target_value = Some(f64::from(wire));
                binding.current_value = Some(f64::from(wire));
            }
            if let Some(binding) = self.bindings.iter().find(|binding| {
                binding.kind == BindingKind::ProfileMap(map_index)
                    && binding.scope == SchedulerScope::Voice(scheduler_voice)
            }) {
                self.scheduler
                    .seed_emitted(binding.control_id, binding.scope, f64::from(wire))
                    .map_err(|error| format!("cannot seed initial mapped control: {error:?}"))?;
            }
        }
        Ok(packets)
    }

    fn initial_global_controls(&mut self) -> Result<Vec<MidiPortPacket>, String> {
        let Some(expression) = self.latest_expression else {
            return Ok(Vec::new());
        };
        let mut packets = Vec::new();
        for map_index in 0..self.maps.len() {
            let map = &self.maps[map_index];
            if map.scope != ControlScope::Global {
                continue;
            }
            let wire = map_wire_value(map, expression_value(expression, map.source_semantic))?
                .round()
                .clamp(0.0, 127.0) as u8;
            if let Some(binding_index) = self.bindings.iter().position(|binding| {
                binding.kind == BindingKind::ProfileMap(map_index)
                    && binding.scope == SchedulerScope::Global
            }) {
                if self.bindings[binding_index].last_wire_value != Some(wire) {
                    packets.push(map_packet(map, 0, wire)?);
                }
                self.bindings[binding_index].last_wire_value = Some(wire);
                self.bindings[binding_index].target_value = Some(f64::from(wire));
                self.bindings[binding_index].current_value = Some(f64::from(wire));
                let control_id = self.bindings[binding_index].control_id;
                self.scheduler
                    .seed_emitted(control_id, SchedulerScope::Global, f64::from(wire))
                    .map_err(|error| format!("cannot seed current global control: {error:?}"))?;
            }
        }
        Ok(packets)
    }

    fn quantized_pitch(&self, slot: VoiceSlot, frequency_hz: f64) -> Result<f64, String> {
        let pitch = RealtimeProjectorInput::note_start_at_frequency(slot.voice, frequency_hz, 0.5)
            .map_err(|error| error.to_string())?;
        let cents = f64::from(pitch.key_number - i16::from(slot.key_number)) * 100.0 + pitch.cents;
        let mut trial = self.output.clone();
        let packets = trial.pitch_change(slot.voice, cents)?;
        let bend = packets
            .iter()
            .find(|packet| {
                packet.bytes.len() == 3
                    && packet.bytes[0] & 0xF0 == 0xE0
                    && packet.bytes[0] & 0x0F == channel_nibble(slot.channel)
            })
            .ok_or("MPE projector returned no pitch bend")?;
        let wire = u16::from(bend.bytes[1]) | (u16::from(bend.bytes[2]) << 7);
        if !matches!(self.policy.route, RealtimeProjectorRoute::Mpe(_)) {
            return Err("held pitch updates need an MPE MIDI route".into());
        }
        Ok(f64::from(wire))
    }

    fn voice_for_scheduler_scope(&self, scope: SchedulerScope) -> Option<VoiceSlot> {
        let SchedulerScope::Voice(scheduler_voice) = scope else {
            return None;
        };
        self.voices
            .iter()
            .copied()
            .find(|slot| slot.active && slot.scheduler_voice == scheduler_voice)
    }
}

/// Converts MIDI port packets into MIDI 1.0 Channel Voice UMP. The packet's
/// ordering mark is preserved exactly.
pub fn to_ump(packets: &[MidiPortPacket], group: u8) -> Result<Vec<UmpOutputPacket>, String> {
    validate_ump_group(group)?;
    packets
        .iter()
        .map(|packet| {
            let ump =
                melo_midi::midi1_channel_voice_ump(group, &packet.bytes).map_err(|error| {
                    format!("a MIDI port packet is not one channel-voice message: {error}")
                })?;
            Ok(UmpOutputPacket {
                words: ump.words().to_vec(),
                after_note_on: packet.after_note_on,
            })
        })
        .collect()
}

fn validate_ump_group(group: u8) -> Result<(), String> {
    if group > 15 {
        Err(format!("a UMP group is 0 through 15, not {group}"))
    } else {
        Ok(())
    }
}

fn prepare_maps(
    policy: RealtimeProjectorPolicy,
    maps: &[LegacyControlMap],
) -> Result<Vec<LegacyControlMap>, String> {
    let mut prepared = Vec::new();
    for map in maps {
        if map.map_version == 0
            || !map.source_range.minimum.is_finite()
            || !map.source_range.maximum.is_finite()
            || map.source_range.minimum >= map.source_range.maximum
            || !map.target_range.minimum.is_finite()
            || !map.target_range.maximum.is_finite()
            || map.target_range.minimum >= map.target_range.maximum
            || !map.dead_zone.is_finite()
            || map.dead_zone < 0.0
            || !map.preferred_rate.is_finite()
            || map.preferred_rate <= 0.0
            || !map.maximum_rate.is_finite()
            || map.maximum_rate < map.preferred_rate
            || !map.unchanged_threshold.is_finite()
            || map.unchanged_threshold < 0.0
            || !map.neutral_value.is_finite()
            || map.neutral_value < map.target_range.minimum
            || map.neutral_value > map.target_range.maximum
        {
            return Err(format!(
                "profile map for {:?} has invalid ranges, rates, threshold, or neutral value",
                map.source_semantic
            ));
        }
        let ControlDestination::MidiControl { controller } = map.destination else {
            return Err(format!(
                "profile map for {:?} is not a MIDI controller destination",
                map.source_semantic
            ));
        };
        if map.scope == ControlScope::PerNote
            && !matches!(policy.route, RealtimeProjectorRoute::Mpe(_))
        {
            return Err(format!(
                "per-note {:?} map requires an MPE MIDI route",
                map.source_semantic
            ));
        }
        if controller > 128 {
            return Err(format!(
                "profile map for {:?} uses unsupported MIDI controller {controller}",
                map.source_semantic
            ));
        }
        if map.source_semantic == ExpressionSemantic::BlueAxis
            && matches!(policy.route, RealtimeProjectorRoute::Mpe(_))
            && controller == 74
        {
            return Err(
                "Blue Axis already sets MPE pitch and must not also be sent as CC74".into(),
            );
        }
        if prepared.iter().any(|prior: &LegacyControlMap| {
            prior.source_semantic == map.source_semantic && prior.scope == map.scope
        }) {
            return Err(format!(
                "profile repeats the {:?} {:?} control map",
                map.source_semantic, map.scope
            ));
        }
        prepared.push(map.clone());
    }
    Ok(prepared)
}

fn map_descriptor(
    map: &LegacyControlMap,
    control_id: u32,
    scope: SchedulerScope,
) -> Result<ControlDescriptor, String> {
    let ControlDestination::MidiControl { controller } = map.destination else {
        return Err("continuous MIDI map destination is not MIDI control".into());
    };
    Ok(ControlDescriptor {
        control_id,
        scope,
        min: 0.0,
        max: 127.0,
        quantum: 1.0,
        min_interval_ns: minimum_interval_ns(f64::from(map.preferred_rate)),
        wire_cost: if controller == 128 { 2 } else { 3 },
    })
}

fn push_binding(
    descriptors: &mut Vec<ControlDescriptor>,
    bindings: &mut Vec<Binding>,
    descriptor: ControlDescriptor,
    kind: BindingKind,
) {
    bindings.push(Binding {
        control_id: descriptor.control_id,
        scope: descriptor.scope,
        kind,
        last_source: None,
        last_wire_value: None,
        target_value: None,
        current_value: None,
        ramp_start_value: None,
        ramp_start_ns: None,
        ramp_target_value: None,
    });
    descriptors.push(descriptor);
}

fn minimum_interval_ns(rate_hz: f64) -> u64 {
    let interval = (1_000_000_000.0 / rate_hz).ceil() as u64;
    interval.max((1_000_000_000.0 / MAX_CONTINUOUS_HZ).ceil() as u64)
}

fn map_is_active(map: &LegacyControlMap, policy: RealtimeProjectorPolicy) -> bool {
    map.scope == ControlScope::Global || matches!(policy.route, RealtimeProjectorRoute::Mpe(_))
}

fn validate_expression(expression: ExpressionSnapshotDto) -> Result<(), String> {
    if [
        expression.arousal,
        expression.blue_axis,
        expression.motion_vibrato_intensity,
        expression.tremolo_intensity,
    ]
    .iter()
    .all(|value| value.is_finite())
    {
        Ok(())
    } else {
        Err("continuous expression contains a non-finite value".into())
    }
}

pub(crate) fn expression_value(expression: ExpressionSnapshotDto, semantic: ExpressionSemantic) -> f64 {
    f64::from(match semantic {
        ExpressionSemantic::Arousal => expression.arousal,
        ExpressionSemantic::BlueAxis => expression.blue_axis,
        ExpressionSemantic::MotionVibratoIntensity => expression.motion_vibrato_intensity,
        ExpressionSemantic::TremoloIntensity => expression.tremolo_intensity,
    })
}

pub(crate) fn map_wire_value(map: &LegacyControlMap, source: f64) -> Result<f64, String> {
    let source_min = f64::from(map.source_range.minimum);
    let source_max = f64::from(map.source_range.maximum);
    let mut normalized = ((source.clamp(source_min, source_max) - source_min)
        / (source_max - source_min))
        .clamp(0.0, 1.0);
    let dead_zone = f64::from(map.dead_zone) / (source_max - source_min);
    if dead_zone > 0.0 {
        let distance = (normalized - 0.5).abs();
        if distance <= dead_zone || dead_zone >= 0.5 {
            normalized = 0.5;
        } else {
            normalized = 0.5
                + (normalized - 0.5).signum() * ((distance - dead_zone) / (0.5 - dead_zone)) * 0.5;
        }
    }
    if map.invert {
        normalized = 1.0 - normalized;
    }
    if map.curve == ControlCurve::SmoothStep {
        normalized = normalized * normalized * (3.0 - 2.0 * normalized);
    }
    let target_min = f64::from(map.target_range.minimum);
    let target_max = f64::from(map.target_range.maximum);
    let target = target_min + normalized * (target_max - target_min);
    if !target.is_finite() || target < target_min || target > target_max {
        return Err("profile control value is outside its target range".into());
    }
    Ok(((target - target_min) / (target_max - target_min) * 127.0).clamp(0.0, 127.0))
}

fn target_wire_value(map: &LegacyControlMap, target: f64) -> Result<u8, String> {
    if !target.is_finite()
        || target < f64::from(map.target_range.minimum)
        || target > f64::from(map.target_range.maximum)
    {
        return Err("profile control value is outside its target range".into());
    }
    let normalized = (target - f64::from(map.target_range.minimum))
        / (f64::from(map.target_range.maximum) - f64::from(map.target_range.minimum));
    Ok((normalized * 127.0).round().clamp(0.0, 127.0) as u8)
}

fn map_packet(map: &LegacyControlMap, channel: u8, wire: u8) -> Result<MidiPortPacket, String> {
    let ControlDestination::MidiControl { controller } = map.destination else {
        return Err("continuous MIDI map destination is not MIDI control".into());
    };
    controller_packet(channel, controller as u8, wire)
}

fn controller_packet(channel: u8, controller: u8, wire: u8) -> Result<MidiPortPacket, String> {
    let message = melo_midi::midi1_controller_write(channel, controller, f64::from(wire) / 127.0)
        .map_err(|error| format!("MIDI controller write was refused: {error}"))?;
    Ok(MidiPortPacket {
        bytes: message.bytes().to_vec(),
        after_note_on: false,
    })
}

fn note_on_fields(packets: &[MidiPortPacket]) -> Option<(u8, u8)> {
    packets.iter().find_map(|packet| {
        (is_note_on(&packet.bytes)).then(|| (packet.bytes[0] & 0x0F, packet.bytes[1]))
    })
}

fn pitch_bend_fields(packets: &[MidiPortPacket], channel: u8) -> Option<u16> {
    packets.iter().find_map(|packet| {
        let bytes = &packet.bytes;
        (bytes.len() == 3 && bytes[0] & 0xF0 == 0xE0 && bytes[0] & 0x0F == channel_nibble(channel))
            .then(|| u16::from(bytes[1]) | (u16::from(bytes[2]) << 7))
    })
}

fn is_note_on(bytes: &[u8]) -> bool {
    bytes.len() == 3 && bytes[0] & 0xF0 == 0x90 && bytes[2] != 0
}

fn channel_nibble(channel: u8) -> u8 {
    channel & 0x0F
}
