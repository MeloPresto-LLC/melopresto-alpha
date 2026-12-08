// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Native MeloPresto Jammer audio lane for Android.
//!
//! The lane states and records; it makes no synthesizer's sound. The output
//! stream's callback takes the jammist's notes and key changes from a queue,
//! states each as a record (for the performance record, for an open MIDI
//! port and for an open hosted synthesizer), and plays the frames the hosted
//! synthesizer's thread queued. With no hosted synthesizer open it plays
//! silence, and the records go on. The one sound made here is the lesson
//! click (`lesson_click`).
//!
//! The host-visible core below is deliberately free of JNI and Oboe so ordinary
//! Mac Rust tests can exercise the queue, all-off ordering, the records and
//! the hosted path. Android-only JNI/Oboe glue lives at the bottom of the
//! file behind `target_os = "android"`.

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::sound_library::JammerLibrary;

const CMD_RING_CAPACITY: usize = 64;
const BLOCK_SIZE: usize = 512;
/// The frames the output stream asks for in one callback. A hosted
/// synthesizer's note is played one callback after the stream takes it, so
/// the callback is kept short.
const OUTPUT_CALLBACK_FRAMES: usize = 192;
/// The most bursts the output stream's buffer is raised by after underruns.
const MAX_BUFFER_RAISE_BURSTS: i32 = 2;

/// The frames one callback asks for: the whole number of the stream's
/// bursts nearest [`OUTPUT_CALLBACK_FRAMES`], the fewer on a tie, and at
/// least one burst. A shared low-latency stream fed in callbacks that are not
/// whole bursts calls back unevenly. A stream that states no burst keeps
/// [`OUTPUT_CALLBACK_FRAMES`].
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn callback_frames_for_burst(burst: i32) -> i32 {
    let target = OUTPUT_CALLBACK_FRAMES as i32;
    if burst <= 0 {
        return target;
    }
    let fewer = (target / burst).max(1);
    let more = fewer + 1;
    if (more * burst - target).abs() < (fewer * burst - target).abs() { more * burst } else { fewer * burst }
}

/// Raises the output stream's buffer by one burst after each new underrun,
/// at most [`MAX_BUFFER_RAISE_BURSTS`] bursts above where it started and
/// never above its capacity: the remedy of Oboe's latency tuner. Each burst
/// raised adds one burst of delay to every sound the stream plays, so after
/// [`BUFFER_QUIET_SECONDS`]
/// without a new underrun it is lowered by one burst again, never below
/// where it started: one stall of the system does not cost delay for the
/// rest of the session. Owned by the stream's callback.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
#[derive(Default)]
struct BufferTuner {
    underruns: Option<i32>,
    floor: i32,
    ceiling: i32,
    /// Frames played since the last new underrun or the last change of size.
    quiet_frames: i64,
}

/// How long the stream must play without a new underrun before a raised
/// buffer is lowered by one burst. A disturbance that comes back more often
/// keeps it raised.
const BUFFER_QUIET_SECONDS: i64 = 10;

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
impl BufferTuner {
    /// After a callback of `frames` at `rate`: the stream's underrun count,
    /// its buffer size, burst and capacity. Returns the size to set when the
    /// buffer is to be raised or lowered.
    fn after_callback(&mut self, underruns: i32, buffer: i32, burst: i32, capacity: i32, frames: i32, rate: i32) -> Option<i32> {
        let Some(seen) = self.underruns else {
            self.underruns = Some(underruns);
            self.floor = buffer;
            self.ceiling = (buffer + MAX_BUFFER_RAISE_BURSTS * burst.max(0)).min(capacity);
            return None;
        };
        if underruns > seen {
            self.underruns = Some(underruns);
            self.quiet_frames = 0;
            let raised = (buffer + burst.max(0)).min(self.ceiling);
            return (raised > buffer).then_some(raised);
        }
        if buffer <= self.floor {
            return None;
        }
        self.quiet_frames += i64::from(frames.max(0));
        if self.quiet_frames < BUFFER_QUIET_SECONDS * i64::from(rate.max(1)) {
            return None;
        }
        self.quiet_frames = 0;
        Some((buffer - burst.max(0)).max(self.floor))
    }
}
const DEFAULT_SAMPLE_RATE: f32 = 48_000.0;
const AUDIO_CMD_KIND_MASK: u64 = 0xc000_0000_0000_0000;
const AUDIO_CMD_KIND_NOTE_ON: u64 = 0;
const AUDIO_CMD_KIND_FENCE: u64 = 0xc000_0000_0000_0000;
const AUDIO_CMD_KIND_REFERENCE_TRANSPOSE: u64 = 0x4000_0000_0000_0000;
const AUDIO_CMD_KIND_NOTE_OFF: u64 = 0x8000_0000_0000_0000;
const AUDIO_CMD_PRESET_FLAG: u64 = 0x0000_0000_0001_0000;
// Full deflection per side, from the captured rest pose: every motion control
// (pitch, roll and yaw alike) saturates at this angle. 60° per side (owner
// decision 2026-11-20, `Libraries/melo/MotionSensing.md` §5.2) ⇒ the bipolar
// Blue Axis spans ±60° (120° total).
const MOTION_CONTROL_RANGE_RAD: f32 = std::f32::consts::PI * 60.0 / 180.0;
const MOTION_DEAD_ZONE_RAD: f32 = std::f32::consts::PI / 90.0;
const MOTION_CONTROL_EPSILON: f32 = 0.005;
// Motion axis directions for the unfolded Z-Fold held facing the user. A gesture
// that feels inverted on-device is a one-line sign flip here (confirmed by feel).
const MOTION_BOW_SIGN: f32 = 1.0; // nose-up bow → +Arousal
const MOTION_LEAN_SIGN: f32 = 1.0; // lean right → +Blue Axis (toward the Right landings)
const MOTION_SWIVEL_SIGN: f32 = 1.0; // rightward swivel → vibrato

// The debug bridge (debug builds only) drives facts: the stated tuning, the
// stated arousal and which motion axes are read. It sets nothing of a
// synthesizer's sound; a synthesizer's parameters are set in the synthesizer.
#[cfg(feature = "jammer-debug-param-bridge")]
const LIVE_CONTROL_KIND_PARAM_F32: u64 = 0;
#[cfg(feature = "jammer-debug-param-bridge")]
const LIVE_CONTROL_KIND_TUNING_SNAPSHOT: u64 = 2;
#[cfg(feature = "jammer-debug-param-bridge")]
const LIVE_CONTROL_KIND_PARAM_BOOL: u64 = 3;
#[cfg(feature = "jammer-debug-param-bridge")]
const TUNING_SLOT_LEN: usize = 7;
#[cfg(feature = "jammer-debug-param-bridge")]
const PROTOCOL_ID: &str = "melo.jammer.debug.param_bridge.v1";
/// The identifier of the whole-tuning setting; it is not one number, so it
/// is no entry of [`LIVE_PARAM`].
#[cfg(feature = "jammer-debug-param-bridge")]
const TUNING_SNAPSHOT_ID: &str = "tuning.snapshot";
#[cfg(feature = "jammer-debug-param-bridge")]
const BOOL_PARAM_IDS: [&str; 3] = [
    "motion.axis.arousal.active",
    "motion.axis.vibrato.active",
    "motion.axis.tremolo.active",
];

#[cfg(feature = "jammer-debug-param-bridge")]
const DEFAULT_TEMPERAMENT_INDEX: u32 = 5;

use crate::lesson_click::{LessonClick, LessonClickRequest};
use crate::stated_tuning::StatedTuning;

#[cfg(any(target_os = "ios", target_os = "android", test))]
#[path = "score_sender.rs"]
mod score_sender;

#[cfg(any(test, target_os = "ios"))]
#[path = "score_reference.rs"]
mod score_reference;

#[cfg(target_os = "ios")]
#[path = "ios_audio.rs"]
pub(crate) mod ios_audio;

#[cfg(feature = "jammer-debug-param-bridge")]
const TEMPERAMENT_NAMES: &[&str] = &[
    "dbl_meantone",
    "hanson",
    "magic",
    "mavila",
    "srutal",
    "syntonic",
];

#[cfg(feature = "jammer-debug-param-bridge")]
/// The numbers of the stated state the debug bridge sets one at a time, in
/// the bridge's slot order: the six of the stated tuning and the stated
/// arousal. Their ranges are read from the Kernel's schema
/// (`melo_api::live_param_schema_json`) and are never restated here.
const LIVE_PARAM: [&str; LIVE_PARAM_LEN] = [
    "tuning.generator_cents",
    "tuning.period_cents",
    "tuning.reference_tone",
    "tuning.prime_limit",
    "tuning.tone_diamond.x",
    "tuning.tone_diamond.y",
    "expression_axis.arousal",
];
#[cfg(feature = "jammer-debug-param-bridge")]
const LIVE_PARAM_LEN: usize = 7;
#[cfg(feature = "jammer-debug-param-bridge")]
const AROUSAL_PARAM_INDEX: usize = 6;

#[cfg(feature = "jammer-debug-param-bridge")]
#[derive(Clone, Copy, Debug, PartialEq)]
struct BridgeParamRange {
    min: f32,
    max: f32,
}

