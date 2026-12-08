// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The MeloPresto Synth engine adapter: the Rust-native object behind the C ABI.
//!
//! It owns one `melo_api::ModalEngine`, the parameter registry state, the
//! event timeline (sample-offset splitting with the deterministic same-offset
//! order), the per-note lattice pairing, the volume ramp, the versioned state
//! envelope and the off-thread instrument preparation. Every audio-thread
//! path is allocation-free after [`MeloSynth::prepare`] (receipt in
//! `tests/melo_synth_adapter.rs`); everything that allocates (creation,
//! prepare, state read/write, instrument preparation) runs off the audio
//! thread and hands results to it through lock-free slots.

use super::events::MAX_EVENTS_PER_CHUNK;
use super::ops::{Neutral, OpTranslator, SynthOp, SynthView, TimedOp, Translation};
use super::registry::{
    registry, ParamSpec, PARAM_AROUSAL, PARAM_BLUE_AXIS, PARAM_GENERATOR_CENTS, PARAM_IDS,
    PARAM_INSTRUMENT, PARAM_OUTPUT_VOLUME, PARAM_PERIOD_CENTS, PARAM_TONE_DIAMOND_X,
    PARAM_TONE_DIAMOND_Y,
};
use super::state::{self, StateError, StateSnapshot};
use melo_api::{HostVoiceLatticeDto, InstrumentCatalog, ModalEngine, PreparedInstrument};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// Maximum simultaneous host voices (the engine's bank size).
pub const MAX_VOICES: usize = 16;
/// Volume ramp length in seconds (bounded, documented zipper control).
pub const VOLUME_RAMP_SECONDS: f64 = 0.010;
/// Render granularity inside a span while the volume ramp is active.
const RAMP_CHUNK_FRAMES: usize = 32;
/// Bounded tail estimate reported to hosts (seconds after the last release).
pub const TAIL_SECONDS: f64 = 12.0;
/// Peak below which a voiceless block counts as silent.
const SILENCE_PEAK: f32 = 1.0e-7;

/// Per-block diagnostics (mirror of `MeloSynthProcessInfo`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ProcessInfo {
    pub active_voices: u32,
    pub host_voices: u32,
    pub rejected_events: u32,
    pub chunked_events: u32,
    pub pending_applied: u32,
    pub silent: u32,
    pub peak: f32,
}

/// Why a process call could not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessError {
    NotPrepared,
    BufferTooSmall,
}

/// Work handed from an off-thread producer (state read, instrument
/// preparation) to the audio thread: a full parameter snapshot and/or a
/// prepared instrument. Boxed and published through an `AtomicPtr`; the
/// audio thread adopts it and pushes the box onto the lock-free retired
/// stack (`next` links it) for off-thread dropping — adoption never waits.
struct Pending {
    plain: Option<[f64; 8]>,
    /// Which entries of `plain` apply (bit i for parameter index i).
    plain_mask: u8,
    instrument: Option<(u32, PreparedInstrument)>,
    next: AtomicPtr<Pending>,
}

/// The registry entries a MeloPresto Sound brings with it: output volume,
/// generator, period, Tone Diamond x and y (`PARAM_IDS` order).
const SOUND_OWNED: u8 = 0b0111_1001;
/// Every registry entry but the instrument, which `instrument` carries.
const ALL_BUT_INSTRUMENT: u8 = 0b0111_1111;

impl Pending {
    fn new(plain: Option<[f64; 8]>, instrument: Option<(u32, PreparedInstrument)>) -> Box<Self> {
        Box::new(Self {
            plain,
            plain_mask: if plain.is_some() { ALL_BUT_INSTRUMENT } else { 0 },
            instrument,
            next: AtomicPtr::new(ptr::null_mut()),
        })
    }

    /// Merge an earlier staged change that the audio thread has not adopted
    /// into this later one. A later state replaces the earlier values (and
    /// keeps an earlier sound only if it states none); a later sound alone
    /// replaces the earlier sound and the values a sound brings with it,
    /// and keeps the earlier state's other values (arousal, Blue Axis).
    /// Returns the entries whose staged value was dropped.
    fn merge_earlier(&mut self, earlier: Pending) -> u8 {
        let Pending { plain, plain_mask, instrument, .. } = earlier;
        if self.plain.is_some() {
            if self.instrument.is_none() {
                self.instrument = instrument;
            }
            return 0;
        }
        self.plain = plain;
        self.plain_mask = plain_mask & !SOUND_OWNED;
        plain_mask & SOUND_OWNED
    }
}

/// Shared between the audio side, the off-thread API and the worker.
struct Shared {
    catalog: InstrumentCatalog,
    specs: [ParamSpec; 8],
    /// Last applied-or-requested plain values (f64 bits), for off-thread readback.
    mirrors: [AtomicU64; 8],
    /// The plain values the audio thread has adopted (f64 bits).
    adopted: [AtomicU64; 8],
    /// Last applied-or-requested instrument index.
    instrument_mirror: AtomicU32,
    /// Instrument index the audio thread asks the worker to prepare (u32::MAX = none).
    instrument_request: AtomicU32,
    /// The index the worker most recently prepared (to avoid re-preparing).
    instrument_prepared: AtomicU32,
    pending: AtomicPtr<Pending>,
    retired: AtomicPtr<Pending>,
    stop: AtomicBool,
}

