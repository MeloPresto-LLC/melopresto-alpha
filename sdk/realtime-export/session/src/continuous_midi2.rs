// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Standard MIDI 2.0 output, with absolute per-note pitch and channel-wide
//! performer controls. No Kernel decisions, new timer, or MIDI 1 conversion.
use crate::continuous::{
    ContinuousScheduler, ControlDescriptor, ControlScope as Scope, OutputBudget, StateEntry,
    StateSnapshot,
};
use crate::continuous_midi1::{expression_value, map_wire_value};
use crate::{
    CapabilityDomain, CapabilityPredicate, ControlCurve, ControlDestination, ControlScope,
    ExpressionSemantic, LegacyControlMap, MidiPortPacket, NumericRange, SmoothingPolicy,
};
use melo_api::{ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto, RealtimeProjectorInput};

const VOICES: usize = 64;
const MAX_VALUE: f64 = u32::MAX as f64;
const PERIOD_NS: u64 = 10_000_000;
/// Continuous traffic only; ordered note starts/releases bypass this budget.
pub const MIDI2_DEFAULT_BUDGET: OutputBudget = OutputBudget {
    bytes_per_second: 8_000,
    burst_bytes: 128,
};
#[derive(Clone, Copy)]
struct Voice {
    token: u64,
    scheduler: u64,
    channel: u8,
    key: u8,
}
struct Control {
    map: LegacyControlMap,
    source: Option<f64>,
    target: f64,
    current: f64,
    start: f64,
    since: Option<u64>,
}
/// Pull-driven output for a generic MIDI 2.0 receiver supporting registered
/// per-note absolute pitch. Channel controls carry ONE performer value,
/// replicated to occupied channels; they are not polyphonic aftertouch.
pub struct ContinuousMidi2Output {
    scheduler: ContinuousScheduler,
    voices: [Option<Voice>; VOICES],
    reserved: [u64; VOICES],
    next_voice: u64,
    controls: Vec<Control>,
    latest: ExpressionSnapshotDto,
    revision: Option<u64>,
    effective_sequence: u64,
    ordered_sequence: u64,
    scheduler_revision: u64,
    pitches: [Option<u32>; VOICES],
    dirty: bool,
}
fn neutral() -> ExpressionSnapshotDto {
    ExpressionSnapshotDto {
        arousal: 0.0,
        blue_axis: 0.0,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    }
}
fn packet(p: melo_midi::UmpPacket, after_note_on: bool) -> MidiPortPacket {
    MidiPortPacket {
        bytes: p.words().iter().flat_map(|w| w.to_be_bytes()).collect(),
        after_note_on,
    }
}
fn control_id(channel: u8, index: usize, count: usize) -> u32 {
    1 + u32::from(channel) * count as u32 + index as u32
}
fn pitch(hz: f64) -> Result<(u8, u32), String> {
    let p =
        RealtimeProjectorInput::note_start_at_frequency(1, hz, 0.5).map_err(|e| e.to_string())?;
    let value = melo_midi::midi2_absolute_pitch_value(f64::from(p.key_number) + p.cents / 100.0)
        .map_err(|e| e.to_string())?;
    Ok((p.key_number as u8, value))
}
fn wire(map: &LegacyControlMap, expression: ExpressionSnapshotDto) -> Result<f64, String> {
    Ok(
        (map_wire_value(map, expression_value(expression, map.source_semantic))? / 127.0
            * MAX_VALUE)
            .round(),
    )
}
fn validate_expression(e: ExpressionSnapshotDto) -> Result<(), String> {
    if !e.arousal.is_finite()
        || !e.blue_axis.is_finite()
        || !e.motion_vibrato_intensity.is_finite()
        || !e.tremolo_intensity.is_finite()
    {
        Err("continuous expression contains a non-finite value".into())
    } else {
        Ok(())
    }
}
fn defaults() -> Vec<LegacyControlMap> {
    [
        ExpressionSemantic::Arousal,
        ExpressionSemantic::BlueAxis,
        ExpressionSemantic::MotionVibratoIntensity,
        ExpressionSemantic::TremoloIntensity,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, semantic)| LegacyControlMap {
        map_version: 1,
        source_semantic: semantic,
        scope: ControlScope::Global,
        destination: ControlDestination::MidiControl {
            controller: 16 + i as u16,
        },
        source_range: NumericRange {
            minimum: if i < 2 { -1.0 } else { 0.0 },
            maximum: 1.0,
        },
        target_range: NumericRange {
            minimum: 0.0,
            maximum: 1.0,
        },
        invert: false,
        dead_zone: 0.0,
        curve: ControlCurve::Linear,
        smoothing: SmoothingPolicy { time_ms: 0.0 },
        preferred_rate: 100.0,
        maximum_rate: 100.0,
        unchanged_threshold: 0.0,
        neutral_value: if i < 2 { 0.5 } else { 0.0 },
        required_capability: CapabilityPredicate {
            domain: CapabilityDomain::Protocols,
            key: "midi2".into(),
            expected: true,
        },
    })
    .collect()
}
impl ContinuousMidi2Output {
    pub fn new(maps: &[LegacyControlMap]) -> Result<Self, String> {
        Self::with_budget(maps, MIDI2_DEFAULT_BUDGET, 0)
    }
    pub fn with_budget(
        maps: &[LegacyControlMap],
        budget: OutputBudget,
        now_ns: u64,
    ) -> Result<Self, String> {
        let mut configured = defaults();
        for (i, map) in maps.iter().enumerate() {
            map.validate()?;
            if map.neutral_value < map.target_range.minimum
                || map.neutral_value > map.target_range.maximum
            {
                return Err("control neutral value is outside target range".into());
            }
            if map.scope != ControlScope::Global {
                return Err("Jammer MIDI 2 performer controls require global scope".into());
            }
            let ControlDestination::MidiControl { controller } = map.destination else {
                return Err("MIDI 2 control mapping requires a MIDI controller".into());
            };
            if controller > 128 {
                return Err("MIDI 2 control mapping cannot replace per-note pitch".into());
            }
            if maps[..i]
                .iter()
                .any(|m| m.source_semantic == map.source_semantic)
            {
                return Err("duplicate MIDI 2 control semantic".into());
            }
            let slot = configured
                .iter()
                .position(|m| m.source_semantic == map.source_semantic)
                .unwrap();
            configured[slot] = map.clone();
        }
        for (i, m) in configured.iter().enumerate() {
            if configured[..i]
                .iter()
                .any(|p| p.destination == m.destination)
            {
                return Err("MIDI 2 control destinations must be distinct".into());
            }
        }
        let controls: Vec<_> = configured
            .into_iter()
            .map(|map| {
                let value = wire(&map, neutral())?;
                Ok(Control {
                    map,
                    source: None,
                    target: value,
                    current: value,
                    start: value,
                    since: None,
                })
            })
            .collect::<Result<_, String>>()?;
        let mut descriptors = Vec::new();
        for v in 1..=VOICES {
            descriptors.push(ControlDescriptor {
                control_id: 0,
                scope: Scope::Voice(v as u64),
                min: 0.0,
                max: MAX_VALUE,
                quantum: 1.0,
                min_interval_ns: PERIOD_NS,
                wire_cost: 8,
            });
        }
        for ch in 0..16 {
            for (i, c) in controls.iter().enumerate() {
                descriptors.push(ControlDescriptor {
                    control_id: control_id(ch, i, controls.len()),
                    scope: Scope::Global,
                    min: 0.0,
                    max: MAX_VALUE,
                    quantum: 1.0,
                    min_interval_ns: PERIOD_NS
                        .max((1e9 / f64::from(c.map.preferred_rate)).ceil() as u64),
                    wire_cost: 8,
                });
            }
        }
        let mut scheduler =
            ContinuousScheduler::new(descriptors, budget, now_ns).map_err(|e| format!("{e:?}"))?;
        for v in 1..=VOICES {
            scheduler.purge_voice(v as u64);
        }
        Ok(Self {
            scheduler,
            voices: [None; VOICES],
            reserved: std::array::from_fn(|i| i as u64 + 1),
            next_voice: VOICES as u64 + 1,
            controls,
            latest: neutral(),
            revision: None,
            effective_sequence: 0,
            ordered_sequence: 0,
            scheduler_revision: 0,
            pitches: [None; VOICES],
            dirty: false,
        })
    }
    pub fn control_maps(&self) -> Vec<LegacyControlMap> {
        self.controls.iter().map(|c| c.map.clone()).collect()
    }
    pub const fn unsupported_tuning_fields(&self) -> &'static [&'static str] {
        &["tone_diamond_x", "tone_diamond_y"]
    }
    pub fn setup(&mut self) -> Result<Vec<MidiPortPacket>, String> {
        Ok(Vec::new())
    }
    fn set_expression(&mut self, e: ExpressionSnapshotDto) -> Result<(), String> {
        validate_expression(e)?;
        let values = self
            .controls
            .iter()
            .map(|c| wire(&c.map, e))
            .collect::<Result<Vec<_>, _>>()?;
        for (c, value) in self.controls.iter_mut().zip(values) {
            let source = expression_value(e, c.map.source_semantic);
            if c.source
                .is_none_or(|s| (source - s).abs() > f64::from(c.map.unchanged_threshold))
            {
                c.source = Some(source);
                if c.target != value {
                    c.target = value;
                    c.start = c.current;
                    c.since = None;
                }
            }
        }
        self.latest = e;
        self.dirty = true;
        Ok(())
    }
    fn channel_controls(&mut self, ch: u8) -> Vec<MidiPortPacket> {
        let mut packets = Vec::new();
        let count = self.controls.len();
        for (i, c) in self.controls.iter().enumerate() {
            let ControlDestination::MidiControl { controller } = c.map.destination else {
                unreachable!()
            };
            let value = c.current.round() as u32;
            packets.push(packet(
                melo_midi::midi2_channel_control(0, ch, controller, value).unwrap(),
                false,
            ));
            self.scheduler
                .seed_emitted(control_id(ch, i, count), Scope::Global, f64::from(value))
                .unwrap();
        }
        packets
    }
    pub fn event(&mut self, e: &ExportEventDto) -> Result<Vec<MidiPortPacket>, String> {
        let packets = match e.kind {
            ExportEventKindDto::NoteStart => {
                let token = e
                    .voice_token
                    .filter(|v| *v != 0)
                    .ok_or("note start lacks voice")?;
                if self.voices.iter().flatten().any(|v| v.token == token) {
                    return Err("voice already active".into());
                }
                let index = self
                    .voices
                    .iter()
                    .position(Option::is_none)
                    .ok_or("MIDI 2 voice capacity exhausted")?;
                let (key, value) = pitch(
                    e.sounding_pitch
                        .ok_or("note start lacks pitch")?
                        .frequency_hz,
                )?;
                let strength = e.strength.ok_or("note start lacks strength")?;
                if !strength.is_finite() || !(0.0..=1.0).contains(&strength) {
                    return Err("invalid note strength".into());
                }
                let ch = (0..16)
                    .find(|ch| {
                        !self
                            .voices
                            .iter()
                            .flatten()
                            .any(|v| v.channel == *ch && v.key == key)
                    })
                    .ok_or("MIDI 2 same-key channel capacity exhausted")?;
                let expression = e.expression.unwrap_or(self.latest);
                validate_expression(expression)?;
                // Validate everything before changing voice allocation.
                let values = self
                    .controls
                    .iter()
                    .map(|c| wire(&c.map, expression))
                    .collect::<Result<Vec<_>, _>>()?;
                let was_empty = self.voices.iter().all(Option::is_none);
                let new_channel = !self.voices.iter().flatten().any(|v| v.channel == ch);
                let scheduler = self.next_voice;
                self.next_voice = self
                    .next_voice
                    .checked_add(1)
                    .ok_or("voice generation exhausted")?;
                self.scheduler
                    .rebind_voice(self.reserved[index], scheduler)
                    .map_err(|err| format!("{err:?}"))?;
                self.reserved[index] = scheduler;
                self.voices[index] = Some(Voice {
                    token,
                    scheduler,
                    channel: ch,
                    key,
                });
                self.pitches[index] = Some(value);
                self.set_expression(expression)?;
                if was_empty {
                    for (c, value) in self.controls.iter_mut().zip(values) {
                        c.target = value;
                        c.current = value;
                        c.start = value;
                        c.since = None;
                    }
                }
                let mut packets = if new_channel {
                    self.channel_controls(ch)
                } else {
                    Vec::new()
                };
                let velocity = (strength * 65535.0).round() as u16;
                let velocity = if strength > 0.0 { velocity.max(1) } else { 0 };
                packets.push(packet(
                    melo_midi::midi2_note_on(0, ch, key, velocity, 0, 0)
                        .map_err(|e| e.to_string())?,
                    false,
                ));
                packets.push(packet(
                    melo_midi::midi2_registered_pitch(0, ch, key, value).unwrap(),
                    true,
                ));
                if let Some(lattice) = e.lattice {
                    let metadata = melo_midi::LatticeMetadata {
                        group: 0, channel: ch, key, voice: token, sequence: e.sequence,
                        n_per: lattice.nPer, n_gen: lattice.nGen,
                    }.encode().expect("validated note address and nonzero voice");
                    packets.extend(melo_midi::sysex7_ump_encode(&metadata, 0)
                        .expect("bounded 7-bit metadata").into_iter().map(|p| packet(p, false)));
                }
                self.scheduler
                    .seed_emitted(0, Scope::Voice(scheduler), f64::from(value))
                    .unwrap();
                packets
            }
            ExportEventKindDto::NoteEnd => {
                let token = e.voice_token.ok_or("note end lacks voice")?;
                let Some(index) = self
                    .voices
                    .iter()
                    .position(|v| v.is_some_and(|v| v.token == token))
                else {
                    self.ordered_sequence = self.ordered_sequence.max(e.sequence);
                    return Ok(Vec::new());
                };
                let v = self.voices[index].take().unwrap();
                self.pitches[index] = None;
                self.scheduler.purge_voice(v.scheduler);
                if !self
                    .voices
                    .iter()
                    .flatten()
                    .any(|other| other.channel == v.channel)
                {
                    for (i, c) in self.controls.iter().enumerate() {
                        self.scheduler
                            .seed_emitted(
                                control_id(v.channel, i, self.controls.len()),
                                Scope::Global,
                                c.current.round(),
                            )
                            .unwrap();
                    }
                }
                if self.voices.iter().all(Option::is_none) {
                    self.scheduler.clear_pending();
                    self.dirty = false;
                    for c in &mut self.controls {
                        c.target = c.current;
                        c.since = None;
                    }
                }
                vec![packet(
                    melo_midi::midi2_note_off(0, v.channel, v.key, 0, 0, 0).unwrap(),
                    false,
                )]
            }
            ExportEventKindDto::Reset | ExportEventKindDto::Panic => self.reset(),
            ExportEventKindDto::Expression => {
                if let Some(expression) = e.expression {
                    self.set_expression(expression)?;
                }
                Vec::new()
            }
            ExportEventKindDto::Snapshot => Vec::new(),
        };
        self.ordered_sequence = self.ordered_sequence.max(e.sequence);
        Ok(packets)
    }
    pub fn offer(
        &mut self,
        revision: u64,
        effective_sequence: u64,
        expression: ExpressionSnapshotDto,
        pitches: &[(u64, f64)],
    ) -> Result<(), String> {
        validate_expression(expression)?;
        if pitches.len() > VOICES {
            return Err("continuous snapshot exceeds voice capacity".into());
        }
        if self.revision == Some(revision) {
            return Ok(());
        }
        if self.revision.is_some_and(|last| revision < last) {
            return Err("stale continuous revision".into());
        }
        if effective_sequence < self.ordered_sequence
            || effective_sequence < self.effective_sequence
        {
            return Ok(());
        }
        let mut next = self.pitches;
        for (i, (token, hz)) in pitches.iter().enumerate() {
            if pitches[..i].iter().any(|(other, _)| other == token) {
                return Err("duplicate voice in continuous snapshot".into());
            }
            let (_, value) = pitch(*hz)?;
            if let Some(index) = self
                .voices
                .iter()
                .position(|v| v.is_some_and(|v| v.token == *token))
            {
                next[index] = Some(value);
            }
        }
        self.set_expression(expression)?;
        self.pitches = next;
        self.revision = Some(revision);
        self.effective_sequence = effective_sequence;
        Ok(())
    }
    pub fn drain(&mut self, now_ns: u64) -> Vec<MidiPortPacket> {
        if !self.dirty && !self.scheduler.has_pending() {
            return Vec::new();
        }
        let mut entries = Vec::new();
        let mut channels = [false; 16];
        for (i, v) in self.voices.iter().enumerate() {
            if let Some(v) = v {
                channels[usize::from(v.channel)] = true;
                if let Some(value) = self.pitches[i] {
                    entries.push(StateEntry {
                        control_id: 0,
                        scope: Scope::Voice(v.scheduler),
                        value: f64::from(value),
                    });
                }
            }
        }
        if !channels.iter().any(|v| *v) {
            channels[0] = true;
        }
        let count = self.controls.len();
        let mut smoothing = false;
        for (i, c) in self.controls.iter_mut().enumerate() {
            if c.current != c.target {
                let duration = f64::from(c.map.smoothing.time_ms) * 1e6;
                let fraction = if duration == 0.0 {
                    1.0
                } else {
                    now_ns.saturating_sub(*c.since.get_or_insert(now_ns)) as f64 / duration
                };
                c.current = c.start + (c.target - c.start) * fraction.clamp(0.0, 1.0);
                smoothing |= fraction < 1.0;
            }
            for (ch, active) in channels.iter().enumerate() {
                if *active {
                    entries.push(StateEntry {
                        control_id: control_id(ch as u8, i, count),
                        scope: Scope::Global,
                        value: c.current.round(),
                    });
                }
            }
        }
        self.scheduler_revision += 1;
        self.scheduler
            .offer(&StateSnapshot {
                revision: self.scheduler_revision,
                entries,
            })
            .expect("validated bounded MIDI 2 snapshot");
        let updates = self.scheduler.drain(now_ns);
        self.dirty = smoothing || self.scheduler.has_pending();
        updates
            .into_iter()
            .filter_map(|u| match u.scope {
                Scope::Voice(id) => self
                    .voices
                    .iter()
                    .flatten()
                    .find(|v| v.scheduler == id)
                    .map(|v| {
                        packet(
                            melo_midi::midi2_registered_pitch(0, v.channel, v.key, u.value as u32)
                                .unwrap(),
                            false,
                        )
                    }),
                Scope::Global => {
                    let id = (u.control_id - 1) as usize;
                    let ch = (id / count) as u8;
                    let ControlDestination::MidiControl { controller } =
                        self.controls[id % count].map.destination
                    else {
                        unreachable!()
                    };
                    Some(packet(
                        melo_midi::midi2_channel_control(0, ch, controller, u.value as u32)
                            .unwrap(),
                        false,
                    ))
                }
            })
            .collect()
    }
    pub fn reset(&mut self) -> Vec<MidiPortPacket> {
        let mut packets = Vec::new();
        for v in &mut self.voices {
            if let Some(v) = v.take() {
                packets.push(packet(
                    melo_midi::midi2_note_off(0, v.channel, v.key, 0, 0, 0).unwrap(),
                    false,
                ));
                self.scheduler.purge_voice(v.scheduler);
            }
        }
        self.scheduler.clear_pending();
        self.pitches = [None; VOICES];
        self.dirty = false;
        self.latest = neutral();
        for c in &mut self.controls {
            let value = wire(&c.map, self.latest).unwrap();
            c.source = None;
            c.target = value;
            c.current = value;
            c.start = value;
            c.since = None;
        }
        packets
    }
    pub fn begin_performance(&mut self) -> Vec<MidiPortPacket> {
        let p = self.reset();
        self.revision = None;
        self.effective_sequence = 0;
        self.ordered_sequence = 0;
        p
    }
}
