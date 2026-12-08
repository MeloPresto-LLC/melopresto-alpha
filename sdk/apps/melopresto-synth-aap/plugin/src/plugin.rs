// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The AAP plug-in instance: the factory the AAP service finds by name
//! (`GetAndroidAudioPluginFactory`), the instance's lifecycle, its
//! `process`, and the presets, state and midi2 extensions. The library
//! offers two plug-ins from one service, and an instance of either is this
//! one [`Instance`] code around its engine ([`crate::engine::Engine`]):
//! MeloPresto Synth, whose sound is made by
//! `melo_synth_bridge::melo_synth::MeloSynth`, the adapter the desktop
//! MeloPresto Synth VST3 instrument also uses, and MeloPresto Singer
//! ([`crate::singer::SingerEngine`]), the singing instrument of the desktop
//! MeloSinger VST3 plug-in under MeloPresto Support. No engine source is here.
//!
//! Threads. The service admits only MeloPresto Jammer and apps signed with its
//! certificate (see the plug-in README), but the instance still relies on no
//! promise of its caller's (AAP's own "Control exclusion",
//! `docs/realtime-processing.md` at aap-core v0.12.2, binds only well-behaved
//! hosts): our own host and tools can misbehave too. Three guards of its own,
//! each taken without waiting or with a bounded wait:
//! - `in_flight`: one `process` at a time touches the block's shared state
//!   (the deferred words, the audio side, the instance's one buffer). A second
//!   `process` that arrives while one is in flight writes nothing and returns.
//! - the exclusion: what `process` uses lives in [`Audio`], which only its
//!   holder touches. `process` takes it with one compare-and-swap and never
//!   waits: when a control call holds it, the block is silence and its words
//!   are kept for the next block (see [`Instance::render`]). `prepare` and
//!   MeloPresto Support's native worker wait for it at most
//!   [`CONTROL_WAIT_MS`], then give up.
//! - `control`: one control call at a time (prepare, state, presets); one
//!   arriving while another holds it waits at most [`CONTROL_WAIT_MS`], then
//!   is refused.
//! Activation is an atomic flag; deactivation asks `process` to reset at its
//! next block. Presets and state go through the adapter's lock-free
//! hand-off (`SynthControl`), which never touches what `process` uses.

use crate::aap::*;
use crate::engine::{Control, Engine};
use crate::metadata::{param_rows, singer_params, PLUGIN_UNIQUE_ID};
use crate::singer::{SingerEngine, SINGER_UNIQUE_ID, SINGER_VOICES};
use crate::kept::KeptWords;
use crate::native::{NativeLink, NativeShared};
use crate::wire::{UmpDecoder, OPS_CAPACITY};
use melo_synth_bridge::melo_synth::{MeloSynth, TimedOp};
use crate::stage::{synth_engine_gain, OutputStage, OUTPUT_STAGE, SYNTH_STAGE_GAIN};
use std::cell::UnsafeCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// The MeloPresto Sound the plug-in starts on: the sound MeloPresto Jammer's
/// in-app synthesizer starts on (an app choice, not a Kernel default).
pub const DEFAULT_SOUND_NAME: &str = "Pipes";
/// The master gain: the one MeloPresto Jammer's in-app synthesizer sets, so
/// that the plug-in is as loud as the synthesizer it replaces.
pub const MASTER_GAIN: f32 = 3.0;
/// The mapping policy (`aap/ext/midi.h`): Control Changes and Assignable
/// Controllers are the plug-in's own (RPN 0, the MPE Configuration Message
/// and the channel-mode messages must reach `process` as they are), and
/// AAP's parameter SysEx8 stays the host's carrier for parameter changes.
pub const MAPPING_POLICY: c_int =
    AAP_PARAMETERS_MAPPING_POLICY_CC | AAP_PARAMETERS_MAPPING_POLICY_ACC;

static LIBRARY_TEXT: OnceLock<String> = OnceLock::new();

/// Hand over the MeloPresto Sound library text (once per process; the app's
/// ContentProvider does it before the AAP service creates an instance). A
/// second hand-over is ignored.
pub fn set_library_text(text: String) -> bool {
    LIBRARY_TEXT.set(text).is_ok()
}

pub fn library_text() -> Option<&'static str> {
    LIBRARY_TEXT.get().map(String::as_str)
}

/// MeloPresto Synth set up as this plug-in sounds: the default sound and the
/// master gain (the engine's share of it; see [`crate::stage`]).
pub fn configured_synth(library: &str, with_worker: bool) -> Result<MeloSynth, String> {
    configured_synth_staged(library, with_worker, OUTPUT_STAGE)
}

/// [`configured_synth`] for an instance with the output stage on or off.
fn configured_synth_staged(library: &str, with_worker: bool, stage: bool) -> Result<MeloSynth, String> {
    let mut synth = MeloSynth::new(library, with_worker)?;
    synth.set_master_gain(synth_engine_gain(MASTER_GAIN, stage))?;
    if let Some(index) = synth
        .instrument_names()
        .iter()
        .position(|n| n == DEFAULT_SOUND_NAME)
    {
        synth.select_instrument(index as u32)?;
    }
    Ok(synth)
}

/// What `process` uses. Only the holder of the instance's exclusion
/// touches it. `synth` is the instance's engine: MeloPresto Synth's adapter,
/// or MeloPresto Singer's.
pub struct Audio<E: Engine = MeloSynth> {
    pub synth: E,
    decoder: UmpDecoder,
    last_decode: LastDecode,
    ops: Vec<TimedOp>,
    chunk: Vec<TimedOp>,
    left: Vec<f32>,
    right: Vec<f32>,
    /// The output stage; `None` when it is switched off.
    stage: Option<OutputStage>,
}

impl<E: Engine> Audio<E> {
    /// The output stage's applied gain now; `None` when the stage is switched off.
    pub fn stage_gain(&self) -> Option<f64> {
        self.stage.as_ref().map(OutputStage::gain)
    }

    /// A MeloPresto Support port is prepared and adopted: native words are read.
    pub fn native_ready(&self) -> bool {
        self.decoder.native().is_some_and(|link| link.ready())
    }

    /// The stated state of the installed MeloPresto Support port.
    pub fn native_state(&self) -> Option<&melo_api::DtSnapshotDto> {
        self.decoder.native().and_then(|link| link.state())
    }

    /// The operations the last block's words became.
    pub fn last_ops(&self) -> &[TimedOp] {
        &self.ops
    }

    /// How many of the last block's words were decoded, and how many were dropped.
    pub fn last_decode(&self) -> LastDecode {
        self.last_decode
    }
}

/// The most frames one block may have: `prepare` refuses a larger stated
/// size before it allocates, and `process` writes no more frames than this.
pub const MAX_BLOCK_FRAMES: usize = 8192;
/// The most instances one process serves; `instantiate` refuses more.
pub const MAX_INSTANCES: usize = 16;
/// The most words of one block's input that are decoded; the rest are
/// counted and dropped. 4,096 words (16 KiB) is more than ten times what
/// MeloPresto Jammer sends in its busiest block (a whole stated state of
/// about 400 words with the notes beside it), and it bounds the decoding
/// work one `process` call can ask for while it holds the instance.
pub const MAX_WORDS_PER_BLOCK: usize = 4096;
/// The shortest time between two stated states the native worker takes up:
/// a newer one waits (and supersedes any older one still waiting), so that a
/// host that sends a state in every block cannot keep the instance held.
pub const MIN_STATE_INTERVAL_MS: u64 = 50;
/// The longest a control call or the native worker waits for the audio side
/// or for another control call before it gives up.
pub const CONTROL_WAIT_MS: u64 = 200;
/// The sample rates the sound engine accepts (melo-sound's
/// `SAMPLE_RATE_MIN_HZ`/`SAMPLE_RATE_MAX_HZ`, checked against the adapter by
/// `hostile_host.rs`): `prepare` refuses any other before it touches anything.
pub const MIN_SAMPLE_RATE_HZ: f64 = 8_000.0;
pub const MAX_SAMPLE_RATE_HZ: f64 = 192_000.0;
/// The largest state `set_state` reads; a larger stated size is refused unread.
pub const MAX_STATE_BYTES: usize = 1 << 20;

/// Calls refused, in every instance of this process, because another call was in flight or the
/// instance was released.
static REFUSED_CALLS: AtomicU64 = AtomicU64::new(0);

/// Calls refused in this process (see [`Instance::refused_calls`]).
pub fn refused_calls_in_process() -> u64 {
    REFUSED_CALLS.load(Ordering::Relaxed)
}

/// The words of the last block: decoded, and dropped beyond [`MAX_WORDS_PER_BLOCK`].
#[derive(Clone, Copy, Debug, Default)]
pub struct LastDecode {
    pub words: u32,
    pub dropped_words: u32,
}

/// A flag whose value is that of the call with the highest sequence number that stated one:
/// a call that began earlier but states last does not overwrite a later call's value.
pub struct Latest(AtomicU64);

impl Latest {
    pub fn new(value: bool) -> Self {
        Self(AtomicU64::new(u64::from(value)))
    }