impl Shared {
    /// Stage a change for the audio thread, merged with any change staged
    /// earlier that it has not adopted yet (never replacing it). Producer
    /// side only; the audio thread's adoption never waits for it.
    fn publish(&self, mut pending: Box<Pending>) {
        loop {
            let old = self.pending.swap(ptr::null_mut(), Ordering::AcqRel);
            if !old.is_null() {
                // SAFETY: the pointer came from Box::into_raw in publish and
                // was not taken by the consumer (the swap returned it to us).
                let old = unsafe { Box::from_raw(old) };
                let dropped = pending.merge_earlier(*old);
                // A staged value that will not be adopted is not reported:
                // the readback returns to the value the sound holds now.
                for i in 0..8 {
                    if dropped & (1 << i) != 0 {
                        self.mirrors[i].store(self.adopted[i].load(Ordering::Acquire), Ordering::Release);
                    }
                }
            }
            let raw = Box::into_raw(pending);
            match self.pending.compare_exchange(ptr::null_mut(), raw, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return,
                // Another producer staged a change meanwhile: merge it too.
                // SAFETY: `raw` was not published.
                Err(_) => pending = unsafe { Box::from_raw(raw) },
            }
        }
    }

    /// Drop every retired box (off the audio thread): take the whole stack.
    fn drop_retired(&self) {
        let mut p = self.retired.swap(ptr::null_mut(), Ordering::AcqRel);
        while !p.is_null() {
            // SAFETY: retired boxes come from `publish`, were adopted by the
            // audio thread and pushed here exactly once; `next` is the stack
            // link written by the audio thread before the push.
            let boxed = unsafe { Box::from_raw(p) };
            p = boxed.next.load(Ordering::Acquire);
            drop(boxed);
        }
    }

    /// Push an adopted box onto the retired stack (audio thread; lock-free,
    /// allocation-free: the node is the box itself).
    fn retire(&self, p: *mut Pending) {
        // SAFETY: `p` is a live box we own until it is dropped off-thread.
        let node = unsafe { &*p };
        let mut head = self.retired.load(Ordering::Acquire);
        loop {
            node.next.store(head, Ordering::Release);
            match self
                .retired
                .compare_exchange_weak(head, p, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => break,
                Err(actual) => head = actual,
            }
        }
    }

    fn mirror_plain(&self, idx: usize, plain: f64) {
        self.mirrors[idx].store(plain.to_bits(), Ordering::Release);
    }

    /// The audio thread adopted `plain` for parameter `idx`.
    fn adopt_plain(&self, idx: usize, plain: f64) {
        self.adopted[idx].store(plain.to_bits(), Ordering::Release);
        self.mirror_plain(idx, plain);
    }

    fn mirrored_plain(&self, idx: usize) -> f64 {
        f64::from_bits(self.mirrors[idx].load(Ordering::Acquire))
    }
}

/// The off-thread calls of one adapter, safe from any thread while the
/// adapter processes on another ([`MeloSynth::control`]).
#[derive(Clone)]
pub struct SynthControl {
    shared: Arc<Shared>,
}

impl SynthControl {
    /// Serialize the current state envelope.
    pub fn state_bytes(&self) -> Vec<u8> {
        let names = self.shared.catalog.names();
        let idx = self.shared.instrument_mirror.load(Ordering::Acquire) as usize;
        let instrument_name = names.get(idx).cloned().unwrap_or_default();
        let mut plain = [0.0; 8];
        for (i, p) in plain.iter_mut().enumerate() {
            *p = self.shared.mirrored_plain(i);
        }
        state::encode(&StateSnapshot {
            instrument_name,
            plain,
            source_version: state::ENVELOPE_VERSION,
        })
    }

    /// Validate and stage a state envelope (off-thread): applied atomically
    /// at the next `process`, reflected immediately in the readbacks.
    /// Rejected input leaves everything unchanged.
    pub fn state_apply(&self, bytes: &[u8]) -> Result<(), StateError> {
        self.shared.drop_retired();
        let snap = state::decode(bytes, &self.shared.specs)?;
        let names = self.shared.catalog.names();
        let idx = names
            .iter()
            .position(|n| *n == snap.instrument_name)
            .ok_or(StateError::BadInstrumentName)?;
        let prepared = self
            .shared
            .catalog
            .prepare_index(idx)
            .and_then(Result::ok)
            .ok_or(StateError::BadInstrumentName)?;
        let mut plain = snap.plain;
        if snap.source_version == super::registry::STATE_VERSION_1 {
            let point = self
                .shared
                .catalog
                .tone_diamond(&snap.instrument_name)
                .ok_or(StateError::BadInstrumentName)?;
            plain[5] = f64::from(point.x);
            plain[6] = f64::from(point.y);
        }
        plain[7] = idx as f64;
        for (i, p) in plain.iter().enumerate() {
            self.shared.mirror_plain(i, *p);
        }
        self.shared
            .instrument_mirror
            .store(idx as u32, Ordering::Release);
        self.shared
            .instrument_prepared
            .store(idx as u32, Ordering::Release);
        // A sound asked for by parameter before this state is not adopted after it.
        self.shared.instrument_request.store(u32::MAX, Ordering::Release);
        self.shared
            .publish(Pending::new(Some(plain), Some((idx as u32, prepared))));
        Ok(())
    }

    /// Stage an instrument switch by index (off-thread).
    pub fn request_instrument(&self, index: u32) -> Result<(), String> {
        self.shared.drop_retired();
        if index as usize >= self.shared.catalog.len() {
            return Err("instrument index out of range".into());
        }
        let prepared = self
            .shared
            .catalog
            .prepare_index(index as usize)
            .ok_or_else(|| "instrument not found".to_string())??;
        self.shared.mirror_plain(7, f64::from(index));
        self.shared
            .instrument_mirror
            .store(index, Ordering::Release);
        self.shared
            .instrument_prepared
            .store(index, Ordering::Release);
        self.shared.instrument_request.store(u32::MAX, Ordering::Release);
        self.shared
            .publish(Pending::new(None, Some((index, prepared))));
        Ok(())
    }

    /// The catalog's MeloPresto Sound names, in order.
    pub fn instrument_names(&self) -> Vec<String> {
        self.shared.catalog.names()
    }