#[cfg(feature = "jammer-debug-param-bridge")]
/// One Kernel schema row for each bridge slot.
fn bridge_param_ranges() -> &'static [BridgeParamRange; LIVE_PARAM_LEN] {
    static RANGES: std::sync::OnceLock<[BridgeParamRange; LIVE_PARAM_LEN]> =
        std::sync::OnceLock::new();
    RANGES.get_or_init(|| {
        let schema: serde_json::Value = serde_json::from_str(
            &melo_api::live_param_schema_json().expect("Kernel live-parameter schema"),
        )
        .expect("Kernel live-parameter schema is JSON");
        let rows = schema.as_array().expect("Kernel live-parameter schema is a list");
        std::array::from_fn(|idx| {
            let id = LIVE_PARAM[idx];
            let row = rows
                .iter()
                .find(|row| row["id"] == id)
                .unwrap_or_else(|| panic!("Kernel live-parameter schema has no row for {id}"));
            let number = |key: &str| {
                row[key]
                    .as_f64()
                    .unwrap_or_else(|| panic!("Kernel schema row {id} has no number {key}"))
                    as f32
            };
            BridgeParamRange { min: number("min"), max: number("max") }
        })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AudioCmd {
    PerformanceFence,
    NoteOn2032 { note: u16, vel_u8: u8 },
    NoteOff2032 { note: u16 },
    ReferenceTranspose { delta_nPer: i16, delta_nGen: i16 },
    TuningPreset { index: u16 },
}

impl AudioCmd {
    fn encode(self) -> u64 {
        match self {
            AudioCmd::PerformanceFence => AUDIO_CMD_KIND_FENCE,
            AudioCmd::TuningPreset { index } => AUDIO_CMD_KIND_FENCE | AUDIO_CMD_PRESET_FLAG | u64::from(index),
            AudioCmd::NoteOn2032 { note, vel_u8 } => (u64::from(note) << 8) | u64::from(vel_u8),
            AudioCmd::NoteOff2032 { note } => AUDIO_CMD_KIND_NOTE_OFF | u64::from(note),
            AudioCmd::ReferenceTranspose {
                delta_nPer,
                delta_nGen,
            } => {
                AUDIO_CMD_KIND_REFERENCE_TRANSPOSE
                    | (u64::from(delta_nPer as u16) << 16)
                    | u64::from(delta_nGen as u16)
            }
        }
    }

    fn decode(raw: u64) -> Self {
        match raw & AUDIO_CMD_KIND_MASK {
            AUDIO_CMD_KIND_FENCE if raw & AUDIO_CMD_PRESET_FLAG != 0 => AudioCmd::TuningPreset { index: raw as u16 },
            AUDIO_CMD_KIND_FENCE => AudioCmd::PerformanceFence,
            AUDIO_CMD_KIND_NOTE_OFF => AudioCmd::NoteOff2032 {
                note: (raw & 0xffff) as u16,
            },
            AUDIO_CMD_KIND_REFERENCE_TRANSPOSE => AudioCmd::ReferenceTranspose {
                delta_nPer: ((raw >> 16) & 0xffff) as u16 as i16,
                delta_nGen: (raw & 0xffff) as u16 as i16,
            },
            AUDIO_CMD_KIND_NOTE_ON => AudioCmd::NoteOn2032 {
                note: ((raw >> 8) & 0xffff) as u16,
                vel_u8: (raw & 0xff) as u8,
            },
            _ => AudioCmd::NoteOn2032 {
                note: ((raw >> 8) & 0xffff) as u16,
                vel_u8: (raw & 0xff) as u8,
            },
        }
    }
}

struct AudioCmdRing {
    cells: [AtomicU64; CMD_RING_CAPACITY],
    timestamps: [AtomicU64; CMD_RING_CAPACITY],
    head: AtomicUsize,
    tail: AtomicUsize,
}

impl AudioCmdRing {
    fn new() -> Self {
        Self {
            cells: std::array::from_fn(|_| AtomicU64::new(0)),
            timestamps: std::array::from_fn(|_| AtomicU64::new(0)),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    fn push(&self, cmd: AudioCmd) -> bool {
        self.push_at(cmd, 0)
    }

    fn push_at(&self, cmd: AudioCmd, captured_ns: u64) -> bool {
        let tail = self.tail.load(Ordering::Relaxed);
        let next_tail = Self::advance(tail);
        if next_tail == self.head.load(Ordering::Acquire) {
            return false;
        }
        self.cells[tail].store(cmd.encode(), Ordering::Relaxed);
        self.timestamps[tail].store(captured_ns, Ordering::Relaxed);
        self.tail.store(next_tail, Ordering::Release);
        true
    }

    fn pop(&self) -> Option<AudioCmd> {
        self.pop_timed().map(|(cmd, _)| cmd)
    }

    fn pop_timed(&self) -> Option<(AudioCmd, u64)> {
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        let cmd = AudioCmd::decode(self.cells[head].load(Ordering::Relaxed));
        let captured_ns = self.timestamps[head].load(Ordering::Relaxed);
        self.head.store(Self::advance(head), Ordering::Release);
        Some((cmd, captured_ns))
    }

    fn drain_discard(&self) {
        while self.pop().is_some() {}
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.head.load(Ordering::Acquire) == self.tail.load(Ordering::Acquire)
    }

    fn advance(index: usize) -> usize {
        (index + 1) % CMD_RING_CAPACITY
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct NeutralMotionSample {
    timestamp_ns: i64,
    valid: bool,
    qw: f32,
    qx: f32,
    qy: f32,
    qz: f32,
    screen_quarter_turns: u8,
}

impl NeutralMotionSample {
    fn new(
        timestamp_ns: i64,
        valid: bool,
        qw: f32,
        qx: f32,
        qy: f32,
        qz: f32,
        screen_quarter_turns: u8,
    ) -> Self {
        if !valid
            || !timestamp_ns.is_positive()
            || !qw.is_finite()
            || !qx.is_finite()
            || !qy.is_finite()
            || !qz.is_finite()
            || screen_quarter_turns > 3
        {
            return Self::invalid();
        }
        let norm = (qw * qw + qx * qx + qy * qy + qz * qz).sqrt();
        if norm <= 0.000_001 || !norm.is_finite() {
            return Self::invalid();
        }
        Self {
            timestamp_ns,
            valid: true,
            qw: qw / norm,
            qx: qx / norm,
            qy: qy / norm,
            qz: qz / norm,
            screen_quarter_turns,
        }
    }

    fn invalid() -> Self {
        Self {
            timestamp_ns: 0,
            valid: false,
            qw: 1.0,
            qx: 0.0,
            qy: 0.0,
            qz: 0.0,
            screen_quarter_turns: 0,
        }
    }

    fn pose(self) -> Option<ScreenMotionPose> {
        self.valid.then_some(ScreenMotionPose {
            quaternion: MotionQuaternion {
                w: self.qw,
                x: self.qx,
                y: self.qy,
                z: self.qz,
            },
            screen_frame: screen_frame_quaternion(self.screen_quarter_turns),
        })
    }

    #[cfg(test)]
    fn quaternion(self) -> Option<MotionQuaternion> {
        self.pose().map(|pose| pose.quaternion)
    }
}

#[derive(Clone, Copy, Debug)]
struct ScreenMotionPose {
    quaternion: MotionQuaternion,
    screen_frame: MotionQuaternion,
}

struct MotionSampleSlots {
    timestamp_ns: [AtomicU64; 2],
    valid: [AtomicBool; 2],
    qw: [AtomicU32; 2],
    qx: [AtomicU32; 2],
    qy: [AtomicU32; 2],
    qz: [AtomicU32; 2],
    screen_quarter_turns: [AtomicU32; 2],
    generation: AtomicU32,
}

impl MotionSampleSlots {
    fn new() -> Self {
        Self {
            timestamp_ns: std::array::from_fn(|_| AtomicU64::new(0)),
            valid: std::array::from_fn(|_| AtomicBool::new(false)),
            qw: std::array::from_fn(|_| AtomicU32::new(1.0f32.to_bits())),
            qx: std::array::from_fn(|_| AtomicU32::new(0.0f32.to_bits())),
            qy: std::array::from_fn(|_| AtomicU32::new(0.0f32.to_bits())),
            qz: std::array::from_fn(|_| AtomicU32::new(0.0f32.to_bits())),
            screen_quarter_turns: std::array::from_fn(|_| AtomicU32::new(0)),
            generation: AtomicU32::new(0),
        }
    }

    fn write(&self, sample: NeutralMotionSample) {
        let next_generation = self.generation.load(Ordering::Relaxed).wrapping_add(1);
        let slot = (next_generation & 1) as usize;
        self.timestamp_ns[slot].store(sample.timestamp_ns as u64, Ordering::Relaxed);
        self.valid[slot].store(sample.valid, Ordering::Relaxed);
        self.qw[slot].store(sample.qw.to_bits(), Ordering::Relaxed);
        self.qx[slot].store(sample.qx.to_bits(), Ordering::Relaxed);
        self.qy[slot].store(sample.qy.to_bits(), Ordering::Relaxed);
        self.qz[slot].store(sample.qz.to_bits(), Ordering::Relaxed);
        self.screen_quarter_turns[slot]
            .store(u32::from(sample.screen_quarter_turns), Ordering::Relaxed);
        self.generation.store(next_generation, Ordering::Release);
    }

    fn read_latest(&self) -> NeutralMotionSample {
        let generation = self.generation.load(Ordering::Acquire);
        let slot = (generation & 1) as usize;
        NeutralMotionSample::new(
            self.timestamp_ns[slot].load(Ordering::Relaxed) as i64,
            self.valid[slot].load(Ordering::Relaxed),
            f32::from_bits(self.qw[slot].load(Ordering::Relaxed)),
            f32::from_bits(self.qx[slot].load(Ordering::Relaxed)),
            f32::from_bits(self.qy[slot].load(Ordering::Relaxed)),
            f32::from_bits(self.qz[slot].load(Ordering::Relaxed)),
            self.screen_quarter_turns[slot].load(Ordering::Relaxed) as u8,
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct MotionQuaternion {
    w: f32,
    x: f32,
    y: f32,
    z: f32,
}

impl MotionQuaternion {
    fn conjugate(self) -> Self {
        Self {
            w: self.w,
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }

    fn mul(self, rhs: Self) -> Self {
        Self {
            w: self.w * rhs.w - self.x * rhs.x - self.y * rhs.y - self.z * rhs.z,
            x: self.w * rhs.x + self.x * rhs.w + self.y * rhs.z - self.z * rhs.y,
            y: self.w * rhs.y - self.x * rhs.z + self.y * rhs.w + self.z * rhs.x,
            z: self.w * rhs.z + self.x * rhs.y - self.y * rhs.x + self.z * rhs.w,
        }
    }

    fn euler(self) -> (f32, f32, f32) {
        let roll = (2.0 * (self.w * self.x + self.y * self.z))
            .atan2(1.0 - 2.0 * (self.x * self.x + self.y * self.y));
        let pitch_sin = (2.0 * (self.w * self.y - self.z * self.x)).clamp(-1.0, 1.0);
        let pitch = pitch_sin.asin();
        let yaw = (2.0 * (self.w * self.z + self.x * self.y))
            .atan2(1.0 - 2.0 * (self.y * self.y + self.z * self.z));
        (roll, pitch, yaw)
    }
}

fn screen_frame_quaternion(quarter_turns: u8) -> MotionQuaternion {
    let angle = f32::from(quarter_turns % 4) * std::f32::consts::FRAC_PI_2;
    let (sin, cos) = (angle * 0.5).sin_cos();
    MotionQuaternion {
        w: cos,
        x: 0.0,
        y: 0.0,
        z: sin,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MotionGestures {
    upward_pitch: f32,
    left_roll: f32,
    right_roll: f32,
    left_yaw: f32,
    right_yaw: f32,
}

impl MotionGestures {
    fn neutral() -> Self {
        Self {
            upward_pitch: 0.0,
            left_roll: 0.0,
            right_roll: 0.0,
            left_yaw: 0.0,
            right_yaw: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MotionExpressionControls {
    arousal: f32,
    /// The Blue Axis position (dimensionless axis-units in [-1, +1]; 0 = the
    /// 12-TET rest). Roll drives this; the kernel turns it into the per-note
    /// blues bend.
    blue_axis: f32,
    motion_vibrato_intensity: f32,
    tremolo_intensity: f32,
}

impl MotionExpressionControls {
    fn neutral() -> Self {
        Self {
            arousal: 0.0,
            blue_axis: 0.0,
            motion_vibrato_intensity: 0.0,
            tremolo_intensity: 0.0,
        }
    }

    /// The motion values as the expression a note record carries.
    fn expression(self) -> melo_api::ExpressionSnapshotDto {
        melo_api::ExpressionSnapshotDto {
            arousal: self.arousal,
            blue_axis: self.blue_axis,
            motion_vibrato_intensity: self.motion_vibrato_intensity,
            tremolo_intensity: self.tremolo_intensity,
        }
    }

    fn close_to(self, other: Self) -> bool {
        (self.arousal - other.arousal).abs() <= MOTION_CONTROL_EPSILON
            && (self.blue_axis - other.blue_axis).abs() <= MOTION_CONTROL_EPSILON
            && (self.motion_vibrato_intensity - other.motion_vibrato_intensity).abs()
                <= MOTION_CONTROL_EPSILON
            && (self.tremolo_intensity - other.tremolo_intensity).abs() <= MOTION_CONTROL_EPSILON
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MotionAxisSwitches {
    arousal: bool,
    vibrato: bool,
    tremolo: bool,
}

impl MotionAxisSwitches {
    fn all_active() -> Self {
        Self {
            arousal: true,
            vibrato: true,
            tremolo: true,
        }
    }

    #[cfg(test)]
    fn all_inactive() -> Self {
        Self {
            arousal: false,
            vibrato: false,
            tremolo: false,
        }
    }
}

struct MotionExpressionRouter;

impl MotionExpressionRouter {
    fn route(gestures: MotionGestures, axes: MotionAxisSwitches) -> MotionExpressionControls {
        MotionExpressionControls {
            arousal: if axes.arousal {
                gestures.upward_pitch
            } else {
                0.0
            },
            // Roll IS the Blue Axis: one bipolar control. Leftward Roll
            // (negative) reaches the Left / Far-Left JI landings, rightward Roll
            // (positive) the Near / Mid / Far-Right ones; rest is the 12-TET
            // center. Not gated by a switch — Roll is always the Blue Axis.
            blue_axis: gestures.right_roll - gestures.left_roll,
            // Tremolo and vibrato intensity moved off Roll onto Yaw
            // (recorded-default handedness, owner-flippable by ear): rightward
            // Yaw drives vibrato, leftward Yaw drives tremolo. Yaw's drift is
            // acceptable here because intensity is not pitch-critical.
            motion_vibrato_intensity: if axes.vibrato {
                gestures.right_yaw
            } else {
                0.0
            },
            tremolo_intensity: if axes.tremolo { gestures.left_yaw } else { 0.0 },
        }
    }
}

struct MotionExpressionTracker {
    rest: Option<ScreenMotionPose>,
    pending_rest: bool,
    last_gestures: MotionGestures,
}

impl MotionExpressionTracker {
    fn new() -> Self {
        Self {
            rest: None,
            pending_rest: false,
            last_gestures: MotionGestures::neutral(),
        }
    }

    fn accepted_note(&mut self, sample: NeutralMotionSample) -> MotionGestures {
        if self.rest.is_none() {
            if let Some(rest) = sample.pose() {
                self.rest = Some(rest);
                self.pending_rest = false;
            } else {
                self.pending_rest = true;
            }
        }
        self.last_gestures = MotionGestures::neutral();
        self.last_gestures
    }

    fn extract(&mut self, sample: NeutralMotionSample, shift_active: bool) -> MotionGestures {
        if shift_active {
            self.last_gestures = MotionGestures::neutral();
            return self.last_gestures;
        }
        let Some(current) = sample.pose() else {
            self.last_gestures = MotionGestures::neutral();
            return self.last_gestures;
        };
        let Some(rest) = self.rest else {
            if self.pending_rest {
                self.rest = Some(current);
                self.pending_rest = false;
            }
            self.last_gestures = MotionGestures::neutral();
            return self.last_gestures;
        };
        let relative = rest.quaternion.conjugate().mul(current.quaternion);
        let relative = current
            .screen_frame
            .conjugate()
            .mul(relative)
            .mul(current.screen_frame);
        // `relative` is already in the user's SCREEN frame (the screen_frame
        // transform above undoes the device's physical orientation using the
        // sample's screenQuarterTurns), so these axes stay fixed to the user
        // across portrait/landscape reorientation. In that screen frame the
        // sensor's euler components correspond to the user's gestures one slot
        // over (confirmed by feel on the unfolded Z-Fold, 2026-07-24):
        //   user bow (Pitch)  = rotation about screen-x = euler roll   → Arousal
        //   user lean (Roll)  = rotation about screen-z = euler yaw     → Blue Axis
        //   user swivel (Yaw) = rotation about screen-y = euler pitch   → tremolo/vibrato
        let (device_roll, device_pitch, device_yaw) = relative.euler();
        let bow = MOTION_BOW_SIGN * device_roll;
        let lean = MOTION_LEAN_SIGN * device_yaw;
        let swivel = MOTION_SWIVEL_SIGN * device_pitch;
        self.last_gestures = MotionGestures {
            upward_pitch: positive_axis(bow),
            left_roll: positive_axis(-lean),
            right_roll: positive_axis(lean),
            left_yaw: positive_axis(-swivel),
            right_yaw: positive_axis(swivel),
        };
        self.last_gestures
    }

    fn reset_expression(&mut self) {
        self.rest = None;
        self.pending_rest = false;
        self.last_gestures = MotionGestures::neutral();
    }

    #[cfg(test)]
    fn last_gestures(&self) -> MotionGestures {
        self.last_gestures
    }
}

fn positive_axis(angle: f32) -> f32 {
    if angle <= MOTION_DEAD_ZONE_RAD {
        0.0
    } else {
        (angle / MOTION_CONTROL_RANGE_RAD).clamp(0.0, 1.0)
    }
}

#[cfg(feature = "jammer-debug-param-bridge")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BridgeStatus {
    Ok = 0,
    BadHandle = 1,
    BadId = 2,
    BadValue = 3,
    QueueFull = 4,
    Unsupported = 5,
    InternalError = 6,
}

#[cfg(feature = "jammer-debug-param-bridge")]
impl BridgeStatus {
    fn code(self) -> i32 {
        self as i32
    }
}

#[cfg(feature = "jammer-debug-param-bridge")]
#[derive(Clone, Copy, Debug, PartialEq)]
enum LiveControlCmd {
    ParamF32 { schema_idx: usize, value: f32 },
    ParamBool { bool_idx: usize, value: bool },
    TuningSnapshot,
}

#[cfg(feature = "jammer-debug-param-bridge")]
fn encode_live_control(cmd: LiveControlCmd) -> u64 {
    match cmd {
        LiveControlCmd::ParamF32 { schema_idx, value } => {
            (LIVE_CONTROL_KIND_PARAM_F32 << 48)
                | ((schema_idx as u64) << 32)
                | u64::from(value.to_bits())
        }
        LiveControlCmd::ParamBool { bool_idx, value } => {
            (LIVE_CONTROL_KIND_PARAM_BOOL << 48) | ((bool_idx as u64) << 32) | u64::from(value)
        }
        LiveControlCmd::TuningSnapshot => LIVE_CONTROL_KIND_TUNING_SNAPSHOT << 48,
    }
}

#[cfg(feature = "jammer-debug-param-bridge")]
fn decode_live_control(raw: u64) -> Option<LiveControlCmd> {
    let kind = (raw >> 48) & 0xffff;
    let schema_idx = ((raw >> 32) & 0xffff) as usize;
    let low = (raw & 0xffff_ffff) as u32;
    match kind {
        LIVE_CONTROL_KIND_PARAM_F32 => Some(LiveControlCmd::ParamF32 {
            schema_idx,
            value: f32::from_bits(low),
        }),
        LIVE_CONTROL_KIND_PARAM_BOOL => Some(LiveControlCmd::ParamBool {
            bool_idx: schema_idx,
            value: (low & 1) != 0,
        }),
        LIVE_CONTROL_KIND_TUNING_SNAPSHOT => Some(LiveControlCmd::TuningSnapshot),
        _ => None,
    }
}

#[cfg(feature = "jammer-debug-param-bridge")]
struct LiveControlRing {
    cells: [AtomicU64; CMD_RING_CAPACITY],
    head: AtomicUsize,
    tail: AtomicUsize,
}

#[cfg(feature = "jammer-debug-param-bridge")]
impl LiveControlRing {
    fn new() -> Self {
        Self {
            cells: std::array::from_fn(|_| AtomicU64::new(0)),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    fn push(&self, cmd: LiveControlCmd) -> bool {
        let tail = self.tail.load(Ordering::Relaxed);
        let next_tail = Self::advance(tail);
        if next_tail == self.head.load(Ordering::Acquire) {
            return false;
        }
        self.cells[tail].store(encode_live_control(cmd), Ordering::Relaxed);
        self.tail.store(next_tail, Ordering::Release);
        true
    }

    fn pop(&self) -> Option<LiveControlCmd> {
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        let raw = self.cells[head].load(Ordering::Relaxed);
        self.head.store(Self::advance(head), Ordering::Release);
        decode_live_control(raw)
    }

    fn advance(index: usize) -> usize {
        (index + 1) % CMD_RING_CAPACITY
    }
}

#[cfg(feature = "jammer-debug-param-bridge")]
#[derive(Clone, Copy, Debug, PartialEq)]
struct TuningSnapshot {
    temperament_idx: u32,
    generator_cents: f32,
    period_cents: f32,
    reference_tone: f32,
    prime_limit: f32,
    tone_diamond_x: f32,
    tone_diamond_y: f32,
}

/// The generator, period and Reference Pitch frequency of a new staff, as
/// `melo-api` states them: the staff the Kernel builds from its default
/// configuration and its default reference (Re0 = D4 at concert pitch).
#[cfg(any(test, target_os = "ios", feature = "jammer-debug-param-bridge"))]
fn new_staff_tuning() -> Result<(f32, f32, f32), String> {
    let configuration = melo_api::melo_staff_default_configuration_v3_json()?;
    let reference = melo_api::melo_staff_default_reference_timeline_v1_json()?;
    let start = r#"{"numerator":0,"denominator":1}"#;
    let request = melo_api::melo_staff_request_v3_json(
        &format!(r#"[{{"at":{start},"configuration":{configuration}}}]"#),
        &reference,
        start,
    )?;
    let metrics: serde_json::Value =
        serde_json::from_str(&melo_api::melo_staff_state_v1_staff_metrics_json(&request)?)
            .map_err(|error| error.to_string())?;
    let number = |name: &str| {
        metrics[name]
            .as_f64()
            .map(|value| value as f32)
            .ok_or_else(|| format!("the staff metrics state no {name}"))
    };
    Ok((number("generator_cents")?, number("period_cents")?, number("reference_frequency_hz")?))
}

#[cfg(feature = "jammer-debug-param-bridge")]
impl Default for TuningSnapshot {
    fn default() -> Self {
        let (generator_cents, period_cents, reference_tone) =
            new_staff_tuning().expect("melo-api states a new staff's tuning");
        Self {
            temperament_idx: DEFAULT_TEMPERAMENT_INDEX,
            generator_cents,
            period_cents,
            reference_tone,
            prime_limit: 2.0,
            tone_diamond_x: 0.0,
            tone_diamond_y: 0.0,
        }
    }
}

#[cfg(feature = "jammer-debug-param-bridge")]
struct AtomicTuningSlots {
    slots: [[AtomicU32; TUNING_SLOT_LEN]; 2],
    generation: AtomicU32,
}

#[cfg(feature = "jammer-debug-param-bridge")]
impl AtomicTuningSlots {
    fn new(default: TuningSnapshot) -> Self {
        let slots = std::array::from_fn(|_| {
            [
                AtomicU32::new(default.temperament_idx),
                AtomicU32::new(default.generator_cents.to_bits()),
                AtomicU32::new(default.period_cents.to_bits()),
                AtomicU32::new(default.reference_tone.to_bits()),
                AtomicU32::new(default.prime_limit.to_bits()),
                AtomicU32::new(default.tone_diamond_x.to_bits()),
                AtomicU32::new(default.tone_diamond_y.to_bits()),
            ]
        });
        Self {
            slots,
            generation: AtomicU32::new(0),
        }
    }

    fn write_next(&self, snapshot: TuningSnapshot) -> u32 {
        let next_generation = self.generation.load(Ordering::Relaxed).wrapping_add(1);
        let slot = (next_generation & 1) as usize;
        self.slots[slot][0].store(snapshot.temperament_idx, Ordering::Relaxed);
        self.slots[slot][1].store(snapshot.generator_cents.to_bits(), Ordering::Relaxed);
        self.slots[slot][2].store(snapshot.period_cents.to_bits(), Ordering::Relaxed);
        self.slots[slot][3].store(snapshot.reference_tone.to_bits(), Ordering::Relaxed);
        self.slots[slot][4].store(snapshot.prime_limit.to_bits(), Ordering::Relaxed);
        self.slots[slot][5].store(snapshot.tone_diamond_x.to_bits(), Ordering::Relaxed);
        self.slots[slot][6].store(snapshot.tone_diamond_y.to_bits(), Ordering::Relaxed);
        self.generation.store(next_generation, Ordering::Release);
        next_generation
    }

    fn read_latest(&self) -> (u32, TuningSnapshot) {
        let generation = self.generation.load(Ordering::Acquire);
        let slot = (generation & 1) as usize;
        (
            generation,
            TuningSnapshot {
                temperament_idx: self.slots[slot][0].load(Ordering::Relaxed),
                generator_cents: f32::from_bits(self.slots[slot][1].load(Ordering::Relaxed)),
                period_cents: f32::from_bits(self.slots[slot][2].load(Ordering::Relaxed)),
                reference_tone: f32::from_bits(self.slots[slot][3].load(Ordering::Relaxed)),
                prime_limit: f32::from_bits(self.slots[slot][4].load(Ordering::Relaxed)),
                tone_diamond_x: f32::from_bits(self.slots[slot][5].load(Ordering::Relaxed)),
                tone_diamond_y: f32::from_bits(self.slots[slot][6].load(Ordering::Relaxed)),
            },
        )
    }
}

/// What the debug bridge's snapshot reports: the stated values, as the
/// callback last published them.
#[cfg(feature = "jammer-debug-param-bridge")]
struct BridgeStateCache {
    params: [AtomicU32; LIVE_PARAM_LEN],
    bools: [AtomicBool; BOOL_PARAM_IDS.len()],
    stated_published: AtomicBool,
    tuning: AtomicTuningSlots,
}

#[cfg(feature = "jammer-debug-param-bridge")]
impl BridgeStateCache {
    fn new() -> Self {
        Self {
            // Unknown until the callback states them.
            params: std::array::from_fn(|_| AtomicU32::new(f32::NAN.to_bits())),
            bools: std::array::from_fn(|_| AtomicBool::new(false)),
            stated_published: AtomicBool::new(false),
            tuning: AtomicTuningSlots::new(TuningSnapshot::default()),
        }
    }

    /// Reports the stated tuning and the stated arousal. Called on the
    /// callback when the cache is first used and at every change of tuning:
    /// atomic stores alone.
    fn publish_stated(&self, stated: &StatedTuning, arousal: f32) {
        let tuning = stated.state().tuning;
        let temperament_idx = find_name_index(TEMPERAMENT_NAMES, stated.temperament_name()).map_or(DEFAULT_TEMPERAMENT_INDEX, |index| index as u32);
        self.store_tuning_snapshot(TuningSnapshot {
            temperament_idx,
            generator_cents: tuning.generator_cents as f32,
            period_cents: tuning.period_cents as f32,
            reference_tone: tuning.reference_tone_hz as f32,
            prime_limit: stated.prime_limit_code(),
            tone_diamond_x: tuning.tone_diamond_x,
            tone_diamond_y: tuning.tone_diamond_y,
        });
        self.store_param_f32(AROUSAL_PARAM_INDEX, arousal);
        self.stated_published.store(true, Ordering::Release);
    }

    fn store_param_f32(&self, schema_idx: usize, value: f32) {
        if let Some(cell) = self.params.get(schema_idx) {
            cell.store(value.to_bits(), Ordering::Release);
        }
    }

    fn store_param_bool(&self, bool_idx: usize, value: bool) {
        if let Some(cell) = self.bools.get(bool_idx) {
            cell.store(value, Ordering::Release);
        }
    }

    fn store_tuning_snapshot(&self, snapshot: TuningSnapshot) {
        self.tuning.write_next(snapshot);
        for (id, value) in [
            ("tuning.generator_cents", snapshot.generator_cents),
            ("tuning.period_cents", snapshot.period_cents),
            ("tuning.reference_tone", snapshot.reference_tone),
            ("tuning.prime_limit", snapshot.prime_limit),
            ("tuning.tone_diamond.x", snapshot.tone_diamond_x),
            ("tuning.tone_diamond.y", snapshot.tone_diamond_y),
        ] {
            if let Some(index) = LIVE_PARAM.iter().position(|candidate| *candidate == id) {
                self.store_param_f32(index, value);
            }
        }
    }
}

/// The tuning the performance is at and the number of its last record, kept
/// for a stream that starts again with no new preparation (`stream_core`),
/// so that stopping and starting the sound undoes nothing the jammist did.
/// Threads: while a stream runs, its callback is the only writer (the
/// tuning at every change of tuning, the number once a block, each an
/// atomic store); the control thread reads it only while no stream runs
/// (in `start`, before the next stream opens) and clears it when a new
/// preparation replaces the performance. Nothing here locks or waits.
struct PerformanceTuning {
    tuning_held: AtomicBool,
    /// Period, generator and Reference Pitch, as f64 bits.
    numbers: [AtomicU64; 3],
    /// The Tone Diamond point, as f32 bits.
    tone_diamond: [AtomicU32; 2],
    /// The stated prime-limit code (the debug bridge can change it), as f32 bits.
    prime_limit_code: AtomicU32,
    sequence_held: AtomicBool,
    sequence: AtomicU64,
}

/// What a restart takes from [`PerformanceTuning`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct HeldPerformance {
    tuning: Option<(melo_api::DtTuningDto, f32)>,
    sequence: Option<u64>,
}

impl PerformanceTuning {
    fn new() -> Self {
        Self {
            tuning_held: AtomicBool::new(false),
            numbers: std::array::from_fn(|_| AtomicU64::new(0)),
            tone_diamond: std::array::from_fn(|_| AtomicU32::new(0)),
            prime_limit_code: AtomicU32::new(0),
            sequence_held: AtomicBool::new(false),
            sequence: AtomicU64::new(0),
        }
    }

    /// Callback: the tuning the performance is now at.
    fn hold_tuning(&self, tuning: melo_api::DtTuningDto, prime_limit_code: f32) {
        for (slot, value) in self.numbers.iter().zip([tuning.period_cents, tuning.generator_cents, tuning.reference_tone_hz]) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
        for (slot, value) in self.tone_diamond.iter().zip([tuning.tone_diamond_x, tuning.tone_diamond_y]) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
        self.prime_limit_code.store(prime_limit_code.to_bits(), Ordering::Relaxed);
        self.tuning_held.store(true, Ordering::Release);
    }

    /// Callback: the number of the performance's last record.
    fn hold_sequence(&self, sequence: u64) {
        self.sequence.store(sequence, Ordering::Relaxed);
        self.sequence_held.store(true, Ordering::Release);
    }

    /// Control thread, no stream running.
    fn held(&self) -> HeldPerformance {
        let tuning = self.tuning_held.load(Ordering::Acquire).then(|| {
            let [period_cents, generator_cents, reference_tone_hz] = self.numbers.each_ref().map(|slot| f64::from_bits(slot.load(Ordering::Relaxed)));
            let [tone_diamond_x, tone_diamond_y] = self.tone_diamond.each_ref().map(|slot| f32::from_bits(slot.load(Ordering::Relaxed)));
            let tuning = melo_api::DtTuningDto { period_cents, generator_cents, reference_tone_hz, tone_diamond_x, tone_diamond_y };
            (tuning, f32::from_bits(self.prime_limit_code.load(Ordering::Relaxed)))
        });
        let sequence = self.sequence_held.load(Ordering::Acquire).then(|| self.sequence.load(Ordering::Relaxed));
        HeldPerformance { tuning, sequence }
    }

    /// Control thread, no stream running: a new preparation starts afresh.
    fn forget(&self) {
        self.tuning_held.store(false, Ordering::Release);
        self.sequence_held.store(false, Ordering::Release);
    }
}

struct AudioSharedControl {
    queue: AudioCmdRing,
    performance: crate::performance_ring::PerformanceRing,
    /// Whether a MIDI port output is open. While it is, the audio thread
    /// also records each note event in `port_events`, which that output drains.
    port_active: AtomicBool,
    port_events: crate::performance_ring::PerformanceRing,
    continuous: crate::continuous_state::ContinuousStateMailbox,
    /// Whether a hosted synthesizer is open. While it is, the audio thread
    /// also records each note event in `hosted_events`, which that output
    /// drains, and the output stream plays that synthesizer's frames. While
    /// none is open the stream plays silence. Each note's record, with its
    /// sounding pitch, comes from the stated tuning state. The queue is
    /// apart from the MIDI port's: the two outputs are independent and may
    /// both receive the same performance.
    hosted_active: AtomicBool,
    hosted_events: crate::performance_ring::PerformanceRing,
    /// The hosted synthesizer's audio, which the app's hosted thread pushes
    /// and the output stream plays.
    hosted_audio: crate::hosted_audio::HostedAudioRing,
    /// Which opening's release was asked for and is not yet acted on: that
    /// opening's count (see `hosted_openings`), or 0 for none. The audio
    /// thread then ends every note, so that a touch still held sounds
    /// nothing in the next synthesizer, and no longer records for the hosted
    /// output. A release of an opening that is no longer the current one
    /// changes nothing.
    hosted_released_opening: AtomicU64,
    /// Counts the openings of a hosted synthesizer, each before any other
    /// store of that opening; the callback reads it to tell an opening made
    /// while it acts on a release (see `render_frames`).
    hosted_openings: AtomicU64,
    /// How many notes the hosted synthesizer last opened states it sounds at
    /// once (`hosted_synth::JammerHostedSynth::voice_count`: the count its
    /// receiver profile states, 16 for MeloPresto Synth and 32 for MeloPresto
    /// Singer), or 0 when its profile states none. Each opening writes it before it sets `hosted_active`,
    /// and it is read only while `hosted_active` is set: with that many
    /// notes held the audio thread ends the oldest explicitly before the
    /// next starts.
    hosted_voices: AtomicUsize,
    /// Set when the hosted synthesizer needs the stated tuning
    /// (MeloPresto Support's stated state): the audio thread records it in
    /// `hosted_events` at its next block.
    hosted_wants_tuning: AtomicBool,
    /// New coherent continuous state, or a paced value still waiting to be sent.
    hosted_continuous_changed: AtomicBool,
    hosted_accepts_continuous: AtomicBool,
    /// How many times every held note of the hosted synthesizer was ended
    /// because the ring of note events was full; the chooser says so.
    hosted_held_notes_ended: AtomicU64,
    performance_revision: AtomicU64,
    /// What a stream that starts again with no new preparation takes up.
    performance_tuning: PerformanceTuning,
    performance_fence_ns: AtomicU64,
    atomic_all_off: AtomicBool,
    atomic_silence_now: AtomicBool,
    motion: MotionSampleSlots,
    shift_active: AtomicBool,
    dropped_note_ons: AtomicU64,
    escalated_note_offs: AtomicU64,
    /// Current semantic motion values as f32 bits, published for
    /// platform-owned real-time export transport adapters.
    published_motion: [AtomicU32; 4],
    /// Whether the UI should run its Blue Axis cue: a Blue Note is held and
    /// the axis is at or very close to a just-intonation landing.
    published_blue_axis_cue: AtomicBool,
    /// The pitch name the Reference Pitch carries now; the UI reads it to
    /// name the pitch on each note-button during a key change.
    reference: crate::reference_identity::ReferenceIdentity,
    /// The lesson click the app asked for; the callback takes it and plays
    /// it. It is no note: nothing of it is recorded or sent anywhere.
    lesson_click: LessonClickRequest,
    #[cfg(feature = "jammer-debug-param-bridge")]
    live_control: LiveControlRing,
    #[cfg(feature = "jammer-debug-param-bridge")]
    pending_tuning: AtomicTuningSlots,
    #[cfg(feature = "jammer-debug-param-bridge")]
    bridge_cache: BridgeStateCache,
}

/// Turns the note events recorded for an open MIDI port output into the byte
/// packets to send, in order, as a JSON list of byte lists.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn midi_port_take_json(control: &AudioSharedControl, port: &mut crate::midi_port::JammerMidiPort) -> String {
    let state = control.continuous.read();
    let mut packets = port.take_preceding_packets();
    while let Some(captured) = control.port_events.pop() {
        packets.extend(port.packets_for(&captured.event));
    }
    if control.port_events.overflow.swap(false, Ordering::AcqRel) {
        // A lost lifecycle event might be a release; no held voice survives it.
        packets.extend(port.release_all());
    }
    packets.extend(port.continuous_at(state.as_ref(), crate::hosted_audio::now_ns()));
    crate::midi_port::packets_json(&packets).to_string()
}

/// Turns the note events recorded for an open hosted synthesizer into UMP
/// (Universal MIDI Packet) packets and writes as many whole packets as fit
/// into `words`, in order; the rest wait for the next call. Returns how many
/// values it wrote (the layout is `hosted_synth::write_packets`'s).
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn hosted_synth_take_words(
    control: &AudioSharedControl,
    synth: &mut crate::hosted_synth::JammerHostedSynth,
    words: &mut [i32],
) -> usize {
    control.hosted_continuous_changed.swap(false, Ordering::AcqRel);
    // Read first: the snapshot can lag the events drained below, but cannot
    // overtake them. A lagging state is retried after the next callback.
    let continuous = control.continuous.read();
    while let Some(captured) = control.hosted_events.pop() {
        synth.queue_recorded(&captured.event, captured.tuning);
    }
    if control.hosted_events.overflow.swap(false, Ordering::AcqRel) {
        synth.queue_release_all();
        control.hosted_held_notes_ended.fetch_add(1, Ordering::AcqRel);
        control.hosted_wants_tuning.store(true, Ordering::Release);
    }
    if control.hosted_accepts_continuous.load(Ordering::Acquire) {
        if let Some(state) = continuous {
            synth.offer_continuous(&state);
        }
    }
    let written = synth.take_into(words);
    if synth.has_pending_continuous() {
        control.hosted_continuous_changed.store(true, Ordering::Release);
    }
    written
}

/// The engine's one hosted synthesizer output, and which opening of it is
/// current. The app gives each opening a serial number and names it in every
/// later call: a call that names another opening does nothing. So a thread of
/// the app that still finishes with one synthesizer can never take the
/// packets of the next one, release it or close it.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
#[derive(Default)]
struct HostedSynthSlot {
    synth: Option<crate::hosted_synth::JammerHostedSynth>,
    serial: u64,
    /// Whether the release of the current opening has been asked for.
    release_requested: bool,
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
impl HostedSynthSlot {
    /// Makes `synth` the current opening, under the serial number the app
    /// gives it. From here on the stream plays its frames and its notes are
    /// recorded for it.
    fn open(&mut self, control: &AudioSharedControl, serial: u64, synth: crate::hosted_synth::JammerHostedSynth) {
        while control.hosted_events.pop().is_some() {}
        // A full ring belongs to the earlier opening: it ends nothing in this one.
        control.hosted_events.overflow.store(false, Ordering::Release);
        // No frame an earlier opening pushed is played after this one opens;
        // what it queued is faded out.
        control.hosted_audio.open(serial);
        let voices = synth.voice_count().map_or(0, |count| count as usize);
        self.synth = Some(synth);
        self.serial = serial;
        self.release_requested = false;
        // Counted first, so that a callback acting on a release meanwhile sees it after it clears the flag.
        control.hosted_openings.fetch_add(1, Ordering::SeqCst);
        // A release still waiting was an earlier opening's; the callback would pass it over anyway.
        control.hosted_released_opening.store(0, Ordering::SeqCst);
        control.hosted_voices.store(voices, Ordering::SeqCst);
        control.hosted_accepts_continuous.store(true, Ordering::SeqCst);
        control.hosted_continuous_changed.store(true, Ordering::SeqCst);
        control.hosted_wants_tuning.store(true, Ordering::SeqCst);
        control.hosted_active.store(true, Ordering::SeqCst);
    }

    /// Another stated state was prepared: the open synthesizer is told, and
    /// the audio thread states the tuning it then sounds.
    fn prepared(&mut self, control: &AudioSharedControl, stated: &melo_api::DtSnapshotDto) {
        if let Some(synth) = self.synth.as_mut() {
            // What the stream recorded before it stopped belongs to the state it sounded.
            while let Some(captured) = control.hosted_events.pop() {
                synth.queue_recorded(&captured.event, captured.tuning);
            }
            if synth.restate(stated.clone()).is_ok() {
                synth.discard_continuous_through(control.continuous.revision());
                control.hosted_wants_tuning.store(true, Ordering::Release);
            }
        }
    }

    fn current(&mut self, serial: u64) -> Option<&mut crate::hosted_synth::JammerHostedSynth> {
        if serial == self.serial { self.synth.as_mut() } else { None }
    }

    /// Writes the packets for the notes played since the last call into `words`.
    fn take(&mut self, control: &AudioSharedControl, serial: u64, words: &mut [i32]) -> usize {
        match self.current(serial) {
            Some(synth) => hosted_synth_take_words(control, synth, words),
            None => 0,
        }
    }

    /// Ends the hosted synthesizer's part in the performance: the release of
    /// every note it still holds is queued behind the packets not yet taken,
    /// which the app takes before it closes, and the audio thread ends every
    /// note and records no more for it.
    fn release(&mut self, control: &AudioSharedControl, serial: u64) {
        let Some(synth) = self.current(serial) else { return };
        while let Some(captured) = control.hosted_events.pop() {
            synth.queue(&captured.event);
        }
        synth.queue_release_all();
        self.release_requested = true;
        // A moving phone hands nothing more over to a released synthesizer.
        control.hosted_accepts_continuous.store(false, Ordering::Release);
        control.hosted_continuous_changed.store(false, Ordering::Release);
        control.release_hosted();
    }

    /// Closes the output. Returns how many notes were left out because the
    /// receiver had no free channel. The release is asked for here only when
    /// none was asked for since the opening: a second one would end a note
    /// the jammist played after the audio thread acted on the first.
    fn close(&mut self, control: &AudioSharedControl, serial: u64) -> u64 {
        if serial != self.serial {
            return 0;
        }
        let Some(synth) = self.synth.take() else { return 0 };
        // What it queued is faded out, and nothing it pushes later is queued.
        control.hosted_audio.close();
        if !self.release_requested {
            self.release_requested = true;
            control.release_hosted();
        }
        while control.hosted_events.pop().is_some() {}
        control.hosted_events.overflow.store(false, Ordering::Release);
        control.hosted_accepts_continuous.store(false, Ordering::Release);
        control.hosted_continuous_changed.store(false, Ordering::Release);
        synth.omitted_notes()
    }
}

/// The hosted thread's own way into the engine: the slot of the hosted
/// synthesizer behind a lock of its own, which only short calls hold (an
/// opening, a release, a close, a take of words), and the ring and the note
/// queue, which take no lock. The app holds one per hosted output through a
/// counted reference, so a late thread of an earlier opening reaches only
/// memory that still exists, and its serial lets it change nothing.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) struct HostedChannel {
    control: std::sync::Arc<AudioSharedControl>,
    slot: Mutex<HostedSynthSlot>,
    /// Set when the slot may still hold words to hand over: a take that wrote
    /// some, or a release. While it is clear and no note waits, a take
    /// returns at once without the lock.
    words_waiting: AtomicBool,
}

/// What the hosted thread is told by [`HostedChannel::await_demand`], packed
/// into one value for the app: the kind in bits 56 to 59, a waiting note in
/// bit 55, the frames the stream's last callback took in bits 24 to 39 and
/// the frames queued in bits 0 to 23.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn pack_demand(demand: crate::hosted_audio::Demand, view: crate::hosted_audio::ProducerView) -> i64 {
    use crate::hosted_audio::Demand;
    let (kind, note) = match demand {
        Demand::Render { note } => (0i64, note),
        Demand::Wait => (1, false),
        Demand::Stalled => (2, false),
        Demand::Gone => (3, false),
        Demand::RateChanged => (4, false),
    };
    (kind << 56) | (i64::from(note) << 55) | ((view.callback.min(0xFFFF) as i64) << 24) | view.queued.min(0xFF_FFFF) as i64
}

#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
impl HostedChannel {
    fn new(control: std::sync::Arc<AudioSharedControl>) -> Self {
        Self { control, slot: Mutex::new(HostedSynthSlot::default()), words_waiting: AtomicBool::new(false) }
    }

    fn slot(&self) -> MutexGuard<'_, HostedSynthSlot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open(&self, serial: u64, synth: crate::hosted_synth::JammerHostedSynth) {
        self.slot().open(&self.control, serial, synth);
        self.words_waiting.store(true, Ordering::Release);
    }

    fn release(&self, serial: u64) {
        self.slot().release(&self.control, serial);
        self.words_waiting.store(true, Ordering::Release);
    }

    fn close(&self, serial: u64) -> u64 {
        self.slot().close(&self.control, serial)
    }

    /// Another stated state was prepared; the
    /// open synthesizer is told (see [`HostedSynthSlot::prepared`]), and the
    /// words that ends its notes wait for the next take.
    fn prepared(&self, stated: &melo_api::DtSnapshotDto) {
        self.slot().prepared(&self.control, stated);
        self.words_waiting.store(true, Ordering::Release);
    }

    /// The opening `serial`'s sound ends now; see [`crate::hosted_audio::HostedAudioRing::end_sound`].
    fn fade_out(&self, serial: u64) {
        self.control.hosted_audio.end_sound(serial);
    }

    /// Writes the packets for the notes played since the last call into
    /// `words`; with none waiting it returns 0 at once, taking no lock.
    fn take(&self, serial: u64, words: &mut [i32]) -> usize {
        // Nothing waits, and no lock is taken, unless a note event, words left
        // over, a full ring of note events, or new motion values for
        // MeloPresto Support wait; each is one atomic load.
        let words_waiting = self.words_waiting.swap(false, Ordering::AcqRel);
        if !self.control.hosted_events.has_pending()
            && !self.control.hosted_events.overflow.load(Ordering::Acquire)
            && !self.control.hosted_continuous_changed.load(Ordering::Acquire)
            && !words_waiting
        {
            return 0;
        }
        let written = self.slot().take(&self.control, serial, words);
        if written > 0 {
            self.words_waiting.store(true, Ordering::Release);
        }
        written
    }

    /// Queues one block rendered at `rate` for the opening `serial`. Returns
    /// where it starts, or why not: -1 not the current opening, -2 another
    /// rate than the stream's, -3 another pusher holds the claim, -4 no room.
    fn play(&self, serial: u64, rate: u32, left: &[f32], right: &[f32]) -> i64 {
        use crate::hosted_audio::PushRefusal;
        match self.control.hosted_audio.push(serial, rate, left, right) {
            Ok(first) => first as i64,
            Err(PushRefusal::Gone) => -1,
            Err(PushRefusal::Rate) => -2,
            Err(PushRefusal::Busy) => -3,
            Err(PushRefusal::Full) => -4,
        }
    }

    /// Waits, at most `timeout_ns`, until the stream wants a block of the
    /// opening `serial` (see [`crate::hosted_audio::demand`]). Woken by each
    /// callback; takes no lock. A stream that has stopped is told once,
    /// with its queue flushed, and then waited on.
    fn await_demand(&self, serial: u64, rate: u32, reserve: u64, block: u64, timeout_ns: u64) -> i64 {
        use crate::hosted_audio::{demand, now_ns, Demand};
        let ring = &self.control.hosted_audio;
        let deadline = now_ns().saturating_add(timeout_ns);
        loop {
            let seen = ring.callbacks();
            let now = now_ns();
            let view = ring.view(serial, rate, now);
            let decided = demand(view, self.control.hosted_events.has_pending(), reserve, block);
            match decided {
                Demand::Wait => {}
                Demand::Stalled => ring.flush_for_stall(serial),
                _ => return pack_demand(decided, view),
            }
            if now >= deadline {
                return pack_demand(decided, view);
            }
            ring.wait_for_callback(seen, (deadline - now).min(10_000_000));
        }
    }

    /// The rate the output stream runs at; 0 before it first started.
    fn stream_rate(&self) -> u32 {
        self.control.hosted_audio.stream_rate()
    }
}

impl AudioSharedControl {
    /// Records a note event for the performance record and, while a MIDI
    /// port output is open, for that output. Audio thread: no allocation.
    fn record_note_event(&self, event: melo_api::ExportEventDto, captured_ns: u64) {
        if self.port_active.load(Ordering::Acquire) {
            self.port_events.push(event, captured_ns);
        }
        if self.hosted_active.load(Ordering::Acquire) {
            self.hosted_events.push(event, captured_ns);
        }
        self.performance.push(event, captured_ns);
    }

    /// Tells each open output (a MIDI port, a hosted synthesizer) that every
    /// note ended at once: all notes off ends every held note without a
    /// note end for each. The performance record is not told here; it is
    /// marked as before. Audio thread: no allocation.
    fn record_all_off_for_outputs(&self, sequence: u64, snapshot_revision: u64) {
        let event = melo_api::ExportEventDto {
            sequence,
            kind: melo_api::ExportEventKindDto::Reset,
            voice_token: None,
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: None,
            snapshot_revision,
        };
        if self.port_active.load(Ordering::Acquire) {
            self.port_events.push(event, 0);
        }
        if self.hosted_active.load(Ordering::Acquire) {
            self.hosted_events.push(event, 0);
        }
    }

    fn new() -> Self {
        Self {
            queue: AudioCmdRing::new(),
            performance: crate::performance_ring::PerformanceRing::new(),
            port_active: AtomicBool::new(false),
            port_events: crate::performance_ring::PerformanceRing::new(),
            continuous: crate::continuous_state::ContinuousStateMailbox::new(),
            hosted_active: AtomicBool::new(false),
            hosted_events: crate::performance_ring::PerformanceRing::new(),
            hosted_audio: crate::hosted_audio::HostedAudioRing::new(),
            hosted_released_opening: AtomicU64::new(0),
            hosted_openings: AtomicU64::new(0),
            hosted_voices: AtomicUsize::new(0),
            hosted_wants_tuning: AtomicBool::new(false),
            hosted_continuous_changed: AtomicBool::new(false),
            hosted_accepts_continuous: AtomicBool::new(false),
            hosted_held_notes_ended: AtomicU64::new(0),
            performance_revision: AtomicU64::new(1),
            performance_tuning: PerformanceTuning::new(),
            performance_fence_ns: AtomicU64::new(0),
            atomic_all_off: AtomicBool::new(false),
            atomic_silence_now: AtomicBool::new(false),
            motion: MotionSampleSlots::new(),
            shift_active: AtomicBool::new(false),
            dropped_note_ons: AtomicU64::new(0),
            escalated_note_offs: AtomicU64::new(0),
            published_motion: std::array::from_fn(|_| AtomicU32::new(0.0f32.to_bits())),
            published_blue_axis_cue: AtomicBool::new(false),
            reference: crate::reference_identity::ReferenceIdentity::new(),
            lesson_click: LessonClickRequest::new(),
            #[cfg(feature = "jammer-debug-param-bridge")]
            live_control: LiveControlRing::new(),
            #[cfg(feature = "jammer-debug-param-bridge")]
            pending_tuning: AtomicTuningSlots::new(TuningSnapshot::default()),
            #[cfg(feature = "jammer-debug-param-bridge")]
            bridge_cache: BridgeStateCache::new(),
        }
    }

    /// Publish the current motion values. Called on the audio thread; relaxed
    /// stores, RT-safe.
    fn publish_motion(&self, controls: MotionExpressionControls) {
        for (slot, value) in self.published_motion.iter().zip([
            controls.arousal,
            controls.blue_axis,
            controls.motion_vibrato_intensity,
            controls.tremolo_intensity,
        ]) {
            slot.store(value.to_bits(), Ordering::Release);
        }
    }

    /// Publish whether the Blue Axis cue applies. Called on the audio thread; a
    /// single store, RT-safe.
    fn publish_blue_axis_cue(&self, active: bool) {
        self.published_blue_axis_cue.store(active, Ordering::Release);
    }

    /// Read the last-published Blue Axis cue. Called from the UI thread (the
    /// phone's haptic poll).
    fn blue_axis_consonance_cue(&self) -> bool {
        self.published_blue_axis_cue.load(Ordering::Acquire)
    }

    fn motion_expression_controls(&self) -> MotionExpressionControls {
        let values = self
            .published_motion
            .each_ref()
            .map(|slot| f32::from_bits(slot.load(Ordering::Acquire)));
        MotionExpressionControls {
            arousal: values[0],
            blue_axis: values[1],
            motion_vibrato_intensity: values[2],
            tremolo_intensity: values[3],
        }
    }

    #[cfg(test)]
    fn enqueue_note_on_2032(&self, note: u16, velocity: f32) {
        self.enqueue_note_on_at(note, velocity, 0);
    }

    fn enqueue_note_on_at(&self, note: u16, velocity: f32, captured_ns: u64) {
        let cmd = AudioCmd::NoteOn2032 {
            note,
            vel_u8: velocity_to_u8(velocity),
        };
        if !self.queue.push_at(cmd, captured_ns) {
            self.dropped_note_ons.fetch_add(1, Ordering::Relaxed);
            self.performance.overflow.store(true, Ordering::Release);
        }
    }

    #[cfg(test)]
    fn enqueue_note_off_2032(&self, note: u16) {
        self.enqueue_note_off_at(note, 0);
    }

    fn enqueue_note_off_at(&self, note: u16, captured_ns: u64) {
        if !self
            .queue
            .push_at(AudioCmd::NoteOff2032 { note }, captured_ns)
        {
            self.escalated_note_offs.fetch_add(1, Ordering::Relaxed);
            self.request_all_off();
        }
    }

    fn enqueue_tuning_preset_at(&self, index: i32, captured_ns: u64) -> bool {
        let Ok(index) = u16::try_from(index) else { return false; };
        self.queue.push_at(AudioCmd::TuningPreset { index }, captured_ns)
    }

    fn enqueue_reference_transpose_at(&self, delta_nPer: i32, delta_nGen: i32, captured_ns:u64) -> bool {
        let (Ok(delta_nPer), Ok(delta_nGen)) =
            (i16::try_from(delta_nPer), i16::try_from(delta_nGen))
        else {
            return false;
        };
        self.queue.push_at(AudioCmd::ReferenceTranspose {
            delta_nPer,
            delta_nGen,
        },captured_ns)
    }

    /// A new preparation replaces the tuning a restart would keep. Control
    /// thread, no stream running.
    fn forget_performance_tuning(&self) {
        self.performance_tuning.forget();
    }

    fn request_all_off(&self) {
        self.atomic_all_off.store(true, Ordering::Release);
    }

    fn request_silence_now(&self) {
        self.atomic_silence_now.store(true, Ordering::Release);
    }

    /// Releases the hosted synthesizer that is open now: the audio thread
    /// ends every note and records no more for it. Called while the opening
    /// cannot change (the slot's lock).
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    fn release_hosted(&self) {
        // The current opening's count; 0 would mean no release, so an opening is counted from 1.
        self.hosted_released_opening.store(self.hosted_openings.load(Ordering::SeqCst).max(1), Ordering::SeqCst);
    }

    /// The app asks for a lesson click; see `lesson_click`.
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    fn ask_lesson_click(&self, accent: bool) {
        self.lesson_click.ask(accent);
    }

    /// The output stream has been stopped: a click still waiting for a
    /// callback is cleared, so that it does not sound when the stream next
    /// starts.
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    fn stream_stopped(&self) {
        self.lesson_click.clear();
    }

    fn take_all_off(&self) -> bool {
        self.atomic_all_off.swap(false, Ordering::AcqRel)
    }

    fn take_silence_now(&self) -> bool {
        self.atomic_silence_now.swap(false, Ordering::AcqRel)
    }

    fn submit_motion_sample(&self, sample: NeutralMotionSample) {
        self.motion.write(sample);
    }

    fn invalidate_motion_sample(&self) {
        self.motion.write(NeutralMotionSample::invalid());
    }

    fn latest_motion_sample(&self) -> NeutralMotionSample {
        self.motion.read_latest()
    }

    fn set_shift_active(&self, active: bool) {
        self.shift_active.store(active, Ordering::Release);
    }

    fn shift_active(&self) -> bool {
        self.shift_active.load(Ordering::Acquire)
    }

    /// Sets one number of the stated state: a tuning number or the stated
    /// arousal. Any other identifier names nothing the engine holds (a
    /// synthesizer's sound is set in the synthesizer) and is refused.
    #[cfg(feature = "jammer-debug-param-bridge")]
    fn bridge_set_param_f32(&self, id: &str, value: f32) -> BridgeStatus {
        if !value.is_finite() {
            return BridgeStatus::BadValue;
        }
        let Some((schema_idx, min, max)) = bridge_param_f32_bounds(id) else {
            return if id == TUNING_SNAPSHOT_ID { BridgeStatus::Unsupported } else { BridgeStatus::BadId };
        };
        // The Kernel refuses a value outside the range; a received value is
        // limited here, to the range read from the Kernel's schema.
        let clamped = value.clamp(min, max);
        if self.live_control.push(LiveControlCmd::ParamF32 {
            schema_idx,
            value: clamped,
        }) {
            BridgeStatus::Ok
        } else {
            BridgeStatus::QueueFull
        }
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    fn bridge_set_param_bool(&self, id: &str, value: bool) -> BridgeStatus {
        let Some(bool_idx) = bridge_param_bool_index(id) else {
            return BridgeStatus::BadId;
        };
        if self
            .live_control
            .push(LiveControlCmd::ParamBool { bool_idx, value })
        {
            BridgeStatus::Ok
        } else {
            BridgeStatus::QueueFull
        }
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    fn bridge_set_tuning_snapshot(
        &self,
        id: &str,
        temperament: &str,
        generator_cents: f32,
        period_cents: f32,
        reference_tone: f32,
        prime_limit: f32,
        tone_diamond_x: f32,
        tone_diamond_y: f32,
    ) -> BridgeStatus {
        if id != TUNING_SNAPSHOT_ID {
            return if bridge_param_index(id).is_some() {
                BridgeStatus::Unsupported
            } else {
                BridgeStatus::BadId
            };
        }
        if ![
            generator_cents,
            period_cents,
            reference_tone,
            prime_limit,
            tone_diamond_x,
            tone_diamond_y,
        ]
        .iter()
        .all(|value| value.is_finite())
        {
            return BridgeStatus::BadValue;
        }
        let Some(temperament_idx) = find_name_index(TEMPERAMENT_NAMES, temperament) else {
            return BridgeStatus::BadValue;
        };
        // The Kernel refuses a live control set outside its range, so the
        // bridge limits each number it received to the Kernel's own range,
        // as it does for a single parameter (owner decision 2026-11-19).
        let limit = |id: &str, value: f32| match bridge_param_f32_bounds(id) {
            Some((_, min, max)) => value.clamp(min, max),
            None => value,
        };
        self.pending_tuning.write_next(TuningSnapshot {
            temperament_idx: temperament_idx as u32,
            generator_cents: limit("tuning.generator_cents", generator_cents),
            period_cents: limit("tuning.period_cents", period_cents),
            reference_tone: limit("tuning.reference_tone", reference_tone),
            prime_limit,
            tone_diamond_x: limit("tuning.tone_diamond.x", tone_diamond_x),
            tone_diamond_y: limit("tuning.tone_diamond.y", tone_diamond_y),
        });
        if self.live_control.push(LiveControlCmd::TuningSnapshot) {
            BridgeStatus::Ok
        } else {
            BridgeStatus::QueueFull
        }
    }

    /// The stated values as the callback last published them: each number
    /// of [`LIVE_PARAM`] (`null` until the callback first states it), the
    /// motion-axis switches and the whole stated tuning.
    #[cfg(feature = "jammer-debug-param-bridge")]
    fn bridge_snapshot_json(&self) -> String {
        let (_, tuning_snapshot) = self.bridge_cache.tuning.read_latest();
        let mut values = serde_json::Map::new();
        for (idx, id) in LIVE_PARAM.iter().enumerate() {
            values.insert(
                (*id).to_string(),
                serde_json::json!(f32::from_bits(
                    self.bridge_cache.params[idx].load(Ordering::Acquire)
                )),
            );
        }
        for (idx, id) in BOOL_PARAM_IDS.iter().enumerate() {
            values.insert(
                (*id).to_string(),
                serde_json::json!(self.bridge_cache.bools[idx].load(Ordering::Acquire)),
            );
        }
        values.insert(
            TUNING_SNAPSHOT_ID.to_string(),
            serde_json::json!({
                "temperament": TEMPERAMENT_NAMES
                    .get(tuning_snapshot.temperament_idx as usize)
                    .copied()
                    .unwrap_or(TEMPERAMENT_NAMES[DEFAULT_TEMPERAMENT_INDEX as usize]),
                "generator_cents": tuning_snapshot.generator_cents,
                "period_cents": tuning_snapshot.period_cents,
                "reference_tone": tuning_snapshot.reference_tone,
                "prime_limit": tuning_snapshot.prime_limit,
                "tone_diamond": {
                    "x": tuning_snapshot.tone_diamond_x,
                    "y": tuning_snapshot.tone_diamond_y,
                },
            }),
        );
        serde_json::json!({
            "type": "snapshot",
            "protocol": PROTOCOL_ID,
            "seq": 0,
            "values": values,
        })
        .to_string()
    }
}

/// How close, in axis units, the Blue Axis must be to a just-intonation
/// landing for this app's vibration cue to apply: one fortieth of the axis's
/// travel. The tolerance is the app's own choice; the Kernel supplies only
/// where the landings are and which notes are Blue Notes.
const BLUE_AXIS_CUE_TOLERANCE: f32 = 0.05;
/// Room for the Blue Axis's just-intonation landings; unused places hold NaN.
const BLUE_AXIS_CUE_LANDING_CAPACITY: usize = 8;

/// The Blue Axis's just-intonation landings, read once from the Kernel. The
/// Kernel's alignment positions are those landings plus the axis's centre
/// (position 0), which is the tempered pitch and not a just landing.
fn blue_axis_just_landings() -> [f32; BLUE_AXIS_CUE_LANDING_CAPACITY] {
    let mut landings = [f32::NAN; BLUE_AXIS_CUE_LANDING_CAPACITY];
    let just = melo_api::blue_axis_alignment_positions()
        .into_iter()
        .filter(|position| *position != 0.0);
    for (place, position) in landings.iter_mut().zip(just) {
        *place = position;
    }
    landings
}

/// Whether `position` is within the cue tolerance of one of `landings`.
/// Allocation-free; called on the audio thread.
fn blue_axis_is_at_a_landing(landings: &[f32], position: f32) -> bool {
    position.is_finite()
        && landings
            .iter()
            .any(|landing| (position - landing).abs() <= BLUE_AXIS_CUE_TOLERANCE)
}

struct JammerAudioCore {
    /// The stated tuning state, the source of every record (see
    /// `stated_tuning` for which thread writes it and which reads it).
    stated: StatedTuning,
    blue_axis_landings: [f32; BLUE_AXIS_CUE_LANDING_CAPACITY],
    performance_sequence: u64,
    /// The held notes: each note's number and its voice token. Its length
    /// is the most notes the engine keeps a record of at once.
    performance_voices: [Option<(u16, u64)>; 64],
    mute_until_note_on: bool,
    continuous_stamp: Option<(u64, u64, melo_api::ExpressionSnapshotDto)>,
    motion: MotionExpressionTracker,
    motion_axes: MotionAxisSwitches,
    motion_controls: MotionExpressionControls,
    /// The stated expression: the motion values last taken up (those that
    /// moved by more than [`MOTION_CONTROL_EPSILON`]), or an arousal the
    /// debug bridge set. Each note record carries it.
    expression: melo_api::ExpressionSnapshotDto,
    /// What the stream's callback keeps of the hosted synthesizer's sound: fades in progress.
    hosted: crate::hosted_audio::HostedConsumer,
    hosted_scratch: [(f32, f32); BLOCK_SIZE],
    /// The lesson click, the one sound made here.
    click: LessonClick,
}

impl JammerAudioCore {
    /// The core over `library`, the MeloPresto Sound library the app handed
    /// over at start-up, in free play.
    #[cfg(test)]
    fn new(sample_rate: f32, library: &JammerLibrary) -> Result<Self, String> {
        Self::new_prepared_bank(sample_rate, library, None, &[])
    }

    #[cfg(test)]
    fn new_prepared(
        sample_rate: f32,
        library: &JammerLibrary,
        snapshot: Option<&melo_api::DtSnapshotDto>,
    ) -> Result<Self, String> {
        Self::new_prepared_bank(sample_rate, library, snapshot, &[])
    }

    /// The core stating `snapshot` with its prepared tuning choices, or free
    /// play when there is none. Control thread: every check is made here,
    /// before the callback starts. A tuning bank cannot change the stated
    /// temperament definition.
    #[cfg(test)]
    fn new_prepared_bank(sample_rate: f32, library: &JammerLibrary, snapshot: Option<&melo_api::DtSnapshotDto>, tunings: &[melo_api::DtTuningDto]) -> Result<Self, String> {
        Self::resumed(sample_rate, library, snapshot, tunings, HeldPerformance::default(), 1)
    }

    /// The core stating `snapshot` (or free play) at the tuning and the
    /// numbering a performance already reached, at `revision`, when `held`
    /// states them. `sample_rate` is the output stream's, at which the
    /// lesson click is computed. Control thread.
    fn resumed(
        sample_rate: f32,
        library: &JammerLibrary,
        snapshot: Option<&melo_api::DtSnapshotDto>,
        tunings: &[melo_api::DtTuningDto],
        held: HeldPerformance,
        revision: u64,
    ) -> Result<Self, String> {
        let mut stated = match snapshot {
            Some(snapshot) => StatedTuning::prepared(library, snapshot, tunings)?,
            None if tunings.is_empty() => StatedTuning::free_play(library)?,
            None => return Err("A tuning bank requires a prepared initial snapshot".into()),
        };
        if let Some((tuning, _prime_limit_code)) = held.tuning {
            #[cfg(feature = "jammer-debug-param-bridge")]
            stated.at_prime_limit_code(_prime_limit_code);
            stated.restate(tuning, revision);
        }
        Ok(Self {
            stated,
            blue_axis_landings: blue_axis_just_landings(),
            performance_sequence: held
                .sequence
                .unwrap_or_else(|| snapshot.map_or(0, |snapshot| snapshot.effective_sequence.saturating_sub(1))),
            performance_voices: [None; 64],
            mute_until_note_on: false,
            continuous_stamp: None,
            motion: MotionExpressionTracker::new(),
            motion_axes: MotionAxisSwitches::all_active(),
            motion_controls: MotionExpressionControls::neutral(),
            expression: MotionExpressionControls::neutral().expression(),
            hosted: crate::hosted_audio::HostedConsumer::new(),
            hosted_scratch: [(0.0, 0.0); BLOCK_SIZE],
            click: LessonClick::new(sample_rate),
        })
    }

    /// One owner processes all inputs in order. Android calls this from its
    /// mixer. The iOS AU host can publish the same records during touch delivery.
    fn process_controls(&mut self, control: &AudioSharedControl) {
        self.state_tuning_for_hosted(control);
        // Read before the release is looked at: an opening counted after
        // this read is seen by the second read below.
        let openings = control.hosted_openings.load(Ordering::SeqCst);
        // A released hosted synthesizer leaves in this order: every note
        // ends (so that a touch still held sounds nothing in the next
        // synthesizer), and then nothing more is recorded for it. A release
        // of an opening that is no longer the current one changes nothing.
        let released = control.hosted_released_opening.swap(0, Ordering::SeqCst);
        let released = released != 0 && released == openings.max(1);
        if released {
            control.request_all_off();
        }
        if !self.consume_note_end_request(control) {
            self.drain_commands(control);
        }
        if control.take_all_off() {
            self.all_off(control);
        }
        if released {
            #[cfg(test)]
            midi_port_feed_tests::release_acted_on();
            // An opening can land anywhere from the read of the count above
            // to the store below. Only this thread clears `hosted_active`,
            // so it clears the flag and then, if an opening was counted
            // meanwhile, sets it again: every opening counts itself before
            // its own stores.
            control.hosted_active.store(false, Ordering::SeqCst);
            if control.hosted_openings.load(Ordering::SeqCst) != openings {
                control.hosted_active.store(true, Ordering::SeqCst);
            }
        }
        self.update_motion_expression(control);
        self.publish_blue_axis_cue(control);
        self.publish_continuous(control);
    }

    /// One callback of the output stream: the jammist's commands become
    /// records, and `output` is filled with the open hosted synthesizer's
    /// frames, or with silence when none is open, and then the lesson click
    /// if one sounds. Nothing here locks, asks for memory or waits.
    fn render_frames(&mut self, control: &AudioSharedControl, output: &mut [(f32, f32)]) {
        self.process_controls(control);
        // No synthesizer's sound is made here: silence, unless a hosted
        // synthesizer plays.
        output.fill((0.0, 0.0));
        if control.hosted_active.load(Ordering::Acquire) {
            // The frames the hosted synthesizer's thread queued, and silence
            // where there are too few; this never waits for the plug-in.
            let mut offset = 0;
            while offset < output.len() {
                let chunk = (output.len() - offset).min(BLOCK_SIZE);
                let scratch = &mut self.hosted_scratch[..chunk];
                let _popped = control.hosted_audio.pop_into(&mut self.hosted, scratch);
                self.hosted.shape(scratch, _popped.popped);
                #[cfg(feature = "jammer-debug-param-bridge")]
                crate::latency_tap::hosted_frames(_popped.first, _popped.popped, _popped.starved, control.hosted_audio.queued());
                output[offset..offset + chunk].copy_from_slice(scratch);
                offset += chunk;
            }
        } else {
            control.hosted_audio.discard(&mut self.hosted);
        }
        // A hosted sound that stopped (another synthesizer chosen, the
        // plug-in closed) is faded out over 5 ms instead of cut.
        self.hosted.mix_fade(output);
        // The lesson click, whether or not a synthesizer sounds.
        self.click.mix(&control.lesson_click, output);
        if self.mute_until_note_on {
            output.fill((0.0, 0.0));
            control.hosted_audio.discard(&mut self.hosted);
            self.hosted = crate::hosted_audio::HostedConsumer::new();
        }
        control.hosted_audio.callback_ended(output.len(), crate::hosted_audio::now_ns());
    }

    /// One coherent current state for every output, with pitches resolved by
    /// the existing Kernel function. Work happens only when a musical input
    /// or the held voices changed, never from an output-specific callback timer.
    fn publish_continuous(&mut self, control: &AudioSharedControl) {
        let stamp = (self.performance_sequence, self.stated.state().revision, self.expression);
        if self.continuous_stamp == Some(stamp) { return; }
        let state = crate::continuous_state::ContinuousState {
            revision: 0, // The mailbox assigns its own monotonic publication revision.
            effective_sequence: self.performance_sequence,
            tuning: self.stated.state().tuning,
            expression: self.expression,
            voices: self.performance_voices.map(|held| {
                let (note, voice) = held?;
                let event = self.stated.note_start(note, 1.0, &self.expression, self.performance_sequence, voice)?;
                Some(crate::continuous_state::VoicePitch { voice, frequency_hz: event.sounding_pitch?.frequency_hz })
            }),
        };
        control.continuous.publish(&state, self.stated.state().revision);
        if control.hosted_accepts_continuous.load(Ordering::Acquire) {
            control.hosted_continuous_changed.store(true, Ordering::Release);
        }
        self.continuous_stamp = Some(stamp);
    }

    /// Handle a normal release or a hard silence before any further rendering.
    fn consume_note_end_request(&mut self, control: &AudioSharedControl) -> bool {
        if control.take_silence_now() {
            control.take_all_off();
            self.all_off(control);
            control.lesson_click.clear();
            self.click.stop();
            self.mute_until_note_on = true;
            true
        } else if control.take_all_off() {
            self.all_off(control);
            true
        } else {
            false
        }
    }

    /// All notes off: every note ends at once, without a note end for each.
    fn all_off(&mut self, control: &AudioSharedControl) {
        self.performance_voices.fill(None);
        self.continuous_stamp = None;
        control.performance.overflow.store(true, Ordering::Release);
        self.performance_sequence += 1;
        control.performance_tuning.hold_sequence(self.performance_sequence);
        control.record_all_off_for_outputs(self.performance_sequence, self.stated.state().revision);
        control.queue.drain_discard();
        self.motion.reset_expression();
        self.apply_motion_controls(control, MotionExpressionControls::neutral());
    }

    fn drain_commands(&mut self, control: &AudioSharedControl) {
        // Every record carries the revision the performance is at: the one
        // the stated state was prepared with, raised at every change of tuning.
        self.stated.at_revision(control.performance_revision.load(Ordering::Acquire));
        while let Some((cmd, captured_ns)) = control.queue.pop_timed() {
            #[cfg(feature = "jammer-debug-param-bridge")]
            match cmd {
                AudioCmd::NoteOn2032 { note, .. } => crate::latency_tap::note(
                    crate::latency_tap::KIND_NOTE_ON, note, captured_ns, control.hosted_active.load(Ordering::Acquire)),
                AudioCmd::NoteOff2032 { note } => crate::latency_tap::note(
                    crate::latency_tap::KIND_NOTE_OFF, note, captured_ns, control.hosted_active.load(Ordering::Acquire)),
                _ => {}
            }
            match cmd {
                AudioCmd::PerformanceFence => {
                    control
                        .performance_fence_ns
                        .store(captured_ns, Ordering::Release);
                }
                AudioCmd::NoteOn2032 { note, vel_u8 } => {
                    self.note_on(control, note, f32::from(vel_u8) / 255.0, captured_ns);
                }
                AudioCmd::NoteOff2032 { note } => self.note_off(control, note, captured_ns),
                AudioCmd::ReferenceTranspose {
                    delta_nPer,
                    delta_nGen,
                } => match self.stated.after_key_change(i32::from(delta_nPer), i32::from(delta_nGen)) {
                    Some(tuning) => {
                        // The Reference Pitch's name moves with its pitch.
                        control.reference.moved_by(delta_nPer, delta_nGen, tuning.reference_tone_hz as f32);
                        self.change_tuning(control, tuning, captured_ns, None, Some((delta_nPer, delta_nGen)));
                    }
                    None => control.performance.overflow.store(true, Ordering::Release),
                },
                AudioCmd::TuningPreset { index } => match self.stated.prepared_tuning(index) {
                    Some(tuning) => {
                        // A prepared state states the name of its Reference Pitch.
                        control.reference.prepared_state_selected(index, tuning.reference_tone_hz as f32);
                        self.change_tuning(control, tuning, captured_ns, Some(index), None);
                    }
                    None => control.performance.overflow.store(true, Ordering::Release),
                },
            }
        }
        #[cfg(feature = "jammer-debug-param-bridge")]
        self.drain_bridge_control(control);
        control.performance_tuning.hold_sequence(self.performance_sequence);
    }

    /// A note starts. The record comes from the stated state; a note it
    /// refuses (a number the 2032 table does not hold, a position outside
    /// the note-class range) changes nothing: nothing is recorded and no
    /// voice is taken. When the open hosted synthesizer states how many
    /// notes it sounds at once and that many are held, the oldest held note
    /// ends first, explicitly, so every listener receives a matched note end
    /// before the new note starts (`Specs/MeloPresto_Jammer_Spec.md` section
    /// 4.6). A synthesizer that states no count is given no limit here.
    /// Callback: no allocation.
    fn note_on(&mut self, control: &AudioSharedControl, note: u16, strength: f32, captured_ns: u64) {
        if self
            .performance_voices
            .iter()
            .flatten()
            .any(|(active, _)| *active == note)
        {
            return;
        }
        // The count belongs to the open hosted synthesizer: with none open there is none.
        let stated_voices = if control.hosted_active.load(Ordering::Acquire) { control.hosted_voices.load(Ordering::Acquire) } else { 0 };
        let taken = match stated_voices {
            0 => None,
            stated => crate::stated_tuning::voice_taken_by_next_note(&self.performance_voices, stated),
        };
        let sequence = self.performance_sequence + 1 + u64::from(taken.is_some());
        let expression = self.stated_expression();
        let Some(start) = self.stated.note_start(note, strength, &expression, sequence, sequence) else {
            return;
        };
        if let Some(index) = taken {
            let (_, voice) = self.performance_voices[index].take().unwrap();
            self.end_note(control, voice, captured_ns);
        }
        let Some(slot) = self.performance_voices.iter().position(Option::is_none) else {
            control.performance.overflow.store(true, Ordering::Release);
            return;
        };
        self.performance_sequence = sequence;
        self.performance_voices[slot] = Some((note, sequence));
        self.mute_until_note_on = false;
        control.record_note_event(start, captured_ns);
        let _ = self.motion.accepted_note(control.latest_motion_sample());
    }

    /// A held note ends. Callback: no allocation.
    fn note_off(&mut self, control: &AudioSharedControl, note: u16, captured_ns: u64) {
        if let Some(slot) = self
            .performance_voices
            .iter()
            .position(|v| v.is_some_and(|(active, _)| active == note))
        {
            let (_, voice) = self.performance_voices[slot].take().unwrap();
            self.end_note(control, voice, captured_ns);
        }
    }

    fn end_note(&mut self, control: &AudioSharedControl, voice: u64, captured_ns: u64) {
        let sequence = self.performance_sequence + 1;
        self.performance_sequence = sequence;
        control.record_note_event(
            crate::stated_tuning::note_end_event(sequence, voice, self.stated.state().revision),
            captured_ns,
        );
    }

    /// The tuning becomes `tuning`: the stated state changes at a new
    /// revision, and the change is recorded for the performance and for an
    /// open hosted synthesizer, whose held notes follow it. Callback: no
    /// allocation.
    fn change_tuning(
        &mut self,
        control: &AudioSharedControl,
        tuning: melo_api::DtTuningDto,
        captured_ns: u64,
        preset_index: Option<u16>,
        reference_interval: Option<(i16, i16)>,
    ) {
        let sequence = self.performance_sequence + 1;
        let revision = control.performance_revision.fetch_add(1, Ordering::AcqRel) + 1;
        self.performance_sequence = sequence;
        self.stated.restate(tuning, revision);
        control.performance_tuning.hold_tuning(tuning, self.stated.prime_limit_code());
        #[cfg(feature = "jammer-debug-param-bridge")]
        control.bridge_cache.publish_stated(&self.stated, self.expression.arousal);
        let event = crate::stated_tuning::tuning_event(sequence, revision);
        control.performance.push_state(event, captured_ns, Some(tuning), preset_index, reference_interval);
        if control.hosted_active.load(Ordering::Acquire) {
            control.hosted_events.push_tuning(event, captured_ns, Some(tuning));
        }
    }

    /// The expression the engine states; each note record carries it.
    fn stated_expression(&self) -> melo_api::ExpressionSnapshotDto {
        self.expression
    }

    /// Records the stated tuning for the hosted synthesizer, when it asked
    /// for it. Audio thread: no allocation.
    fn state_tuning_for_hosted(&self, control: &AudioSharedControl) {
        if control.hosted_wants_tuning.swap(false, Ordering::AcqRel) {
            let event = crate::stated_tuning::tuning_event(0, control.performance_revision.load(Ordering::Acquire));
            if !control.hosted_events.push_tuning(event, 0, Some(self.stated.state().tuning)) {
                // Stated at the next callback.
                control.hosted_wants_tuning.store(true, Ordering::Release);
            }
        }
    }

    /// The Blue Axis cue applies while a Blue Note (Me, Te or Fi) is held and
    /// the axis position the engine states is at or very close to a
    /// just-intonation landing. The Kernel says which notes are Blue Notes and
    /// where the landings are; how close counts is this app's choice. The UI
    /// only runs its motor while this is true.
    fn publish_blue_axis_cue(&self, control: &AudioSharedControl) {
        let blue_note_held = self
            .performance_voices
            .iter()
            .flatten()
            .any(|(note, _)| melo_api::blue_axis_note_is_blue(*note));
        control.publish_blue_axis_cue(
            blue_note_held
                && blue_axis_is_at_a_landing(
                    &self.blue_axis_landings,
                    self.motion_controls.blue_axis,
                ),
        );
    }

    fn update_motion_expression(&mut self, control: &AudioSharedControl) {
        let gestures = self
            .motion
            .extract(control.latest_motion_sample(), control.shift_active());
        self.apply_motion_controls(
            control,
            MotionExpressionRouter::route(gestures, self.motion_axes),
        );
    }

    fn apply_motion_controls(
        &mut self,
        control: &AudioSharedControl,
        controls: MotionExpressionControls,
    ) {
        // Publish the motion values on every update, independent of the
        // dead-band below, for the real-time export transport adapters.
        control.publish_motion(controls);
        if controls.close_to(self.motion_controls) {
            return;
        }
        // The stated expression takes up the motion values that moved.
        self.expression = controls.expression();
        self.motion_controls = controls;
    }

    /// The debug bridge sets facts: the stated tuning, the stated arousal
    /// and which motion axes are read. A tuning the bridge sets is a change
    /// of the stated tuning, recorded at a new revision and sent to an open
    /// hosted synthesizer as any change of tuning is. A temperament other
    /// than the stated state's is refused: the stated state cannot take
    /// another definition on the callback.
    #[cfg(feature = "jammer-debug-param-bridge")]
    fn drain_bridge_control(&mut self, control: &AudioSharedControl) {
        if !control.bridge_cache.stated_published.load(Ordering::Acquire) {
            control.bridge_cache.publish_stated(&self.stated, self.expression.arousal);
        }
        while let Some(cmd) = control.live_control.pop() {
            match cmd {
                LiveControlCmd::ParamF32 { schema_idx, value } => {
                    if self.apply_bridge_param_f32(control, schema_idx, value).is_ok() {
                        control.bridge_cache.store_param_f32(schema_idx, value);
                    }
                }
                LiveControlCmd::ParamBool { bool_idx, value } => {
                    if let Some(axes) = apply_motion_axis_bool(self.motion_axes, bool_idx, value) {
                        self.motion_axes = axes;
                        control.bridge_cache.store_param_bool(bool_idx, value);
                    }
                }
                LiveControlCmd::TuningSnapshot => {
                    let (_generation, snapshot) = control.pending_tuning.read_latest();
                    let stated_temperament = TEMPERAMENT_NAMES
                        .get(snapshot.temperament_idx as usize)
                        .is_some_and(|name| name.eq_ignore_ascii_case(self.stated.temperament_name()));
                    let tuning = melo_api::DtTuningDto {
                        period_cents: f64::from(snapshot.period_cents),
                        generator_cents: f64::from(snapshot.generator_cents),
                        reference_tone_hz: f64::from(snapshot.reference_tone),
                        tone_diamond_x: snapshot.tone_diamond_x,
                        tone_diamond_y: snapshot.tone_diamond_y,
                    };
                    // The stated state decides, exactly; a tuning it refuses
                    // changes nothing.
                    if stated_temperament && self.stated.has_prime_limit_code(snapshot.prime_limit) && self.stated.accepts(tuning) {
                        // The debug bridge sets a frequency and states no
                        // pitch name; a Reference Pitch it moved has no name.
                        if snapshot.reference_tone != self.stated.reference_pitch_hz() {
                            control.reference.lost_its_name(snapshot.reference_tone);
                        }
                        self.stated.at_prime_limit_code(snapshot.prime_limit);
                        self.change_tuning(control, tuning, 0, None, None);
                    }
                }
            }
        }
    }

    /// Sets one number the debug bridge carries. A tuning number is a
    /// change of the stated tuning; a Tone Diamond coordinate is set with
    /// the other one's stated value, and a point outside the diamond is
    /// refused, as is any tuning the stated state does not accept.
    #[cfg(feature = "jammer-debug-param-bridge")]
    fn apply_bridge_param_f32(
        &mut self,
        control: &AudioSharedControl,
        schema_idx: usize,
        value: f32,
    ) -> Result<(), String> {
        let stated = self.stated.state().tuning;
        let tuning = match LIVE_PARAM.get(schema_idx).copied() {
            Some("tuning.tone_diamond.x") => melo_api::DtTuningDto { tone_diamond_x: value, ..stated },
            Some("tuning.tone_diamond.y") => melo_api::DtTuningDto { tone_diamond_y: value, ..stated },
            Some("tuning.generator_cents") => melo_api::DtTuningDto { generator_cents: f64::from(value), ..stated },
            Some("tuning.period_cents") => melo_api::DtTuningDto { period_cents: f64::from(value), ..stated },
            Some("tuning.reference_tone") => melo_api::DtTuningDto { reference_tone_hz: f64::from(value), ..stated },
            Some("tuning.prime_limit") => {
                // Only an exact code of the stated temperament is taken.
                if !self.stated.has_prime_limit_code(value) {
                    return Err(format!("prime-limit code {value} is not one of the stated temperament's"));
                }
                self.stated.at_prime_limit_code(value);
                stated
            }
            Some("expression_axis.arousal") => {
                // The arousal the records state; the motion values take it
                // back when they next move.
                self.expression.arousal = value;
                return Ok(());
            }
            _ => return Err(format!("unknown schema index: {schema_idx}")),
        };
        if !self.stated.accepts(tuning) {
            return Err("the stated state does not accept that tuning".into());
        }
        if tuning.reference_tone_hz != stated.reference_tone_hz {
            control.reference.lost_its_name(tuning.reference_tone_hz as f32);
        }
        self.change_tuning(control, tuning, 0, None, None);
        Ok(())
    }

    /// How many notes are held.
    #[cfg(test)]
    fn held_notes(&self) -> usize {
        self.performance_voices.iter().flatten().count()
    }

    #[cfg(test)]
    fn motion_gestures(&self) -> MotionGestures {
        self.motion.last_gestures()
    }
}

/// A preparation checked whole before the running stream is touched.
struct PreparedCandidate {
    /// The stated state as MeloPresto Synth holds it.
    actual: melo_api::DtSnapshotDto,
    reference_hz: f32,
    start_name: Option<crate::reference_identity::StatedReference>,
    prepared_names: Vec<crate::reference_identity::StatedReference>,
}

/// Checks a preparation whole: the stated state and each prepared tuning
/// choice, and the names of the Reference Pitch. Control thread. A refusal
/// leaves everything as it was, because nothing here is kept.
fn prepare_candidate(
    library: &JammerLibrary,
    snapshot: melo_api::DtSnapshotDto,
    tuning_presets: &[melo_api::DtTuningDto],
    reference_names_json: &str,
) -> Result<PreparedCandidate, String> {
    let stated = StatedTuning::prepared(library, &snapshot, tuning_presets)?;
    let (start_name, prepared_names) = stated_reference_names(reference_names_json, tuning_presets.len())?;
    for reference in start_name.iter().chain(&prepared_names) {
        melo_api::spelled_pitch_at_displacement_json(&reference.name, 0, 0)?;
    }
    Ok(PreparedCandidate {
        actual: stated.state().clone(),
        reference_hz: stated.reference_pitch_hz(),
        start_name,
        prepared_names,
    })
}

/// The audio core a starting stream plays with, and the Reference Pitch
/// frequency the start's name is given, when the start is named again.
/// Control thread, with no stream running.
fn stream_core(
    sample_rate: f32,
    library: &JammerLibrary,
    prepared: Option<&melo_api::DtSnapshotDto>,
    tuning_presets: &[melo_api::DtTuningDto],
    control: &AudioSharedControl,
) -> Result<(JammerAudioCore, Option<f32>), String> {
    // A stream that stopped and starts again with no new preparation takes
    // up the tuning, the revision and the numbering the performance reached:
    // stopping the stream undoes nothing the jammist did, and the pitch names
    // on the note-buttons stay. What was held ends (the stop asked for all
    // notes off), and the motion values start again from rest.
    let held = control.performance_tuning.held();
    let revision = control.performance_revision.load(Ordering::Acquire);
    let core = JammerAudioCore::resumed(sample_rate, library, prepared, tuning_presets, held, revision)?;
    let start_name = held.tuning.is_none().then(|| core.stated.reference_pitch_hz());
    Ok((core, start_name))
}

fn velocity_to_u8(velocity: f32) -> u8 {
    (velocity.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(feature = "jammer-debug-param-bridge")]
fn find_name_index(names: &[&str], value: &str) -> Option<usize> {
    names
        .iter()
        .position(|candidate| candidate.eq_ignore_ascii_case(value.trim()))
}

#[cfg(feature = "jammer-debug-param-bridge")]
fn bridge_param_index(id: &str) -> Option<usize> {
    LIVE_PARAM
        .iter()
        .position(|candidate| *candidate == id)
}

#[cfg(feature = "jammer-debug-param-bridge")]
fn bridge_param_bool_index(id: &str) -> Option<usize> {
    BOOL_PARAM_IDS.iter().position(|candidate| *candidate == id)
}

#[cfg(feature = "jammer-debug-param-bridge")]
fn bridge_param_f32_bounds(id: &str) -> Option<(usize, f32, f32)> {
    let idx = bridge_param_index(id)?;
    let range = bridge_param_ranges()[idx];
    Some((idx, range.min, range.max))
}

#[cfg(feature = "jammer-debug-param-bridge")]
fn apply_motion_axis_bool(
    mut axes: MotionAxisSwitches,
    bool_idx: usize,
    value: bool,
) -> Option<MotionAxisSwitches> {
    match BOOL_PARAM_IDS.get(bool_idx).copied()? {
        "motion.axis.arousal.active" => axes.arousal = value,
        "motion.axis.vibrato.active" => axes.vibrato = value,
        "motion.axis.tremolo.active" => axes.tremolo = value,
        _ => return None,
    }
    Some(axes)
}

/// Locked registry backing the `jlong` handles handed across the JNI (Java
/// Native Interface) boundary, replacing raw `Box::into_raw` pointers.
///
/// Safety properties, in order of importance:
/// - Every access runs under the registry lock, so a destroy (`remove`) cannot
///   free state while another JNI thread — e.g. the MeloPresto Simulator debug-bridge
///   websocket worker racing the UI thread's teardown — is mid-call.
/// - IDs come from a monotonically increasing counter and are never reused, so
///   a stale handle held after destroy can never alias a later engine; it just
///   misses the lookup and the call fails safely.
/// - ID 0 is never allocated; it stays the Kotlin-side "no engine" sentinel.
///
/// The audio callback never touches the registry — it owns its
/// `Arc<AudioSharedControl>` captured at stream start — so the RT-001 no-locks
/// discipline on the audio path is unaffected; this lock only serializes
/// control-plane JNI calls.
struct HandleRegistry<T> {
    next_id: AtomicI64,
    entries: Mutex<Vec<(i64, T)>>,
}

impl<T> HandleRegistry<T> {
    const fn new() -> Self {
        Self {
            next_id: AtomicI64::new(1),
            entries: Mutex::new(Vec::new()),
        }
    }

    fn insert(&self, value: T) -> i64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.lock().push((id, value));
        id
    }

    fn contains(&self, id: i64) -> bool {
        self.lock().iter().any(|(entry_id, _)| *entry_id == id)
    }

    fn with<R>(&self, id: i64, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut entries = self.lock();
        let (_, value) = entries.iter_mut().find(|(entry_id, _)| *entry_id == id)?;
        Some(f(value))
    }

    fn remove(&self, id: i64) -> Option<T> {
        let mut entries = self.lock();
        let index = entries.iter().position(|(entry_id, _)| *entry_id == id)?;
        Some(entries.swap_remove(index).1)
    }

    fn lock(&self) -> MutexGuard<'_, Vec<(i64, T)>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The interval of the Shift transposition gesture: from Do0 to the tapped
/// button (`Specs/MeloPresto_Jammer_Spec.md` section 8.6). The gesture and its
/// Do0 origin belong to this app. The Kernel supplies both notes' lattice
/// positions and refuses a button that is not one of its notes.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn shift_delta_from_do0(n_per: i32, n_gen: i32) -> Option<(i32, i32)> {
    let position = |json: String| -> Option<(i32, i32)> {
        let note: serde_json::Value = serde_json::from_str(&json).ok()?;
        Some((
            i32::try_from(note["nPer"].as_i64()?).ok()?,
            i32::try_from(note["nGen"].as_i64()?).ok()?,
        ))
    };
    let do_class = melo_api::canonical_note_class_catalog()
        .into_iter()
        .find(|(_, name)| name == "Do")?
        .0;
    let do0 = position(melo_api::note_for_class_octave_json(do_class, 0).ok()?)?;
    let target = position(melo_api::note_for_lattice_json(n_per, n_gen).ok()?)?;
    Some((target.0 - do0.0, target.1 - do0.1))
}

/// The label of the pitch each note sounds now, for the UI to draw during a
/// key change. `notes_json` is a flat list of lattice positions,
/// `[nPer, nGen, nPer, nGen, …]`; the reply lists one label (such as `"F♯4"`)
/// or `null` per position, in the same order.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn note_pitch_labels_json(control: &AudioSharedControl, notes_json: &str) -> Result<String, String> {
    let flat: Vec<i32> = serde_json::from_str(notes_json).map_err(|error| error.to_string())?;
    if flat.len() % 2 != 0 {
        return Err("A lattice position needs both nPer and nGen".into());
    }
    let notes: Vec<(i32, i32)> = flat.chunks_exact(2).map(|pair| (pair[0], pair[1])).collect();
    serde_json::to_string(&control.reference.note_pitch_labels(&notes)).map_err(|error| error.to_string())
}

/// One captured performance event as the app's Kotlin reads it. A tuning
/// state names what produced it: `preset_index` for a prepared state, or
/// `reference_interval` (`[nPer, nGen]`) for a key change.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn captured_event_json(captured: &crate::performance_ring::CapturedEvent) -> serde_json::Value {
    serde_json::json!({
        "captured_ns": captured.captured_ns,
        "event": captured.event,
        "tuning": captured.tuning,
        "preset_index": captured.preset_index,
        "reference_interval": captured.reference_interval.map(|(n_per, n_gen)| [n_per, n_gen]),
    })
}

/// The Reference Pitches a preparer states with a snapshot and its bank of
/// `bank_len` prepared states: `{"initial": identity or null, "presets":
/// [identity, …]}`. An identity is a conventional pitch name and the key
/// changes made since, in the shape `melo-api` writes a staff's Reference
/// Pitch identity: `{"initial":{"step":"D","alter":0,"octave":4},
/// "displacement":{"nPer":0,"nGen":0}}`. Every prepared state states one; the
/// start may state none.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
fn stated_reference_names(
    names_json: &str,
    bank_len: usize,
) -> Result<(Option<crate::reference_identity::StatedReference>, Vec<crate::reference_identity::StatedReference>), String> {
    fn identity(value: &serde_json::Value) -> Result<crate::reference_identity::StatedReference, String> {
        let fields = value.as_object().filter(|fields| fields.len() == 2).ok_or("A Reference Pitch identity states exactly initial and displacement")?;
        let name = fields.get("initial").filter(|name| name.is_object()).ok_or("A Reference Pitch identity states no pitch name")?;
        let displacement = fields.get("displacement").and_then(serde_json::Value::as_object).filter(|d| d.len() == 2).ok_or("A Reference Pitch identity states no displacement")?;
        let interval = |key: &str| displacement.get(key).and_then(serde_json::Value::as_i64).and_then(|n| i16::try_from(n).ok()).ok_or_else(|| format!("A Reference Pitch displacement needs a whole {key} in the counted range"));
        Ok(crate::reference_identity::StatedReference { name: name.to_string(), n_per: interval("nPer")?, n_gen: interval("nGen")? })
    }
    let serde_json::Value::Object(stated) = serde_json::from_str(names_json).map_err(|error| error.to_string())? else {
        return Err("Reference Pitch identities must be an object".into());
    };
    if stated.len() != 2 {
        return Err("Reference Pitch identities must state exactly initial and presets".into());
    }
    let start = match stated.get("initial").ok_or("Reference Pitch identities state no initial")? {
        serde_json::Value::Null => None,
        value => Some(identity(value)?),
    };
    let prepared = stated.get("presets").and_then(serde_json::Value::as_array).ok_or("Reference Pitch identities state no presets")?;
    if prepared.len() != bank_len {
        return Err("Every prepared state must state its Reference Pitch".into());
    }
    Ok((start, prepared.iter().map(identity).collect::<Result<_, _>>()?))
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    // `jstring` and `ptr` are used by the always-built string getters;
    // `JString` is only needed by the debug-bridge string setters.
    use jni::objects::{JFloatArray, JIntArray, JString};
    use jni::sys::jstring;
    use jni::{
        objects::{GlobalRef, JClass, JObject},
        sys::{jboolean, jfloat, jint, jlong, JNI_VERSION_1_6},
        JNIEnv, JavaVM, NativeMethod,
    };
    use oboe::{AudioOutputCallback, AudioOutputStreamSafe, AudioStream, AudioStreamBase, AudioStreamSafe};
    use std::ptr;
    use std::{
        ffi::c_void,
        sync::{Arc, Once, OnceLock},
    };

    /// The most values one call hands the app's audio thread for a hosted
    /// synthesizer: room for every packet of a sixteen-note chord and its setup.
    const HOSTED_TAKE_VALUES: usize = 512;

    static ANDROID_CONTEXT_INIT: Once = Once::new();
    static APP_CONTEXT: OnceLock<GlobalRef> = OnceLock::new();
    static AUDIO_HANDLES: HandleRegistry<NativeAudioHandle> = HandleRegistry::new();

    pub(super) struct NativeAudioHandle {
        /// The MeloPresto Sound library the app handed over in `nativeCreate`.
        library: Arc<JammerLibrary>,
        control: Arc<AudioSharedControl>,
        prepared: Option<melo_api::DtSnapshotDto>,
        tuning_presets: Vec<melo_api::DtTuningDto>,
        stream: Option<oboe::AudioStreamAsync<oboe::Output, JammerAudioCallback>>,
        /// The MIDI port the notes are also sent to, when one is open.
        midi_port: Option<crate::midi_port::JammerMidiPort>,
        /// The hosted synthesizer that plays, when one is open.
        hosted: Arc<HostedChannel>,
        /// The frames the stream asks for in one callback, as last chosen from its burst.
        callback_frames: i32,
    }

    impl NativeAudioHandle {
        fn new(library: JammerLibrary) -> Self {
            let control = Arc::new(AudioSharedControl::new());
            Self {
                library: Arc::new(library),
                hosted: Arc::new(HostedChannel::new(Arc::clone(&control))),
                callback_frames: OUTPUT_CALLBACK_FRAMES as i32,
                control,
                prepared: None,
                tuning_presets: Vec::new(),
                stream: None,
                midi_port: None,
            }
        }

        /// Opens the output to a hosted AAP (Audio Plugins For Android)
        /// synthesizer: the shared selection decides the mode from the
        /// profile of the plug-in's exact build. From here on the stream
        /// plays its frames. `serial` is the app's number for this
        /// opening, which every later call names. Returns the description as JSON.
        fn open_hosted_synth(
            &mut self,
            serial: u64,
            package: &str,
            plugin_id: &str,
            version_name: &str,
            version_code: u64,
            has_midi2_port: bool,
            profiles: &str,
        ) -> Result<String, String> {
            let (prepared, library) = (self.prepared.clone(), Arc::clone(&self.library));
            let (synth, description) = crate::hosted_synth::JammerHostedSynth::open_aap_stated(
                package, plugin_id, version_name, version_code, has_midi2_port, profiles,
                || match prepared {
                    Some(stated) => Ok(stated),
                    None => melo_realtime_session::melo_support_unprepared_state(&crate::stated_tuning::default_sound_tuning(&library)?),
                },
            )?;
            self.hosted.open(serial, synth);
            Ok(description.to_string())
        }

        /// Opens the MIDI port output: the shared selection decides the mode
        /// from what the jammist states about the receiver, or else from the
        /// port's profile. Returns its description as JSON.
        fn open_midi_port(&mut self, name: &str, version: &str, route: &str, transport: &str, profiles: &str, receiver: &str) -> Result<String, String> {
            let (port, description) = crate::midi_port::JammerMidiPort::open(name, version, route, transport, profiles, receiver)?;
            while self.control.port_events.pop().is_some() {}
            self.control.port_events.overflow.store(false, Ordering::Release);
            self.midi_port = Some(port);
            self.control.port_active.store(true, Ordering::Release);
            Ok(description.to_string())
        }

        fn take_midi_port_json(&mut self) -> String {
            match self.midi_port.as_mut() {
                Some(port) => midi_port_take_json(&self.control, port),
                None => "[]".to_string(),
            }
        }

        /// Closes the MIDI port output and returns the packets that end what
        /// it still holds: the events not yet taken, then every held note's release.
        fn close_midi_port(&mut self) -> String {
            self.control.port_active.store(false, Ordering::Release);
            let Some(mut port) = self.midi_port.take() else {
                return "[]".to_string();
            };
            let mut packets = port.take_preceding_packets();
            while let Some(captured) = self.control.port_events.pop() {
                packets.extend(port.packets_for(&captured.event));
            }
            packets.extend(port.release_all());
            crate::midi_port::packets_json(&packets).to_string()
        }

        fn start(&mut self) -> Result<(), String> {
            if self.stream.is_some() {
                return Ok(());
            }
            let open = |callback: JammerAudioCallback, rate: i32, frames: i32| {
                oboe::AudioStreamBuilder::default()
                    .set_stereo()
                    .set_f32()
                    .set_sample_rate(rate)
                    .set_frames_per_callback(frames)
                    .set_performance_mode(oboe::PerformanceMode::LowLatency)
                    .set_sharing_mode(oboe::SharingMode::Shared)
                    .set_usage(oboe::Usage::Game)
                    .set_content_type(oboe::ContentType::Music)
                    .set_callback(callback)
                    .open_stream()
                    .map_err(|err| format!("open Oboe stream: {err:?}"))
            };
            let callback = |rate: i32| -> Result<(JammerAudioCallback, Option<f32>), String> {
                let (core, start_name) = stream_core(rate as f32, &self.library, self.prepared.as_ref(), &self.tuning_presets, &self.control)?;
                Ok((JammerAudioCallback { core, control: Arc::clone(&self.control), tuner: BufferTuner::default() }, start_name))
            };
            let mut rate = DEFAULT_SAMPLE_RATE as i32;
            let mut frames = OUTPUT_CALLBACK_FRAMES as i32;
            // The sample rate does not change the Reference Pitch, so the
            // first core's answer holds for a core built again at another rate.
            let (first, start_name) = callback(rate)?;
            let mut stream = open(first, rate, frames)?;
            // The device may not give 48 kHz (e.g. an OpenSL ES fallback pinned
            // to the hardware rate): the negotiated rate is adopted, and the
            // hosted synthesizer is opened at it. And
            // the callback is made a whole number of the stream's bursts. Each
            // needs the stream opened again, at most once.
            let opened_rate = stream.get_sample_rate();
            if !(8_000..=192_000).contains(&opened_rate) {
                return Err(format!("unusable Oboe sample rate {opened_rate}"));
            }
            let wanted = callback_frames_for_burst(stream.get_frames_per_burst());
            if opened_rate != rate || wanted != frames {
                drop(stream);
                rate = opened_rate;
                frames = wanted;
                stream = open(callback(rate)?.0, rate, frames)?;
                let reopened = stream.get_sample_rate();
                if reopened != rate {
                    return Err(format!("Oboe sample rate changed between opens: {rate} then {reopened}"));
                }
            }
            // What was queued for an earlier stream is not played, and a hosted
            // synthesizer rendering at another rate is refused until it reopens.
            self.control.hosted_audio.stream_started(rate as u32);
            stream
                .request_start()
                .map_err(|err| format!("start Oboe stream: {err:?}"))?;
            self.callback_frames = frames;
            self.stream = Some(stream);
            if let Some(reference_hz) = start_name {
                self.control.reference.restarted(reference_hz);
            }
            Ok(())
        }

        fn prepare_snapshot(
            &mut self,
            snapshot: melo_api::DtSnapshotDto,
            tuning_presets: Vec<melo_api::DtTuningDto>,
            reference_names_json: &str,
        ) -> Result<melo_api::DtSnapshotDto, String> {
            // The whole preparation is checked while the running stream is untouched.
            let PreparedCandidate { actual, reference_hz, start_name, prepared_names } =
                prepare_candidate(&self.library, snapshot, &tuning_presets, reference_names_json)?;
            self.stop();
            // With the stream stopped nothing else renames the Reference Pitch.
            self.control.reference.prepared(start_name, prepared_names, reference_hz)?;
            self.control.queue.drain_discard();
            while self.control.performance.pop().is_some() {}
            self.control.atomic_all_off.store(false, Ordering::Release);
            self.control.atomic_silence_now.store(false, Ordering::Release);
            self.control
                .performance_fence_ns
                .store(0, Ordering::Release);
            self.control
                .performance
                .overflow
                .store(false, Ordering::Release);
            self.control
                .performance_revision
                .store(actual.revision, Ordering::Release);
            // The new preparation replaces the performance a restart would take up.
            self.control.forget_performance_tuning();
            self.prepared = Some(actual.clone());
            self.hosted.prepared(&actual);
            if let Some(port) = &mut self.midi_port {
                port.prepare_performance(self.control.continuous.revision(), std::iter::from_fn(|| self.control.port_events.pop().map(|c| c.event)));
            }
            self.tuning_presets = tuning_presets;
            self.start()?;
            Ok(actual)
        }

        fn stop(&mut self) {
            if let Some(stream) = self.stream.as_mut() {
                let _ = stream.request_stop();
            }
            self.stream = None;
            self.control.stream_stopped();
        }

        fn audio_route_json(&mut self)->Result<String,String> {
            let stream=self.stream.as_mut().ok_or("Phone audio output is not running")?;
            if !matches!(stream.get_state(),oboe::StreamState::Starting|oboe::StreamState::Started) {
                return Err("Phone audio stream stopped or disconnected; prepare again".into());
            }
            let device=stream.get_device_id();
            // OpenSL ES may report device 0. Preserve that playable fallback;
            // the SDK must not apply route-specific calibration to it.
            Ok(serde_json::json!({"device_id":device,"sample_rate":stream.get_sample_rate(),"buffer_frames":stream.get_buffer_size_in_frames(),"burst_frames":stream.get_frames_per_burst(),"callback_frames":self.callback_frames,"backend":format!("{:?}",stream.get_audio_api())}).to_string())
        }
    }

    struct JammerAudioCallback {
        core: JammerAudioCore,
        control: Arc<AudioSharedControl>,
        tuner: BufferTuner,
    }

    impl AudioOutputCallback for JammerAudioCallback {
        type FrameType = (f32, oboe::Stereo);

        fn on_audio_ready(
            &mut self,
            _audio_stream: &mut dyn AudioOutputStreamSafe,
            audio_data: &mut [(f32, f32)],
        ) -> oboe::DataCallbackResult {
            // Debug builds only: the latency tap's stamps of this callback (see `latency_tap`).
            #[cfg(feature = "jammer-debug-param-bridge")]
            let tapped = crate::latency_tap::enabled().then(|| {
                let written = _audio_stream.get_frames_written();
                crate::latency_tap::callback_begins(written);
                crate::latency_tap::stream_facts([
                    _audio_stream.get_performance_mode() as i64,
                    _audio_stream.get_sharing_mode() as i64,
                    i64::from(_audio_stream.get_sample_rate()),
                    i64::from(_audio_stream.get_buffer_size_in_frames()),
                    i64::from(_audio_stream.get_buffer_capacity_in_frames()),
                    i64::from(_audio_stream.get_frames_per_burst()),
                    _audio_stream.get_audio_api() as i64,
                ]);
                (written, crate::latency_tap::now_ns())
            });
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.core.render_frames(&self.control, audio_data);
            }));
            #[cfg(feature = "jammer-debug-param-bridge")]
            if let Some((written, entry_ns)) = tapped {
                // CLOCK_MONOTONIC is 1 on Android.
                let presented = _audio_stream.get_timestamp(1).ok().map(|stamp| (stamp.position, stamp.timestamp));
                let underruns = _audio_stream.get_xrun_count().map_or(-1, i64::from);
                crate::latency_tap::callback_ends(written, entry_ns, presented, underruns, audio_data.iter().map(|frame| frame.0));
            }
            // One burst more of buffer after each new underrun, bounded; the
            // calls are the stream's own getters and setter, which a callback may make.
            if let Ok(underruns) = _audio_stream.get_xrun_count() {
                let buffer = _audio_stream.get_buffer_size_in_frames();
                let burst = _audio_stream.get_frames_per_burst();
                let capacity = _audio_stream.get_buffer_capacity_in_frames();
                let rate = _audio_stream.get_sample_rate();
                let frames = audio_data.len() as i32;
                if let Some(size) = self.tuner.after_callback(underruns, buffer, burst, capacity, frames, rate) {
                    let _ = _audio_stream.set_buffer_size_in_frames(size);
                }
            }
            if outcome.is_err() {
                // A panic anywhere in the engine must not unwind into
                // Oboe's C++ frame: emit silence and keep the stream alive.
                for frame in audio_data.iter_mut() {
                    *frame = (0.0, 0.0);
                }
            }
            oboe::DataCallbackResult::Continue
        }
    }

    #[no_mangle]
    pub unsafe extern "system" fn JNI_OnLoad(
        vm: *mut jni::sys::JavaVM,
        _reserved: *mut c_void,
    ) -> jint {
        guard(0, || match register_natives(vm) {
            Ok(()) => JNI_VERSION_1_6,
            Err(_) => 0,
        })
    }

    fn register_natives(vm: *mut jni::sys::JavaVM) -> Result<(), String> {
        let java_vm = unsafe { JavaVM::from_raw(vm) }.map_err(|err| err.to_string())?;
        let mut env = java_vm.get_env().map_err(|err| err.to_string())?;
        let methods = [
            NativeMethod {
                name: "nativePrepareSnapshotJson".into(),
                sig: "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
                fn_ptr: native_prepare_snapshot_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeNotePitchLabelsJson".into(),
                sig: "(JLjava/lang/String;)Ljava/lang/String;".into(),
                fn_ptr: native_note_pitch_labels_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeTakePerformanceJson".into(),
                sig: "(JJ)Ljava/lang/String;".into(),
                fn_ptr: native_take_performance_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeMidiPortOpenJson".into(),
                sig: "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
                fn_ptr: native_midi_port_open_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeMidiPortRoutesJson".into(),
                sig: "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
                fn_ptr: native_midi_port_routes_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeMidiPortTakeJson".into(),
                sig: "(J)Ljava/lang/String;".into(),
                fn_ptr: native_midi_port_take_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeMidiPortCloseJson".into(),
                sig: "(J)Ljava/lang/String;".into(),
                fn_ptr: native_midi_port_close_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedSynthOpenJson".into(),
                sig: "(JJLjava/lang/String;Ljava/lang/String;Ljava/lang/String;JZLjava/lang/String;)Ljava/lang/String;".into(),
                fn_ptr: native_hosted_synth_open_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedChannelOpen".into(),
                sig: "(J)J".into(),
                fn_ptr: native_hosted_channel_open as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedChannelClose".into(),
                sig: "(J)V".into(),
                fn_ptr: native_hosted_channel_close as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedStreamRate".into(),
                sig: "(J)I".into(),
                fn_ptr: native_hosted_stream_rate as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedChannelTake".into(),
                sig: "(JJ[I)I".into(),
                fn_ptr: native_hosted_channel_take as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedChannelPlay".into(),
                sig: "(JJI[F[FI)J".into(),
                fn_ptr: native_hosted_channel_play as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedChannelFadeOut".into(),
                sig: "(JJ)V".into(),
                fn_ptr: native_hosted_channel_fade_out as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedChannelAwait".into(),
                sig: "(JJIIIJ)J".into(),
                fn_ptr: native_hosted_channel_await as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedSynthRelease".into(),
                sig: "(JJ)V".into(),
                fn_ptr: native_hosted_synth_release as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedSynthClose".into(),
                sig: "(JJ)J".into(),
                fn_ptr: native_hosted_synth_close as *mut c_void,
            },
            NativeMethod {
                name: "nativeAudioRouteJson".into(),
                sig: "(J)Ljava/lang/String;".into(),
                fn_ptr: native_audio_route_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeCreate".into(),
                sig: "(Landroid/content/Context;Ljava/lang/String;)J".into(),
                fn_ptr: native_create as *mut c_void,
            },
            NativeMethod {
                name: "nativeDestroy".into(),
                sig: "(J)V".into(),
                fn_ptr: native_destroy as *mut c_void,
            },
            NativeMethod {
                name: "nativeStart".into(),
                sig: "(J)I".into(),
                fn_ptr: native_start as *mut c_void,
            },
            NativeMethod {
                name: "nativeStop".into(),
                sig: "(J)V".into(),
                fn_ptr: native_stop as *mut c_void,
            },
            NativeMethod {
                name: "nativeAllOff".into(),
                sig: "(J)V".into(),
                fn_ptr: native_all_off as *mut c_void,
            },
            NativeMethod {
                name: "nativeSilenceNow".into(),
                sig: "(J)V".into(),
                fn_ptr: native_silence_now as *mut c_void,
            },
            NativeMethod {
                name: "nativeTransposeReferenceByLatticeInterval".into(),
                sig: "(JIIJ)Z".into(),
                fn_ptr: native_transpose_reference_by_lattice_interval as *mut c_void,
            },
            NativeMethod {
                name: "nativeSelectTuningPreset".into(),
                sig: "(JIJ)Z".into(),
                fn_ptr: native_select_tuning_preset as *mut c_void,
            },
            NativeMethod {
                name: "nativeShiftDeltaFromDo0".into(),
                sig: "(II)J".into(),
                fn_ptr: native_shift_delta_from_do0 as *mut c_void,
            },
            NativeMethod {
                name: "melo_jammer_audio_note_on_2032".into(),
                sig: "(JIFJ)V".into(),
                fn_ptr: melo_jammer_audio_note_on_2032 as *mut c_void,
            },
            NativeMethod {
                name: "melo_jammer_audio_note_off_2032".into(),
                sig: "(JIJ)V".into(),
                fn_ptr: melo_jammer_audio_note_off_2032 as *mut c_void,
            },
            NativeMethod {
                name: "nativeSubmitMotionSample".into(),
                sig: "(JJZFFFFI)V".into(),
                fn_ptr: native_submit_motion_sample as *mut c_void,
            },
            NativeMethod {
                name: "nativeSetShiftActive".into(),
                sig: "(JZ)V".into(),
                fn_ptr: native_set_shift_active as *mut c_void,
            },
            NativeMethod {
                name: "nativeLessonClick".into(),
                sig: "(JZ)V".into(),
                fn_ptr: native_lesson_click as *mut c_void,
            },
            NativeMethod {
                name: "nativeHostedHeldNotesEnded".into(),
                sig: "(J)J".into(),
                fn_ptr: native_hosted_held_notes_ended as *mut c_void,
            },
            NativeMethod {
                name: "nativeBlueAxisConsonanceCue".into(),
                sig: "(J)Z".into(),
                fn_ptr: native_blue_axis_consonance_cue as *mut c_void,
            },
            NativeMethod {
                name: "nativeMotionExpressionSnapshotJson".into(),
                sig: "(J)Ljava/lang/String;".into(),
                fn_ptr: native_motion_expression_snapshot_json as *mut c_void,
            },
        ];
        env.register_native_methods("org/melopresto/jammer/JammerAudioEngine", &methods)
            .map_err(|err| err.to_string())?;
        #[cfg(feature = "jammer-debug-param-bridge")]
        register_debug_bridge_natives(&mut env)?;
        Ok(())
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    fn register_debug_bridge_natives(env: &mut JNIEnv) -> Result<(), String> {
        let methods = [
            NativeMethod {
                name: "nativeSetParamF32".into(),
                sig: "(JLjava/lang/String;F)I".into(),
                fn_ptr: native_set_param_f32 as *mut c_void,
            },
            NativeMethod {
                name: "nativeSetParamBool".into(),
                sig: "(JLjava/lang/String;Z)I".into(),
                fn_ptr: native_set_param_bool as *mut c_void,
            },
            NativeMethod {
                name: "nativeSetTuningSnapshot".into(),
                sig: "(JLjava/lang/String;Ljava/lang/String;FFFFFF)I".into(),
                fn_ptr: native_set_tuning_snapshot as *mut c_void,
            },
            NativeMethod {
                name: "nativeSnapshotJson".into(),
                sig: "(J)Ljava/lang/String;".into(),
                fn_ptr: native_snapshot_json as *mut c_void,
            },
            NativeMethod {
                name: "nativeLatencyTapStart".into(),
                sig: "(Ljava/lang/String;)Ljava/lang/String;".into(),
                fn_ptr: native_latency_tap_start as *mut c_void,
            },
            NativeMethod {
                name: "nativeLatencyTapStop".into(),
                sig: "()Ljava/lang/String;".into(),
                fn_ptr: native_latency_tap_stop as *mut c_void,
            },
        ];
        env.register_native_methods("org/melopresto/jammer/MeloSimDebugBridgeNative", &methods)
            .map_err(|err| err.to_string())
    }

    /// Creates the native audio handle over `library_json`, the MeloPresto
    /// Sound library text the app read from its APK asset, which the engine
    /// reads for facts alone. Returns 0 (no engine) when the text is not a
    /// library.
    unsafe extern "system" fn native_create(
        mut env: JNIEnv,
        _class: JClass,
        context: JObject,
        library_json: JString,
    ) -> jlong {
        guard(0, || {
            if ensure_android_context(&mut env, context).is_err() {
                return 0;
            }
            let Ok(text) = env.get_string(&library_json).map(String::from) else {
                return 0;
            };
            let Ok(library) = JammerLibrary::parse(&text) else {
                return 0;
            };
            AUDIO_HANDLES.insert(NativeAudioHandle::new(library)) as jlong
        })
    }

    unsafe extern "system" fn native_destroy(_env: JNIEnv, _class: JClass, handle: jlong) {
        guard((), || {
            // `remove` waits for any in-flight registry access to finish, and once
            // it returns no other thread can reach this handle, so stopping and
            // dropping outside the lock is exclusive.
            let Some(mut audio) = AUDIO_HANDLES.remove(handle) else {
                return;
            };
            audio.stop();
        })
    }

    unsafe extern "system" fn native_start(_env: JNIEnv, _class: JClass, handle: jlong) -> jint {
        guard(-1, || {
            match AUDIO_HANDLES.with(handle, |audio| audio.start().is_ok()) {
                Some(true) => 0,
                _ => -1,
            }
        })
    }

    unsafe extern "system" fn native_stop(_env: JNIEnv, _class: JClass, handle: jlong) {
        guard((), || {
            AUDIO_HANDLES.with(handle, |audio| {
                audio.control.invalidate_motion_sample();
                audio.control.set_shift_active(false);
                audio.control.request_all_off();
                audio.stop();
            });
        })
    }

    unsafe extern "system" fn native_prepare_snapshot_json(
        mut env: JNIEnv,
        _class: JClass,
        handle: jlong,
        json: JString,
        presets_json: JString,
        reference_names_json: JString,
    ) -> jstring {
        let result = (|| -> Result<String, String> {
            let input: String = env.get_string(&json).map_err(|e| e.to_string())?.into();
            if input.len() > 32768 {
                return Err("Snapshot exceeds configuration limit".into());
            }
            let snapshot = serde_json::from_str(&input).map_err(|e| e.to_string())?;
            let presets_input: String = env.get_string(&presets_json).map_err(|e| e.to_string())?.into();
            if presets_input.len() > 32768 { return Err("Tuning preset bank exceeds configuration limit".into()); }
            let presets = serde_json::from_str(&presets_input).map_err(|e| e.to_string())?;
            let names_input: String = env.get_string(&reference_names_json).map_err(|e| e.to_string())?.into();
            if names_input.len() > 32768 { return Err("Reference Pitch names exceed configuration limit".into()); }
            let snapshot = AUDIO_HANDLES
                .with(handle, |audio| audio.prepare_snapshot(snapshot, presets, &names_input))
                .ok_or("Audio handle is unavailable")??;
            serde_json::to_string(&snapshot).map_err(|e| e.to_string())
        })();
        match result {
            Ok(json) => env
                .new_string(json)
                .map(|s| s.into_raw())
                .unwrap_or(ptr::null_mut()),
            Err(error) => {
                let _ = env.throw_new("java/lang/IllegalStateException", error);
                ptr::null_mut()
            }
        }
    }

    /// The label of the pitch each note sounds now, or `null` when the labels
    /// cannot be stated; see `note_pitch_labels_json`.
    unsafe extern "system" fn native_note_pitch_labels_json(mut env: JNIEnv, _class: JClass, handle: jlong, notes_json: JString) -> jstring {
        guard(ptr::null_mut(), || {
            let Ok(notes) = env.get_string(&notes_json).map(String::from) else { return ptr::null_mut() };
            if notes.len() > 65536 { return ptr::null_mut(); }
            match AUDIO_HANDLES.with(handle, |audio| note_pitch_labels_json(&audio.control, &notes)) {
                Some(Ok(labels)) => env.new_string(labels).map(|s| s.into_raw()).unwrap_or(ptr::null_mut()),
                _ => ptr::null_mut(),
            }
        })
    }

    /// Opens the MIDI port output for the named destination; throws with the
    /// reason when the port cannot be served.
    unsafe extern "system" fn native_midi_port_open_json(
        mut env: JNIEnv,
        _class: JClass,
        handle: jlong,
        name: JString,
        version: JString,
        route: JString,
        transport: JString,
        profiles: JString,
        receiver: JString,
    ) -> jstring {
        guard(ptr::null_mut(), || {
            let mut text = |value: &JString| env.get_string(value).map(String::from).map_err(|err| err.to_string());
            let arguments =
                (|| Ok::<_, String>((text(&name)?, text(&version)?, text(&route)?, text(&transport)?, text(&profiles)?, text(&receiver)?)))();
            let opened = arguments.and_then(|(name, version, route, transport, profiles, receiver)| {
                AUDIO_HANDLES
                    .with(handle, |audio| audio.open_midi_port(&name, &version, &route, &transport, &profiles, &receiver))
                    .ok_or("Phone audio handle unavailable".to_string())
                    .and_then(|result| result)
            });
            match opened {
                Ok(value) => env.new_string(value).map(|s| s.into_raw()).unwrap_or(ptr::null_mut()),
                Err(error) => {
                    let _ = env.throw_new("java/lang/IllegalStateException", error);
                    ptr::null_mut()
                }
            }
        })
    }

    /// The routes this destination can use, as JSON; throws when its
    /// transport or receiver profiles cannot be read.
    unsafe extern "system" fn native_midi_port_routes_json(
        mut env: JNIEnv, _class: JClass, name: JString, version: JString, route: JString, transport: JString, profiles: JString,
    ) -> jstring {
        guard(ptr::null_mut(), || {
            let mut text = |value: &JString| env.get_string(value).map(String::from).map_err(|err| err.to_string());
            let listed = (|| Ok::<_, String>((
                text(&name)?, text(&version)?, text(&route)?, text(&transport)?, text(&profiles)?,
            )))().and_then(|(name, version, route, transport, profiles)| {
                crate::midi_port::route_choices_json(&name, &version, &route, &transport, &profiles)
            });
            match listed {
                Ok(value) => env.new_string(value).map(|s| s.into_raw()).unwrap_or(ptr::null_mut()),
                Err(error) => {
                    let _ = env.throw_new("java/lang/IllegalStateException", error);
                    ptr::null_mut()
                }
            }
        })
    }

    /// The byte packets for the notes played since the last call.
    unsafe extern "system" fn native_midi_port_take_json(env: JNIEnv, _class: JClass, handle: jlong) -> jstring {
        guard(ptr::null_mut(), || {
            let packets = AUDIO_HANDLES.with(handle, NativeAudioHandle::take_midi_port_json).unwrap_or_else(|| "[]".to_string());
            env.new_string(packets).map(|s| s.into_raw()).unwrap_or(ptr::null_mut())
        })
    }

    /// Closes the MIDI port output; the reply holds the packets that release what it held.
    unsafe extern "system" fn native_midi_port_close_json(env: JNIEnv, _class: JClass, handle: jlong) -> jstring {
        guard(ptr::null_mut(), || {
            let packets = AUDIO_HANDLES.with(handle, NativeAudioHandle::close_midi_port).unwrap_or_else(|| "[]".to_string());
            env.new_string(packets).map(|s| s.into_raw()).unwrap_or(ptr::null_mut())
        })
    }

    /// Opens the output to the named hosted AAP synthesizer; throws with
    /// the reason when the plug-in cannot be served.
    unsafe extern "system" fn native_hosted_synth_open_json(
        mut env: JNIEnv,
        _class: JClass,
        handle: jlong,
        serial: jlong,
        package: JString,
        plugin_id: JString,
        version_name: JString,
        version_code: jlong,
        has_midi2_port: jboolean,
        profiles: JString,
    ) -> jstring {
        guard(ptr::null_mut(), || {
            let mut text = |value: &JString| env.get_string(value).map(String::from).map_err(|err| err.to_string());
            let arguments = (|| Ok::<_, String>((text(&package)?, text(&plugin_id)?, text(&version_name)?, text(&profiles)?)))();
            let opened = arguments.and_then(|(package, plugin_id, version_name, profiles)| {
                let version_code = u64::try_from(version_code).map_err(|_| "a version code is not negative".to_string())?;
                AUDIO_HANDLES
                    .with(handle, |audio| {
                        audio.open_hosted_synth(serial as u64, &package, &plugin_id, &version_name, version_code, has_midi2_port != 0, &profiles)
                    })
                    .ok_or("Phone audio handle unavailable".to_string())
                    .and_then(|result| result)
            });
            match opened {
                Ok(value) => env.new_string(value).map(|s| s.into_raw()).unwrap_or(ptr::null_mut()),
                Err(error) => {
                    let _ = env.throw_new("java/lang/IllegalStateException", error);
                    ptr::null_mut()
                }
            }
        })
    }

    /// The hosted channel a pointer from `nativeHostedChannelOpen` names;
    /// None for 0. The app passes only a pointer it opened and has not closed.
    unsafe fn hosted_channel<'a>(channel: jlong) -> Option<&'a HostedChannel> {
        (channel != 0).then(|| unsafe { &*(channel as *const HostedChannel) })
    }

    /// Opens the hosted thread's own way into the engine: a counted
    /// reference that lives until `nativeHostedChannelClose`, whatever
    /// happens to the engine's handle meanwhile. 0 when the handle is gone.
    unsafe extern "system" fn native_hosted_channel_open(_env: JNIEnv, _class: JClass, handle: jlong) -> jlong {
        guard(0, || AUDIO_HANDLES.with(handle, |audio| Arc::into_raw(Arc::clone(&audio.hosted)) as jlong).unwrap_or(0))
    }

    unsafe extern "system" fn native_hosted_channel_close(_env: JNIEnv, _class: JClass, channel: jlong) {
        guard((), || {
            if channel != 0 {
                // SAFETY: the pointer came from `Arc::into_raw` in `native_hosted_channel_open`, once.
                drop(unsafe { Arc::from_raw(channel as *const HostedChannel) });
            }
        })
    }

    /// The rate the output stream runs at; 0 before it first started.
    unsafe extern "system" fn native_hosted_stream_rate(_env: JNIEnv, _class: JClass, handle: jlong) -> jint {
        guard(0, || AUDIO_HANDLES.with(handle, |audio| audio.hosted.stream_rate() as jint).unwrap_or(0))
    }

    /// Writes the UMP packets for the notes played since the last call into
    /// `words` and returns how many values it wrote. `serial` names the
    /// opening; for any other than the current one nothing is written.
    /// Takes no lock while no note waits.
    unsafe extern "system" fn native_hosted_channel_take(env: JNIEnv, _class: JClass, channel: jlong, serial: jlong, words: JIntArray) -> jint {
        guard(0, || {
            let Some(channel) = (unsafe { hosted_channel(channel) }) else { return 0 };
            let mut buffer = [0i32; HOSTED_TAKE_VALUES];
            let room = env.get_array_length(&words).map_or(0, |length| (length.max(0) as usize).min(buffer.len()));
            let written = channel.take(serial as u64, &mut buffer[..room]);
            if written > 0 && env.set_int_array_region(&words, 0, &buffer[..written]).is_err() {
                return 0;
            }
            written as jint
        })
    }

    /// The most frames one call of `nativeHostedChannelPlay` hands over.
    const HOSTED_PLAY_FRAMES: usize = 1024;

    /// Queues one block of the hosted synthesizer's audio, rendered at
    /// `rate`, for the output stream; see `HostedChannel::play`. Never waits.
    unsafe extern "system" fn native_hosted_channel_play(
        env: JNIEnv,
        _class: JClass,
        channel: jlong,
        serial: jlong,
        rate: jint,
        left: JFloatArray,
        right: JFloatArray,
        frames: jint,
    ) -> jlong {
        guard(-1, || {
            let Some(channel) = (unsafe { hosted_channel(channel) }) else { return -1 };
            let frames = (frames.max(0) as usize).min(HOSTED_PLAY_FRAMES);
            let mut l = [0.0f32; HOSTED_PLAY_FRAMES];
            let mut r = [0.0f32; HOSTED_PLAY_FRAMES];
            if env.get_float_array_region(&left, 0, &mut l[..frames]).is_err()
                || env.get_float_array_region(&right, 0, &mut r[..frames]).is_err()
            {
                return -1;
            }
            channel.play(serial as u64, rate.max(0) as u32, &l[..frames], &r[..frames])
        })
    }

    unsafe extern "system" fn native_hosted_channel_fade_out(_env: JNIEnv, _class: JClass, channel: jlong, serial: jlong) {
        guard((), || {
            if let Some(channel) = unsafe { hosted_channel(channel) } {
                channel.fade_out(serial as u64);
            }
        })
    }

    /// Waits until the stream wants a block; see `HostedChannel::await_demand` and `pack_demand`.
    unsafe extern "system" fn native_hosted_channel_await(
        _env: JNIEnv,
        _class: JClass,
        channel: jlong,
        serial: jlong,
        rate: jint,
        reserve: jint,
        block: jint,
        timeout_ns: jlong,
    ) -> jlong {
        guard(3 << 56, || {
            let Some(channel) = (unsafe { hosted_channel(channel) }) else { return 3 << 56 };
            channel.await_demand(serial as u64, rate.max(0) as u32, reserve.max(0) as u64, block.max(1) as u64, timeout_ns.max(0) as u64)
        })
    }

    unsafe extern "system" fn native_hosted_synth_release(_env: JNIEnv, _class: JClass, handle: jlong, serial: jlong) {
        guard((), || {
            AUDIO_HANDLES.with(handle, |audio| audio.hosted.release(serial as u64));
        })
    }

    /// Closes the output to the hosted synthesizer; returns how many notes it left out.
    unsafe extern "system" fn native_hosted_synth_close(_env: JNIEnv, _class: JClass, handle: jlong, serial: jlong) -> jlong {
        guard(0, || {
            AUDIO_HANDLES.with(handle, |audio| audio.hosted.close(serial as u64)).unwrap_or(0) as jlong
        })
    }

    unsafe extern "system" fn native_audio_route_json(mut env:JNIEnv,_class:JClass,handle:jlong)->jstring {
        guard(ptr::null_mut(),||{
            match AUDIO_HANDLES.with(handle,NativeAudioHandle::audio_route_json).ok_or("Phone audio handle unavailable".to_string()).and_then(|r|r) {
                Ok(value)=>env.new_string(value).map(|s|s.into_raw()).unwrap_or(ptr::null_mut()),
                Err(error)=>{let _=env.throw_new("java/lang/IllegalStateException",error);ptr::null_mut()}
            }
        })
    }

    unsafe extern "system" fn native_take_performance_json(
        env: JNIEnv,
        _class: JClass,
        handle: jlong,
        polled_ns: jlong,
    ) -> jstring {
        guard(ptr::null_mut(), || {
            let json=AUDIO_HANDLES.with(handle,|audio|{
                let fence=audio.control.performance_fence_ns.load(Ordering::Acquire);
                let queued=polled_ns>=0 && audio.control.queue.push_at(AudioCmd::PerformanceFence,polled_ns as u64);
                let overflow=audio.control.performance.overflow.swap(false,Ordering::AcqRel) || !queued;
                let mut events=Vec::new();
                while let Some(captured)=audio.control.performance.pop(){events.push(captured_event_json(&captured));}
                serde_json::json!({"reset_required":overflow,"through_ns":fence.saturating_sub(50_000_000),"events":events}).to_string()
            }).unwrap_or_else(||"{\"reset_required\":true,\"events\":[]}".into());
            env.new_string(json)
                .map(|s| s.into_raw())
                .unwrap_or(ptr::null_mut())
        })
    }

    unsafe extern "system" fn native_all_off(_env: JNIEnv, _class: JClass, handle: jlong) {
        guard((), || {
            AUDIO_HANDLES.with(handle, |audio| {
                audio.control.invalidate_motion_sample();
                audio.control.set_shift_active(false);
                audio.control.request_all_off();
            });
        })
    }

    unsafe extern "system" fn native_silence_now(_env: JNIEnv, _class: JClass, handle: jlong) {
        guard((), || {
            AUDIO_HANDLES.with(handle, |audio| {
                audio.control.invalidate_motion_sample();
                audio.control.set_shift_active(false);
                audio.control.request_silence_now();
            });
        })
    }

    unsafe extern "system" fn native_transpose_reference_by_lattice_interval(
        _env: JNIEnv,
        _class: JClass,
        handle: jlong,
        delta_nPer: jint,
        delta_nGen: jint,
        captured_ns:jlong,
    ) -> jboolean {
        guard(0, || {
            AUDIO_HANDLES
                .with(handle, |audio| {
                    if audio
                        .control
                        .enqueue_reference_transpose_at(delta_nPer, delta_nGen, captured_ns.max(0) as u64)
                    {
                        1
                    } else {
                        audio.control.request_all_off();
                        0
                    }
                })
                .unwrap_or(0)
        })
    }

    unsafe extern "system" fn native_select_tuning_preset(
        _env: JNIEnv, _class: JClass, handle: jlong, index: jint, captured_ns: jlong,
    ) -> jboolean {
        guard(0, || AUDIO_HANDLES.with(handle, |audio| {
            if index >= 0 && (index as usize) < audio.tuning_presets.len() && captured_ns > 0
                && audio.control.enqueue_tuning_preset_at(index, captured_ns as u64) { 1 }
            else { audio.control.request_all_off(); 0 }
        }).unwrap_or(0))
    }

    unsafe extern "system" fn native_shift_delta_from_do0(
        _env: JNIEnv,
        _class: JClass,
        nPer: jint,
        nGen: jint,
    ) -> jlong {
        guard(
            i64::MIN as jlong,
            || match super::shift_delta_from_do0(nPer, nGen) {
                Some((delta_n_per, delta_n_gen)) => {
                    ((i64::from(delta_n_per) << 32) | i64::from(delta_n_gen as u32)) as jlong
                }
                None => i64::MIN as jlong,
            },
        )
    }

    unsafe extern "system" fn melo_jammer_audio_note_on_2032(
        _env: JNIEnv,
        _class: JClass,
        handle: jlong,
        note: jint,
        velocity: jfloat,
        captured_ns: jlong,
    ) {
        guard((), || {
            if let Ok(note) = u16::try_from(note) {
                AUDIO_HANDLES.with(handle, |audio| {
                    audio
                        .control
                        .enqueue_note_on_at(note, velocity, captured_ns.max(0) as u64);
                });
            }
        })
    }

    unsafe extern "system" fn melo_jammer_audio_note_off_2032(
        _env: JNIEnv,
        _class: JClass,
        handle: jlong,
        note: jint,
        captured_ns: jlong,
    ) {
        guard((), || {
            if let Ok(note) = u16::try_from(note) {
                AUDIO_HANDLES.with(handle, |audio| {
                    audio
                        .control
                        .enqueue_note_off_at(note, captured_ns.max(0) as u64);
                });
            }
        })
    }

    unsafe extern "system" fn native_submit_motion_sample(
        _env: JNIEnv,
        _class: JClass,
        handle: jlong,
        timestamp_ns: jlong,
        valid: jboolean,
        qw: jfloat,
        qx: jfloat,
        qy: jfloat,
        qz: jfloat,
        screen_quarter_turns: jint,
    ) {
        guard((), || {
            AUDIO_HANDLES.with(handle, |audio| {
                audio.control.submit_motion_sample(NeutralMotionSample::new(
                    timestamp_ns,
                    valid != 0,
                    qw,
                    qx,
                    qy,
                    qz,
                    u8::try_from(screen_quarter_turns).unwrap_or(u8::MAX),
                ));
            });
        })
    }

    unsafe extern "system" fn native_set_shift_active(
        _env: JNIEnv,
        _class: JClass,
        handle: jlong,
        active: jboolean,
    ) {
        guard((), || {
            AUDIO_HANDLES.with(handle, |audio| {
                audio.control.set_shift_active(active != 0);
                if active != 0 {
                    audio.control.invalidate_motion_sample();
                }
            });
        })
    }

    /// Asks for one lesson click (`accent` for a bar's first beat): the
    /// output stream's next callback starts it. It is the engine's own
    /// sound, no note; see `lesson_click`.
    unsafe extern "system" fn native_lesson_click(_env: JNIEnv, _class: JClass, handle: jlong, accent: jboolean) {
        guard((), || {
            AUDIO_HANDLES.with(handle, |audio| audio.control.ask_lesson_click(accent != 0));
        })
    }

    /// How many times the hosted synthesizer's held notes were ended because it fell behind.
    unsafe extern "system" fn native_hosted_held_notes_ended(_env: JNIEnv, _class: JClass, handle: jlong) -> jlong {
        guard(0, || {
            AUDIO_HANDLES
                .with(handle, |audio| audio.control.hosted_held_notes_ended.load(Ordering::Acquire) as jlong)
                .unwrap_or(0)
        })
    }

    /// Whether the UI should run its Blue Axis cue now: a Blue Note is held
    /// and the axis is at or very close to a just-intonation landing. Reads a
    /// published atomic; the Kernel owns no vibration and no cue.
    unsafe extern "system" fn native_blue_axis_consonance_cue(
        _env: JNIEnv,
        _class: JClass,
        handle: jlong,
    ) -> jboolean {
        guard(0, || {
            AUDIO_HANDLES
                .with(handle, |audio| audio.control.blue_axis_consonance_cue())
                .map_or(0, u8::from)
        })
    }

    unsafe extern "system" fn native_motion_expression_snapshot_json(
        env: JNIEnv,
        _class: JClass,
        handle: jlong,
    ) -> jstring {
        guard(std::ptr::null_mut(), || {
            let controls = AUDIO_HANDLES
                .with(handle, |audio| audio.control.motion_expression_controls())
                .unwrap_or_else(MotionExpressionControls::neutral);
            let json = format!(
                "{{\"arousal\":{},\"blue_axis\":{},\"motion_vibrato_intensity\":{},\"tremolo_intensity\":{}}}",
                controls.arousal,
                controls.blue_axis,
                controls.motion_vibrato_intensity,
                controls.tremolo_intensity,
            );
            env.new_string(json)
                .map(|value| value.into_raw())
                .unwrap_or(std::ptr::null_mut())
        })
    }

    /// Starts the latency tap writing `<stem>.events` and `<stem>.f32`;
    /// returns an empty text, or why it could not start.
    #[cfg(feature = "jammer-debug-param-bridge")]
    unsafe extern "system" fn native_latency_tap_start(mut env: JNIEnv, _class: JClass, stem: JString) -> jni::sys::jstring {
        let reply = guard("the tap panicked".to_string(), || match java_string(&mut env, stem) {
            Ok(stem) => crate::latency_tap::start(&stem).err().unwrap_or_default(),
            Err(_) => "no file name".to_string(),
        });
        env.new_string(reply).map(|value| value.into_raw()).unwrap_or(std::ptr::null_mut())
    }

    /// Stops the latency tap; returns `{"dropped_records":n,"dropped_samples":n}` or `{"error":…}`.
    #[cfg(feature = "jammer-debug-param-bridge")]
    unsafe extern "system" fn native_latency_tap_stop(env: JNIEnv, _class: JClass) -> jni::sys::jstring {
        let reply = guard(serde_json::json!({"error": "the tap panicked"}), || match crate::latency_tap::stop() {
            Ok((records, samples)) => serde_json::json!({"dropped_records": records, "dropped_samples": samples}),
            Err(error) => serde_json::json!({"error": error}),
        });
        env.new_string(reply.to_string()).map(|value| value.into_raw()).unwrap_or(std::ptr::null_mut())
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    unsafe extern "system" fn native_set_param_f32(
        mut env: JNIEnv,
        _class: JClass,
        handle: jlong,
        id: JString,
        value: jfloat,
    ) -> jint {
        guard(BridgeStatus::InternalError.code(), || unsafe {
            if !AUDIO_HANDLES.contains(handle) {
                return BridgeStatus::BadHandle.code();
            }
            let Ok(id) = java_string(&mut env, id) else {
                return BridgeStatus::BadId.code();
            };
            AUDIO_HANDLES
                .with(handle, |audio| {
                    audio.control.bridge_set_param_f32(&id, value).code()
                })
                .unwrap_or_else(|| BridgeStatus::BadHandle.code())
        })
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    unsafe extern "system" fn native_set_param_bool(
        mut env: JNIEnv,
        _class: JClass,
        handle: jlong,
        id: JString,
        value: jboolean,
    ) -> jint {
        guard(BridgeStatus::InternalError.code(), || unsafe {
            if !AUDIO_HANDLES.contains(handle) {
                return BridgeStatus::BadHandle.code();
            }
            let Ok(id) = java_string(&mut env, id) else {
                return BridgeStatus::BadId.code();
            };
            AUDIO_HANDLES
                .with(handle, |audio| {
                    audio.control.bridge_set_param_bool(&id, value != 0).code()
                })
                .unwrap_or_else(|| BridgeStatus::BadHandle.code())
        })
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    unsafe extern "system" fn native_set_tuning_snapshot(
        mut env: JNIEnv,
        _class: JClass,
        handle: jlong,
        id: JString,
        temperament: JString,
        generator_cents: jfloat,
        period_cents: jfloat,
        reference_tone: jfloat,
        prime_limit: jfloat,
        tone_diamond_x: jfloat,
        tone_diamond_y: jfloat,
    ) -> jint {
        guard(BridgeStatus::InternalError.code(), || unsafe {
            if !AUDIO_HANDLES.contains(handle) {
                return BridgeStatus::BadHandle.code();
            }
            let Ok(id) = java_string(&mut env, id) else {
                return BridgeStatus::BadId.code();
            };
            let Ok(temperament) = java_string(&mut env, temperament) else {
                return BridgeStatus::BadValue.code();
            };
            AUDIO_HANDLES
                .with(handle, |audio| {
                    audio
                        .control
                        .bridge_set_tuning_snapshot(
                            &id,
                            &temperament,
                            generator_cents,
                            period_cents,
                            reference_tone,
                            prime_limit,
                            tone_diamond_x,
                            tone_diamond_y,
                        )
                        .code()
                })
                .unwrap_or_else(|| BridgeStatus::BadHandle.code())
        })
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    unsafe extern "system" fn native_snapshot_json(
        env: JNIEnv,
        _class: JClass,
        handle: jlong,
    ) -> jstring {
        guard(ptr::null_mut(), || unsafe {
            let Some(json) =
                AUDIO_HANDLES.with(handle, |audio| audio.control.bridge_snapshot_json())
            else {
                return ptr::null_mut();
            };
            match env.new_string(json) {
                Ok(value) => value.into_raw(),
                Err(_) => ptr::null_mut(),
            }
        })
    }

    /// Runs an FFI entry body, turning any panic into `fallback` instead of
    /// unwinding into the JVM or Oboe foreign frame - the discipline the
    /// melo-musescore-bridge and melo-synth-bridge FFI layers already follow.
    fn guard<T>(fallback: T, body: impl FnOnce() -> T) -> T {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or(fallback)
    }

    fn ensure_android_context(env: &mut JNIEnv, context: JObject) -> Result<(), String> {
        if APP_CONTEXT.get().is_none() {
            let app_context = env
                .call_method(
                    &context,
                    "getApplicationContext",
                    "()Landroid/content/Context;",
                    &[],
                )
                .and_then(|value| value.l())
                .unwrap_or_else(|_| JObject::null());
            let global = if app_context.is_null() {
                env.new_global_ref(context)
            } else {
                env.new_global_ref(app_context)
            }
            .map_err(|err| err.to_string())?;
            let _ = APP_CONTEXT.set(global);
        }
        let global = APP_CONTEXT
            .get()
            .ok_or_else(|| "Android application context unavailable".to_string())?;
        let java_vm = env.get_java_vm().map_err(|err| err.to_string())?;
        ANDROID_CONTEXT_INIT.call_once(|| unsafe {
            ndk_context::initialize_android_context(
                java_vm.get_java_vm_pointer().cast(),
                global.as_obj().as_raw().cast(),
            );
        });
        Ok(())
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    fn java_string(env: &mut JNIEnv, value: JString) -> Result<String, String> {
        env.get_string(&value)
            .map(|value| value.into())
            .map_err(|err| err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use crate::sound_library::test_library;

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn the_debug_bridge_starts_at_the_tuning_melo_api_states_for_a_new_staff() {
        let defaults: serde_json::Value = serde_json::from_str(&melo_api::universal_defaults_json()).unwrap();
        let start = super::TuningSnapshot::default();
        assert_eq!(f64::from(start.generator_cents), defaults["new_staff_generator_cents"].as_f64().unwrap());
        assert_eq!(start.period_cents, 1200.0);
        assert_eq!(start.reference_tone, 293.664_77_f32);
    }

    #[test]
    fn prepared_audio_publishes_only_accepted_notes_with_capture_time() {
        let snapshot = melo_api::syntonic_realtime_snapshot(
            melo_api::DtTuningDto {
                period_cents: 1200.0,
                generator_cents: 700.0,
                reference_tone_hz: 293.6647679174076,
                tone_diamond_x: 0.0,
                tone_diamond_y: 0.0,
            },
            7,
            11,
        )
        .unwrap();
        let mut core =
            JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&snapshot)).unwrap();
        let control = AudioSharedControl::new();
        control.performance_revision.store(7, Ordering::Release);
        let note = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
        control.enqueue_note_on_at(note, 0.9, 987_654_321);
        let mut output = [(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut output);
        let on = control.performance.pop().unwrap();
        assert_eq!(on.captured_ns, 987_654_321);
        assert_eq!(
            on.event.lattice,
            Some(melo_api::LatticePointDto { nPer: 0, nGen: 0 })
        );
        assert_eq!(on.event.snapshot_revision, 7);
        assert!((on.event.sounding_pitch.unwrap().frequency_hz - 293.6647679174076).abs() < 0.001);
        control.enqueue_note_off_at(note, 1_100_000_000);
        core.render_frames(&control, &mut output);
        let off = control.performance.pop().unwrap();
        assert_eq!(off.captured_ns, 1_100_000_000);
        assert_eq!(off.event.voice_token, on.event.voice_token);
        assert_eq!(off.event.sequence, on.event.sequence + 1);
        control.enqueue_note_on_at(u16::MAX, 0.9, 1_200_000_000);
        core.render_frames(&control, &mut output);
        assert!(control.performance.pop().is_none());
    }
    #[test]
    fn performance_fence_cannot_overtake_accepted_audio_commands() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let note = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
        control.enqueue_note_on_at(note, 0.9, 100);
        assert!(control.queue.push_at(AudioCmd::PerformanceFence, 200));
        assert_eq!(control.performance_fence_ns.load(Ordering::Acquire), 0);
        core.drain_commands(&control);
        assert_eq!(control.performance_fence_ns.load(Ordering::Acquire), 200);
        assert_eq!(control.performance.pop().unwrap().captured_ns, 100);
        assert!(control.performance.pop().is_none());
    }
    #[test]
    fn shift_gesture_interval_runs_from_do0_to_the_tapped_button() {
        // Do0 itself: no change. Re0 is a major second above Do0.
        assert_eq!(shift_delta_from_do0(1, -2), Some((0, 0)));
        assert_eq!(shift_delta_from_do0(0, 0), Some((-1, 2)));
        // The Kernel has note classes through +17 and no further.
        assert!(shift_delta_from_do0(0, 17).is_some());
        assert_eq!(shift_delta_from_do0(0, 18), None);
    }

    #[test]
    fn preparation_rejects_a_definition_that_only_matches_by_name() {
        let snapshot = (&melo_api::realtime_export_conformance_snapshot(1, true).unwrap()).into();
        assert!(JammerAudioCore::new_prepared(DEFAULT_SAMPLE_RATE, test_library(), Some(&snapshot)).is_err());
    }

    use super::*;

    /// The app hands the engine the MeloPresto Sound library at start-up
    /// (`KERN-014`: content is loaded, not compiled in), so no source file of
    /// this crate outside its tests compiles a library file in.
    #[test]
    fn the_engine_compiles_in_no_library_file() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for file in ["lib.rs", "jammer_audio.rs", "performance_ring.rs", "sound_library.rs"] {
            let text = std::fs::read_to_string(src.join(file)).expect("engine source");
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap_or_default();
            assert!(!code.contains("include_str!"), "{file} compiles a file in");
        }
    }

    /// Free play starts in the tuning of the sound MeloPresto Synth starts
    /// on: the name stated here is the plug-in's own, and free play's state
    /// is that sound's tuning.
    #[test]
    fn free_play_starts_in_the_tuning_of_the_sound_melopresto_synth_starts_on() {
        use crate::stated_tuning::{default_sound_tuning, DEFAULT_SOUND_NAME};
        assert_eq!(DEFAULT_SOUND_NAME, "Pipes");
        let plugin = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/melopresto-synth-aap/plugin/src/plugin.rs");
        let plugin = std::fs::read_to_string(plugin).expect("the plug-in's source");
        assert!(
            plugin.contains(&format!("pub const DEFAULT_SOUND_NAME: &str = \"{DEFAULT_SOUND_NAME}\";")),
            "MeloPresto Synth starts on another sound than free play's"
        );
        let core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        let sound = melo_realtime_session::melo_support_unprepared_state(&default_sound_tuning(test_library()).unwrap()).unwrap();
        assert_eq!(core.stated.state(), &sound);
    }

    #[test]
    fn queue_overflow_escalates_note_off_to_all_off() {
        let control = AudioSharedControl::new();
        for note in 0..CMD_RING_CAPACITY {
            control.enqueue_note_on_2032(note as u16, 0.5);
        }
        control.enqueue_note_off_2032(50);
        assert!(control.atomic_all_off.load(Ordering::Acquire));
        assert!(control.escalated_note_offs.load(Ordering::Relaxed) > 0);
    }

    #[test]
    fn all_off_barrier_discards_stale_commands() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        control.enqueue_note_on_2032(50, 0.9);
        let mut first = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut first);
        assert_eq!(core.held_notes(), 1);

        control.enqueue_note_on_2032(51, 0.9);
        control.request_all_off();
        let mut second = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut second);
        assert_eq!(core.held_notes(), 0, "the held note ended and the stale note never started");
        assert!(control.queue.is_empty());
    }

    #[test]
    fn immediate_silence_clears_held_notes_and_mutes_output_until_a_new_note() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        control.enqueue_note_on_2032(50, 0.9);
        let mut sounding = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut sounding);
        assert_eq!(core.held_notes(), 1);

        control.ask_lesson_click(false);
        core.render_frames(&control, &mut sounding);
        assert!(sounding.iter().any(|frame| *frame != (0.0, 0.0)));

        control.request_silence_now();
        let mut after = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut after);
        assert_eq!(core.held_notes(), 0);
        assert!(core.mute_until_note_on);
        assert!(after.iter().all(|&(left, right)| left == 0.0 && right == 0.0));

        control.enqueue_note_on_2032(51, 0.9);
        core.render_frames(&control, &mut after);
        assert_eq!(core.held_notes(), 1);
        assert!(!core.mute_until_note_on);
        assert!(after.iter().all(|frame| *frame == (0.0, 0.0)));
    }

    #[test]
    fn reference_gesture_captures_actual_state_between_attack_and_release() {
        let control=AudioSharedControl::new();
        let mut core=JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        control.enqueue_note_on_at(50,0.9,100);
        assert!(control.queue.push_at(AudioCmd::ReferenceTranspose{delta_nPer:1,delta_nGen:0},200));
        control.enqueue_note_off_at(50,300);
        core.render_frames(&control,&mut [(0.0,0.0);BLOCK_SIZE]);
        let attack=control.performance.pop().unwrap();let state=control.performance.pop().unwrap();let release=control.performance.pop().unwrap();
        assert_eq!(state.event.kind,melo_api::ExportEventKindDto::Snapshot);
        assert_eq!(state.captured_ns,200);
        assert_eq!(state.event.sequence,attack.event.sequence+1);
        assert_eq!(state.event.snapshot_revision,attack.event.snapshot_revision+1);
        assert_eq!(state.tuning.unwrap(),core.stated.state().tuning);
        // The report says which interval the Reference Pitch moved by, so the
        // game can keep its name; the frequency alone has no spelling.
        assert_eq!(state.reference_interval,Some((1,0)));
        assert_eq!(state.preset_index,None);
        assert_eq!((attack.reference_interval,release.reference_interval),(None,None));
        assert_eq!(release.event.snapshot_revision,state.event.snapshot_revision);
        assert_eq!(release.event.voice_token,attack.event.voice_token);
        assert_eq!(release.captured_ns,300);
        assert!(control.performance.pop().is_none());
        assert!(!control.performance.overflow.load(Ordering::Acquire));
    }

    #[test]
    fn prepared_preset_is_ordered_with_notes_and_captures_its_accepted_identity() {
        let control = AudioSharedControl::new();
        let initial = melo_api::syntonic_realtime_snapshot(melo_api::DtTuningDto { period_cents:1200.0, generator_cents:700.0, reference_tone_hz:293.66476, tone_diamond_x:0.0, tone_diamond_y:0.0 }, 1, 7).unwrap();
        let target = melo_api::DtTuningDto { generator_cents:720.0, reference_tone_hz:329.62756, ..initial.tuning };
        let mut core = JammerAudioCore::new_prepared_bank(DEFAULT_SAMPLE_RATE, test_library(), Some(&initial), &[target]).unwrap();
        control.enqueue_note_on_at(62, 0.8, 100);
        assert!(control.enqueue_tuning_preset_at(0, 200));
        control.enqueue_note_off_at(62, 300);
        core.render_frames(&control, &mut [(0.0,0.0); BLOCK_SIZE]);
        let attack = control.performance.pop().unwrap();
        let change = control.performance.pop().unwrap();
        let release = control.performance.pop().unwrap();
        assert_eq!(change.preset_index, Some(0));
        assert_eq!(change.reference_interval, None);
        assert_eq!(change.captured_ns, 200);
        assert_eq!(change.event.sequence, attack.event.sequence + 1);
        assert_eq!(change.event.snapshot_revision, attack.event.snapshot_revision + 1);
        let tuning = change.tuning.unwrap();
        assert_eq!(tuning, core.stated.state().tuning);
        assert_eq!(tuning.generator_cents, 720.0);
        assert_eq!(tuning.reference_tone_hz, f64::from(329.62756_f32));
        assert_eq!(release.event.voice_token, attack.event.voice_token);
        assert_eq!(release.event.snapshot_revision, change.event.snapshot_revision);
        assert_eq!(release.preset_index, None);
        assert!(!control.performance.overflow.load(Ordering::Acquire));
        assert!(control.performance.pop().is_none());
        for index in [0, 1, u16::MAX] {
            let command = AudioCmd::TuningPreset { index };
            assert_eq!(AudioCmd::decode(command.encode()), command);
        }
        assert_eq!(AudioCmd::decode(AudioCmd::PerformanceFence.encode()), AudioCmd::PerformanceFence);
    }

    #[test]
    fn invalid_or_unprepared_preset_cannot_claim_an_accepted_state() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let before = core.stated.state().tuning;
        assert!(control.enqueue_tuning_preset_at(0, 200));
        core.render_frames(&control, &mut [(0.0,0.0); BLOCK_SIZE]);
        assert!(control.performance.overflow.load(Ordering::Acquire));
        assert!(control.performance.pop().is_none());
        assert_eq!(core.stated.state().tuning, before);
        assert!(!control.enqueue_tuning_preset_at(-1, 300));
        assert!(!control.enqueue_tuning_preset_at(65_536, 300));
    }

    /// The label of the pitch on the note at one lattice position.
    fn pitch_label(control: &AudioSharedControl, n_per: i32, n_gen: i32) -> Option<String> {
        let labels: Vec<Option<String>> = serde_json::from_str(&note_pitch_labels_json(control, &format!("[{n_per},{n_gen}]")).unwrap()).unwrap();
        labels.into_iter().next().unwrap()
    }

    #[test]
    fn an_accepted_key_change_renames_the_pitch_on_every_note_button() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        control.reference.restarted(core.stated.reference_pitch_hz());
        assert_eq!(pitch_label(&control, 0, 0).as_deref(), Some("D4"));
        // Shift, Do0, So0, release: the Reference Pitch rises one generator.
        let (n_per, n_gen) = shift_delta_from_do0(0, 1).map(|_| (0, 1)).unwrap();
        assert!(control.enqueue_reference_transpose_at(n_per, n_gen, 0));
        // The name follows the sound: it changes when the audio thread accepts
        // the change, not when the command is queued.
        assert_eq!(pitch_label(&control, 0, 0).as_deref(), Some("D4"));
        core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
        assert_eq!(pitch_label(&control, 0, 0).as_deref(), Some("A4"));
        assert_eq!(pitch_label(&control, 0, 1).as_deref(), Some("E5"));
        assert_eq!(pitch_label(&control, 0, 18), None, "eighteen generators from Re0 is not a note");
    }

    #[test]
    fn a_key_change_the_stated_state_refuses_leaves_every_name_unchanged() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        control.reference.restarted(core.stated.reference_pitch_hz());
        let before = core.stated.reference_pitch_hz();
        assert!(control.enqueue_reference_transpose_at(40, 0, 0));
        core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
        assert_eq!(core.stated.reference_pitch_hz(), before, "forty periods up is refused");
        assert_eq!(pitch_label(&control, 0, 0).as_deref(), Some("D4"));
    }

    #[test]
    fn selecting_a_prepared_state_takes_the_name_that_state_states() {
        let control = AudioSharedControl::new();
        let initial = melo_api::syntonic_realtime_snapshot(melo_api::DtTuningDto { period_cents:1200.0, generator_cents:700.0, reference_tone_hz:293.66476, tone_diamond_x:0.0, tone_diamond_y:0.0 }, 1, 7).unwrap();
        let target = melo_api::DtTuningDto { generator_cents:720.0, reference_tone_hz:329.62756, ..initial.tuning };
        let mut core = JammerAudioCore::new_prepared_bank(DEFAULT_SAMPLE_RATE, test_library(), Some(&initial), &[target]).unwrap();
        // The prepared state's Reference Pitch is one key change (a whole tone up) from D4.
        let (start, prepared) = stated_reference_names(r#"{"initial":{"initial":{"step":"D","alter":0,"octave":4},"displacement":{"nPer":0,"nGen":0}},"presets":[{"initial":{"step":"D","alter":0,"octave":4},"displacement":{"nPer":-1,"nGen":2}}]}"#, 1).unwrap();
        control.reference.prepared(start, prepared, core.stated.reference_pitch_hz()).unwrap();
        assert_eq!(pitch_label(&control, 0, 0).as_deref(), Some("D4"));
        assert!(control.enqueue_tuning_preset_at(0, 0));
        core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
        assert_eq!(pitch_label(&control, 0, 0).as_deref(), Some("E4"));
        // A state outside the prepared bank is refused and renames nothing.
        assert!(control.enqueue_tuning_preset_at(1, 0));
        core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
        assert_eq!(pitch_label(&control, 0, 0).as_deref(), Some("E4"));
    }

    #[test]
    fn a_negative_key_change_interval_survives_the_report_queue() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        assert!(control.enqueue_reference_transpose_at(1, -2, 50));
        core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
        let state = control.performance.pop().unwrap();
        assert_eq!(state.reference_interval, Some((1, -2)));
        assert_eq!(state.preset_index, None);
        let json = captured_event_json(&state);
        assert_eq!(json["reference_interval"], serde_json::json!([1, -2]));
        assert!(json["preset_index"].is_null());
    }

    #[test]
    fn stated_reference_identities_must_match_the_prepared_bank() {
        use crate::reference_identity::StatedReference;
        let identity = |n_per: i32, n_gen: i32| format!(r#"{{"initial":{{"step":"D","alter":0,"octave":4}},"displacement":{{"nPer":{n_per},"nGen":{n_gen}}}}}"#);
        // A name is kept as JSON text in serde_json's own key order.
        let d4 = r#"{"alter":0,"octave":4,"step":"D"}"#.to_string();
        let stated = |n_per, n_gen| StatedReference { name: d4.clone(), n_per, n_gen };
        assert_eq!(stated_reference_names(&format!(r#"{{"initial":null,"presets":[{}]}}"#, identity(0, 0)), 1).unwrap(), (None, vec![stated(0, 0)]));
        assert_eq!(stated_reference_names(&format!(r#"{{"initial":{},"presets":[]}}"#, identity(-1, 2)), 0).unwrap(), (Some(stated(-1, 2)), Vec::new()));
        for refused in [
            format!(r#"{{"initial":null,"presets":[{}]}}"#, identity(0, 0)),                          // one identity for two prepared states
            format!(r#"{{"initial":{0},"presets":[null,{0}]}}"#, identity(0, 0)),                     // a prepared state without one
            format!(r#"{{"initial":{}}}"#, identity(0, 0)),                                           // no list of prepared identities
            format!(r#"{{"initial":{0},"presets":[{0},{0}],"extra":1}}"#, identity(0, 0)),            // an unknown field
            format!(r#"{{"initial":null,"presets":[{},{}]}}"#, identity(0, 0), identity(0, 70000)),   // an interval past the counted range
            r#"{"initial":null,"presets":[{"step":"D","alter":0,"octave":4},{"step":"D","alter":0,"octave":4}]}"#.to_string(), // bare names
            "[]".to_string(),
        ] {
            assert!(stated_reference_names(&refused, 2).is_err(), "{refused}");
        }
    }

    #[test]
    fn note_pitch_labels_are_asked_for_as_a_flat_list_of_lattice_positions() {
        let control = AudioSharedControl::new();
        control.reference.restarted(293.664_77);
        assert_eq!(note_pitch_labels_json(&control, "[0,0,0,1,0,18,-1,2]").unwrap(), r#"["D4","A4",null,"E4"]"#);
        assert_eq!(note_pitch_labels_json(&control, "[]").unwrap(), "[]");
        for refused in ["[0]", "[0,0.5]", "{}", "[0,99999999999]"] {
            assert!(note_pitch_labels_json(&control, refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn reference_transpose_producer_retains_original_key_release_time() {
        let control=AudioSharedControl::new();
        assert!(control.enqueue_reference_transpose_at(-1,2,7_654_321));
        let (command,captured_ns)=control.queue.pop_timed().unwrap();
        assert_eq!(captured_ns,7_654_321);
        assert!(matches!(command,AudioCmd::ReferenceTranspose{delta_nPer:-1,delta_nGen:2}));
    }

    #[test]
    fn reference_transpose_command_updates_release_capable_audio_core() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        let start = core.stated.state().tuning;
        control.enqueue_note_on_2032(50, 0.9);
        let mut first = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut first);
        assert_eq!(core.held_notes(), 1);

        assert!(control.enqueue_reference_transpose_at(-1, 2,0));
        control.enqueue_note_off_2032(50);
        let mut second = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut second);

        let cents = -start.period_cents + 2.0 * start.generator_cents;
        let expected_reference = start.reference_tone_hz * 2.0f64.powf(cents / 1200.0);
        let actual_reference = core.stated.state().tuning.reference_tone_hz;
        assert!((actual_reference - expected_reference).abs() < 0.02);
        assert_eq!(core.held_notes(), 0, "the release after the key change ends the note");
    }

    #[test]
    fn jammer_motion_slots_are_latest_value_wins_and_do_not_touch_note_queue() {
        let control = AudioSharedControl::new();
        assert!(!control.latest_motion_sample().valid);

        for step in 0..(CMD_RING_CAPACITY * 4) {
            control.submit_motion_sample(NeutralMotionSample::new(
                step as i64,
                true,
                1.0,
                0.0,
                step as f32 * 0.001,
                0.0,
                0,
            ));
        }

        let latest = control.latest_motion_sample();
        assert!(latest.valid);
        assert_eq!(latest.timestamp_ns, (CMD_RING_CAPACITY * 4 - 1) as i64);
        assert!(control.queue.is_empty());
        assert_eq!(control.dropped_note_ons.load(Ordering::Relaxed), 0);

        control.submit_motion_sample(NeutralMotionSample::new(
            900,
            true,
            f32::NAN,
            0.0,
            0.0,
            0.0,
            0,
        ));
        assert!(!control.latest_motion_sample().valid);
    }

    #[test]
    fn jammer_motion_full_range_is_sixty_degrees_to_each_side() {
        // Owner decision 2026-11-20: a control saturates at 60 degrees per side,
        // for pitch, roll and yaw alike. The literal degrees pin the number itself.
        for (degrees_tilted, expected) in [(20.0, 1.0 / 3.0), (40.0, 2.0 / 3.0), (60.0, 1.0), (75.0, 1.0)] {
            let mut tracker = MotionExpressionTracker::new();
            tracker.extract(sample_from_euler(1, 0.0, 0.0, 0.0), false);
            tracker.accepted_note(sample_from_euler(2, 0.0, 0.0, 0.0));
            let angle = degrees(degrees_tilted);
            assert_close(
                tracker.extract(sample_from_euler(3, angle, 0.0, 0.0), false).upward_pitch,
                expected,
                0.002,
            );
            assert_close(
                tracker.extract(sample_from_euler(4, 0.0, 0.0, angle), false).right_roll,
                expected,
                0.002,
            );
            assert_close(
                tracker.extract(sample_from_euler(5, 0.0, 0.0, -angle), false).left_roll,
                expected,
                0.002,
            );
            assert_close(
                tracker.extract(sample_from_euler(6, 0.0, angle, 0.0), false).right_yaw,
                expected,
                0.002,
            );
            assert_close(
                tracker.extract(sample_from_euler(7, 0.0, -angle, 0.0), false).left_yaw,
                expected,
                0.002,
            );
        }
        assert_close(MOTION_CONTROL_RANGE_RAD, degrees(60.0), 1e-6);
    }

    #[test]
    fn jammer_motion_gesture_extractor_captures_rest_and_clamps_axes() {
        let mut tracker = MotionExpressionTracker::new();
        let rest = sample_from_euler(10, 0.0, 0.0, 0.0);
        let pitch_half = sample_from_euler(11, MOTION_CONTROL_RANGE_RAD / 2.0, 0.0, 0.0);
        let pitch_full = sample_from_euler(12, degrees(75.0), 0.0, 0.0);
        let pitch_down = sample_from_euler(13, -(MOTION_CONTROL_RANGE_RAD / 2.0), 0.0, 0.0);
        let roll_left = sample_from_euler(14, 0.0, 0.0, -(MOTION_CONTROL_RANGE_RAD / 2.0));
        let roll_right = sample_from_euler(15, 0.0, 0.0, MOTION_CONTROL_RANGE_RAD / 2.0);

        assert_eq!(
            tracker.extract(pitch_full, false),
            MotionGestures::neutral()
        );
        assert_eq!(tracker.accepted_note(rest), MotionGestures::neutral());

        assert_close(tracker.extract(pitch_half, false).upward_pitch, 0.5, 0.03);
        assert_close(tracker.extract(pitch_full, false).upward_pitch, 1.0, 0.001);
        assert_close(tracker.extract(pitch_down, false).upward_pitch, 0.0, 0.001);

        let left = tracker.extract(roll_left, false);
        assert_close(left.left_roll, 0.5, 0.03);
        assert_close(left.right_roll, 0.0, 0.001);

        let right = tracker.extract(roll_right, false);
        assert_close(right.left_roll, 0.0, 0.001);
        assert_close(right.right_roll, 0.5, 0.03);
        assert_close(right.left_yaw, 0.0, 0.001);
        assert_close(right.right_yaw, 0.0, 0.001);
    }

    #[test]
    fn jammer_motion_landscape_lower_right_camera_keeps_user_axes_fixed() {
        let mut tracker = MotionExpressionTracker::new();
        let rest = sample_from_user_euler(16, 0.0, 0.0, 0.0, 1);
        let pitch_up = sample_from_user_euler(17, MOTION_CONTROL_RANGE_RAD / 2.0, 0.0, 0.0, 1);
        let roll_right = sample_from_user_euler(18, 0.0, 0.0, MOTION_CONTROL_RANGE_RAD / 2.0, 1);

        assert_eq!(tracker.accepted_note(rest), MotionGestures::neutral());

        let pitch = tracker.extract(pitch_up, false);
        assert_close(pitch.upward_pitch, 0.5, 0.03);
        assert_close(max_roll(pitch), 0.0, normalized_motion_dead_zone());

        let right = tracker.extract(roll_right, false);
        assert_close(right.upward_pitch, 0.0, normalized_motion_dead_zone());
        assert_close(right.left_roll, 0.0, normalized_motion_dead_zone());
        assert_close(right.right_roll, 0.5, 0.03);

        let controls = MotionExpressionRouter::route(
            right,
            MotionAxisSwitches {
                arousal: true,
                vibrato: true,
                tremolo: true,
            },
        );
        // Rightward Roll is now the positive Blue Axis, not vibrato.
        assert_close(controls.arousal, 0.0, normalized_motion_dead_zone());
        assert_close(controls.blue_axis, 0.5, 0.03);
        assert_close(
            controls.motion_vibrato_intensity,
            0.0,
            normalized_motion_dead_zone(),
        );
        assert_close(
            controls.tremolo_intensity,
            0.0,
            normalized_motion_dead_zone(),
        );
    }

    #[test]
    fn jammer_motion_pending_rest_captures_first_later_valid_sample_without_jump() {
        let mut tracker = MotionExpressionTracker::new();
        let neutral = MotionGestures::neutral();
        let first_valid_pose = sample_from_euler(20, degrees(45.0), 0.0, degrees(15.0));
        let relative_pitch = sample_from_euler(
            21,
            degrees(45.0) + MOTION_CONTROL_RANGE_RAD / 2.0,
            0.0,
            degrees(15.0),
        );

        assert_eq!(
            tracker.accepted_note(NeutralMotionSample::invalid()),
            neutral
        );
        assert_eq!(tracker.extract(first_valid_pose, false), neutral);
        assert_close(
            tracker.extract(relative_pitch, false).upward_pitch,
            0.5,
            0.03,
        );
    }

    #[test]
    fn jammer_motion_non_neutral_rest_keeps_local_roll_out_of_pitch() {
        let mut tracker = MotionExpressionTracker::new();
        let rest = sample_from_euler(24, degrees(20.0), 0.0, 0.0);
        let rest_quaternion = rest.quaternion().expect("rest quaternion");
        let right_roll = rest_quaternion.mul(
            sample_from_euler(25, 0.0, 0.0, MOTION_CONTROL_RANGE_RAD / 2.0)
                .quaternion()
                .expect("right roll quaternion"),
        );
        let left_roll = rest_quaternion.mul(
            sample_from_euler(26, 0.0, 0.0, -(MOTION_CONTROL_RANGE_RAD / 2.0))
                .quaternion()
                .expect("left roll quaternion"),
        );
        let pitch_up = rest_quaternion.mul(
            sample_from_euler(29, MOTION_CONTROL_RANGE_RAD / 2.0, 0.0, 0.0)
                .quaternion()
                .expect("pitch quaternion"),
        );
        let local_yaw = rest_quaternion.mul(
            sample_from_euler(30, 0.0, MOTION_CONTROL_RANGE_RAD / 2.0, 0.0)
                .quaternion()
                .expect("yaw quaternion"),
        );

        assert_eq!(tracker.accepted_note(rest), MotionGestures::neutral());

        let right = tracker.extract(sample_from_quaternion(27, right_roll), false);
        assert_close(right.upward_pitch, 0.0, normalized_motion_dead_zone());
        assert_close(right.left_roll, 0.0, normalized_motion_dead_zone());
        assert_close(right.right_roll, 0.5, 0.03);
        let right_controls =
            MotionExpressionRouter::route(right, MotionAxisSwitches::all_inactive());
        assert_close(right_controls.arousal, 0.0, normalized_motion_dead_zone());
        assert_close(
            right_controls.tremolo_intensity,
            0.0,
            normalized_motion_dead_zone(),
        );
        // Roll is the Blue Axis (always on, not switch-gated): rightward → +.
        assert_close(right_controls.blue_axis, 0.5, 0.03);

        let left = tracker.extract(sample_from_quaternion(28, left_roll), false);
        assert_close(left.upward_pitch, 0.0, normalized_motion_dead_zone());
        assert_close(left.left_roll, 0.5, 0.03);
        assert_close(left.right_roll, 0.0, normalized_motion_dead_zone());
        let left_controls = MotionExpressionRouter::route(left, MotionAxisSwitches::all_inactive());
        assert_close(left_controls.arousal, 0.0, normalized_motion_dead_zone());
        assert_close(
            left_controls.motion_vibrato_intensity,
            0.0,
            normalized_motion_dead_zone(),
        );
        // Leftward Roll → negative Blue Axis.
        assert_close(left_controls.blue_axis, -0.5, 0.03);

        let pitch = tracker.extract(sample_from_quaternion(31, pitch_up), false);
        assert_close(pitch.upward_pitch, 0.5, 0.03);
        assert_close(max_roll(pitch), 0.0, normalized_motion_dead_zone());
        assert_close(
            MotionExpressionRouter::route(pitch, MotionAxisSwitches::all_inactive()).arousal,
            0.0,
            normalized_motion_dead_zone(),
        );

        let yaw = tracker.extract(sample_from_quaternion(32, local_yaw), false);
        // Yaw now drives tremolo/vibrato, so a local Yaw registers on a Yaw
        // half-axis — but it must not leak into the Blue Axis (Roll).
        assert!(
            yaw.left_yaw > 0.3 || yaw.right_yaw > 0.3,
            "local yaw should register on a yaw half-axis: left={}, right={}",
            yaw.left_yaw,
            yaw.right_yaw
        );
        assert_close(
            MotionExpressionRouter::route(yaw, MotionAxisSwitches::all_inactive()).blue_axis,
            0.0,
            0.05,
        );

        let mut identity_tracker = MotionExpressionTracker::new();
        identity_tracker.accepted_note(sample_from_euler(33, 0.0, 0.0, 0.0));
        let identity_right = identity_tracker.extract(
            sample_from_euler(34, 0.0, 0.0, MOTION_CONTROL_RANGE_RAD / 2.0),
            false,
        );
        assert_close(
            identity_right.upward_pitch,
            0.0,
            normalized_motion_dead_zone(),
        );
        assert_close(identity_right.right_roll, 0.5, 0.03);
    }

    #[test]
    fn jammer_motion_rolled_rest_keeps_local_pitch_roll_residual_bounded() {
        let mut tracker = MotionExpressionTracker::new();
        let rest = sample_from_euler(35, 0.0, 0.0, degrees(20.0));
        let rest_quaternion = rest.quaternion().expect("rest quaternion");
        let pitch_up = rest_quaternion.mul(
            sample_from_euler(36, MOTION_CONTROL_RANGE_RAD / 2.0, 0.0, 0.0)
                .quaternion()
                .expect("pitch quaternion"),
        );

        assert_eq!(tracker.accepted_note(rest), MotionGestures::neutral());

        let gestures = tracker.extract(sample_from_quaternion(37, pitch_up), false);
        assert_close(gestures.upward_pitch, 0.5, 0.03);
        // Body-frame composition measures no Pitch-to-Roll residual beyond f32 noise here, so the tight dead-zone-derived bound applies.
        assert_close(max_roll(gestures), 0.0, normalized_motion_dead_zone());
        assert_close(
            MotionExpressionRouter::route(gestures, MotionAxisSwitches::all_inactive()).arousal,
            0.0,
            normalized_motion_dead_zone(),
        );
    }

    #[test]
    fn jammer_motion_shift_forces_neutral_without_resetting_rest() {
        let mut tracker = MotionExpressionTracker::new();
        tracker.accepted_note(sample_from_euler(30, 0.0, 0.0, 0.0));
        let pitched = sample_from_euler(31, degrees(60.0), 0.0, 0.0);

        assert_close(tracker.extract(pitched, false).upward_pitch, 1.0, 0.001);
        assert_eq!(tracker.extract(pitched, true), MotionGestures::neutral());
        assert_close(tracker.extract(pitched, false).upward_pitch, 1.0, 0.001);
    }

    #[test]
    fn jammer_motion_router_keeps_extraction_independent_from_effect_assignment() {
        let gestures = MotionGestures {
            upward_pitch: 0.25,
            left_roll: 0.5,
            right_roll: 0.75,
            left_yaw: 0.5,
            right_yaw: 0.75,
        };

        let controls = MotionExpressionRouter::route(gestures, MotionAxisSwitches::all_inactive());

        // arousal / vibrato / tremolo are switch-gated (off here); the Blue Axis
        // is not gated — Roll always maps to it (right_roll − left_roll).
        assert_eq!(controls.arousal, 0.0);
        assert_eq!(controls.motion_vibrato_intensity, 0.0);
        assert_eq!(controls.tremolo_intensity, 0.0);
        assert_eq!(controls.blue_axis, 0.25);

        let enabled = MotionExpressionRouter::route(
            gestures,
            MotionAxisSwitches {
                arousal: true,
                vibrato: true,
                tremolo: true,
            },
        );
        assert_eq!(enabled.arousal, 0.25);
        // Vibrato ← rightward Yaw, tremolo ← leftward Yaw.
        assert_eq!(enabled.motion_vibrato_intensity, 0.75);
        assert_eq!(enabled.tremolo_intensity, 0.5);
        assert_eq!(enabled.blue_axis, 0.25);
    }

    #[test]
    fn jammer_motion_all_off_resets_rest_and_expression_without_stuck_controls() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        control.submit_motion_sample(sample_from_euler(40, 0.0, 0.0, 0.0));
        control.enqueue_note_on_2032(50, 0.9);
        let mut first = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut first);
        assert_eq!(core.motion_gestures(), MotionGestures::neutral());

        control.submit_motion_sample(sample_from_euler(41, degrees(60.0), 0.0, 0.0));
        let mut second = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut second);
        assert_close(core.motion_gestures().upward_pitch, 1.0, 0.001);

        control.request_all_off();
        let mut third = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut third);
        assert_eq!(core.motion_gestures(), MotionGestures::neutral());

        control.enqueue_note_on_2032(50, 0.9);
        let mut fourth = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut fourth);
        assert_eq!(core.motion_gestures(), MotionGestures::neutral());
    }

    #[test]
    fn blue_axis_cue_landings_are_the_just_landings_and_not_the_centre() {
        let landings = blue_axis_just_landings();
        let just = [-1.0f32, -0.474, 0.153, 0.445, 1.0];
        assert_eq!(&landings[..just.len()], &just);
        assert!(landings[just.len()..].iter().all(|place| place.is_nan()));
        let tolerance = BLUE_AXIS_CUE_TOLERANCE;
        assert_eq!(tolerance, 0.05);
        for landing in just {
            assert!(blue_axis_is_at_a_landing(&landings, landing));
            for near in [landing - 0.9 * tolerance, landing + 0.9 * tolerance] {
                assert!(blue_axis_is_at_a_landing(&landings, near), "{near}");
            }
        }
        // The tempered centre and the stretches between landings give no cue.
        for off in [0.0f32, 0.04, 0.3, 0.7, -0.7, f32::NAN] {
            assert!(!blue_axis_is_at_a_landing(&landings, off), "{off}");
        }
        for (landing, off) in [(-0.474f32, -0.53f32), (0.153, 0.21), (0.445, 0.39)] {
            assert!((landing - off).abs() > tolerance);
            assert!(!blue_axis_is_at_a_landing(&landings, off), "{off}");
        }
    }

    #[test]
    fn blue_axis_cue_needs_a_held_blue_note_at_a_consonance_point() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        let mut out = vec![(0.0, 0.0); BLOCK_SIZE];
        let blue = (-4..=8)
            .find_map(|n_per| melo_api::dtf0_note_for_period_generator(n_per, -5))
            .expect("a Me note");
        let plain = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
        assert!(melo_api::blue_axis_note_is_blue(blue));
        assert!(!melo_api::blue_axis_note_is_blue(plain));
        let mut timestamp = 41;
        // Lean the phone to a fraction of the Blue Axis's travel and render.
        let mut lean = |core: &mut JammerAudioCore, fraction: f32| {
            timestamp += 1;
            control.submit_motion_sample(sample_from_euler(
                timestamp,
                0.0,
                0.0,
                fraction * MOTION_CONTROL_RANGE_RAD,
            ));
            core.render_frames(&control, &mut out);
            control.blue_axis_consonance_cue()
        };

        // A note that is not a Blue Note, at rest and then at the far-right landing.
        control.enqueue_note_on_2032(plain, 0.9);
        assert!(!lean(&mut core, 0.0));
        assert!(!lean(&mut core, 1.5));
        assert_close(core.motion_controls.blue_axis, 1.0, 1e-6);

        // A Blue Note held at rest: the tempered centre is not a consonance point.
        assert!(!lean(&mut core, 0.0));
        control.enqueue_note_on_2032(blue, 0.9);
        assert!(!lean(&mut core, 0.0));
        // The same Blue Note with the axis at a landing, between landings, and back.
        assert!(lean(&mut core, 1.5));
        assert!(!lean(&mut core, 0.7));
        assert!(lean(&mut core, 1.5));
        // Releasing the Blue Note ends the cue even though the axis has not moved.
        control.enqueue_note_off_2032(blue);
        assert!(!lean(&mut core, 1.5));
    }

    #[test]
    fn jammer_motion_axes_are_active_by_default_for_standalone_app() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        control.submit_motion_sample(sample_from_euler(42, 0.0, 0.0, 0.0));
        control.enqueue_note_on_2032(50, 0.9);
        let mut first = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut first);

        control.submit_motion_sample(sample_from_euler(
            43,
            MOTION_CONTROL_RANGE_RAD / 2.0,
            0.0,
            MOTION_CONTROL_RANGE_RAD / 2.0,
        ));
        let mut second = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut second);

        // Pitch → arousal; Roll → Blue Axis. With no Yaw, vibrato/tremolo rest.
        assert_close(core.motion_controls.arousal, 0.5, 0.03);
        assert_close(core.motion_controls.blue_axis, 0.5, 0.03);
        assert_close(
            core.motion_controls.motion_vibrato_intensity,
            0.0,
            normalized_motion_dead_zone(),
        );
        assert_close(
            core.motion_controls.tremolo_intensity,
            0.0,
            normalized_motion_dead_zone(),
        );
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn live_control_ring_encode_decode_f32() {
        let raw = encode_live_control(LiveControlCmd::ParamF32 {
            schema_idx: 8,
            value: 0.25,
        });
        assert_eq!(
            decode_live_control(raw),
            Some(LiveControlCmd::ParamF32 {
                schema_idx: 8,
                value: 0.25
            })
        );
        assert_eq!(raw >> 48, LIVE_CONTROL_KIND_PARAM_F32);
        assert_eq!((raw >> 32) & 0xffff, 8);
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn live_control_ring_encode_decode_bool() {
        let raw = encode_live_control(LiveControlCmd::ParamBool {
            bool_idx: 1,
            value: true,
        });
        assert_eq!(
            decode_live_control(raw),
            Some(LiveControlCmd::ParamBool {
                bool_idx: 1,
                value: true,
            })
        );
        assert_eq!(raw >> 48, LIVE_CONTROL_KIND_PARAM_BOOL);
        assert_eq!((raw >> 32) & 0xffff, 1);
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn live_control_ring_overflow_returns_queue_full() {
        let control = AudioSharedControl::new();
        for _ in 0..(CMD_RING_CAPACITY - 1) {
            assert_eq!(
                control.bridge_set_param_f32("tuning.generator_cents", 700.25),
                BridgeStatus::Ok
            );
        }
        assert_eq!(
            control.bridge_set_param_f32("tuning.generator_cents", 700.25),
            BridgeStatus::QueueFull
        );
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn a_tuning_number_applies_to_the_stated_state_via_drain() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        assert_eq!(
            control.bridge_set_param_f32("tuning.generator_cents", 700.25),
            BridgeStatus::Ok
        );
        let mut output = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut output);
        assert_eq!(core.stated.state().tuning.generator_cents, 700.25);
        let change = control.performance.pop().expect("the change of tuning is recorded");
        assert_eq!(change.event.kind, melo_api::ExportEventKindDto::Snapshot);
    }

    /// The debug bridge sets nothing of a synthesizer's sound: every
    /// identifier that only drove the sound is refused as unknown, and
    /// nothing is queued for the callback.
    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn the_debug_bridge_refuses_what_only_drove_a_synthesizers_sound() {
        let control = AudioSharedControl::new();
        for id in [
            "fx.reverb.mix",
            "resonator.brightness",
            "body.xfade",
            "body.model",
            "exciter.mode",
            "exciter.pluck_position",
            "global.volume",
            "vibrato.amount",
            "instrument.document",
            "expression_axis.arousal.richness",
            "expression_axis.arousal.retained_energy",
        ] {
            assert_eq!(control.bridge_set_param_f32(id, 0.25), BridgeStatus::BadId, "{id}");
        }
        assert!(control.live_control.pop().is_none());
        assert_eq!(LIVE_PARAM.len(), LIVE_PARAM_LEN);
        assert!(LIVE_PARAM.iter().all(|id| id.starts_with("tuning.") || *id == "expression_axis.arousal"));
    }

    /// The snapshot the debug bridge gives a client states the stated
    /// values, and nothing of a synthesizer's sound.
    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn the_debug_bridges_snapshot_states_the_stated_values_alone() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
        assert!(control.enqueue_reference_transpose_at(0, 1, 0));
        core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
        let snapshot: serde_json::Value = serde_json::from_str(&control.bridge_snapshot_json()).expect("snapshot json");
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["protocol"], PROTOCOL_ID);
        let stated = core.stated.state().tuning;
        let tuning = &snapshot["values"]["tuning.snapshot"];
        assert_eq!(tuning["temperament"], "syntonic");
        assert_eq!(tuning["generator_cents"].as_f64().unwrap() as f32, stated.generator_cents as f32);
        assert_eq!(tuning["reference_tone"].as_f64().unwrap() as f32, stated.reference_tone_hz as f32, "after the key change");
        assert_eq!(tuning["prime_limit"].as_f64().unwrap() as f32, core.stated.prime_limit_code());
        assert_eq!(snapshot["values"]["expression_axis.arousal"], serde_json::json!(0.0));
        let keys: Vec<&String> = snapshot["values"].as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), LIVE_PARAM_LEN + BOOL_PARAM_IDS.len() + 1, "{keys:?}");
        assert!(snapshot.get("instrument").is_none());
        for sound in ["body.model", "exciter.mode", "fx.reverb.mix"] {
            assert!(snapshot["values"].get(sound).is_none(), "{sound}");
        }
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn received_values_outside_a_kernel_range_are_limited_before_the_stated_state() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        assert_eq!(
            control.bridge_set_tuning_snapshot("tuning.snapshot", "syntonic", 700.0, 3000.0, 10.0, 2.0, 0.0, 0.0),
            BridgeStatus::Ok
        );
        let mut output = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut output);
        assert_eq!(core.stated.state().tuning.period_cents, 2400.0);
        assert_eq!(core.stated.state().tuning.reference_tone_hz, 20.0);
        assert_eq!(control.bridge_set_param_f32("tuning.reference_tone", 1.0e9), BridgeStatus::Ok);
        core.render_frames(&control, &mut output);
        let (_, _, max) = bridge_param_f32_bounds("tuning.reference_tone").unwrap();
        assert_eq!(core.stated.state().tuning.reference_tone_hz, f64::from(max));
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn an_arousal_the_bridge_sets_is_the_stated_arousal() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        assert_eq!(
            bridge_param_f32_bounds("expression_axis.arousal"),
            Some((AROUSAL_PARAM_INDEX, -1.0, 1.0))
        );
        assert_eq!(LIVE_PARAM[AROUSAL_PARAM_INDEX], "expression_axis.arousal");
        assert_eq!(
            control.bridge_set_param_f32("expression_axis.arousal", 0.5),
            BridgeStatus::Ok
        );
        let mut output = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut output);
        assert_eq!(core.stated_expression().arousal, 0.5);
        // The next note's record carries it.
        control.enqueue_note_on_2032(melo_api::dtf0_note_for_period_generator(0, 0).unwrap(), 0.9);
        core.render_frames(&control, &mut output);
        let start = control.performance.pop().expect("the note starts");
        assert_eq!(start.event.expression.unwrap().arousal, 0.5);
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn motion_axis_bool_params_apply_via_drain_and_snapshot() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        assert_eq!(core.motion_axes, MotionAxisSwitches::all_active());
        assert_eq!(
            control.bridge_set_param_bool("motion.axis.arousal.active", false),
            BridgeStatus::Ok
        );
        assert_eq!(
            control.bridge_set_param_bool("motion.axis.vibrato.active", false),
            BridgeStatus::Ok
        );
        assert_eq!(
            control.bridge_set_param_bool("motion.axis.tremolo.active", false),
            BridgeStatus::Ok
        );

        let mut output = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut output);
        assert_eq!(core.motion_axes, MotionAxisSwitches::all_inactive());

        assert_eq!(
            control.bridge_set_param_bool("motion.axis.arousal.active", true),
            BridgeStatus::Ok
        );
        assert_eq!(
            control.bridge_set_param_bool("motion.axis.vibrato.active", true),
            BridgeStatus::Ok
        );
        assert_eq!(
            control.bridge_set_param_bool("motion.axis.tremolo.active", true),
            BridgeStatus::Ok
        );

        core.render_frames(&control, &mut output);

        assert_eq!(
            core.motion_axes,
            MotionAxisSwitches {
                arousal: true,
                vibrato: true,
                tremolo: true,
            }
        );
        let snapshot: serde_json::Value =
            serde_json::from_str(&control.bridge_snapshot_json()).expect("snapshot json");
        assert_eq!(
            snapshot["values"]["motion.axis.arousal.active"],
            serde_json::json!(true)
        );
        assert_eq!(
            snapshot["values"]["motion.axis.vibrato.active"],
            serde_json::json!(true)
        );
        assert_eq!(
            snapshot["values"]["motion.axis.tremolo.active"],
            serde_json::json!(true)
        );
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn tuning_snapshot_preserves_note_off_regression() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        assert_eq!(
            control.bridge_set_tuning_snapshot(
                "tuning.snapshot",
                "syntonic",
                697.07,
                1200.0,
                146.832001,
                2.0,
                51.798561,
                -43.0,
            ),
            BridgeStatus::Ok
        );
        control.enqueue_note_on_2032(50, 0.9);
        let mut first = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut first);
        assert_eq!(core.held_notes(), 1);
        control.enqueue_note_off_2032(50);
        let mut second = vec![(0.0, 0.0); BLOCK_SIZE * 8];
        core.render_frames(&control, &mut second);
        assert_eq!(core.held_notes(), 0);
        let mut kinds = Vec::new();
        while let Some(captured) = control.performance.pop() {
            kinds.push(captured.event.kind);
        }
        use melo_api::ExportEventKindDto::{NoteEnd, NoteStart, Snapshot};
        assert_eq!(kinds, [NoteStart, Snapshot, NoteEnd], "the note, then the bridge's tuning, then the note's end");
    }

    #[cfg(feature = "jammer-debug-param-bridge")]
    #[test]
    fn bridge_cache_updated_by_callback_after_apply() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).expect("audio core");
        assert_eq!(
            control.bridge_set_param_f32("tuning.generator_cents", 700.25),
            BridgeStatus::Ok
        );
        // The stated values are unknown until the audio thread states them.
        assert!(f32::from_bits(control.bridge_cache.params[0].load(Ordering::Acquire)).is_nan());
        let mut output = vec![(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut output);
        assert_eq!(f32::from_bits(control.bridge_cache.params[0].load(Ordering::Acquire)), 700.25);
    }

    #[test]
    fn rt_callback_audit_records_what_asks_for_memory_on_the_callback() {
        // On the callback's success path the engine's own code drains only fixed atomic rings, the two-slot atomic motion buffer, atomic Shift/all-off flags and stack scratch buffers; it reads the stated tuning state by reference and writes its numbers in place; melo-api's stateless functions (note_start_event, transposed_reference_pitch) ask for no memory when they accept (melo-api/tests/stated_state_no_allocation.rs). A refusal is not allocation-free: a stated-state function that refuses builds an ApiError (a String and a Vec) on the callback. A jammist can cause one kind: a key change that would take the Reference Pitch outside the range a MeloPresto Sound accepts, once per such key change. A note outside the note-class range (the 2032 table's 32 notes of generator count -18) builds one per note, and only a debug player can send one. The callback makes no synthesizer's sound, so nothing of a note's setup asks for memory here. The lesson click takes its request with one atomic swap and computes each frame from the frame's number (lesson_click.rs, whose own test holds its code to no allocation, lock or wait). The hosted synthesizer's frames come from a fixed ring of atomics.
        assert_eq!(BLOCK_SIZE, 512);
        assert_eq!(CMD_RING_CAPACITY, 64);
        // The callback's own function holds nothing that allocates, locks or waits.
        let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/jammer_audio.rs")).unwrap();
        let start = text.find("    fn render_frames(&mut self, control: &AudioSharedControl, output: &mut [(f32, f32)]) {").expect("the callback's function");
        let end = start + text[start..].find("\n    }\n").expect("its end");
        let controls = text.find("    fn process_controls(&mut self, control: &AudioSharedControl) {").unwrap();
        let body = &text[controls..end];
        for forbidden in ["Vec<", "vec!", "Box::", "String", ".lock(", "Mutex", "sleep", ".to_string(", "format!", ".collect"] {
            assert!(!body.contains(forbidden), "the callback's function holds `{forbidden}`");
        }
        assert!(body.contains("self.click.mix(&control.lesson_click, output);"), "the click is mixed on the callback");
    }

    #[test]
    fn continuous_state_combines_held_tuning_and_all_motion_controls_from_kernel() {
        let control = AudioSharedControl::new();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let notes = [(-4, 7), (3, -5)].map(|(p,g)| melo_api::dtf0_note_for_period_generator(p,g).unwrap());
        control.submit_motion_sample(sample_from_euler(1, 0.0, 0.0, 0.0));
        for note in notes { control.enqueue_note_on_2032(note, 0.8); }
        core.render_frames(&control, &mut [(0.0,0.0); BLOCK_SIZE]);
        let original = control.continuous.read().unwrap();
        for (index, yaw) in [-20.0_f32, 20.0].into_iter().enumerate() {
            let tuning = melo_api::DtTuningDto { generator_cents: 696.578, tone_diamond_x: 0.25, tone_diamond_y: 0.1, ..core.stated.state().tuning };
            core.change_tuning(&control, tuning, 0, None, None);
            control.submit_motion_sample(sample_from_euler(2 + index as i64, degrees(20.0), degrees(yaw), degrees(15.0)));
            core.render_frames(&control, &mut [(0.0,0.0); BLOCK_SIZE]);
            let state = control.continuous.read().unwrap();
            assert_eq!(state.tuning, tuning);
            assert_eq!(state.expression, core.expression);
            assert_ne!(state.expression, original.expression);
            assert!(state.revision > original.revision);
            for ((note, voice), pitch) in core.performance_voices.iter().flatten().zip(state.voices.iter().flatten()) {
                let expected = core.stated.note_start(*note, 1.0, &state.expression, state.effective_sequence, *voice).unwrap();
                assert_eq!(pitch.voice, *voice);
                assert_eq!(pitch.frequency_hz, expected.sounding_pitch.unwrap().frequency_hz);
            }
            let before = state.revision;
            core.publish_continuous(&control);
            assert_eq!(control.continuous.read().unwrap().revision, before, "unchanged state causes no publication");
        }
        control.request_all_off();
        core.render_frames(&control, &mut [(0.0,0.0); BLOCK_SIZE]);
        assert!(control.continuous.read().unwrap().voices.iter().all(Option::is_none));
    }

    fn degrees(value: f32) -> f32 {
        value.to_radians()
    }

    fn sample_from_euler(
        timestamp_ns: i64,
        roll: f32,
        pitch: f32,
        yaw: f32,
    ) -> NeutralMotionSample {
        sample_from_user_euler(timestamp_ns, roll, pitch, yaw, 0)
    }

    fn sample_from_user_euler(
        timestamp_ns: i64,
        roll: f32,
        pitch: f32,
        yaw: f32,
        screen_quarter_turns: u8,
    ) -> NeutralMotionSample {
        let (sr, cr) = (roll * 0.5).sin_cos();
        let (sp, cp) = (pitch * 0.5).sin_cos();
        let (sy, cy) = (yaw * 0.5).sin_cos();
        let screen_frame = screen_frame_quaternion(screen_quarter_turns);
        let user_quaternion = MotionQuaternion {
            w: cr * cp * cy + sr * sp * sy,
            x: sr * cp * cy - cr * sp * sy,
            y: cr * sp * cy + sr * cp * sy,
            z: cr * cp * sy - sr * sp * cy,
        };
        let device_quaternion = screen_frame
            .mul(user_quaternion)
            .mul(screen_frame.conjugate());
        NeutralMotionSample::new(
            timestamp_ns,
            true,
            device_quaternion.w,
            device_quaternion.x,
            device_quaternion.y,
            device_quaternion.z,
            screen_quarter_turns,
        )
    }

    fn sample_from_quaternion(
        timestamp_ns: i64,
        quaternion: MotionQuaternion,
    ) -> NeutralMotionSample {
        NeutralMotionSample::new(
            timestamp_ns,
            true,
            quaternion.w,
            quaternion.x,
            quaternion.y,
            quaternion.z,
            0,
        )
    }

    fn normalized_motion_dead_zone() -> f32 {
        MOTION_DEAD_ZONE_RAD / MOTION_CONTROL_RANGE_RAD
    }

    fn max_roll(gestures: MotionGestures) -> f32 {
        gestures.left_roll.max(gestures.right_roll)
    }

    fn assert_close(actual: f32, expected: f32, tolerance: f32) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "expected {actual} to be within {tolerance} of {expected}",
        );
    }

    #[test]
    fn handle_registry_rejects_zero_and_unknown_ids() {
        let registry: HandleRegistry<u32> = HandleRegistry::new();
        assert_eq!(registry.with(0, |value| *value), None);
        assert_eq!(registry.with(12345, |value| *value), None);
        assert!(registry.remove(0).is_none());
        assert!(registry.remove(12345).is_none());
        assert!(!registry.contains(0));
    }

    #[test]
    fn handle_registry_with_after_remove_fails_safely() {
        let registry: HandleRegistry<u32> = HandleRegistry::new();
        let id = registry.insert(7);
        assert_ne!(id, 0);
        assert!(registry.contains(id));
        assert_eq!(registry.with(id, |value| *value), Some(7));
        assert_eq!(registry.remove(id), Some(7));
        assert_eq!(registry.with(id, |value| *value), None);
        assert!(registry.remove(id).is_none());
        assert!(!registry.contains(id));
    }

    #[test]
    fn handle_registry_never_reuses_ids() {
        let registry: HandleRegistry<u32> = HandleRegistry::new();
        let first = registry.insert(1);
        assert_eq!(registry.remove(first), Some(1));
        let second = registry.insert(2);
        assert_ne!(first, second);
        assert_eq!(registry.with(first, |value| *value), None);
        assert_eq!(registry.with(second, |value| *value), Some(2));
    }

    #[test]
    fn handle_registry_serializes_use_against_destroy() {
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;

        // A drop flag stands in for freed native state: if a `with` closure
        // ever observes `alive == false`, a destroy ran while the value was
        // still in use — the exact use-after-free this registry exists to
        // prevent.
        struct DropFlag(Arc<AtomicBool>);
        impl Drop for DropFlag {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }

        for _ in 0..64 {
            let registry = Arc::new(HandleRegistry::<DropFlag>::new());
            let alive = Arc::new(AtomicBool::new(true));
            let id = registry.insert(DropFlag(Arc::clone(&alive)));
            let users: Vec<_> = (0..4)
                .map(|_| {
                    let registry = Arc::clone(&registry);
                    std::thread::spawn(move || {
                        while registry
                            .with(id, |value| assert!(value.0.load(Ordering::SeqCst)))
                            .is_some()
                        {}
                    })
                })
                .collect();
            drop(registry.remove(id));
            for user in users {
                user.join().expect("registry user thread panicked");
            }
        }
    }
}

#[cfg(test)]
mod midi_port_feed_tests {
    use super::*;

    thread_local! {
        /// What a test does where the callback has acted on a release and is about to stop recording for the hosted output: the interleaving point.
        static RELEASE_ACTED_ON: std::cell::RefCell<Option<Box<dyn FnMut()>>> = std::cell::RefCell::new(None);
    }

    /// Runs the interleaving a test set, once.
    pub(super) fn release_acted_on() {
        if let Some(mut step) = RELEASE_ACTED_ON.with(|cell| cell.borrow_mut().take()) {
            step();
        }
    }

    #[test]
    fn an_opening_made_while_the_callback_acts_on_a_release_stays_open() {
        // The callback has ended the released synthesizer's notes and is about to stop recording for
        // the hosted output; just then the next synthesizer opens.
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = std::sync::Arc::new(AudioSharedControl::new());
        control.hosted_audio.stream_started(48_000);
        let channel = std::sync::Arc::new(HostedChannel::new(std::sync::Arc::clone(&control)));
        channel.open(1, odin());
        let mut output = [(0.0, 0.0); 192];
        core.render_frames(&control, &mut output);
        channel.close(1);
        let next = std::sync::Arc::clone(&channel);
        RELEASE_ACTED_ON.with(|cell| *cell.borrow_mut() = Some(Box::new(move || next.open(2, odin()))));
        for _ in 0..4 {
            core.render_frames(&control, &mut output);
        }
        assert!(RELEASE_ACTED_ON.with(|cell| cell.borrow().is_none()), "the opening was made inside the callback");
        assert!(control.hosted_active.load(Ordering::Acquire), "the opening made inside the callback that acted on the release was undone");
        assert_eq!(channel.play(2, 48_000, &[0.25; 192], &[0.25; 192]), 0);
        core.render_frames(&control, &mut output);
        assert!(output.iter().any(|frame| frame.0 == 0.25), "and the next synthesizer is heard");
    }

    /// A release of an opening that is no longer the current one (the next
    /// synthesizer opened before the callback came) ends nothing of the
    /// next one's and leaves it open.
    #[test]
    fn a_release_of_an_earlier_opening_changes_nothing_of_the_next() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = std::sync::Arc::new(AudioSharedControl::new());
        control.hosted_audio.stream_started(48_000);
        let channel = HostedChannel::new(std::sync::Arc::clone(&control));
        channel.open(1, odin());
        channel.release(1);
        channel.close(1);
        channel.open(2, odin());
        control.enqueue_note_on_at(melo_api::dtf0_note_for_period_generator(0, 0).unwrap(), 0.9, 1);
        let mut output = [(0.0, 0.0); 192];
        core.render_frames(&control, &mut output);
        assert!(control.hosted_active.load(Ordering::Acquire));
        assert_eq!(core.held_notes(), 1, "the note played for the next synthesizer is not ended");
        assert_eq!(control.hosted_released_opening.load(Ordering::Acquire), 0);
    }
    use crate::sound_library::test_library;

    fn note(kind: melo_api::ExportEventKindDto, voice: u64, frequency_hz: Option<f64>) -> melo_api::ExportEventDto {
        melo_api::ExportEventDto {
            sequence: voice,
            kind,
            voice_token: Some(voice),
            lattice: None,
            sounding_pitch: frequency_hz.map(|frequency_hz| melo_api::SoundingPitchDto { frequency_hz }),
            strength: frequency_hz.map(|_| 0.8),
            expression: None,
            snapshot_revision: 1,
        }
    }

    #[test]
    fn note_events_reach_the_midi_port_only_while_one_is_open() {
        let control = AudioSharedControl::new();
        let (mut port, _) =
            crate::midi_port::JammerMidiPort::open("Unknown Synth", "", "android-midi:1:MIDI1_BYTES", "MIDI1_BYTES", "[]", "").unwrap();

        // No port is open: the note is recorded for the performance record alone.
        control.record_note_event(note(melo_api::ExportEventKindDto::NoteStart, 1, Some(440.0)), 10);
        assert_eq!(midi_port_take_json(&control, &mut port), "[]");
        assert!(control.performance.pop().is_some());

        control.port_active.store(true, Ordering::Release);
        control.record_note_event(note(melo_api::ExportEventKindDto::NoteStart, 2, Some(440.0)), 20);
        control.record_note_event(note(melo_api::ExportEventKindDto::NoteEnd, 2, None), 30);
        // Key 69, strength 0.8 -> velocity 102, then its Note Off; nothing is left for a second call.
        assert_eq!(
            midi_port_take_json(&control, &mut port),
            r#"[{"after_note_on":false,"bytes":[144,69,102]},{"after_note_on":false,"bytes":[128,69,0]}]"#
        );
        assert_eq!(midi_port_take_json(&control, &mut port), "[]");
        assert_eq!(control.performance.pop().map(|captured| captured.captured_ns), Some(20), "the performance record still has it");
    }

    #[test]
    fn a_lost_port_event_releases_all_held_voices_and_cancels_continuous_updates() {
        let control = AudioSharedControl::new();
        control.port_active.store(true, Ordering::Release);
        let (mut port, _) = crate::midi_port::JammerMidiPort::open("USB", "", "usb", "MIDI1_BYTES", "[]", r#"{"kind":"mpe_synthesizer"}"#).unwrap();
        control.record_note_event(note(melo_api::ExportEventKindDto::NoteStart, 1, Some(440.0)), 0);
        midi_port_take_json(&control, &mut port);
        // Fill the actual queue until an event cannot be recorded.
        for sequence in 2..=300 {
            control.port_events.push(crate::stated_tuning::tuning_event(sequence, 1), 0);
        }
        assert!(control.port_events.overflow.load(Ordering::Acquire));
        let packets: serde_json::Value = serde_json::from_str(&midi_port_take_json(&control, &mut port)).unwrap();
        assert!(packets.as_array().unwrap().iter().any(|p| p["bytes"][0].as_u64().unwrap() & 0xf0 == 0x80));
        assert!(port.release_all().is_empty());
        assert!(port.continuous_at(None, 10_000_000_000).is_empty());
    }

    #[test]
    fn a_held_enharmonic_pair_reaches_midi_with_combined_tuning_and_expression() {
        let control = AudioSharedControl::new();
        control.port_active.store(true, Ordering::Release);
        let (mut port, _) = crate::midi_port::JammerMidiPort::open("USB", "", "usb", "MIDI1_BYTES", "[]", r#"{"kind":"mpe_synthesizer"}"#).unwrap();
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let tuning = melo_api::DtTuningDto { generator_cents: 700.0, ..core.stated.state().tuning };
        core.change_tuning(&control, tuning, 0, None, None);
        let notes = [(-4,7), (3,-5)].map(|(p,g)| melo_api::dtf0_note_for_period_generator(p,g).unwrap());
        for note in notes { core.note_on(&control, note, 0.6, 0); }
        core.publish_continuous(&control);
        let initial: serde_json::Value = serde_json::from_str(&midi_port_take_json(&control, &mut port)).unwrap();
        assert_eq!(initial.as_array().unwrap().iter().filter(|p| p["bytes"][0].as_u64().unwrap() & 0xf0 == 0x90).count(), 2);
        core.change_tuning(&control, melo_api::DtTuningDto { generator_cents: 696.578, ..tuning }, 0, None, None);
        core.apply_motion_controls(&control, MotionExpressionControls { arousal: 0.8, blue_axis: 0.5, motion_vibrato_intensity: 0.25, tremolo_intensity: 0.75 });
        core.publish_continuous(&control);
        let state = control.continuous.read().unwrap();
        let packets = port.continuous_at(Some(&state), 1_000_000_000);
        let bends: Vec<_> = packets.iter().filter(|p| p.bytes[0] & 0xf0 == 0xe0).collect();
        assert_eq!(bends.len(), 2, "both held voices must retune");
        assert_ne!(bends[0].bytes[1..], bends[1].bytes[1..], "the enharmonic pair has independent pitches");
        assert_eq!(packets.iter().filter(|p| p.bytes[0] & 0xf0 == 0xd0 && p.bytes[1] == 114).count(), 2);
        for note in notes { core.note_off(&control, note, 0); }
        core.publish_continuous(&control);
        let released: serde_json::Value = serde_json::from_str(&midi_port_take_json(&control, &mut port)).unwrap();
        assert_eq!(released.as_array().unwrap().iter().filter(|p| p["bytes"][0].as_u64().unwrap() & 0xf0 == 0x80).count(), 2);
        assert!(port.continuous_at(Some(&control.continuous.read().unwrap()), 2_000_000_000).is_empty());
    }

    const DEXED: (&str, &str, &str, u64) = ("org.androidaudioplugin.ports.juce.dexed", "juceaap:44657864", "1.0.0", 130);
    const DEXED_PROFILE: &str = include_str!("../../../../realtime-export/profiles/dexed-aap-0-9.json");

    fn dexed() -> crate::hosted_synth::JammerHostedSynth {
        crate::hosted_synth::JammerHostedSynth::open_aap(DEXED.0, DEXED.1, DEXED.2, DEXED.3, true, &format!("[{DEXED_PROFILE}]")).unwrap().0
    }

    #[test]
    fn note_events_reach_the_hosted_synthesizer_only_while_one_is_open() {
        let control = AudioSharedControl::new();
        let mut synth = dexed();
        let mut words = [0i32; 64];

        control.record_note_event(note(melo_api::ExportEventKindDto::NoteStart, 1, Some(440.0)), 10);
        assert_eq!(hosted_synth_take_words(&control, &mut synth, &mut words), 0, "no hosted synthesizer is open");

        control.hosted_active.store(true, Ordering::Release);
        control.record_note_event(note(melo_api::ExportEventKindDto::NoteStart, 2, Some(440.0)), 20);
        control.record_note_event(note(melo_api::ExportEventKindDto::NoteEnd, 2, None), 30);
        // Note On of key 69 on member channel 2, its bend at the centre marked as following it, then the Note Off.
        let mark = crate::hosted_synth::PACKET_AFTER_NOTE_ON;
        assert_eq!(hosted_synth_take_words(&control, &mut synth, &mut words), 8);
        assert_eq!(words[..8], [1, 0x20D1_4000, 1, 0x2091_4566, 1 | mark, 0x20E1_0040, 1, 0x2081_4500]);
        assert_eq!(hosted_synth_take_words(&control, &mut synth, &mut words), 0);
    }

    #[test]
    fn a_midi_port_and_a_hosted_synthesizer_each_receive_the_same_performance() {
        let control = AudioSharedControl::new();
        let (mut port, _) =
            crate::midi_port::JammerMidiPort::open("Unknown Synth", "", "android-midi:1:MIDI1_BYTES", "MIDI1_BYTES", "[]", "").unwrap();
        let mut synth = dexed();
        let mut words = [0i32; 64];
        control.port_active.store(true, Ordering::Release);
        control.hosted_active.store(true, Ordering::Release);
        control.record_note_event(note(melo_api::ExportEventKindDto::NoteStart, 1, Some(440.0)), 10);
        // Taking for one output leaves the other's events where they were.
        assert_eq!(hosted_synth_take_words(&control, &mut synth, &mut words), 6);
        assert_eq!(midi_port_take_json(&control, &mut port), r#"[{"after_note_on":false,"bytes":[144,69,102]}]"#);
        control.port_active.store(false, Ordering::Release);
        control.record_note_event(note(melo_api::ExportEventKindDto::NoteEnd, 1, None), 20);
        assert_eq!(hosted_synth_take_words(&control, &mut synth, &mut words), 2);
        assert_eq!(midi_port_take_json(&control, &mut port), "[]", "the port was closed before the release");
    }

    #[test]
    fn all_notes_off_releases_what_each_open_output_holds() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = AudioSharedControl::new();
        let (mut port, _) =
            crate::midi_port::JammerMidiPort::open("Unknown Synth", "", "android-midi:1:MIDI1_BYTES", "MIDI1_BYTES", "[]", "").unwrap();
        let mut synth = dexed();
        let mut words = [0i32; 64];
        control.port_active.store(true, Ordering::Release);
        control.hosted_active.store(true, Ordering::Release);
        let mut output = [(0.0, 0.0); BLOCK_SIZE];
        control.enqueue_note_on_at(melo_api::dtf0_note_for_period_generator(0, 0).unwrap(), 0.9, 1);
        core.render_frames(&control, &mut output);
        assert_eq!(hosted_synth_take_words(&control, &mut synth, &mut words), 6, "initial expression, a Note On and its bend");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&midi_port_take_json(&control, &mut port)).unwrap().as_array().unwrap().len(), 1);

        // All notes off ends every held note without a note end for each; the outputs are told once.
        control.request_all_off();
        core.render_frames(&control, &mut output);
        assert_eq!(hosted_synth_take_words(&control, &mut synth, &mut words), 2);
        assert_eq!(words[1] as u32 & 0xFFF0_0000, 0x2080_0000, "the Note Off of the held note");
        let released: serde_json::Value = serde_json::from_str(&midi_port_take_json(&control, &mut port)).unwrap();
        assert_eq!(released[0]["bytes"][0], 0x80);
        // With nothing held, another all notes off sends nothing.
        control.request_all_off();
        core.render_frames(&control, &mut output);
        assert_eq!(hosted_synth_take_words(&control, &mut synth, &mut words), 0);
        assert_eq!(midi_port_take_json(&control, &mut port), "[]");
    }

    #[test]
    fn controls_reach_both_outputs_before_an_audio_block_and_are_not_replayed() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = AudioSharedControl::new();
        control.hosted_active.store(true, Ordering::Release);
        control.port_active.store(true, Ordering::Release);
        let note = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
        control.enqueue_note_on_at(note, 0.9, 1);
        core.process_controls(&control);
        assert_eq!(core.held_notes(), 1);
        assert!(control.hosted_events.pop().is_some());
        assert!(control.port_events.pop().is_some());
        core.render_frames(&control, &mut [(0.0, 0.0); BLOCK_SIZE]);
        assert!(control.hosted_events.pop().is_none());
        assert!(control.port_events.pop().is_none());
        control.enqueue_note_off_at(note, 2);
        core.process_controls(&control);
        assert_eq!(core.held_notes(), 0);
        assert!(control.hosted_events.pop().is_some());
        assert!(control.port_events.pop().is_some());
    }

    #[test]
    fn a_note_still_held_when_the_hosted_synthesizer_goes_is_ended_and_nothing_sounds() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = AudioSharedControl::new();
        control.hosted_active.store(true, Ordering::Release);
        control.port_active.store(true, Ordering::Release);
        let held = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
        control.enqueue_note_on_at(held, 0.9, 1);
        let mut output = [(9.0, 9.0); BLOCK_SIZE];
        core.render_frames(&control, &mut output);
        while control.port_events.pop().is_some() {}
        while control.hosted_events.pop().is_some() {}
        // The hosted synthesizer is released (the jammist chose another, or its app stopped)
        // while the touch is still down. The held note is ended for every output, so that it
        // sounds nothing in the next synthesizer, and the stream plays silence.
        control.release_hosted();
        assert!(control.hosted_active.load(Ordering::Acquire), "until the audio thread has ended the held notes");
        core.render_frames(&control, &mut output);
        assert!(!control.hosted_active.load(Ordering::Acquire), "the callback that ended the notes stops recording for the hosted output");
        assert_eq!(core.held_notes(), 0, "no phantom note");
        assert_eq!(control.port_events.pop().map(|captured| captured.event.kind), Some(melo_api::ExportEventKindDto::Reset), "a MIDI destination is told every note ended");
        assert_eq!(control.hosted_events.pop().map(|captured| captured.event.kind), Some(melo_api::ExportEventKindDto::Reset), "and so is the hosted synthesizer, while it still takes its words");
        for _ in 0..8 {
            core.render_frames(&control, &mut output);
            assert!(output.iter().all(|frame| *frame == (0.0, 0.0)), "the engine makes no sound of its own");
        }
    }

    /// With no synthesizer open the button-field still plays: the next note
    /// is recorded for the performance and sent to an open MIDI port; it is
    /// not recorded for a hosted output, and the stream is silent.
    #[test]
    fn the_next_note_played_after_the_hosted_synthesizer_goes_is_recorded_and_silent() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = AudioSharedControl::new();
        let (mut port, _) =
            crate::midi_port::JammerMidiPort::open("Unknown Synth", "", "android-midi:1:MIDI1_BYTES", "MIDI1_BYTES", "[]", "").unwrap();
        control.port_active.store(true, Ordering::Release);
        control.hosted_active.store(true, Ordering::Release);
        control.enqueue_note_on_at(melo_api::dtf0_note_for_period_generator(0, 0).unwrap(), 0.9, 1);
        let mut output = [(9.0, 9.0); BLOCK_SIZE];
        core.render_frames(&control, &mut output);
        control.release_hosted();
        core.render_frames(&control, &mut output);
        assert!(!control.hosted_active.load(Ordering::Acquire));
        while control.performance.pop().is_some() {}
        while control.hosted_events.pop().is_some() {}
        let _ = midi_port_take_json(&control, &mut port);
        control.enqueue_note_on_at(melo_api::dtf0_note_for_period_generator(0, 1).unwrap(), 0.9, 2);
        core.render_frames(&control, &mut output);
        let recorded = control.performance.pop().expect("the note is recorded");
        assert_eq!(recorded.event.kind, melo_api::ExportEventKindDto::NoteStart);
        assert!(recorded.event.sounding_pitch.is_some(), "with the pitch the stated state gives it");
        let sent: serde_json::Value = serde_json::from_str(&midi_port_take_json(&control, &mut port)).unwrap();
        assert_eq!(sent[0]["bytes"][0], 0x90, "a chosen MIDI destination is sent the note");
        assert!(control.hosted_events.pop().is_none(), "nothing is recorded for a hosted output that is not open");
        assert!(output.iter().all(|frame| *frame == (0.0, 0.0)), "and the stream is silent: no synthesizer sounds");
    }

    #[test]
    fn closing_after_a_release_does_not_end_the_note_the_jammist_played_meanwhile() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = AudioSharedControl::new();
        let mut slot = HostedSynthSlot::default();
        let serial = 41;
        slot.open(&control, serial, dexed());
        let mut output = [(0.0, 0.0); BLOCK_SIZE];
        control.enqueue_note_on_at(melo_api::dtf0_note_for_period_generator(0, 0).unwrap(), 0.9, 1);
        core.render_frames(&control, &mut output);

        // The app releases the hosted synthesizer, and the audio thread acts on it: every note ends.
        slot.release(&control, serial);
        core.render_frames(&control, &mut output);
        assert_eq!(control.hosted_released_opening.load(Ordering::Acquire), 0, "the release was acted on");
        // The jammist plays the next note before the app, still handing the plug-in its releases, closes.
        control.enqueue_note_on_at(melo_api::dtf0_note_for_period_generator(0, 1).unwrap(), 0.9, 2);
        slot.close(&control, serial);
        assert_eq!(control.hosted_released_opening.load(Ordering::Acquire), 0, "the close asks for no second release");
        core.render_frames(&control, &mut output);
        assert!(core.performance_voices.iter().any(Option::is_some), "the new note was not ended");
    }

    #[test]
    fn closing_without_a_release_still_ends_the_hosted_output() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = AudioSharedControl::new();
        let mut slot = HostedSynthSlot::default();
        let serial = 7;
        slot.open(&control, serial, dexed());
        slot.close(&control, serial);
        let mut output = [(0.0, 0.0); BLOCK_SIZE];
        core.render_frames(&control, &mut output);
        assert!(!control.hosted_active.load(Ordering::Acquire));
    }

    #[test]
    fn a_call_that_names_an_earlier_opening_does_nothing() {
        let control = AudioSharedControl::new();
        let mut slot = HostedSynthSlot::default();
        let (first, second) = (1, 2);
        slot.open(&control, first, dexed());
        assert_eq!(slot.close(&control, first), 0);
        slot.open(&control, second, dexed());
        let mut words = [0i32; 64];
        control.record_note_event(note(melo_api::ExportEventKindDto::NoteStart, 1, Some(440.0)), 10);
        // A thread of the app that still finishes with the first opening:
        assert_eq!(slot.take(&control, first, &mut words), 0, "takes none of the second one's packets");
        slot.release(&control, first);
        assert_eq!(control.hosted_released_opening.load(Ordering::Acquire), 0, "does not release it");
        slot.close(&control, first);
        assert!(control.hosted_active.load(Ordering::Acquire), "and does not close it");
        assert_eq!(slot.take(&control, second, &mut words), 6, "the second opening has initial expression, Note On and bend");
    }

    fn odin() -> crate::hosted_synth::JammerHostedSynth {
        crate::hosted_synth::JammerHostedSynth::open_aap(
            "org.androidaudioplugin.ports.juce.odin2", "juceaap:4f44494e", "1.0.0", 90, true, "[]",
        ).unwrap().0
    }

    /// A hosted channel over a stream that runs at 48 kHz, with `serial` open.
    fn open_channel(serial: u64) -> (std::sync::Arc<AudioSharedControl>, HostedChannel) {
        let control = std::sync::Arc::new(AudioSharedControl::new());
        control.hosted_audio.stream_started(48_000);
        let channel = HostedChannel::new(std::sync::Arc::clone(&control));
        channel.open(serial, odin());
        (control, channel)
    }

    const DEMAND_KIND: i64 = 0xF << 56;

    #[test]
    fn the_output_stream_plays_the_hosted_synthesizers_frames() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let (control, channel) = open_channel(7);
        let mut output = [(9.0, 9.0); 96];
        core.render_frames(&control, &mut output);
        assert!(output.iter().all(|frame| *frame == (0.0, 0.0)), "nothing pushed yet: silence");
        let left: Vec<f32> = (0..256).map(|i| i as f32 / 1000.0).collect();
        let right: Vec<f32> = left.iter().map(|x| -x).collect();
        assert_eq!(channel.play(7, 48_000, &left, &right), 0);
        assert_eq!(channel.play(6, 48_000, &left, &right), -1, "an earlier opening's thread cannot push");
        assert_eq!(channel.await_demand(7, 48_000, 0, 128, 0), 1 << 56 | 96 << 24 | 256, "nothing is wanted: 256 queued, callbacks of 96");
        core.render_frames(&control, &mut output);
        // A new opening's sound rises from silence over 64 frames, then plays as it was rendered.
        assert!(output[64..].iter().enumerate().all(|(i, frame)| *frame == ((i + 64) as f32 / 1000.0, -((i + 64) as f32) / 1000.0)));
        assert!(output[..64].iter().enumerate().all(|(i, frame)| frame.0 >= 0.0 && frame.0 < i as f32 / 1000.0 + 1.0e-6));
        let played = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
        control.enqueue_note_on_at(played, 0.9, 1);
        core.render_frames(&control, &mut output);
        assert_eq!(channel.await_demand(7, 48_000, 0, 128, 0), 1 << 55 | 96 << 24 | 64, "a note taken by the stream is waiting: render now");
        assert_eq!(channel.await_demand(6, 48_000, 0, 128, 0) & DEMAND_KIND, 3 << 56, "another opening is gone");
        let mut words = [0i32; 64];
        assert!(channel.take(7, &mut words) > 0, "the note's words are taken");
    }

    #[test]
    fn immediate_silence_mutes_queued_hosted_audio_until_a_new_note() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let (control, channel) = open_channel(7);
        let mut output = [(0.0, 0.0); 96];
        core.render_frames(&control, &mut output);
        let left = vec![0.5; 256];
        let right = vec![-0.5; 256];
        assert_eq!(channel.play(7, 48_000, &left, &right), 0);
        core.render_frames(&control, &mut output);
        assert!(output.iter().any(|frame| frame.0 != 0.0));

        control.request_silence_now();
        core.render_frames(&control, &mut output);
        assert!(output.iter().all(|frame| *frame == (0.0, 0.0)));
        core.render_frames(&control, &mut output);
        assert!(output.iter().all(|frame| *frame == (0.0, 0.0)));

        control.enqueue_note_on_2032(50, 0.9);
        assert!(channel.play(7, 48_000, &left, &right) >= 0);
        core.render_frames(&control, &mut output);
        assert!(output.iter().any(|frame| frame.0 != 0.0));
    }

    #[test]
    fn a_hosted_synthesizer_that_renders_nothing_leaves_the_stream_running_in_silence() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let (control, _channel) = open_channel(1);
        let played = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
        control.enqueue_note_on_at(played, 0.9, 1);
        let mut output = [(9.0, 9.0); 512];
        for _ in 0..20 {
            core.render_frames(&control, &mut output);
            assert!(output.iter().all(|frame| *frame == (0.0, 0.0)));
        }
        assert!(control.hosted_audio.starved_frames() >= 19 * 512, "each lacking frame is counted");
    }

    #[test]
    fn frames_left_by_a_closed_hosted_synthesizer_fade_out_and_are_then_never_heard() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let (control, channel) = open_channel(3);
        let mut output = [(0.0, 0.0); 64];
        core.render_frames(&control, &mut output);
        assert_eq!(channel.play(3, 48_000, &[0.5; 256], &[0.5; 256]), 0);
        channel.close(3);
        assert_eq!(channel.play(3, 48_000, &[0.5; 256], &[0.5; 256]), -1, "a closed opening cannot push");
        let mut heard = Vec::new();
        for _ in 0..8 {
            core.render_frames(&control, &mut output);
            heard.extend(output.iter().map(|frame| frame.0));
        }
        assert!(heard.windows(2).all(|pair| pair[1] <= pair[0] + 1.0e-6), "the closed synthesizer's frames only fall");
        assert!(heard[crate::hosted_audio::FADE_FRAMES..].iter().all(|x| x.abs() < 1.0e-3), "and are not heard after the fade");
    }

    /// While the playing synthesizer is opened again (the stream's rate
    /// changed) the stream is silent and a note played meanwhile is still
    /// recorded; the synthesizer plays once it is open again.
    #[test]
    fn while_the_playing_synthesizer_is_opened_again_the_stream_is_silent_and_notes_are_recorded() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let (control, channel) = open_channel(1);
        let mut output = [(9.0, 9.0); 192];
        core.render_frames(&control, &mut output);
        channel.release(1);
        channel.close(1);
        let played = melo_api::dtf0_note_for_period_generator(0, 1).unwrap();
        core.render_frames(&control, &mut output);
        while control.performance.pop().is_some() {}
        control.enqueue_note_on_at(played, 0.9, 1);
        for _ in 0..30 {
            core.render_frames(&control, &mut output);
            assert!(output.iter().all(|frame| *frame == (0.0, 0.0)), "silent until the synthesizer is open again");
        }
        assert_eq!(control.performance.pop().map(|captured| captured.event.kind), Some(melo_api::ExportEventKindDto::NoteStart), "the note is recorded all the same");
        assert!(!control.hosted_active.load(Ordering::Acquire));
        channel.open(2, odin());
        assert_eq!(channel.play(2, 48_000, &[0.25; 192], &[0.25; 192]), 0);
        core.render_frames(&control, &mut output);
        assert!(output.iter().any(|frame| frame.0 == 0.25), "the synthesizer opened again is heard");
    }

    #[test]
    fn a_stream_at_another_rate_refuses_the_plug_ins_frames_and_tells_its_thread() {
        let (control, channel) = open_channel(2);
        control.hosted_audio.stream_started(44_100);
        assert_eq!(channel.play(2, 48_000, &[0.1; 128], &[0.1; 128]), -2, "never played at the wrong rate");
        assert_eq!(channel.await_demand(2, 48_000, 128, 128, 0) & DEMAND_KIND, 4 << 56, "the thread is told the rate changed");
        assert_eq!(channel.stream_rate(), 44_100, "and the app reads the rate to open the plug-in at");
        assert_eq!(channel.play(2, 44_100, &[0.1; 128], &[0.1; 128]), 0);
    }

    #[test]
    fn a_stream_that_stops_calling_back_is_told_as_stalled_and_its_queue_dropped() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let (control, channel) = open_channel(4);
        assert_eq!(channel.await_demand(4, 48_000, 128, 128, 0) & DEMAND_KIND, 2 << 56, "no callback yet");
        let mut output = [(0.0, 0.0); 192];
        core.render_frames(&control, &mut output);
        assert_eq!(channel.await_demand(4, 48_000, 128, 128, 0) & DEMAND_KIND, 0, "a callback came: render");
        assert_eq!(channel.play(4, 48_000, &[0.3; 256], &[0.3; 256]), 0);
        std::thread::sleep(std::time::Duration::from_nanos(crate::hosted_audio::STREAM_STALL_NS + 10_000_000));
        let began = std::time::Instant::now();
        assert_eq!(channel.await_demand(4, 48_000, 128, 128, 20_000_000) & DEMAND_KIND, 2 << 56);
        assert!(began.elapsed() >= std::time::Duration::from_millis(15), "the thread waits for callbacks instead of rendering");
        assert_eq!(control.hosted_audio.queued(), 0, "what was queued is dropped");
        core.render_frames(&control, &mut output);
        assert!(output.iter().all(|frame| frame.0 == 0.0), "and never played late");
        assert_eq!(channel.await_demand(4, 48_000, 128, 128, 0) & DEMAND_KIND, 0, "rendering starts clean when callbacks resume");
    }

    #[test]
    fn a_take_with_no_word_waiting_takes_no_lock() {
        let (_control, channel) = open_channel(5);
        let mut words = [0i32; 64];
        while channel.take(5, &mut words) > 0 {}
        let channel = std::sync::Arc::new(channel);
        let held = std::sync::Arc::clone(&channel);
        let (locked, unlock) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
        let holder = std::thread::spawn(move || {
            let _slot = held.slot();
            locked.0.send(()).unwrap();
            unlock.1.recv().unwrap();
        });
        locked.1.recv().unwrap();
        let began = std::time::Instant::now();
        assert_eq!(channel.take(5, &mut words), 0);
        assert!(began.elapsed() < std::time::Duration::from_millis(50), "returned while another thread holds the slot");
        unlock.0.send(()).unwrap();
        holder.join().unwrap();
    }

    #[test]
    fn the_callback_is_a_whole_number_of_bursts_near_192_frames() {
        assert_eq!(callback_frames_for_burst(96), 192, "the owner's phone");
        assert_eq!(callback_frames_for_burst(192), 192);
        assert_eq!(callback_frames_for_burst(128), 128, "between one burst and two, the fewer");
        assert_eq!(callback_frames_for_burst(144), 144);
        assert_eq!(callback_frames_for_burst(48), 192);
        assert_eq!(callback_frames_for_burst(240), 240, "at least one burst");
        assert_eq!(callback_frames_for_burst(80), 160);
        assert_eq!(callback_frames_for_burst(0), 192, "no burst stated");
        for burst in 1..=1024 {
            assert_eq!(callback_frames_for_burst(burst) % burst, 0);
        }
    }

    #[test]
    fn each_new_underrun_raises_the_buffer_by_one_burst_up_to_two() {
        let mut tuner = BufferTuner::default();
        assert_eq!(tuner.after_callback(3, 192, 96, 3072, 192, 48_000), None, "the first callback notes where things stand");
        assert_eq!(tuner.after_callback(3, 192, 96, 3072, 192, 48_000), None, "no new underrun");
        assert_eq!(tuner.after_callback(4, 192, 96, 3072, 192, 48_000), Some(288));
        assert_eq!(tuner.after_callback(4, 288, 96, 3072, 192, 48_000), None);
        assert_eq!(tuner.after_callback(9, 288, 96, 3072, 192, 48_000), Some(384), "a run of underruns raises one burst");
        assert_eq!(tuner.after_callback(10, 384, 96, 3072, 192, 48_000), None, "two bursts above the start at most");
        let mut small = BufferTuner::default();
        small.after_callback(0, 192, 96, 240, 192, 48_000);
        assert_eq!(small.after_callback(1, 192, 96, 240, 192, 48_000), Some(240), "never above the capacity");
    }

    #[test]
    fn a_raised_buffer_comes_back_down_one_burst_after_ten_quiet_seconds_and_never_below_its_start() {
        // On the phone a 29 ms stall of the system raised the buffer by two bursts, 4 ms more for the rest of the run.
        let mut tuner = BufferTuner::default();
        tuner.after_callback(0, 192, 96, 1536, 192, 48_000);
        assert_eq!(tuner.after_callback(1, 192, 96, 1536, 192, 48_000), Some(288));
        assert_eq!(tuner.after_callback(2, 288, 96, 1536, 192, 48_000), Some(384));
        let quiet = |tuner: &mut BufferTuner, buffer: i32| -> (usize, Option<i32>) {
            for callback in 1..=3000 {
                if let Some(size) = tuner.after_callback(2, buffer, 96, 1536, 192, 48_000) {
                    return (callback, Some(size));
                }
            }
            (3000, None)
        };
        assert_eq!(quiet(&mut tuner, 384), (2500, Some(288)), "after 2,500 callbacks of 4 ms: 10 s");
        assert_eq!(quiet(&mut tuner, 288), (2500, Some(192)));
        assert_eq!(quiet(&mut tuner, 192), (3000, None), "never below where it started");
        assert_eq!(tuner.after_callback(3, 192, 96, 1536, 192, 48_000), Some(288), "and raised again by a new underrun");
    }

    #[test]
    fn the_engine_states_every_note_for_a_hosted_synthesizer_and_is_silent_itself() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = AudioSharedControl::new();
        control.hosted_active.store(true, Ordering::Release);
        let played = melo_api::dtf0_note_for_period_generator(0, 0).unwrap();
        control.enqueue_note_on_at(played, 0.9, 1);
        let mut output = [(9.0, 9.0); BLOCK_SIZE];
        for _ in 0..4 {
            core.render_frames(&control, &mut output);
            assert!(output.iter().all(|frame| *frame == (0.0, 0.0)), "the hosted synthesizer queued no frame: silence");
        }
        let heard = control.hosted_events.pop().expect("the hosted synthesizer is told of the note");
        assert_eq!(heard.event.kind, melo_api::ExportEventKindDto::NoteStart);
        assert!(heard.event.sounding_pitch.is_some(), "with the pitch the engine states for it");

        // With no hosted synthesizer open the held note sounds nowhere in the engine.
        control.hosted_active.store(false, Ordering::Release);
        for _ in 0..4 {
            core.render_frames(&control, &mut output);
            assert!(output.iter().all(|frame| *frame == (0.0, 0.0)), "the engine makes no sound of its own");
        }
        assert!(control.hosted_events.pop().is_none());
    }

    /// A callback longer than the engine's block plays the hosted
    /// synthesizer's frames whole and in order: the chunks leave no gap.
    #[test]
    fn an_oversized_callback_plays_the_hosted_synthesizers_frames_whole() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let (control, channel) = open_channel(3);
        // The opening's rise from silence is played first.
        assert_eq!(channel.play(3, 48_000, &[0.0; 128], &[0.0; 128]), 0);
        core.render_frames(&control, &mut [(0.0, 0.0); 128]);
        let frames = BLOCK_SIZE * 2 + 37;
        let ramp: Vec<f32> = (0..frames).map(|i| i as f32 / 4096.0).collect();
        for block in ramp.chunks(1024) {
            assert!(channel.play(3, 48_000, block, block) >= 0);
        }
        let mut output = vec![(f32::NAN, f32::NAN); frames];
        core.render_frames(&control, &mut output);
        assert!(output.iter().zip(&ramp).all(|(frame, wanted)| frame.0 == *wanted && frame.1 == *wanted));
    }

    use crate::lesson_click::{click_frames, click_sample, ACCENT_LEVEL, CLICK_LEVEL};

    /// A hosted synthesizer at full scale with an accented click: the
    /// callback's output stays within full scale, and is the synthesizer's
    /// own frames again, bit for bit, once the click has ended.
    #[test]
    fn a_full_scale_hosted_synthesizer_with_a_lesson_click_stays_within_full_scale() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let (control, channel) = open_channel(5);
        let mut output = [(0.0, 0.0); 192];
        for _ in 0..2 {
            assert!(channel.play(5, 48_000, &[1.0; 192], &[-1.0; 192]) >= 0);
            core.render_frames(&control, &mut output);
        }
        assert!(output.iter().all(|frame| *frame == (1.0, -1.0)), "the synthesizer's own frames, at full scale, untouched");
        control.ask_lesson_click(true);
        let mut heard = Vec::new();
        for _ in 0..10 {
            assert!(channel.play(5, 48_000, &[1.0; 192], &[-1.0; 192]) >= 0);
            core.render_frames(&control, &mut output);
            heard.extend_from_slice(&output);
        }
        let sounding = click_frames(DEFAULT_SAMPLE_RATE) as usize;
        let past = (0..sounding).filter(|frame| 1.0 + click_sample(DEFAULT_SAMPLE_RATE, true, *frame as u32) > 1.0).count();
        assert!(past > 300, "the plain sum would pass full scale in {past} frames");
        // No sample passes full scale at any frame of the click, and the click's first frame is the
        // synthesizer's own sample: no step where the click starts.
        for (frame, sample) in heard.iter().enumerate() {
            assert!(sample.0.abs() <= 1.0 && sample.1.abs() <= 1.0, "frame {frame} is {sample:?}");
        }
        assert_eq!(heard[0], (1.0, -1.0), "the click's first frame");
        assert!(heard[..sounding].iter().any(|frame| *frame != (1.0, -1.0)), "the click is heard in it");
        assert!(heard[sounding..].iter().all(|frame| *frame == (1.0, -1.0)), "and after it the frames are the synthesizer's own");
    }

    /// A click asked for while the stream is stopped does not sound when the
    /// stream next starts: stopping the stream clears it, and the callback
    /// drops any request older than 100 ms.
    #[test]
    fn a_lesson_click_asked_for_while_the_stream_is_stopped_does_not_sound_at_the_next_start() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = AudioSharedControl::new();
        let mut output = [(9.0, 9.0); 192];
        // Asked for, and then the stream is stopped before a callback takes it.
        control.ask_lesson_click(true);
        control.stream_stopped();
        core.render_frames(&control, &mut output);
        assert!(output.iter().all(|frame| *frame == (0.0, 0.0)), "cleared by the stop");
        // Asked for while the stream is stopped; the stream starts 150 ms later.
        control.ask_lesson_click(false);
        crate::lesson_click::test_clock::pass_ms(150);
        for _ in 0..10 {
            core.render_frames(&control, &mut output);
            assert!(output.iter().all(|frame| *frame == (0.0, 0.0)), "too old to sound");
        }
        // One asked for 50 ms before the callback sounds.
        control.ask_lesson_click(false);
        crate::lesson_click::test_clock::pass_ms(50);
        core.render_frames(&control, &mut output);
        assert!(output.iter().any(|frame| *frame != (0.0, 0.0)));
        // The stream's own stop on Android clears the request through this one call.
        let source = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/jammer_audio.rs")).unwrap();
        let stop = &source[source.find("        fn stop(&mut self) {").unwrap()..];
        let stop = &stop[..stop.find("\n        }\n").unwrap()];
        assert!(stop.contains("self.control.stream_stopped();"), "the stream's stop clears a waiting click:\n{stop}");
    }

    /// The lesson click with no synthesizer open: its frames are the
    /// callback's output, at its stated level, and it is no note: nothing is
    /// recorded for the performance, for a MIDI port or for a hosted output.
    #[test]
    fn the_lesson_click_sounds_with_no_synthesizer_and_is_no_note() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let control = AudioSharedControl::new();
        let (mut port, _) =
            crate::midi_port::JammerMidiPort::open("Unknown Synth", "", "android-midi:1:MIDI1_BYTES", "MIDI1_BYTES", "[]", "").unwrap();
        control.port_active.store(true, Ordering::Release);
        for (accent, level) in [(false, CLICK_LEVEL), (true, ACCENT_LEVEL)] {
            let mut heard = Vec::new();
            let mut output = [(9.0, 9.0); 192];
            core.render_frames(&control, &mut output);
            assert!(output.iter().all(|frame| *frame == (0.0, 0.0)), "silent before the click");
            control.ask_lesson_click(accent);
            for _ in 0..10 {
                core.render_frames(&control, &mut output);
                heard.extend_from_slice(&output);
            }
            for (frame, sample) in heard.iter().enumerate() {
                assert_eq!(*sample, (click_sample(DEFAULT_SAMPLE_RATE, accent, frame as u32), click_sample(DEFAULT_SAMPLE_RATE, accent, frame as u32)), "frame {frame}");
            }
            let peak = heard.iter().fold(0.0f32, |most, frame| most.max(frame.0.abs()));
            assert!(peak >= 0.9 * level && peak <= level, "the click's highest sample {peak}, stated level {level}");
            assert!(heard[click_frames(DEFAULT_SAMPLE_RATE) as usize..].iter().all(|frame| *frame == (0.0, 0.0)), "30 ms and no more");
        }
        assert!(control.performance.pop().is_none(), "the click is not recorded as a note");
        assert!(!control.performance.overflow.load(Ordering::Acquire));
        assert!(control.port_events.pop().is_none());
        assert_eq!(midi_port_take_json(&control, &mut port), "[]", "no MIDI packet results from it");
        assert!(control.hosted_events.pop().is_none());
        assert_eq!(core.held_notes(), 0);
    }

    /// The lesson click while a hosted synthesizer plays: it is added to
    /// that synthesizer's frames, at the same level, and the synthesizer is
    /// sent no word for it.
    #[test]
    fn the_lesson_click_is_added_to_a_hosted_synthesizers_frames_and_sends_it_nothing() {
        let mut core = JammerAudioCore::new(DEFAULT_SAMPLE_RATE, test_library()).unwrap();
        let (control, channel) = open_channel(5);
        let mut words = [0i32; 64];
        while channel.take(5, &mut words) > 0 {}
        // The synthesizer plays a steady 0.25 (after its opening's rise from silence).
        let mut output = [(0.0, 0.0); 192];
        for _ in 0..2 {
            assert!(channel.play(5, 48_000, &[0.25; 192], &[-0.25; 192]) >= 0);
            core.render_frames(&control, &mut output);
        }
        assert!(output.iter().all(|frame| *frame == (0.25, -0.25)), "the synthesizer's own frames");
        control.ask_lesson_click(true);
        let mut heard = Vec::new();
        for _ in 0..10 {
            assert!(channel.play(5, 48_000, &[0.25; 192], &[-0.25; 192]) >= 0);
            core.render_frames(&control, &mut output);
            heard.extend_from_slice(&output);
        }
        for (frame, sample) in heard.iter().enumerate() {
            let click = click_sample(DEFAULT_SAMPLE_RATE, true, frame as u32);
            assert_eq!(*sample, (0.25 + click, -0.25 + click), "frame {frame}");
        }
        let peak = heard.iter().fold(0.0f32, |most, frame| most.max((frame.0 - 0.25).abs()));
        assert!(peak >= 0.9 * ACCENT_LEVEL && peak <= ACCENT_LEVEL + 1.0e-6);
        assert_eq!(channel.take(5, &mut words), 0, "no word to the hosted output");
        assert!(control.hosted_events.pop().is_none());
        assert!(control.performance.pop().is_none(), "and no note record");
    }
}

#[cfg(test)]
#[path = "jammer_audio_hosted_tests.rs"]
mod hosted_tests;

#[cfg(test)]
#[path = "jammer_audio_stated_tests.rs"]
mod stated_tests;