    /// States `value` for the call numbered `sequence` (from 1), unless a later call stated one.
    pub fn record(&self, sequence: u64, value: bool) {
        let packed = (sequence << 1) | u64::from(value);
        let _ = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |now| (now >> 1 <= sequence).then_some(packed));
    }

    pub fn get(&self) -> bool {
        self.0.load(Ordering::Acquire) & 1 == 1
    }
}

/// Present only in a build with the `test-hooks` feature, which only this crate's integration tests
/// enable: MeloPresto Jammer's package check refuses a native library that holds these bytes.
#[cfg(feature = "test-hooks")]
#[used]
#[no_mangle]
pub static MELOPRESTO_SYNTH_TEST_HOOKS_ENABLED: [u8; 35] = *b"MELOPRESTO_SYNTH_TEST_HOOKS_ENABLED";

/// Faults a test can arm on one instance, to show what a panic at that point leaves behind (the
/// `test-hooks` feature only; a shipped build has neither the faults nor the loads that read them).
#[cfg(feature = "test-hooks")]
pub mod test_faults {
    pub const PANIC_IN_PREPARE: u8 = 1;
    pub const PANIC_IN_WORKER: u8 = 2;
    /// In the native worker while it holds the audio side: notes stopped and the synthesizer
    /// re-prepared, the new port not yet installed.
    pub const PANIC_IN_WORKER_HOLDING_AUDIO: u8 = 4;
}

/// Panics if `fault` is armed in `armed`, disarming it.
#[cfg(feature = "test-hooks")]
fn maybe_panic(armed: &AtomicU8, fault: u8) {
    if armed.load(Ordering::Relaxed) & fault != 0 && armed.fetch_and(!fault, Ordering::Relaxed) & fault != 0 {
        panic!("a fault armed by a test");
    }
}

const FREE: u8 = 0;
const PROCESSING: u8 = 1;
const CONTROL: u8 = 2;

/// One plug-in instance, of MeloPresto Synth (when the engine is not named)
/// or of MeloPresto Singer.
pub struct Instance<E: Engine = MeloSynth> {
    host: UnsafeCell<AndroidAudioPluginHost>,
    plugin_id: CString,
    control: E::Control,
    preset_names: Vec<String>,
    active: AtomicBool,
    reset_requested: AtomicBool,
    side: Arc<AudioSide<E>>,
    /// Blocks rendered as silence because a control call held the audio side.
    excluded: AtomicU64,
    /// Taken by one `process` before it touches anything the instance
    /// shares; a `process` that finds it taken writes silence and returns.
    in_flight: AtomicBool,
    /// Held by one control call at a time (prepare, state, presets).
    control_lock: Mutex<()>,
    /// Calls refused or blocks silenced because another call was in flight.
    refused_calls: AtomicU64,
    /// Calls of `process` refused because another `process` was in flight on this instance.
    refused_processes: AtomicU64,
    /// The outcome of the latest `prepare`, by its sequence: while it is a
    /// refusal the instance is unprepared and silent. See [`Latest`].
    prepare_refused: Latest,
    /// Sequence numbers of `prepare` calls, in the order they began.
    prepare_sequence: AtomicU64,
    /// Words beyond [`MAX_WORDS_PER_BLOCK`], dropped.
    dropped_words: AtomicU64,

    /// The words of blocks that met a held exclusion, read at the start of
    /// the next block that runs; reached only by the holder of `in_flight`.
    deferred: UnsafeCell<Deferred>,
    /// The state whose size was last stated to the host, so that the bytes
    /// it then asks for are that state's (control threads only).
    stated_state: Mutex<Option<Vec<u8>>>,
    lost_words: AtomicU64,
    /// MeloPresto Support: what the audio thread and the native worker share.
    native: Arc<NativeShared>,
    native_worker: Option<std::thread::JoinHandle<()>>,
}

// SAFETY: `side.audio` is reached only under `side.exclusion`; `deferred`
// only by the holder of `in_flight`, which `render` takes with one
// compare-and-swap before it touches anything shared (so two host threads
// never reach it at once, whatever the host does); `host` is written only
// when the instance is made and only read after; everything else is
// immutable, atomic, behind a Mutex, or the lock-free `SynthControl`, whose
// calls `control_lock` keeps to one thread at a time.
unsafe impl<E: Engine> Sync for Instance<E> {}
unsafe impl<E: Engine> Send for Instance<E> {}

impl Instance {
    /// An instance of MeloPresto Synth.
    pub fn new(
        library: &str,
        plugin_id: CString,
        host: AndroidAudioPluginHost,
    ) -> Result<Self, String> {
        Self::staged(library, plugin_id, host, OUTPUT_STAGE)
    }

    /// An instance of MeloPresto Synth with the output stage on or off, as
    /// [`OUTPUT_STAGE`] set to `stage` builds it.
    #[cfg(feature = "test-hooks")]
    pub fn new_with_output_stage(
        library: &str,
        plugin_id: CString,
        host: AndroidAudioPluginHost,
        stage: bool,
    ) -> Result<Self, String> {
        Self::staged(library, plugin_id, host, stage)
    }

    fn staged(library: &str, plugin_id: CString, host: AndroidAudioPluginHost, stage: bool) -> Result<Self, String> {
        let synth = configured_synth_staged(library, true, stage)?;
        let params = param_rows(&synth)
            .into_iter()
            .map(|row| row.param)
            .collect();
        let (control, preset_names) = (synth.control(), synth.instrument_names());
        let stage = stage.then(|| OutputStage::new(SYNTH_STAGE_GAIN));
        Self::with_engine(synth, control, preset_names, params, plugin_id, host, stage)
    }
}

impl Instance<SingerEngine> {
    /// An instance of MeloPresto Singer. The voice's pages are read here
    /// once per process ([`singer_voice_ready`]), on the thread that makes
    /// the instance, before any block can be asked of it.
    pub fn new_singer(
        library: &str,
        plugin_id: CString,
        host: AndroidAudioPluginHost,
    ) -> Result<Self, String> {
        Self::staged_singer(library, plugin_id, host, OUTPUT_STAGE)
    }

    /// An instance of MeloPresto Singer with the output stage on or off.
    #[cfg(feature = "test-hooks")]
    pub fn new_singer_with_output_stage(
        library: &str,
        plugin_id: CString,
        host: AndroidAudioPluginHost,
        stage: bool,
    ) -> Result<Self, String> {
        Self::staged_singer(library, plugin_id, host, stage)
    }

    fn staged_singer(library: &str, plugin_id: CString, host: AndroidAudioPluginHost, stage: bool) -> Result<Self, String> {
        let (engine, control) = SingerEngine::new(library)?;
        singer_voice_ready();
        // The singer's level is its own; the stage adds no gain.
        let stage = stage.then(|| OutputStage::new(1.0));
        Self::with_engine(engine, control, Vec::new(), singer_params(), plugin_id, host, stage)
    }
}

/// How long reading the voice's pages took, in microseconds, once per process.
static SINGER_VOICE_READY: OnceLock<u128> = OnceLock::new();

/// Read one byte of every page of MeloPresto Singer's voice (44 MB of this
/// library's file), once per process, so that the pages are in memory before
/// the first note asks for them on the thread that serves `process`. Called
/// when a Singer instance is made, never from `process`. Returns how long
/// the first call took, in microseconds.
pub fn singer_voice_ready() -> u128 {
    *SINGER_VOICE_READY.get_or_init(|| {
        let start = std::time::Instant::now();
        let sum = melosinger_support::touch_voice();
        let took = start.elapsed().as_micros();
        crate::log(&format!(
            "MeloPresto Singer: the voice's pages ({} bytes) were read in {took} us (sum {sum})",
            melosinger_support::voice_bytes()
        ));
        took
    })
}