    pub fn instrument_count(&self) -> usize {
        self.shared.catalog.len()
    }

    /// The current (applied or requested) plain value of a parameter.
    pub fn param_plain(&self, id: u32) -> Option<f64> {
        ParamSpec::index_of(id).map(|i| self.shared.mirrored_plain(i))
    }
}

/// A voice started by lattice position and the 2032 note it sounds through.
#[derive(Debug, Clone, Copy)]
struct LatticeVoice {
    voice: u32,
    note: u16,
    age: u64,
}

const NO_LATTICE_VOICE: LatticeVoice = LatticeVoice { voice: u32::MAX, note: 0, age: 0 };

/// The MeloPresto Synth adapter (one per plug-in instance).
pub struct MeloSynth {
    engine: ModalEngine,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    /// Audio-side authority for the plain host values.
    plain: [f64; 8],
    instrument_index: u32,
    prepared: bool,
    sample_rate: f64,
    max_block: u32,
    /// One block's application order: (offset, rank, arrival index).
    order: Vec<(u32, u8, u32)>,
    /// Voices started by lattice position: the 2032 note each sounds through.
    lattice_voices: [LatticeVoice; MAX_VOICES],
    lattice_age: u64,
    /// The plug-in was given a tuning state: the tuning sounding at a sound
    /// change (with every later generator, period, Tone Diamond, state or
    /// key change in it) is carried over to the new sound.
    tuning_stated: bool,
    volume_current: f64,
    volume_target: f64,
    volume_step: f64,
    last_peak: f32,
    last_silent: bool,
    /// Absolute frames rendered since prepare (ramp-step alignment).
    frames_rendered: u64,
    /// The absolute ramp window most recently applied.
    ramp_window: u64,
}

impl MeloSynth {
    /// Create an adapter over the MeloPresto Sound library the host hands in
    /// as text (the form [`super::library`] describes). The Kernel's
    /// sound-production component (`ModalEngine`) is built from that text
    /// through `melo-api`; text it cannot read is refused. `with_worker` spawns
    /// the off-thread instrument-preparation worker (the plug-in does; tests
    /// may drive [`Self::poll_off_thread`] by hand instead).
    pub fn new(library_json: &str, with_worker: bool) -> Result<Self, String> {
        let mut engine = ModalEngine::from_library_text(library_json)?;
        let mut catalog = engine.instrument_catalog();
        // Owner instruction (Jim, 2026-08-20): MeloSynth ships only the
        // syntonic-temperament MeloPresto Sounds. The filter reads each sound's own
        // `tuning.temperament` (a Kernel fact), so a new syntonic preset in
        // the library appears automatically and non-syntonic ones never do.
        // Everything downstream — the registry list parameter, instrument
        // switching, and state validation — follows this catalog.
        catalog.retain_temperament("syntonic");
        if catalog.is_empty() {
            return Err("no syntonic instruments in the library".into());
        }
        let names = catalog.names();
        let default_index = names
            .iter()
            .position(|n| n == engine.current_instrument())
            .unwrap_or(0);
        let specs = registry(catalog.len(), default_index);
        let _ = engine.set_sample_rate(48_000.0);
        let mut plain = [0.0; 8];
        for (i, s) in specs.iter().enumerate() {
            plain[i] = s.default;
        }
        let shared = Arc::new(Shared {
            catalog,
            specs,
            mirrors: std::array::from_fn(|i| AtomicU64::new(plain[i].to_bits())),
            adopted: std::array::from_fn(|i| AtomicU64::new(plain[i].to_bits())),
            instrument_mirror: AtomicU32::new(default_index as u32),
            instrument_request: AtomicU32::new(u32::MAX),
            instrument_prepared: AtomicU32::new(default_index as u32),
            pending: AtomicPtr::new(ptr::null_mut()),
            retired: AtomicPtr::new(ptr::null_mut()),
            stop: AtomicBool::new(false),
        });
        let mut synth = Self {
            engine,
            shared: Arc::clone(&shared),
            worker: None,
            plain,
            instrument_index: default_index as u32,
            prepared: false,
            sample_rate: 48_000.0,
            max_block: 0,
            order: Vec::new(),
            lattice_voices: [NO_LATTICE_VOICE; MAX_VOICES],
            lattice_age: 0,
            tuning_stated: false,
            volume_current: plain[0],
            volume_target: plain[0],
            volume_step: 0.0,
            last_peak: 0.0,
            last_silent: true,
            frames_rendered: 0,
            ramp_window: 0,
        };
        // The engine's own live values are the authority for volume/gen/per.
        synth.read_back_engine_params(true);
        if with_worker {
            let worker_shared = Arc::clone(&shared);
            synth.worker = Some(std::thread::spawn(move || worker_loop(worker_shared)));
        }
        Ok(synth)
    }

    // --- off-thread API ------------------------------------------------------

    /// Set the gain applied to the summed voices (the Kernel's master gain;
    /// MeloPresto Jammer's in-app synthesizer uses 3.0). Off-thread.
    pub fn set_master_gain(&mut self, gain: f32) -> Result<(), String> {
        self.engine.set_master(gain).map_err(|e| e.to_string())
    }

    /// Sound the catalog's MeloPresto Sound `index` at once (off-thread,
    /// before processing starts or between blocks; held notes end).
    pub fn select_instrument(&mut self, index: u32) -> Result<(), String> {
        let mut prepared = self
            .shared
            .catalog
            .prepare_index(index as usize)
            .ok_or_else(|| "instrument index out of range".to_string())?
            .map_err(|e| e.to_string())?;
        let carried = self.current_tuning();
        self.engine.all_voices_reset();
        self.lattice_voices = [NO_LATTICE_VOICE; MAX_VOICES];
        self.engine
            .adopt_prepared_instrument(&mut prepared)
            .map_err(|e| e.to_string())?;
        self.instrument_index = index;
        self.plain[7] = f64::from(index);
        self.shared.instrument_mirror.store(index, Ordering::Release);
        self.shared.instrument_prepared.store(index, Ordering::Release);
        self.shared.adopt_plain(7, f64::from(index));
        let (arousal, blue) = (self.plain[1], self.plain[2]);
        let _ = self.engine.set_arousal(arousal as f32);
        let _ = self.engine.set_blue_axis(blue as f32);
        self.read_back_engine_params(true);
        self.reapply_tuning(carried);
        Ok(())
    }

    /// Prepare the stated tuning state `snapshot` (off-thread, with no voice
    /// sounding): the Kernel sets the sound to the first temperament of its
    /// library with the state's exact definition and returns the state the
    /// sound took (`melo_api::prepare_modal_realtime_snapshot`).
    pub fn prepare_snapshot(
        &mut self,
        snapshot: melo_api::DtSnapshotDto,
    ) -> Result<melo_api::DtSnapshotDto, String> {
        let prepared = melo_api::prepare_modal_realtime_snapshot(&mut self.engine, snapshot)
            .map_err(|e| e.to_string())?;
        self.tuning_stated = true;
        self.mirror_tuning_params();
        Ok(prepared)
    }

    /// The pitch, in hertz, of the note at lattice position `(n_per, n_gen)`
    /// under the plug-in's current tuning state, without the Blue Axis bend
    /// (`melo_api::ModalEngine::note_frequency`).
    pub fn note_frequency(&self, n_per: i32, n_gen: i32) -> Result<f64, String> {
        self.engine
            .note_frequency(n_per, n_gen)
            .map_err(|e| e.to_string())
    }

    /// Prepare for processing (allocates; resets every voice).
    pub fn prepare(&mut self, sample_rate: f64, max_block_frames: u32) -> Result<(), String> {
        if !(sample_rate.is_finite() && sample_rate > 0.0) || max_block_frames == 0 {
            return Err("invalid sample rate or block size".into());
        }
        self.sample_rate = sample_rate;
        self.max_block = max_block_frames;
        self.engine
            .set_sample_rate(sample_rate as f32)
            .map_err(|e| e.to_string())?;
        self.engine.all_voices_reset();
        self.order = Vec::with_capacity(MAX_EVENTS_PER_CHUNK);
        self.lattice_voices = [NO_LATTICE_VOICE; MAX_VOICES];
        self.volume_step = (1.0 / (VOLUME_RAMP_SECONDS * sample_rate)).max(1.0e-9);
        self.volume_current = self.volume_target;
        self.prepared = true;
        self.last_peak = 0.0;
        self.last_silent = true;
        self.frames_rendered = 0;
        self.ramp_window = 0;
        Ok(())
    }