impl<E: Engine> Instance<E> {
    /// The instance around `engine`: the same for every engine.
    fn with_engine(
        engine: E,
        control: E::Control,
        preset_names: Vec<String>,
        params: Vec<crate::wire::AapParam>,
        plugin_id: CString,
        host: AndroidAudioPluginHost,
        stage: Option<OutputStage>,
    ) -> Result<Self, String> {
        let synth = engine;
        let native = NativeShared::new();
        let link = NativeLink::new(Arc::clone(&native));
        let side = Arc::new(AudioSide {
            exclusion: AtomicU8::new(FREE),
            audio: UnsafeCell::new(Audio {
                synth,
                decoder: UmpDecoder::new(48_000.0, params).with_native(link),
                last_decode: LastDecode::default(),
                ops: Vec::with_capacity(OPS_CAPACITY),
                chunk: Vec::with_capacity(OPS_CAPACITY),
                left: Vec::new(),
                right: Vec::new(),
                stage,
            }),
        });
        let (worker_shared, worker_side) = (Arc::clone(&native), Arc::clone(&side));
        let native_worker = std::thread::Builder::new()
            .name("melopresto-synth-native".into())
            .spawn(move || native_worker(worker_shared, worker_side))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            host: UnsafeCell::new(host),
            plugin_id,
            control,
            preset_names,
            active: AtomicBool::new(false),
            reset_requested: AtomicBool::new(false),
            side,
            excluded: AtomicU64::new(0),
            in_flight: AtomicBool::new(false),
            control_lock: Mutex::new(()),
            refused_calls: AtomicU64::new(0),
            refused_processes: AtomicU64::new(0),
            prepare_refused: Latest::new(false),
            prepare_sequence: AtomicU64::new(0),
            dropped_words: AtomicU64::new(0),
            deferred: UnsafeCell::new(Deferred {
                words: KeptWords::new(DEFERRED_WORDS),
                joined: KeptWords::new(2 * DEFERRED_WORDS),
            }),
            stated_state: Mutex::new(None),
            lost_words: AtomicU64::new(0),
            native,
            native_worker: Some(native_worker),
        })
    }

    /// What MeloPresto Support's audio side and worker share (counters).
    pub fn native(&self) -> &NativeShared {
        &self.native
    }

    /// The engine's off-thread calls, safe from any thread.
    pub fn control(&self) -> &E::Control {
        &self.control
    }

    /// Run `f` with the audio side, waiting (off the audio thread) until no
    /// block is being processed.
    pub fn with_audio<R>(&self, f: impl FnOnce(&mut Audio<E>) -> R) -> R {
        self.side.with_audio(f)
    }

    /// One control call at a time: runs `f` holding `control_lock`, or
    /// refuses after waiting at most [`CONTROL_WAIT_MS`] for another.
    pub fn control_call<R>(&self, what: &str, f: impl FnOnce() -> R) -> Result<R, String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(CONTROL_WAIT_MS);
        loop {
            match self.control_lock.try_lock() {
                Ok(_guard) => return Ok(f()),
                Err(std::sync::TryLockError::Poisoned(poisoned)) => {
                    let _guard = poisoned.into_inner();
                    return Ok(f());
                }
                Err(std::sync::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_micros(200));
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    self.refused();
                    return Err(format!("{what} refused: another control call is in flight"));
                }
            }
        }
    }

    fn refused(&self) {
        self.refused_calls.fetch_add(1, Ordering::Relaxed);
        REFUSED_CALLS.fetch_add(1, Ordering::Relaxed);
    }

    /// Calls refused, and blocks silenced, because another call was in flight.
    pub fn refused_calls(&self) -> u64 {
        self.refused_calls.load(Ordering::Relaxed)
    }

    /// Calls of `process` refused because another `process` was in flight on this instance (control
    /// calls and prepares are not counted here).
    pub fn refused_processes(&self) -> u64 {
        self.refused_processes.load(Ordering::Relaxed)
    }

    /// Words dropped beyond [`MAX_WORDS_PER_BLOCK`].
    pub fn dropped_words(&self) -> u64 {
        self.dropped_words.load(Ordering::Relaxed)
    }

    /// Prepare for blocks of at most `max_frames` frames (allocates; waits
    /// at most [`CONTROL_WAIT_MS`] for a block in flight to finish).
    ///
    /// A size above [`MAX_BLOCK_FRAMES`], or a sample rate outside what the
    /// sound engine accepts ([`MIN_SAMPLE_RATE_HZ`] to [`MAX_SAMPLE_RATE_HZ`]),
    /// is refused before anything is touched, and leaves the instance
    /// unprepared (it then writes silence); nothing of it is applied.
    pub fn prepare(&self, sample_rate: f64, max_frames: u32) -> Result<(), String> {
        // Each prepare takes a sequence number as it begins and states itself refused at once, so
        // that a panic inside leaves the instance unprepared; its outcome then replaces that only
        // if no later prepare has stated one (two prepares racing never leave an earlier success
        // over a later refusal). Refused on any path (bad values, a busy control lock, the audio
        // side held too long): unprepared and silent until a prepare succeeds.
        let sequence = self.prepare_sequence.fetch_add(1, Ordering::SeqCst) + 1;
        self.prepare_refused.record(sequence, true);
        #[cfg(feature = "test-hooks")]
        maybe_panic(&self.native.test_faults, test_faults::PANIC_IN_PREPARE);
        let result = self.prepare_inner(sample_rate, max_frames);
        self.prepare_refused.record(sequence, result.is_err());
        result
    }

    fn prepare_inner(&self, sample_rate: f64, max_frames: u32) -> Result<(), String> {
        let max_frames = max_frames.max(1);
        let valid = max_frames as usize <= MAX_BLOCK_FRAMES
            && sample_rate.is_finite()
            && (MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate);
        self.control_call("prepare", || {
            self.side
                .try_with_audio(|a| {
                    if !valid {
                        a.left = Vec::new();
                        a.right = Vec::new();
                        return Err(format!(
                            "{max_frames} frames at {sample_rate} Hz: at most {MAX_BLOCK_FRAMES} frames per block, \
                             {MIN_SAMPLE_RATE_HZ} to {MAX_SAMPLE_RATE_HZ} Hz"
                        ));
                    }
                    if let Err(error) = a.synth.prepare(sample_rate, max_frames) {
                        a.left = Vec::new();
                        a.right = Vec::new();
                        return Err(error);
                    }
                    a.decoder.set_sample_rate(sample_rate);
                    a.decoder.clear();
                    a.left = vec![0.0; max_frames as usize];
                    a.right = vec![0.0; max_frames as usize];
                    if let Some(stage) = a.stage.as_mut() {
                        stage.prepare(sample_rate);
                    }
                    Ok(())
                })
                .unwrap_or_else(|| {
                    self.refused();
                    Err("prepare refused: a block held the instance too long".to_string())
                })
        })?
    }

    /// The frames of one block the instance is prepared for; 0 when it is not.
    pub fn prepared_frames(&self) -> usize {
        if self.prepare_refused.get() {
            return 0;
        }
        self.with_audio(|a| a.left.len())
    }

    pub fn activate(&self) {
        self.active.store(true, Ordering::Release);
    }

    /// Stop sounding: the next block resets the voices and the decoder.
    pub fn deactivate(&self) {
        self.active.store(false, Ordering::Release);
        self.reset_requested.store(true, Ordering::Release);
    }

    /// One block of `frames` frames into `outs` (the host's channels; the
    /// first takes the left channel, every other the right), every frame
    /// written: silence when the instance is not prepared, not active, or a
    /// control call holds the audio side. A block longer than the prepared
    /// size is rendered in pieces. Allocation-free; never waits.
    ///
    /// A block that meets a held exclusion is silence, and its words are
    /// kept, without their timestamps, for the next block that runs, which
    /// reads them at its start: a note is late by a block, never lost. Up
    /// to [`DEFERRED_WORDS`] words are kept; more are counted in
    /// [`Instance::lost_words`]. `prepare` (which AAP's own control
    /// exclusion keeps apart from a running stream, aap-core v0.12.2
    /// `docs/realtime-processing.md`, "Control exclusion") and MeloPresto
    /// Support's native worker, which prepares a stated state, hold it.
    pub fn render(&self, words: &[u32], outs: &mut [&mut [f32]], frames: usize) -> bool {
        if self
            .in_flight
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            // Another `process` is in flight on this instance, with the instance's one buffer:
            // this one writes nothing at all and returns.
            self.refused();
            self.refused_processes.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let _release = FlagGuard(&self.in_flight);
        self.render_in_flight(words, 0, outs, frames)
    }

    /// [`Self::render`] for words of which `dropped` more were not passed
    /// (the cap of `process`); both counts are kept for [`Audio::last_decode`].
    /// None when the call was refused (another `process` in flight): it wrote nothing.
    fn render_counted(&self, words: &[u32], dropped: usize, outs: &mut [&mut [f32]], frames: usize) -> Option<bool> {
        if self
            .in_flight
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            // As in `render`: the call in flight owns the buffer; this one writes nothing.
            self.refused();
            self.refused_processes.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        if dropped > 0 {
            self.dropped_words.fetch_add(dropped as u64, Ordering::Relaxed);
        }
        let _release = FlagGuard(&self.in_flight);
        Some(self.render_in_flight(words, dropped, outs, frames))
    }

    /// Tests only: holds the instance's in-flight flag as a `process` in flight does, until dropped.
    #[cfg(feature = "test-hooks")]
    pub fn hold_in_flight_for_tests(&self) -> impl Drop + '_ {
        while self.in_flight.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            std::thread::yield_now();
        }
        FlagGuard(&self.in_flight)
    }

    /// Tests only: arms `fault` (one of [`test_faults`]) for its next occurrence in this instance.
    #[cfg(feature = "test-hooks")]
    pub fn arm_fault_for_tests(&self, fault: u8) {
        self.native.test_faults.fetch_or(fault, Ordering::Relaxed);
    }

    /// Tests only: poisons the lock of the state whose size was last stated.
    #[cfg(feature = "test-hooks")]
    pub fn poison_stated_state_for_tests(&self) {
        let _ = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _held = self.stated_state.lock();
                    panic!("poisons the lock");
                })
                .join()
        });
    }

    fn render_in_flight(&self, words: &[u32], dropped: usize, outs: &mut [&mut [f32]], frames: usize) -> bool {
        // SAFETY: the caller holds `in_flight`, the only way to `deferred`.
        let deferred = unsafe { &mut *self.deferred.get() };
        if self
            .side
            .exclusion
            .compare_exchange(FREE, PROCESSING, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            self.excluded.fetch_add(1, Ordering::Relaxed);
            deferred.keep(words, &self.lost_words);
            silence(outs, frames);
            return false;
        }
        let _free = ExclusionGuard(&self.side.exclusion);
        // SAFETY: the exclusion is held.
        let a = unsafe { &mut *self.side.audio.get() };
        if self.reset_requested.swap(false, Ordering::AcqRel) {
            a.synth.reset();
            a.decoder.clear();
            deferred.words.clear();
            if let Some(stage) = a.stage.as_mut() {
                stage.reset();
            }
        }
        let words = deferred.join(words, &self.lost_words);
        a.last_decode = LastDecode { words: words.len() as u32, dropped_words: dropped as u32 };
        let sounded = self.active.load(Ordering::Acquire)
            && !self.prepare_refused.get()
            && a.synth.is_prepared()
            && !a.left.is_empty();
        if sounded && self.native.silenced.load(Ordering::Acquire) {
            // After a panic in the native worker: the words are still read (so the next whole state
            // reaches the worker), and nothing they ask for is played; silence until that state is
            // installed.
            a.decoder.decode(words, frames as u32, &mut a.ops);
            a.ops.clear();
            silence(outs, frames);
            return false;
        }
        if sounded {
            a.decoder.decode(words, frames as u32, &mut a.ops);
            let piece = a.left.len();
            let mut start = 0;
            while start < frames {
                let n = (frames - start).min(piece);
                a.chunk.clear();
                for op in a.ops.iter() {
                    let at = op.sample_offset as usize;
                    if at >= start && at < start + n {
                        a.chunk.push(TimedOp {
                            sample_offset: (at - start) as u32,
                            op: op.op,
                        });
                    }
                }
                if !a.synth.render(&a.chunk, &mut a.left, &mut a.right, n) {
                    a.left[..n].fill(0.0);
                    a.right[..n].fill(0.0);
                }
                // The output stage: the one place between the engine's render and the host's
                // buffers, for either engine.
                if let Some(stage) = a.stage.as_mut() {
                    stage.run(&mut a.left[..n], &mut a.right[..n]);
                }
                for (c, out) in outs.iter_mut().enumerate() {
                    let src = if c == 0 { &a.left[..n] } else { &a.right[..n] };
                    let end = (start + n).min(out.len());
                    if start < end {
                        out[start..end].copy_from_slice(&src[..end - start]);
                    }
                }
                start += n;
            }
        } else {
            silence(outs, frames);
        }
        sounded
    }

    /// Words of excluded blocks that did not fit the deferred buffer.
    pub fn lost_words(&self) -> u64 {
        self.lost_words.load(Ordering::Relaxed)
    }

    /// How many blocks were silence because a control call held the audio side.
    pub fn excluded_blocks(&self) -> u64 {
        self.excluded.load(Ordering::Relaxed)
    }

    /// Host-neutral preset catalog, shared by the Android and Apple facades.
    pub fn preset_names(&self) -> &[String] { &self.preset_names }

    /// Prepare a preset on the control thread; the render thread adopts it.
    pub fn request_preset(&self, index: u32) -> Result<(), String> {
        if index as usize >= self.preset_names.len() { return Err("unknown preset".into()); }
        self.control_call("preset", || self.control.request_preset(index))?
    }

    fn preset_count(&self) -> i32 {
        self.preset_names.len() as i32
    }

    /// The size of the state now, which is kept so that the bytes the host then asks for are that
    /// state's (the state extension's `get_state_size`).
    fn state_size(&self) -> usize {
        self.control_call("state size", || {
            let bytes = self.control.state_bytes();
            let size = bytes.len();
            *self.stated_state.lock().unwrap_or_else(|e| e.into_inner()) = Some(bytes);
            size
        })
        .unwrap_or(0)
    }

    /// Writes the state into the host's buffer `record` (its address and room); returns the bytes
    /// written, 0 when it does not fit or the call was refused (the state extension's `get_state`).
    fn write_state(&self, record: Option<(*mut c_void, usize)>) -> usize {
        self.control_call("get state", || {
            let (data, room) = record?;
            // The state now, when it fits the host's buffer (the host sized the
            // buffer from `get_state_size`); otherwise the state whose size was
            // stated, which a change in between has made longer than the buffer.
            let stated = self.stated_state.lock().unwrap_or_else(|e| e.into_inner()).take();
            let now = self.control.state_bytes();
            let bytes = match stated {
                Some(stated) if now.len() > room => stated,
                _ => now,
            };
            if bytes.len() > room {
                return None;
            }
            // SAFETY: the host's buffer holds `room` bytes, read once above, and no more are written.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), data as *mut u8, bytes.len()) };
            Some(bytes.len())
        })
        .ok()
        .flatten()
        .unwrap_or(0)
    }
}