    pub fn is_prepared(&self) -> bool {
        self.prepared
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    pub fn specs(&self) -> &[ParamSpec; 8] {
        &self.shared.specs
    }

    pub fn instrument_names(&self) -> Vec<String> {
        self.shared.catalog.names()
    }

    /// The temperament of a catalog instrument (None when not in the catalog).
    pub fn catalog_temperament(&self, name: &str) -> Option<String> {
        self.shared.catalog.temperament(name).map(str::to_string)
    }

    pub fn instrument_count(&self) -> usize {
        self.shared.catalog.len()
    }

    /// The current (applied or requested) plain value of a parameter.
    pub fn param_plain(&self, id: u32) -> Option<f64> {
        ParamSpec::index_of(id).map(|i| self.shared.mirrored_plain(i))
    }

    /// The current (applied or requested) normalized value of a parameter.
    pub fn param_normalized(&self, id: u32) -> Option<f64> {
        let i = ParamSpec::index_of(id)?;
        Some(self.shared.specs[i].plain_to_normalized(self.shared.mirrored_plain(i)))
    }

    /// Display string for a normalized value (instrument names for the list).
    pub fn param_value_string(&self, id: u32, normalized: f64) -> Option<String> {
        let i = ParamSpec::index_of(id)?;
        let spec = &self.shared.specs[i];
        let plain = spec.normalized_to_plain(normalized);
        if id == PARAM_INSTRUMENT {
            let names = self.shared.catalog.names();
            return names.get(plain as usize).cloned();
        }
        Some(if spec.units.is_empty() {
            format!("{plain:.3}")
        } else {
            format!("{plain:.2} {}", spec.units)
        })
    }

    /// Serialize the current state envelope.
    pub fn state_bytes(&self) -> Vec<u8> {
        self.control().state_bytes()
    }

    /// Validate and stage a state envelope (off-thread): applied atomically
    /// at the next `process`, reflected immediately in the readbacks.
    /// Rejected input leaves everything unchanged.
    pub fn state_apply(&mut self, bytes: &[u8]) -> Result<(), StateError> {
        self.control().state_apply(bytes)
    }

    /// Stage an instrument switch by index (off-thread).
    pub fn request_instrument(&mut self, index: u32) -> Result<(), String> {
        self.control().request_instrument(index)
    }

    /// A handle for the calls a plug-in shell makes off the audio thread
    /// while `process` may run on another: it reaches only the lock-free
    /// shared slots, never what `process` uses.
    pub fn control(&self) -> SynthControl {
        SynthControl { shared: Arc::clone(&self.shared) }
    }

    /// One iteration of the worker's duties (for tests without a worker
    /// thread): drop retired boxes and prepare a requested instrument.
    pub fn poll_off_thread(&self) {
        worker_step(&self.shared);
    }

    /// Bounded tail estimate at the prepared sample rate.
    pub fn tail_frames(&self) -> u32 {
        (TAIL_SECONDS * self.sample_rate).round() as u32
    }

    pub fn latency_frames(&self) -> u32 {
        0
    }

    // --- audio side ------------------------------------------------------------

    /// Hard reset (call when the host is not processing).
    pub fn reset(&mut self) {
        self.engine.all_voices_reset();
        self.lattice_voices = [NO_LATTICE_VOICE; MAX_VOICES];
        self.last_peak = 0.0;
        self.last_silent = true;
    }

    pub fn host_voice_count(&self) -> usize {
        self.engine.host_voice_count()
    }

    pub fn active_voice_count(&self) -> usize {
        self.engine.active_voice_count()
    }

    /// The host voice `voice` (held or still sounding its tail).
    pub fn host_voice(&self, voice: u32) -> Option<melo_api::HostVoiceInfoDto> {
        self.engine.host_voice(voice)
    }

    /// Blue Axis deviation readout (oracle helper).
    pub fn blue_axis_delta_cents(&self, n_gen: i8) -> f64 {
        self.engine.blue_axis_delta_cents(n_gen)
    }

    /// Apply `ops` (any order) within `[0, frames)` and render `frames`
    /// stereo samples. Allocation-free.
    pub fn process(
        &mut self,
        ops: &[TimedOp],
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
    ) -> Result<ProcessInfo, ProcessError> {
        self.process_with(&mut Neutral, ops, left, right, frames)
    }

    /// Apply `records` of a wire format through `translator` (any order)
    /// within `[0, frames)` and render `frames` stereo samples. Each record
    /// is translated just before it applies. Allocation-free.
    pub fn process_with<T: OpTranslator>(
        &mut self,
        translator: &mut T,
        records: &[T::Record],
        left: &mut [f32],
        right: &mut [f32],
        frames: usize,
    ) -> Result<ProcessInfo, ProcessError> {
        if !self.prepared {
            left.iter_mut().take(frames).for_each(|v| *v = 0.0);
            right.iter_mut().take(frames).for_each(|v| *v = 0.0);
            return Err(ProcessError::NotPrepared);
        }
        if left.len() < frames || right.len() < frames {
            return Err(ProcessError::BufferTooSmall);
        }
        let mut info = ProcessInfo {
            pending_applied: u32::from(self.apply_pending()),
            ..ProcessInfo::default()
        };

        let left = &mut left[..frames];
        let right = &mut right[..frames];
        let mut cursor = 0usize;
        let last = frames.saturating_sub(1) as u32;
        let mut chunk_start = 0usize;
        while chunk_start < records.len() {
            let chunk_end = (chunk_start + MAX_EVENTS_PER_CHUNK).min(records.len());
            if chunk_start > 0 {
                info.chunked_events += (chunk_end - chunk_start) as u32;
            }
            self.order.clear();
            for (i, record) in records[chunk_start..chunk_end].iter().enumerate() {
                let mut offset = T::offset(record).min(last);
                // A later chunk can carry offsets already rendered past:
                // apply them at the cursor (bounded, documented degradation).
                if (offset as usize) < cursor {
                    offset = cursor as u32;
                }
                self.order.push((offset, T::rank(record), i as u32));
            }
            self.order.sort_unstable();
            let mut i = 0;
            while i < self.order.len() {
                let (offset, _, seq) = self.order[i];
                let offset = offset as usize;
                if offset > cursor {
                    self.render_span(left, right, cursor, offset);
                    cursor = offset;
                }
                let record = &records[chunk_start + seq as usize];
                let accepted = match translator.translate(record, &EngineView { synth: self }) {
                    Translation::Apply(op) => self.apply_op(&op),
                    Translation::Held => true,
                    Translation::Rejected => false,
                };
                if !accepted {
                    info.rejected_events += 1;
                }
                i += 1;
            }
            chunk_start = chunk_end;
        }
        if cursor < frames {
            self.render_span(left, right, cursor, frames);
        }

        let mut peak = 0.0f32;
        for v in left.iter().chain(right.iter()) {
            let a = v.abs();
            if a > peak {
                peak = a;
            }
        }
        self.last_peak = peak;
        info.peak = peak;
        info.active_voices = self.engine.active_voice_count() as u32;
        info.host_voices = self.engine.host_voice_count() as u32;
        self.last_silent = info.active_voices == 0 && peak < SILENCE_PEAK;
        info.silent = u32::from(self.last_silent);
        self.frames_rendered += frames as u64;
        Ok(info)
    }

    pub fn last_silent(&self) -> bool {
        self.last_silent
    }

    // --- internals -------------------------------------------------------------

    fn render_span(&mut self, left: &mut [f32], right: &mut [f32], from: usize, to: usize) {
        let mut pos = from;
        while pos < to {
            let ramping = (self.volume_current - self.volume_target).abs() > 1.0e-12;
            if !ramping {
                self.engine
                    .render_stereo(&mut left[pos..to], &mut right[pos..to]);
                // Remember the window of the next sample so a later ramp
                // starts from here, not from an old window.
                self.ramp_window = (self.frames_rendered + to as u64) / RAMP_CHUNK_FRAMES as u64;
                return;
            }
            // The ramp advances only at absolute RAMP_CHUNK_FRAMES boundaries
            // (one window step per window crossed, bounded by the remaining
            // distance), so the rendered ramp is identical for every block
            // size and every event offset (documented: 10 ms, 32-frame steps).
            let abs = self.frames_rendered + pos as u64;
            let window = abs / RAMP_CHUNK_FRAMES as u64;
            if window != self.ramp_window {
                let windows = window.saturating_sub(self.ramp_window) as f64;
                let max_step = self.volume_step * RAMP_CHUNK_FRAMES as f64 * windows;
                let delta = self.volume_target - self.volume_current;
                self.volume_current += delta.clamp(-max_step, max_step);
                if (self.volume_current - self.volume_target).abs() <= 1.0e-12 {
                    self.volume_current = self.volume_target;
                }
                let _ = self.engine.set_output_volume(self.volume_current as f32);
                self.ramp_window = window;
            }
            let window_end =
                ((window + 1) * RAMP_CHUNK_FRAMES as u64 - self.frames_rendered) as usize;
            let chunk_end = window_end.min(to);
            self.engine
                .render_stereo(&mut left[pos..chunk_end], &mut right[pos..chunk_end]);
            pos = chunk_end;
        }
    }

    /// Returns false when the operation was refused.
    fn apply_op(&mut self, op: &SynthOp) -> bool {
        match *op {
            SynthOp::NoteStart { voice, frequency_hz, strength } => self
                .engine
                .host_voice_start(voice, frequency_hz as f32, strength.clamp(0.0, 1.0), None)
                .is_ok(),
            SynthOp::LatticeNoteStart { voice, n_per, n_gen, strength } => {
                self.start_lattice_voice(voice, n_per, n_gen, strength)
            }
            SynthOp::NoteEnd { voice } => match self.lattice_slot(voice) {
                Some(i) => {
                    let note = self.lattice_voices[i].note;
                    self.lattice_voices[i] = NO_LATTICE_VOICE;
                    self.engine.note_off_2032_auto(note).is_ok()
                }
                None => self.engine.host_voice_release(voice).is_ok(),
            },
            SynthOp::Tuning(dto) => match melo_api::DtTuning::try_from(dto) {
                Ok(tuning) => {
                    let ok = self.engine.apply_prepared_numeric_tuning(&tuning).is_ok();
                    if ok {
                        self.tuning_stated = true;
                    }
                    self.mirror_tuning_params();
                    ok
                }
                Err(_) => false,
            },
            SynthOp::MotionVibrato(value) => {
                value.is_finite() && self.engine.set_motion_vibrato_intensity(value.clamp(0.0, 1.0)).is_ok()
            }
            SynthOp::Tremolo(value) => {
                value.is_finite() && self.engine.set_tremolo_intensity(value.clamp(0.0, 1.0)).is_ok()
            }
            SynthOp::NotePitchOffset { voice, cents } => self
                .engine
                .host_voice_set_expression_cents(voice, cents)
                .is_ok(),
            SynthOp::NoteLattice { voice, n_per, n_gen } => self
                .engine
                .host_voice_set_lattice(voice, HostVoiceLatticeDto { nPer: n_per, nGen: n_gen })
                .is_ok(),
            SynthOp::Param { id, plain } => match ParamSpec::index_of(id) {
                Some(idx) if plain.is_finite() => self.apply_plain(id, idx, plain),
                _ => false,
            },
            SynthOp::AllNotesOff => {
                self.engine.host_voices_release_all();
                for i in 0..MAX_VOICES {
                    if self.lattice_voices[i].voice != u32::MAX {
                        let _ = self.engine.note_off_2032_auto(self.lattice_voices[i].note);
                        self.lattice_voices[i] = NO_LATTICE_VOICE;
                    }
                }
                true
            }
            SynthOp::Reset => {
                self.engine.all_voices_reset();
                self.lattice_voices = [NO_LATTICE_VOICE; MAX_VOICES];
                true
            }
        }
    }

    /// Start `voice` through the 2032 note of its lattice position, as the
    /// in-app synthesizer of MeloPresto Jammer does. A voice already held is
    /// refused; with every lattice slot taken the oldest voice ends first.
    fn start_lattice_voice(&mut self, voice: u32, n_per: i32, n_gen: i32, strength: f32) -> bool {
        if self.lattice_slot(voice).is_some() || !strength.is_finite() {
            return false;
        }
        let (Ok(p), Ok(g)) = (i16::try_from(n_per), i16::try_from(n_gen)) else {
            return false;
        };
        let Some(note) = melo_api::dtf0_note_for_period_generator(p, g) else {
            return false;
        };
        let slot = match self.lattice_voices.iter().position(|v| v.voice == u32::MAX) {
            Some(i) => i,
            None => {
                let mut oldest = 0;
                for (i, v) in self.lattice_voices.iter().enumerate() {
                    if v.age < self.lattice_voices[oldest].age {
                        oldest = i;
                    }
                }
                let _ = self.engine.note_off_2032_auto(self.lattice_voices[oldest].note);
                oldest
            }
        };
        if self.engine.note_on_2032_auto(note, strength.clamp(0.0, 1.0)).is_err() {
            self.lattice_voices[slot] = NO_LATTICE_VOICE;
            return false;
        }
        self.lattice_age += 1;
        self.lattice_voices[slot] = LatticeVoice { voice, note, age: self.lattice_age };
        true
    }

    fn lattice_slot(&self, voice: u32) -> Option<usize> {
        self.lattice_voices.iter().position(|v| v.voice == voice)
    }

    /// The tuning sounding now, when one was stated (taken before a sound
    /// change). Allocation-free unless the Kernel refuses it.
    fn current_tuning(&self) -> Option<melo_api::DtTuning> {
        if !self.tuning_stated {
            return None;
        }
        self.engine.realtime_tuning_snapshot().ok().and_then(|t| melo_api::DtTuning::try_from(t).ok())
    }

    /// Apply `tuning` again (after a sound change). Allocation-free unless
    /// the tuning is refused.
    fn reapply_tuning(&mut self, tuning: Option<melo_api::DtTuning>) {
        if let Some(tuning) = tuning {
            let _ = self.engine.apply_prepared_numeric_tuning(&tuning);
            self.mirror_tuning_params();
        }
    }

    /// Mirror the tuning state's generator, period and Tone Diamond into
    /// the parameter readbacks. Allocation-free.
    fn mirror_tuning_params(&mut self) {
        let values = [
            (3usize, self.engine.tuning_generator_cents()),
            (4, self.engine.tuning_period_cents()),
            (5, self.engine.tone_diamond_x()),
            (6, self.engine.tone_diamond_y()),
        ];
        for (i, v) in values {
            if let Ok(v) = v {
                self.plain[i] = f64::from(v);
                self.shared.adopt_plain(i, f64::from(v));
            }
        }
    }

    /// Apply a normalized parameter change on the audio thread.
    #[cfg(test)]
    fn apply_param(&mut self, id: u32, normalized: f64) -> bool {
        if !normalized.is_finite() {
            return false;
        }
        let Some(idx) = ParamSpec::index_of(id) else {
            return false;
        };
        let plain = self.shared.specs[idx].normalized_to_plain(normalized);
        self.apply_plain(id, idx, plain)
    }

    fn apply_plain(&mut self, id: u32, idx: usize, plain: f64) -> bool {
        // The Kernel refuses a live control set outside its range. The host
        // hands this plug-in its values, so the plug-in limits each one to
        // the range its parameter registry read from the Kernel's schema;
        // a rounding overshoot at either end then lands on the limit.
        let spec = &self.shared.specs[idx];
        let plain = if plain.is_finite() { plain.clamp(spec.min, spec.max) } else { plain };
        let ok = match id {
            PARAM_OUTPUT_VOLUME => {
                self.volume_target = plain;
                true
            }
            PARAM_AROUSAL => self.engine.set_arousal(plain as f32).is_ok(),
            PARAM_BLUE_AXIS => self.engine.set_blue_axis(plain as f32).is_ok(),
            PARAM_GENERATOR_CENTS => self.engine.set_tuning_generator_cents(plain as f32).is_ok(),
            PARAM_PERIOD_CENTS => self.engine.set_tuning_period_cents(plain as f32).is_ok(),
            // The Kernel sets the Tone Diamond point with both coordinates
            // together and refuses a point outside the diamond; each of the
            // two plug-in parameters sets the point with the other one's
            // current value.
            PARAM_TONE_DIAMOND_X => match self.engine.tone_diamond_y() {
                Ok(y) => self.engine.set_tone_diamond(plain as f32, y).is_ok(),
                Err(_) => false,
            },
            PARAM_TONE_DIAMOND_Y => match self.engine.tone_diamond_x() {
                Ok(x) => self.engine.set_tone_diamond(x, plain as f32).is_ok(),
                Err(_) => false,
            },
            PARAM_INSTRUMENT => {
                let index = plain as u32;
                if index != self.instrument_index {
                    // Prepared off-thread by the worker; adopted at a later block.
                    self.shared
                        .instrument_request
                        .store(index, Ordering::Release);
                }
                self.shared
                    .instrument_mirror
                    .store(index, Ordering::Release);
                true
            }
            _ => false,
        };
        if ok {
            self.plain[idx] = plain;
            self.shared.adopt_plain(idx, plain);
        }
        ok
    }

    /// Adopt pending off-thread work at block start. Returns true if applied.
    fn apply_pending(&mut self) -> bool {
        let p = self.shared.pending.swap(ptr::null_mut(), Ordering::AcqRel);
        if p.is_null() {
            return false;
        }
        // SAFETY: published by `Shared::publish`; we own it until retired.
        let pending: &mut Pending = unsafe { &mut *p };
        if let Some((index, prepared)) = pending.instrument.as_mut() {
            // Instrument change ends the held notes (their tails ring) and
            // swaps the prepared MeloPresto Sound in without allocating.
            self.engine.host_voices_release_all();
            let carried = self.current_tuning();
            // The catalog is this engine's own, whose library was proven when
            // the engine was built, so the adoption is not refused; a refused
            // adoption changes nothing.
            if self.engine.adopt_prepared_instrument(prepared).is_ok() {
                self.instrument_index = *index;
                self.plain[7] = f64::from(*index);
                self.shared
                    .instrument_prepared
                    .store(*index, Ordering::Release);
                self.shared
                    .instrument_mirror
                    .store(*index, Ordering::Release);
                self.shared.adopt_plain(7, f64::from(*index));
                // The engine reset arousal/dynamics; re-apply the plug-in's own
                // continuous values so parameter state and engine agree.
                let (arousal, blue) = (self.plain[1], self.plain[2]);
                let _ = self.engine.set_arousal(arousal as f32);
                let _ = self.engine.set_blue_axis(blue as f32);
                // Volume/generator/period come from the new preset, and the
                // tuning state the plug-in was last given is applied again.
                self.read_back_engine_params(false);
                self.reapply_tuning(carried);
            }
        }
        if let Some(plain) = pending.plain {
            for (idx, id) in PARAM_IDS.iter().enumerate() {
                if *id == PARAM_INSTRUMENT || pending.plain_mask & (1 << idx) == 0 {
                    continue;
                }
                self.apply_plain(*id, idx, plain[idx]);
            }
            // Volume snaps on state restore (no audible ramp from a stale value).
            self.volume_current = self.volume_target;
            let _ = self.engine.set_output_volume(self.volume_current as f32);
        }
        // Retire the box for the worker/off-thread API to drop.
        self.shared.retire(p);
        true
    }

    /// Mirror the engine's live volume/generator/period into the parameter
    /// state (after creation and after an instrument switch). `snap_volume`
    /// jumps the audible level to the preset immediately (correct at
    /// construction, where nothing is sounding); an instrument switch passes
    /// `false` so the documented 10 ms zipper ramp carries any ringing tails
    /// from the pre-switch level to the new preset instead of clicking.
    fn read_back_engine_params(&mut self, snap_volume: bool) {
        if let Ok(v) = self.engine.output_volume() {
            self.plain[0] = f64::from(v);
            self.volume_target = f64::from(v);
            if snap_volume {
                self.volume_current = f64::from(v);
            } else {
                // Undo the preset volume the instrument swap wrote into the
                // live sound; render_span ramps toward the new target.
                let _ = self.engine.set_output_volume(self.volume_current as f32);
            }
            self.shared.adopt_plain(0, f64::from(v));
        }
        if let Ok(g) = self.engine.tuning_generator_cents() {
            self.plain[3] = f64::from(g);
            self.shared.adopt_plain(3, f64::from(g));
        }
        if let Ok(p) = self.engine.tuning_period_cents() {
            self.plain[4] = f64::from(p);
            self.shared.adopt_plain(4, f64::from(p));
        }
        if let Ok(x) = self.engine.tone_diamond_x() {
            self.plain[5] = f64::from(x);
            self.shared.adopt_plain(5, f64::from(x));
        }
        if let Ok(y) = self.engine.tone_diamond_y() {
            self.plain[6] = f64::from(y);
            self.shared.adopt_plain(6, f64::from(y));
        }
    }
}

impl Drop for MeloSynth {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        // Drop whatever the slots still hold (off the audio thread by now).
        self.shared.drop_retired();
        let p = self.shared.pending.swap(ptr::null_mut(), Ordering::AcqRel);
        if !p.is_null() {
            // SAFETY: see `Shared::publish`.
            drop(unsafe { Box::from_raw(p) });
        }
    }
}

/// What a translator sees of the adapter while it translates.
struct EngineView<'a> {
    synth: &'a MeloSynth,
}

impl SynthView for EngineView<'_> {
    fn has_voice(&self, voice: u32) -> bool {
        self.synth.engine.host_voice(voice).is_some() || self.synth.lattice_slot(voice).is_some()
    }
    fn param_normalized_to_plain(&self, id: u32, normalized: f64) -> Option<f64> {
        ParamSpec::index_of(id).map(|i| self.synth.shared.specs[i].normalized_to_plain(normalized))
    }
}

fn worker_step(shared: &Shared) {
    shared.drop_retired();
    let requested = shared.instrument_request.load(Ordering::Acquire);
    if requested != u32::MAX && requested != shared.instrument_prepared.load(Ordering::Acquire) {
        if let Some(Ok(prepared)) = shared.catalog.prepare_index(requested as usize) {
            // Published only if no later state or sound replaced the request
            // while it was prepared.
            if shared
                .instrument_request
                .compare_exchange(requested, u32::MAX, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                shared.instrument_prepared.store(requested, Ordering::Release);
                shared.publish(Pending::new(None, Some((requested, prepared))));
            }
        } else {
            shared.instrument_request.store(u32::MAX, Ordering::Release);
        }
    }
}