impl<E: Engine> Drop for Instance<E> {
    fn drop(&mut self) {
        self.native.stop.store(true, Ordering::Release);
        self.native.wake();
        if let Some(worker) = self.native_worker.take() {
            let _ = worker.join();
        }
    }
}

/// The native worker (never the audio thread): woken when the audio thread
/// hands a whole stated state over, it takes the newest, prepares a
/// MeloPresto Support port from it; then, holding the exclusion, stops every
/// note, prepares the synthesizer from the same state, as MeloPresto Jammer
/// prepares its in-app synthesizer, and installs the port. The replaced port
/// is dropped here.
fn native_worker<E: Engine>(shared: Arc<NativeShared>, side: Arc<AudioSide<E>>) {
    shared.set_worker(std::thread::current());
    let interval = std::time::Duration::from_millis(MIN_STATE_INTERVAL_MS);
    let mut last_taken: Option<std::time::Instant> = None;
    while !shared.stop.load(Ordering::Acquire) {
        // A state is taken up at most once per MIN_STATE_INTERVAL_MS; a newer
        // one handed over meanwhile supersedes the one waiting.
        if let Some(wait) = last_taken.and_then(|at| interval.checked_sub(at.elapsed())) {
            std::thread::park_timeout(wait);
            continue;
        }
        let Some((generation, bytes)) = shared.take_newest() else {
            // Woken by a whole state or by `Drop`; the timeout is only a guard.
            std::thread::park_timeout(std::time::Duration::from_millis(100));
            continue;
        };
        last_taken = Some(std::time::Instant::now());
        let mut held_us = 0u128;
        // A panic while a state is prepared is caught here: the state is refused (so notes behind
        // it sound nothing, as for any refused state), the exclusion has been given back by its
        // guard, and the loop goes on to the next state; the worker never ends while the instance lives.
        let mut panicked = false;
        let installed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(feature = "test-hooks")]
            maybe_panic(&shared.test_faults, test_faults::PANIC_IN_WORKER);
            NativeShared::prepare(&bytes).and_then(|(port, snapshot)| {
            side.try_with_audio(|a| {
                // The synthesizer is silent while this holds the instance.
                let start = std::time::Instant::now();
                a.synth.reset();
                let prepared = a.synth.prepare_stated(snapshot);
                #[cfg(feature = "test-hooks")]
                maybe_panic(&shared.test_faults, test_faults::PANIC_IN_WORKER_HOLDING_AUDIO);
                let replaced = prepared.map(|_| a.decoder.native_mut().and_then(|link| link.install(port, generation)));
                held_us = start.elapsed().as_micros();
                replaced
            })
            .unwrap_or_else(|| Err("the audio side was held too long".to_string()))
            })
        }))
        .unwrap_or_else(|_| {
            panicked = true;
            Err("a panic while the state was prepared".to_string())
        });
        if panicked {
            // The panic may have come while this held the audio side: notes stopped, the synthesizer
            // partly re-prepared, the new port not installed beside the old one. Put the audio side in
            // a known state: silent on every path (the flag, which `render` reads before it sounds
            // anything, holds even if the audio side cannot be taken now), every note stopped and no
            // port, until the next whole state is prepared and installed.
            shared.silenced.store(true, Ordering::Release);
            let cleared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                side.try_with_audio(|a| {
                    a.synth.reset();
                    a.decoder.native_mut().and_then(|link| link.uninstall())
                })
            }));
            match cleared {
                Ok(Some(port)) => drop(port),
                _ => crate::log("MeloPresto Support: after a panic the audio side could not be cleared now; it stays silent until the next whole state"),
            }
        }
        match installed {
            Ok(replaced) => {
                drop(replaced);
                shared.silenced.store(false, Ordering::Release);
                shared.prepared_states.fetch_add(1, Ordering::Relaxed);
                crate::log(&format!(
                    "MeloPresto Support: stated state {generation} prepared the synthesizer and the receiving port; the instance was held {held_us} us"
                ));
            }
            Err(error) => {
                shared.refused(generation);
                // The refusal's own words; the measuring tools and MeloPresto Jammer's recorder read this line.
                crate::log(&format!("MeloPresto Support: stated state {generation} was refused: {error}"));
            }
        }
    }
}

/// What `process` uses, and the exclusion that guards it; shared with the
/// native worker.
pub struct AudioSide<E: Engine = MeloSynth> {
    exclusion: AtomicU8,
    audio: UnsafeCell<Audio<E>>,
}

// SAFETY: `audio` is reached only under `exclusion`.
unsafe impl<E: Engine> Sync for AudioSide<E> {}
unsafe impl<E: Engine> Send for AudioSide<E> {}

impl<E: Engine> AudioSide<E> {
    /// [`Self::with_audio`], waiting at most [`CONTROL_WAIT_MS`]: None when
    /// the audio side stayed held that long.
    fn try_with_audio<R>(&self, f: impl FnOnce(&mut Audio<E>) -> R) -> Option<R> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(CONTROL_WAIT_MS);
        while self
            .exclusion
            .compare_exchange_weak(FREE, CONTROL, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            if std::time::Instant::now() >= deadline {
                return None;
            }
            std::thread::yield_now();
        }
        let _free = ExclusionGuard(&self.exclusion);
        // SAFETY: the exclusion is held (and given back on unwind by the guard).
        Some(f(unsafe { &mut *self.audio.get() }))
    }

    fn with_audio<R>(&self, f: impl FnOnce(&mut Audio<E>) -> R) -> R {
        while self
            .exclusion
            .compare_exchange_weak(FREE, CONTROL, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            std::thread::yield_now();
        }
        let _free = ExclusionGuard(&self.exclusion);
        // SAFETY: the exclusion is held (and given back on unwind by the guard).
        f(unsafe { &mut *self.audio.get() })
    }
}

/// Gives an exclusion back when dropped, so that a panic inside never leaves it held.
struct ExclusionGuard<'a>(&'a AtomicU8);

impl Drop for ExclusionGuard<'_> {
    fn drop(&mut self) {
        self.0.store(FREE, Ordering::Release);
    }
}

/// Clears a flag when dropped (the in-flight flag of `process`), also on unwind.
struct FlagGuard<'a>(&'a AtomicBool);

impl Drop for FlagGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// The words a block kept when it met a held exclusion.
pub const DEFERRED_WORDS: usize = 4096;

/// The words of blocks that met the held exclusion (whole packets, without
/// timestamps), and the room in which they are joined to the next block's.
struct Deferred {
    words: KeptWords,
    joined: KeptWords,
}

impl Deferred {
    /// Keep a block's whole packets, without its timestamps. Allocation-free.
    fn keep(&mut self, words: &[u32], lost: &AtomicU64) {
        lost.fetch_add(self.words.keep(words, false) as u64, Ordering::Relaxed);
    }

    /// The kept words, then this block's, whole packets only. Allocation-free.
    fn join<'a>(&'a mut self, words: &'a [u32], lost: &AtomicU64) -> &'a [u32] {
        if self.words.is_empty() {
            return words;
        }
        self.joined.clear();
        // The kept words are read once: cleared as soon as they are copied, and on unwind too.
        struct ClearOnDrop<'a>(&'a mut KeptWords);
        impl Drop for ClearOnDrop<'_> {
            fn drop(&mut self) {
                self.0.clear();
            }
        }
        {
            let kept = ClearOnDrop(&mut self.words);
            self.joined.keep(kept.0.as_slice(), true);
        }
        lost.fetch_add(self.joined.keep(words, true) as u64, Ordering::Relaxed);
        self.joined.as_slice()
    }
}

/// The first whole packets of `words` up to [`MAX_WORDS_PER_BLOCK`] words,
/// and how many words were left out.
fn capped_words(words: &[u32]) -> (&[u32], usize) {
    if words.len() <= MAX_WORDS_PER_BLOCK {
        return (words, 0);
    }
    let mut at = 0;
    while at < words.len() {
        let next = at + crate::wire::packet_words(words[at]);
        if next > MAX_WORDS_PER_BLOCK {
            break;
        }
        at = next;
    }
    (&words[..at], words.len() - at)
}

// --- the instances this process serves ------------------------------------------

/// How many instances this process serves now.
static LIVE: Mutex<usize> = Mutex::new(0);

/// Takes a place for an instance under [`MAX_INSTANCES`], or says why not.
fn take_place() -> Result<(), String> {
    let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    if *live >= MAX_INSTANCES {
        return Err(format!("this process already serves {MAX_INSTANCES} instances"));
    }
    *live += 1;
    Ok(())
}

fn give_back_place() {
    let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    *live = live.saturating_sub(1);
}