fn worker_loop(shared: Arc<Shared>) {
    while !shared.stop.load(Ordering::Acquire) {
        worker_step(&shared);
        std::thread::sleep(Duration::from_millis(3));
    }
    shared.drop_retired();
}

#[cfg(test)]
mod volume_ramp_tests {
    use super::*;

    #[test]
    fn a_host_value_at_or_past_either_end_reaches_the_kernel_inside_its_range() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
        let library = crate::melo_synth::library::library_text_from_dir(&dir).expect("library");
        let mut s = MeloSynth::new(&library, false).expect("adapter");
        s.prepare(48_000.0, 1024).expect("prepare");
        // At x = 50 every y in its range is inside the Tone Diamond, which
        // refuses a point outside it.
        s.engine.set_tone_diamond(50.0, 0.0).expect("the diamond's centre");
        for id in [PARAM_AROUSAL, PARAM_BLUE_AXIS, PARAM_GENERATOR_CENTS, PARAM_PERIOD_CENTS, PARAM_TONE_DIAMOND_Y] {
            let idx = ParamSpec::index_of(id).expect("registered parameter");
            let (min, max) = (s.shared.specs[idx].min, s.shared.specs[idx].max);
            let overshoot = (max - min) * 1.0e-3;
            for (plain, expected) in [(max + overshoot, max), (min - overshoot, min)] {
                assert!(s.apply_plain(id, idx, plain), "parameter {id} at {plain}");
                assert_eq!(s.plain[idx], expected, "parameter {id}");
            }
            assert!(s.apply_param(id, 1.0), "parameter {id} at normalized 1");
            assert!(s.apply_param(id, 0.0), "parameter {id} at normalized 0");
        }
    }

    #[test]
    fn instrument_switch_ramps_volume_instead_of_snapping() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
        let library = crate::melo_synth::library::library_text_from_dir(&dir).expect("library");
        let mut s = MeloSynth::new(&library, false).expect("adapter");
        s.prepare(48_000.0, 1024).expect("prepare");
        // Pin the live level well below any preset default, ramp settled.
        s.volume_current = 0.1;
        s.volume_target = 0.1;
        let _ = s.engine.set_output_volume(0.1);

        let idx = s
            .instrument_names()
            .iter()
            .position(|n| n == "Finger bass")
            .expect("catalog instrument") as u32;
        s.request_instrument(idx).expect("request");
        s.poll_off_thread();

        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        s.process(&[], &mut l, &mut r, 64).expect("adopt block");

        assert!(
            s.volume_target > 0.2,
            "test needs a preset louder than the pinned 0.1 level: {}",
            s.volume_target
        );
        assert!(
            (s.volume_current - s.volume_target).abs() > 1.0e-6
                && s.volume_current < s.volume_target * 0.5,
            "instrument switch must ramp from the pre-switch level, not snap: current {} target {}",
            s.volume_current,
            s.volume_target
        );
    }
}