/// How many instances this process serves now (each made and not yet released).
pub fn live_instances() -> usize {
    *LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn silence(outs: &mut [&mut [f32]], frames: usize) {
    for out in outs.iter_mut() {
        let n = frames.min(out.len());
        out[..n].fill(0.0);
    }
}

// --- the C entry points --------------------------------------------------------

/// What `plugin_specific` points at: an instance's lifetime across calls. Every entry point enters
/// through [`instance`], which counts the call; `release` marks the handle dead, waits (at most
/// [`RELEASE_WAIT_MS`]) for the calls under way to leave, and only then frees the instance, so that a
/// release racing a call never frees what the call uses. The handle and the `AndroidAudioPlugin`
/// record stay allocated after release (80 bytes per instance ever made on arm64-v8a, 40 on
/// armeabi-v7a), so that a call made with the pointer after release finds the handle dead and is
/// refused instead of reading freed memory.
///
/// Who frees. Exactly one party frees an instance, exactly once, and never on a thread serving a host
/// call (`process` above all, which the host waits on):
/// - when the calls under way leave inside the wait, `release` frees it on its own thread, and returns
///   only after its place is given back;
/// - when the wait runs out, `release` counts it in [`instances_left_allocated`] and sets
///   `left_to_last_call`. Whoever then takes `calls` to 0 with that flag set (a call leaving, a refused
///   call, or `release` itself in its check after setting the flag) takes the flag with a swap, so only
///   one of them can, and hands the instance to the reaper thread, which frees it, gives its place
///   back and lowers the count. A party that takes `calls` to 0 without the flag frees nothing.
struct Handle {
    calls: std::sync::atomic::AtomicUsize,
    dead: AtomicBool,
    /// Set by a `release` that gave up waiting; taken (swapped off) by the one party that frees.
    left_to_last_call: AtomicBool,
    instance: std::sync::atomic::AtomicPtr<Served>,
}

/// The instance a handle serves: of MeloPresto Synth or of MeloPresto
/// Singer, by the plug-in id it was asked for. Both are the same
/// [`Instance`] code; an entry point runs the same body on either ([`on`]).
pub enum Served {
    Synth(Instance),
    Singer(Instance<SingerEngine>),
}

/// Runs `$body` on the instance `$call` holds, whichever plug-in it is of.
macro_rules! on {
    ($call:expr, $i:ident => $body:expr) => {
        match $call.instance {
            Served::Synth($i) => $body,
            Served::Singer($i) => $body,
        }
    };
}

/// Every handle whose instance is not released, by address: what [`release_all`] frees.
static HANDLES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// The longest `release_all` waits, for all the instances together.
pub const RELEASE_ALL_WAIT_MS: u64 = 5_000;

/// The longest `release` waits for calls under way before it leaves the instance allocated instead.
pub const RELEASE_WAIT_MS: u64 = 2_000;

/// One call's hold on an instance: the instance stays allocated while it is held.
struct Call {
    handle: &'static Handle,
    instance: &'static Served,
}

impl Drop for Call {
    fn drop(&mut self) {
        leave(self.handle);
    }
}

/// A call leaves the handle (a call that ran, or one refused): see [`Handle`] for who frees.
fn leave(handle: &'static Handle) {
    if handle.calls.fetch_sub(1, Ordering::SeqCst) == 1 && handle.left_to_last_call.swap(false, Ordering::SeqCst) {
        // This thread serves a host call: the instance goes to the reaper, never freed here.
        reap(handle);
    }
}

/// The reaper: frees instances a `release` left to their last call, on a thread of its own.
static REAPER: OnceLock<Mutex<std::sync::mpsc::Sender<usize>>> = OnceLock::new();

/// Starts the reaper (once per process; `instantiate` calls it, so it runs before any instance can
/// be left to it). False when it could not be started.
fn start_reaper() -> bool {
    if REAPER.get().is_some() {
        return true;
    }
    let (send, receive) = std::sync::mpsc::channel::<usize>();
    let started = std::thread::Builder::new().name("melopresto-synth-reaper".into()).spawn(move || {
        for address in receive {
            // SAFETY: every address sent is a leaked Handle, never freed.
            let handle = unsafe { &*(address as *const Handle) };
            if free_instance(handle) {
                LEFT_ALLOCATED.fetch_sub(1, Ordering::SeqCst);
                crate::log("release: the last call left an instance released while it was under way; it is freed");
            }
        }
    });
    if started.is_err() {
        return false;
    }
    let _ = REAPER.set(Mutex::new(send));
    true
}

fn reap(handle: &'static Handle) {
    let sent = REAPER
        .get()
        .is_some_and(|reaper| reaper.lock().unwrap_or_else(|e| e.into_inner()).send(handle as *const Handle as usize).is_ok());
    if !sent {
        // Unreachable (the reaper starts before the first instance and never ends): the instance stays
        // allocated and keeps its place, rather than being freed on a thread serving a call.
        crate::log("release: no reaper; an instance left to its last call stays allocated");
    }
}

/// Instances released while a call stayed under way past the wait: still allocated, still holding
/// their place under [`MAX_INSTANCES`], and freed by the reaper once the last call has left each.
static LEFT_ALLOCATED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Instances released but not yet freed, because a call was still under way in each.
pub fn instances_left_allocated() -> usize {
    LEFT_ALLOCATED.load(Ordering::SeqCst)
}

/// Frees the handle's instance and gives its place back, once: true for the caller that did.
fn free_instance(handle: &'static Handle) -> bool {
    let pointer = handle.instance.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if pointer.is_null() {
        return false;
    }
    // SAFETY: made by `instantiate`; dead, and no call is under way (the caller saw the count at 0
    // after `dead` was set, and a call that begins now sees `dead` and leaves).
    drop(unsafe { Box::from_raw(pointer) });
    give_back_place();
    #[cfg(feature = "test-hooks")]
    FREED_ON.lock().unwrap_or_else(|e| e.into_inner()).push(std::thread::current().id());
    true
}

/// Tests only: the threads that freed instances, in order, since the last call (which clears them).
#[cfg(feature = "test-hooks")]
static FREED_ON: Mutex<Vec<std::thread::ThreadId>> = Mutex::new(Vec::new());

/// Tests only: the threads that freed instances since the last call.
#[cfg(feature = "test-hooks")]
pub fn freed_on_for_tests() -> Vec<std::thread::ThreadId> {
    std::mem::take(&mut *FREED_ON.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Tests only: a call on the record that has counted itself and not yet looked at the handle, as a
/// call arriving during a release does; dropping it finishes the call as `instance` does, refused.
#[cfg(feature = "test-hooks")]
pub fn arriving_call_for_tests(plugin: *mut AndroidAudioPlugin) -> Option<impl Drop> {
    struct Arriving(&'static Handle);
    impl Drop for Arriving {
        fn drop(&mut self) {
            // The refused path of `instance`.
            leave(self.0);
        }
    }
    let handle = handle_of(plugin)?;
    handle.calls.fetch_add(1, Ordering::SeqCst);
    Some(Arriving(handle))
}

/// Tests only: holds a call on the plug-in record as an entry point does, until dropped.
#[cfg(feature = "test-hooks")]
pub fn hold_call_for_tests(plugin: *mut AndroidAudioPlugin) -> Option<impl Drop> {
    instance(plugin)
}

fn handle_of(plugin: *mut AndroidAudioPlugin) -> Option<&'static Handle> {
    // SAFETY: a record `instantiate` made (never freed); its `plugin_specific` is a leaked Handle.
    unsafe { plugin.as_ref().and_then(|p| (p.plugin_specific as *const Handle).as_ref()) }
}

fn instance(plugin: *mut AndroidAudioPlugin) -> Option<Call> {
    let handle = handle_of(plugin)?;
    handle.calls.fetch_add(1, Ordering::SeqCst);
    let pointer = handle.instance.load(Ordering::SeqCst);
    if handle.dead.load(Ordering::SeqCst) || pointer.is_null() {
        // The same leaving as a call that ran: a refused call can be the last one out.
        leave(handle);
        REFUSED_CALLS.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    // SAFETY: the instance is freed only after `dead` is set and `calls` has fallen to 0; this call
    // counted itself before it read `dead` (both SeqCst), so release waits for it.
    Some(Call { handle, instance: unsafe { &*pointer } })
}

/// Tests only: the MeloPresto Synth instance behind a plug-in record (None once released, and for
/// a record of MeloPresto Singer).
#[cfg(feature = "test-hooks")]
pub fn instance_for_tests(plugin: *mut AndroidAudioPlugin) -> Option<&'static Instance> {
    let handle = handle_of(plugin)?;
    let pointer = handle.instance.load(Ordering::SeqCst);
    // SAFETY: as `instance`; a test does not release while it holds this.
    match unsafe { pointer.as_ref() } {
        Some(Served::Synth(instance)) => Some(instance),
        _ => None,
    }
}

/// Tests only: the MeloPresto Singer instance behind a plug-in record (None once released, and for
/// a record of MeloPresto Synth).
#[cfg(feature = "test-hooks")]
pub fn singer_for_tests(plugin: *mut AndroidAudioPlugin) -> Option<&'static Instance<SingerEngine>> {
    let handle = handle_of(plugin)?;
    let pointer = handle.instance.load(Ordering::SeqCst);
    // SAFETY: as `instance`; a test does not release while it holds this.
    match unsafe { pointer.as_ref() } {
        Some(Served::Singer(instance)) => Some(instance),
        _ => None,
    }
}

/// Runs a C entry point's body, so that no panic crosses the C boundary (which would abort the
/// process): a panic is logged and `fallback` returned.
fn shield<R>(what: &str, fallback: R, body: impl FnOnce() -> R) -> R {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) {
        Ok(out) => out,
        Err(_) => {
            crate::log(&format!("{what}: a panic was caught at the C boundary"));
            fallback
        }
    }
}

extern "C" fn instantiate(
    _factory: *mut AndroidAudioPluginFactory,
    plugin_id: *const c_char,
    host: *mut AndroidAudioPluginHost,
) -> *mut AndroidAudioPlugin {
    if !start_reaper() {
        crate::log("instantiate refused: the reaper thread could not be started");
        return std::ptr::null_mut();
    }
    if let Err(why) = take_place() {
        crate::log(&format!("instantiate refused: {why}"));
        return std::ptr::null_mut();
    }
    let made = std::panic::catch_unwind(|| {
        let library = library_text().ok_or("no MeloPresto Sound library was handed over")?;
        if plugin_id.is_null() || host.is_null() {
            return Err("null plug-in id or host".to_string());
        }
        // SAFETY: the host passes a NUL-terminated id and a live host record.
        let id = unsafe { CStr::from_ptr(plugin_id) }.to_owned();
        let host = unsafe { *host };
        // The library offers two plug-ins; the id asked for says which.
        if id.to_bytes() == PLUGIN_UNIQUE_ID.as_bytes() {
            Instance::new(library, id, host).map(Served::Synth)
        } else if id.to_bytes() == SINGER_UNIQUE_ID.as_bytes() {
            Instance::new_singer(library, id, host).map(Served::Singer)
        } else {
            Err(format!("{id:?} is not a plug-in of this library ({PLUGIN_UNIQUE_ID}, {SINGER_UNIQUE_ID})"))
        }
    });
    match made {
        Ok(Ok(instance)) => {
            match &instance {
                Served::Synth(synth) => crate::log(&format!(
                    "instantiate: {} sounds, default {DEFAULT_SOUND_NAME}; this process serves {} instances",
                    synth.preset_count(),
                    live_instances()
                )),
                Served::Singer(_) => crate::log(&format!(
                    "instantiate: MeloPresto Singer, {SINGER_VOICES} voices; this process serves {} instances",
                    live_instances()
                )),
            }
            let handle = Box::leak(Box::new(Handle {
                calls: std::sync::atomic::AtomicUsize::new(0),
                dead: AtomicBool::new(false),
                left_to_last_call: AtomicBool::new(false),
                instance: std::sync::atomic::AtomicPtr::new(Box::into_raw(Box::new(instance))),
            }));
            HANDLES.lock().unwrap_or_else(|e| e.into_inner()).push(handle as *const Handle as usize);
            Box::into_raw(Box::new(AndroidAudioPlugin {
                plugin_specific: handle as *mut Handle as *mut c_void,
                prepare,
                activate,
                process,
                deactivate,
                get_extension,
                get_plugin_info,
            }))
        }
        Ok(Err(error)) => {
            give_back_place();
            crate::log(&format!("instantiate refused: {error}"));
            std::ptr::null_mut()
        }
        Err(_) => {
            give_back_place();
            std::ptr::null_mut()
        }
    }
}

/// Marks `handle` dead, waits until `deadline` for the calls under way to leave, then frees its
/// instance on this thread and gives its place back before it returns. When a call is still under
/// way at the deadline the instance stays allocated and keeps its place: it is counted in
/// [`instances_left_allocated`] and left to the last call out (see [`Handle`]). False when it was
/// released before.
fn release_handle(handle: &'static Handle, deadline: std::time::Instant) -> bool {
    if handle.dead.swap(true, Ordering::SeqCst) {
        return false;
    }
    HANDLES.lock().unwrap_or_else(|e| e.into_inner()).retain(|h| *h != handle as *const Handle as usize);
    while handle.calls.load(Ordering::SeqCst) > 0 {
        if std::time::Instant::now() >= deadline {
            LEFT_ALLOCATED.fetch_add(1, Ordering::SeqCst);
            handle.left_to_last_call.store(true, Ordering::SeqCst);
            // The last call may have left before the flag was set, and then saw no flag: if the count
            // is 0 now, this thread (which serves no `process`) takes the flag and frees it here. A call
            // leaving at the same moment can take it instead; the swap lets only one of them.
            if handle.calls.load(Ordering::SeqCst) == 0 && handle.left_to_last_call.swap(false, Ordering::SeqCst) {
                if free_instance(handle) {
                    LEFT_ALLOCATED.fetch_sub(1, Ordering::SeqCst);
                }
                return true;
            }
            crate::log("release: a call did not leave the instance in time; it stays allocated, keeps its place, and is freed when the last call leaves");
            return true;
        }
        std::thread::sleep(std::time::Duration::from_micros(100));
    }
    // In time: no flag was set, so no leaving call frees; this thread does, before returning.
    free_instance(handle);
    true
}

extern "C" fn release(_factory: *mut AndroidAudioPluginFactory, plugin: *mut AndroidAudioPlugin) {
    shield("release", (), || {
        if let Some(handle) = handle_of(plugin) {
            if release_handle(handle, std::time::Instant::now() + std::time::Duration::from_millis(RELEASE_WAIT_MS)) {
                crate::log(&format!("release: this process serves {} instances", live_instances()));
            }
        }
    })
}

/// Releases every instance this process serves: called when the service's last client is gone, so
/// that a host that died without releasing its instances leaves no place taken. The AAP library may
/// still hold their records; a call it makes with one later is refused, and its release is harmless.
/// Returns how many were released.
pub fn release_all() -> usize {
    let handles: Vec<usize> = std::mem::take(&mut *HANDLES.lock().unwrap_or_else(|e| e.into_inner()));
    let mut released = 0;
    // One deadline for every handle, well inside Android's 20 s service time-out (this runs on the
    // main thread, in onUnbind): what is still in use at it stays allocated and keeps its place.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(RELEASE_ALL_WAIT_MS);
    for address in handles {
        // SAFETY: every address in HANDLES is a leaked Handle, never freed.
        if release_handle(unsafe { &*(address as *const Handle) }, deadline) {
            released += 1;
        }
    }
    crate::log(&format!("release all: {released} instances released; this process serves {}", live_instances()));
    released
}

extern "C" fn prepare(
    plugin: *mut AndroidAudioPlugin,
    sample_rate: c_int,
    buffer: *mut aap_buffer_t,
) {
    shield("prepare", (), || prepare_body(plugin, sample_rate, buffer))
}

fn prepare_body(
    plugin: *mut AndroidAudioPlugin,
    sample_rate: c_int,
    buffer: *mut aap_buffer_t,
) {
    let Some(call) = instance(plugin) else { return };
    // The buffer's own size; a missing, negative or zero size prepares nothing.
    let frames = unsafe { buffer.as_mut() }
        .and_then(|b| b.num_frames.map(|f| f(b)))
        .and_then(|f| u32::try_from(f).ok())
        .unwrap_or(0);
    if frames == 0 {
        let _ = on!(call, i => i.prepare(f64::from(sample_rate), u32::MAX));
        crate::log("prepare refused: the buffer states no size");
        return;
    }
    match on!(call, i => i.prepare(f64::from(sample_rate), frames)) {
        Ok(()) => crate::log(&format!(
            "prepare: {sample_rate} Hz, at most {frames} frames per block"
        )),
        Err(error) => crate::log(&format!("prepare refused: {error}")),
    }
}

extern "C" fn activate(plugin: *mut AndroidAudioPlugin) {
    shield("activate", (), || activate_body(plugin))
}

fn activate_body(plugin: *mut AndroidAudioPlugin) {
    if let Some(call) = instance(plugin) {
        on!(call, i => i.activate());
    }
}

extern "C" fn deactivate(plugin: *mut AndroidAudioPlugin) {
    shield("deactivate", (), || deactivate_body(plugin))
}

fn deactivate_body(plugin: *mut AndroidAudioPlugin) {
    if let Some(call) = instance(plugin) {
        on!(call, i => i.deactivate());
    }
}

/// The input event buffer's words, after its 32-byte header: as many whole
/// words as the header's length states and the buffer's capacity holds.
///
/// # Safety
/// `header` is null or points at an AAP event buffer of `capacity` bytes.
unsafe fn event_words<'a>(header: *const AAPMidiBufferHeader, capacity: i32) -> &'a [u32] {
    let Some(h) = (unsafe { header.as_ref() }) else {
        return &[];
    };
    let header_bytes = std::mem::size_of::<AAPMidiBufferHeader>();
    // The capacity is the AAP library's own size of the mapped buffer; it is
    // used up to MAX_EVENT_BYTES. The length is the caller's, bounded by it.
    let capacity = (capacity.max(0) as usize).min(MAX_EVENT_BYTES);
    if capacity < header_bytes {
        return &[];
    }
    let room = capacity - header_bytes;
    let bytes = (h.length as usize).min(room) / 4 * 4;
    unsafe {
        std::slice::from_raw_parts(
            (header as *const u8).add(header_bytes) as *const u32,
            bytes / 4,
        )
    }
}

/// The largest input event buffer read, header included.
pub const MAX_EVENT_BYTES: usize = 1 << 20;

/// The most host channels written (stereo, and room for more).
const MAX_CHANNELS: usize = 8;

extern "C" fn process(
    plugin: *mut AndroidAudioPlugin,
    buffer: *mut aap_buffer_t,
    frame_count: i32,
    _timeout_ns: i64,
) {
    shield("process", (), || process_body(plugin, buffer, frame_count, _timeout_ns))
}

fn process_body(
    plugin: *mut AndroidAudioPlugin,
    buffer: *mut aap_buffer_t,
    frame_count: i32,
    _timeout_ns: i64,
) {
    let Some(call) = instance(plugin) else { return };
    let Some(b) = (unsafe { buffer.as_mut() }) else {
        return;
    };
    // The block is written only within the host's buffer: never more frames
    // than the buffer states it holds, nor than MAX_BLOCK_FRAMES. A buffer
    // that states no size, or a negative one, is not written at all.
    let Some(buffer_frames) = b.num_frames.map(|f| f(b)).and_then(|f| usize::try_from(f).ok()) else {
        return;
    };
    let frames = usize::try_from(frame_count).unwrap_or(0).min(buffer_frames).min(MAX_BLOCK_FRAMES);
    let input = b
        .get_event_buffer
        .map(|f| f(b, AAP_PORT_DIRECTION_INPUT, 0) as *const AAPMidiBufferHeader)
        .unwrap_or(std::ptr::null());
    let capacity = b
        .get_event_buffer_capacity
        .map(|f| f(b, AAP_PORT_DIRECTION_INPUT, 0))
        .unwrap_or(0);
    // SAFETY: the host's event buffer of `capacity` bytes.
    let words = unsafe { event_words(input, capacity) };
    let channels = b
        .get_audio_channel_count
        .map(|f| f(b, AAP_PORT_DIRECTION_OUTPUT, 0))
        .unwrap_or(0)
        .max(0) as usize;
    let outs = b
        .get_audio_channels
        .map(|f| f(b, AAP_PORT_DIRECTION_OUTPUT, 0))
        .unwrap_or(std::ptr::null_mut());
    let mut slices: [&mut [f32]; MAX_CHANNELS] = Default::default();
    let mut seen: [*mut f32; MAX_CHANNELS] = [std::ptr::null_mut(); MAX_CHANNELS];
    let mut count = 0;
    if !outs.is_null() {
        for c in 0..channels.min(MAX_CHANNELS) {
            // SAFETY: the host gives `channels` channel pointers of the
            // buffer's `num_frames` floats each, and `frames` is no more.
            let dst = unsafe { *outs.add(c) };
            // A pointer handed for two channels is written once, with the
            // first of them, so that no two slices cover the same memory.
            if !dst.is_null() && !seen[..count].contains(&dst) {
                seen[count] = dst;
                slices[count] = unsafe { std::slice::from_raw_parts_mut(dst, frames) };
                count += 1;
            }
        }
    }
    let (words, dropped) = capped_words(words);
    if on!(call, i => i.render_counted(words, dropped, &mut slices[..count], frames)).is_none() {
        // Refused: the call in flight owns the instance's buffer, and this one writes nothing in it.
        return;
    }
    // The output event buffer carries nothing back.
    if let Some(out) = b
        .get_event_buffer
        .map(|f| f(b, AAP_PORT_DIRECTION_OUTPUT, 0) as *mut AAPMidiBufferHeader)
        .and_then(|p| unsafe { p.as_mut() })
    {
        out.length = 0;
    }
}

extern "C" fn get_plugin_info(plugin: *mut AndroidAudioPlugin) -> aap_plugin_info_t {
    shield("get_plugin_info", aap_plugin_info_t { members: [std::ptr::null_mut(); 13] }, || get_plugin_info_body(plugin))
}

fn get_plugin_info_body(plugin: *mut AndroidAudioPlugin) -> aap_plugin_info_t {
    let empty = aap_plugin_info_t {
        members: [std::ptr::null_mut(); 13],
    };
    let Some(call) = instance(plugin) else {
        return empty;
    };
    let (host, plugin_id) = on!(call, i => (i.host.get(), i.plugin_id.as_ptr()));
    // SAFETY: the host record is the host's own copy, passed back to it.
    let Some(get_extension) = (unsafe { (*host).get_extension }) else {
        return empty;
    };
    let ext = get_extension(
        host,
        AAP_PLUGIN_INFO_EXTENSION_URI.as_ptr() as *const c_char,
    ) as *mut aap_host_plugin_info_extension_t;
    match unsafe { ext.as_ref() }.and_then(|e| e.get) {
        Some(get) => get(ext, host, plugin_id),
        None => empty,
    }
}

// --- extensions ---------------------------------------------------------------------

extern "C" fn mapping_policy(
    _ext: *mut aap_midi_extension_t,
    _plugin: *mut AndroidAudioPlugin,
) -> c_int {
    shield("mapping_policy", MAPPING_POLICY, || mapping_policy_body(_ext, _plugin))
}

fn mapping_policy_body(
    _ext: *mut aap_midi_extension_t,
    _plugin: *mut AndroidAudioPlugin,
) -> c_int {
    // A control call, never made from process.
    crate::log(&format!("mapping policy asked: {MAPPING_POLICY}"));
    MAPPING_POLICY
}

extern "C" fn preset_count(
    _ext: *mut aap_presets_extension_t,
    plugin: *mut AndroidAudioPlugin,
) -> i32 {
    shield("preset_count", 0, || preset_count_body(_ext, plugin))
}

fn preset_count_body(
    _ext: *mut aap_presets_extension_t,
    plugin: *mut AndroidAudioPlugin,
) -> i32 {
    instance(plugin).map(|call| on!(call, i => i.preset_count())).unwrap_or(0)
}

extern "C" fn get_preset(
    _ext: *mut aap_presets_extension_t,
    plugin: *mut AndroidAudioPlugin,
    index: i32,
    preset: *mut aap_preset_t,
    _callback: aapxs_completion_callback,
    _data: *mut c_void,
) {
    shield("get_preset", (), || get_preset_body(_ext, plugin, index, preset, _callback, _data))
}

fn get_preset_body(
    _ext: *mut aap_presets_extension_t,
    plugin: *mut AndroidAudioPlugin,
    index: i32,
    preset: *mut aap_preset_t,
    _callback: aapxs_completion_callback,
    _data: *mut c_void,
) {
    let Some(p) = (unsafe { preset.as_mut() }) else {
        return;
    };
    p.name = [0; AAP_PRESETS_EXTENSION_MAX_NAME_LENGTH];
    let name = instance(plugin).and_then(|call| {
        usize::try_from(index)
            .ok()
            .and_then(|n| on!(call, i => i.preset_names.get(n).cloned()))
    });
    match name {
        Some(name) => {
            p.id = index;
            for (dst, src) in p
                .name
                .iter_mut()
                .zip(name.bytes().take(AAP_PRESETS_EXTENSION_MAX_NAME_LENGTH - 1))
            {
                *dst = src as c_char;
            }
        }
        None => p.id = -1,
    }
}

extern "C" fn set_preset_index(
    _ext: *mut aap_presets_extension_t,
    plugin: *mut AndroidAudioPlugin,
    index: i32,
) {
    shield("set_preset_index", (), || set_preset_index_body(_ext, plugin, index))
}

fn set_preset_index_body(
    _ext: *mut aap_presets_extension_t,
    plugin: *mut AndroidAudioPlugin,
    index: i32,
) {
    // Prepared here, off the audio thread, and adopted at the next block.
    if let (Some(call), Ok(index)) = (instance(plugin), u32::try_from(index)) {
        match on!(call, i => i.control_call("preset", || i.control.request_preset(index))) {
            Ok(Ok(())) => {}
            Ok(Err(error)) | Err(error) => crate::log(&format!("preset {index} refused: {error}")),
        }
    }
}

extern "C" fn state_size(
    _ext: *mut aap_state_extension_t,
    plugin: *mut AndroidAudioPlugin,
) -> usize {
    shield("state_size", 0, || state_size_body(_ext, plugin))
}

fn state_size_body(
    _ext: *mut aap_state_extension_t,
    plugin: *mut AndroidAudioPlugin,
) -> usize {
    let Some(call) = instance(plugin) else { return 0 };
    on!(call, i => i.state_size())
}

/// The host's state record, read once: its buffer and the size it states.
/// The record is the host's; it is read and written only through raw
/// pointers, field by field, and each field is read once.
///
/// # Safety
/// `state` is null or points at an `aap_state_t`.
unsafe fn read_state_record(state: *const aap_state_t) -> Option<(*mut c_void, usize)> {
    if state.is_null() {
        return None;
    }
    // SAFETY: a live record, read field by field.
    let (data, size) = unsafe {
        (std::ptr::addr_of!((*state).data).read_volatile(), std::ptr::addr_of!((*state).data_size).read_volatile())
    };
    (!data.is_null()).then_some((data, size))
}

extern "C" fn get_state(
    _ext: *mut aap_state_extension_t,
    plugin: *mut AndroidAudioPlugin,
    state: *mut aap_state_t,
) {
    shield("get_state", (), || get_state_body(_ext, plugin, state))
}

fn get_state_body(
    _ext: *mut aap_state_extension_t,
    plugin: *mut AndroidAudioPlugin,
    state: *mut aap_state_t,
) {
    let Some(call) = instance(plugin) else { return };
    // SAFETY: the host's record.
    let record = unsafe { read_state_record(state) };
    let written = on!(call, i => i.write_state(record));
    if !state.is_null() {
        // SAFETY: the host's record; only its size field is written.
        unsafe { std::ptr::addr_of_mut!((*state).data_size).write_volatile(written) };
    }
}

extern "C" fn set_state(
    _ext: *mut aap_state_extension_t,
    plugin: *mut AndroidAudioPlugin,
    state: *mut aap_state_t,
) {
    shield("set_state", (), || set_state_body(_ext, plugin, state))
}

fn set_state_body(
    _ext: *mut aap_state_extension_t,
    plugin: *mut AndroidAudioPlugin,
    state: *mut aap_state_t,
) {
    let Some(call) = instance(plugin) else { return };
    // SAFETY: the host's record, each field read once.
    let Some((data, size)) = (unsafe { read_state_record(state) }) else {
        return;
    };
    if size > MAX_STATE_BYTES {
        crate::log(&format!("state refused ({size} bytes): more than {MAX_STATE_BYTES}; the state is unchanged"));
        return;
    }
    // SAFETY: the host's state of `size` bytes (read once), no more than MAX_STATE_BYTES; copied
    // before use, so that a host changing its buffer meanwhile changes nothing read.
    let bytes = unsafe { std::slice::from_raw_parts(data as *const u8, size) }.to_vec();
    match on!(call, i => i.control_call("set state", || Control::state_apply(&i.control, &bytes))) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => crate::log(&format!("state refused ({size} bytes): {error}; the state is unchanged")),
        Err(error) => crate::log(&error),
    }
}

struct Extensions {
    midi: aap_midi_extension_t,
    presets: aap_presets_extension_t,
    state: aap_state_extension_t,
}

static mut EXTENSIONS: Extensions = Extensions {
    midi: aap_midi_extension_t {
        aapxs_context: std::ptr::null_mut(),
        get_mapping_policy: mapping_policy,
    },
    presets: aap_presets_extension_t {
        aapxs_context: std::ptr::null_mut(),
        get_preset_count: preset_count,
        get_preset,
        set_preset_index,
    },
    state: aap_state_extension_t {
        aapxs_context: std::ptr::null_mut(),
        get_state_size: state_size,
        get_state,
        set_state,
    },
};

extern "C" fn get_extension(_plugin: *mut AndroidAudioPlugin, uri: *const c_char) -> *mut c_void {
    shield("get_extension", std::ptr::null_mut(), || get_extension_body(_plugin, uri))
}

fn get_extension_body(_plugin: *mut AndroidAudioPlugin, uri: *const c_char) -> *mut c_void {
    if uri.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: a NUL-terminated URI from the host. The extension records are
    // static; the AAP library writes only their `aapxs_context`.
    let uri = unsafe { CStr::from_ptr(uri) }.to_bytes();
    unsafe {
        let e = std::ptr::addr_of_mut!(EXTENSIONS);
        if uri == AAP_MIDI_EXTENSION_URI {
            return std::ptr::addr_of_mut!((*e).midi) as *mut c_void;
        }
        if uri == AAP_PRESETS_EXTENSION_URI {
            return std::ptr::addr_of_mut!((*e).presets) as *mut c_void;
        }
        if uri == AAP_STATE_EXTENSION_URI {
            return std::ptr::addr_of_mut!((*e).state) as *mut c_void;
        }
    }
    std::ptr::null_mut()
}

static mut FACTORY: AndroidAudioPluginFactory = AndroidAudioPluginFactory {
    instantiate,
    release,
    factory_context: std::ptr::null_mut(),
};

/// The entry point the AAP service looks up by name in the library
/// `aap_metadata.xml` names (`aap/android-audio-plugin.h`).
#[no_mangle]
pub extern "C" fn GetAndroidAudioPluginFactory() -> *mut AndroidAudioPluginFactory {
    std::ptr::addr_of_mut!(FACTORY)
}
