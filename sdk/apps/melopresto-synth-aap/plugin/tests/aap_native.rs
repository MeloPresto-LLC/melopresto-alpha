// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloPresto Support through the plug-in: the words a sender writes with
//! `melo_api::NativeMidi2Port` (and the stated state with
//! `melo_realtime_session::melo_support_state_words`) go through the
//! plug-in's `render`, which reads them with `NativeMidi2Port::receive` and
//! sounds each note at its lattice position. The parity test plays one
//! performance both ways: through the wire into the plug-in, and into the
//! Kernel's sound-production component (`ModalEngine`) driven as MeloPresto
//! Jammer drives it, and compares the samples.

use melo_api::{
    captured_realtime_snapshot, syntonic_realtime_snapshot, DtSnapshotDto, DtTuningDto,
    ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto, ModalEngine, NativeMidi2Port,
};
use melo_realtime_session::{melo_support_state_words, melo_support_unprepared_state};
use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melo_synth_bridge::melo_synth::SynthOp;
use melopresto_synth_aap::aap::AndroidAudioPluginHost;
use melopresto_synth_aap::native::{NATIVE_DEVICE, NATIVE_GROUP, NATIVE_PITCH_BEND_RANGE};
use melopresto_synth_aap::plugin::Instance;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::CString;
use std::sync::atomic::{AtomicUsize, Ordering};

struct CountingAlloc;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}
fn armed() -> bool {
    ARMED.try_with(|a| a.get()).unwrap_or(false)
}
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if armed() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if armed() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if armed() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(ptr, layout, new_size)
    }
}
#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

const BLOCK: usize = 256;
const JAMMER_MASTER_GAIN: f32 = 3.0;

fn library() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    library_text_from_dir(&dir).expect("Sounds/library reads")
}

fn no_host() -> AndroidAudioPluginHost {
    AndroidAudioPluginHost {
        context: std::ptr::null_mut(),
        get_extension: None,
        request_process: None,
    }
}

/// MeloPresto Jammer's in-app synthesizer: Pipes at its master gain,
/// prepared from [`stated_state`] (as for a song) or never prepared (free
/// play).
fn jammer(prepared: bool) -> ModalEngine {
    let mut e = ModalEngine::from_library_text(&library()).unwrap();
    e.set_instrument("Pipes").unwrap();
    e.set_sample_rate(48_000.0).unwrap();
    e.set_master(JAMMER_MASTER_GAIN).unwrap();
    if prepared {
        melo_api::prepare_modal_realtime_snapshot(&mut e, stated_state()).unwrap();
    }
    e
}

fn in_app() -> ModalEngine {
    jammer(true)
}

/// The sender of a performance on `jammer(prepared)`: its stated state is
/// the one the in-app synthesizer was prepared from, or, in free play, the
/// state of the Pipes sound's own tuning, which it then sounds.
fn sender(prepared: bool) -> (Sender, Vec<u32>) {
    let stated = if prepared {
        stated_state()
    } else {
        melo_support_unprepared_state(&pipes_tuning()).unwrap()
    };
    Sender::new(stated, prepared)
}

/// The tuning the Pipes sound states, which MeloPresto Jammer plays in
/// free play.
fn pipes_tuning() -> melo_api::MeloSoundTuningDto {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library/sounds");
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| std::fs::read_to_string(entry.unwrap().path()).ok())
        .filter_map(|text| melo_api::read_melo_sound_json_str(&text).ok())
        .find(|sound| sound.meta.name == "Pipes")
        .expect("the library has Pipes")
        .tuning
}

/// A stated state as MeloPresto Jammer prepares one: the syntonic
/// temperament at its 11-limit, the generator of 696.578 cents, the
/// Reference Pitch D4 (the bridge's parity test uses the same).
fn stated_state() -> DtSnapshotDto {
    syntonic_realtime_snapshot(
        DtTuningDto {
            period_cents: 1200.0,
            generator_cents: 696.578,
            reference_tone_hz: 293.664_767_917_407_6,
            tone_diamond_x: 50.0,
            tone_diamond_y: 40.0,
        },
        1,
        11,
    )
    .unwrap()
}

fn words(packets: Vec<Vec<u8>>) -> Vec<u32> {
    packets
        .iter()
        .flat_map(|p| {
            p.chunks(4)
                .map(|w| u32::from_be_bytes([w[0], w[1], w[2], w[3]]))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The sending end, as MeloPresto Jammer's hosted output would be: the
/// stated state of the in-app synthesizer's tuning, the port that writes
/// every later word, and the engine whose note events it encodes.
struct Sender {
    port: NativeMidi2Port,
    snapshot: DtSnapshotDto,
    sequence: u64,
    engine: ModalEngine,
}

impl Sender {
    fn new(snapshot: DtSnapshotDto, prepared: bool) -> (Self, Vec<u32>) {
        let mut port = NativeMidi2Port::new(
            None,
            true,
            NATIVE_DEVICE,
            NATIVE_GROUP,
            NATIVE_PITCH_BEND_RANGE,
        )
        .unwrap();
        port.prepare(snapshot.clone()).unwrap();
        let state = melo_support_state_words(&snapshot, NATIVE_GROUP).unwrap();
        let sequence = snapshot.effective_sequence;
        (
            Self {
                port,
                snapshot,
                sequence,
                engine: jammer(prepared),
            },
            state,
        )
    }

    fn next(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    fn note_on(&mut self, note: u16, strength: f32, token: u64) -> Vec<u32> {
        let sequence = self.next();
        let event = self
            .engine
            .realtime_note_on_2032(note, strength, sequence, token, self.snapshot.revision)
            .unwrap();
        words(self.port.encode(event).unwrap())
    }

    fn note_off(&mut self, note: u16, token: u64) -> Vec<u32> {
        let sequence = self.next();
        let event = self
            .engine
            .realtime_note_off_2032(note, sequence, token, self.snapshot.revision)
            .unwrap();
        words(self.port.encode(event).unwrap())
    }

    fn expression(&mut self, expression: ExpressionSnapshotDto) -> Vec<u32> {
        let event = ExportEventDto {
            sequence: self.next(),
            kind: ExportEventKindDto::Expression,
            voice_token: None,
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: Some(expression),
            snapshot_revision: self.snapshot.revision,
        };
        words(self.port.encode(event).unwrap())
    }

    fn tuning(&mut self, engine: &ModalEngine) -> Vec<u32> {
        let sequence = self.next();
        let next = captured_realtime_snapshot(
            self.snapshot.clone(),
            engine.realtime_tuning_snapshot().unwrap(),
            self.snapshot.revision + 1,
            sequence,
        )
        .unwrap();
        let out = words(self.port.update(next.clone()).unwrap());
        self.snapshot = next;
        out
    }
}

fn plug_in() -> Instance {
    let i = Instance::new(
        &library(),
        CString::new("urn:org.melopresto/synth").unwrap(),
        no_host(),
    )
    .unwrap();
    i.prepare(48_000.0, BLOCK as u32).unwrap();
    i.activate();
    i
}

/// The plug-in with its output stage switched on or off (`plugin::stage`):
/// off is the output as it was before the stage, the engine at the whole
/// master gain.
fn plug_in_with_stage(stage: bool) -> Instance {
    let i = Instance::new_with_output_stage(
        &library(),
        CString::new("urn:org.melopresto/synth").unwrap(),
        no_host(),
        stage,
    )
    .unwrap();
    i.prepare(48_000.0, BLOCK as u32).unwrap();
    i.activate();
    i
}

fn block(i: &Instance, words: &[u32]) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0f32; BLOCK];
    let mut r = vec![0.0f32; BLOCK];
    i.render(words, &mut [&mut l[..], &mut r[..]], BLOCK);
    (l, r)
}

/// Hand the stated state over in one block and wait (up to two seconds,
/// rendering nothing) for the native worker to prepare the synthesizer and
/// install the port. Preparing stops every note and restarts the motion
/// vibrato and the tremolo, as MeloPresto Jammer's own preparation does.
fn connect(i: &Instance, state: &[u32]) {
    block(i, state);
    for _ in 0..1000 {
        if i.with_audio(|a| a.native_ready()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the plug-in prepared no MeloPresto Support port");
}

fn render_in_app(e: &mut ModalEngine) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0f32; BLOCK];
    let mut r = vec![0.0f32; BLOCK];
    e.render_stereo(&mut l, &mut r);
    (l, r)
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (b / a).log2()
}

/// The 2032 note at a lattice position.
fn note(n_per: i16, n_gen: i16) -> u16 {
    melo_api::dtf0_note_for_period_generator(n_per, n_gen).unwrap()
}

#[test]
fn a_note_sent_by_melopresto_support_sounds_at_its_lattice_position() {
    let i = plug_in();
    let e = in_app();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    let words = s.note_on(note(0, 1), 0.9, 1);
    let (l, _) = block(&i, &words);
    assert!(l.iter().any(|v| v.abs() > 1e-4), "the note sounds");
    let stated = i.with_audio(|a| a.synth.note_frequency(0, 1)).unwrap();
    assert!(cents(e.note_frequency(0, 1).unwrap(), stated).abs() < 0.01);
    let off = s.note_off(note(0, 1), 1);
    block(&i, &off);
    assert_eq!(i.native().refused_blocks.load(Ordering::Relaxed), 0);
}

/// The strength a 16-bit MIDI 2.0 Note On velocity carries.
fn on_the_wire(strength: f32) -> f32 {
    (strength * 65_535.0).round() / 65_535.0
}

/// One performance, both ways: a chord, the Blue Axis and arousal moved
/// while it is held, a key change (the Reference Pitch up one generator),
/// motion vibrato and tremolo, a release. The in-app synthesizer starts its
/// notes at `in_app_strength(0.9)`; it was `prepared` from a stated state,
/// or not (free play). The plug-in's output stage is switched on or off.
/// Returns the largest sample difference and the in-app peak.
fn perform(blue_note_only: bool, in_app_strength: fn(f32) -> f32, prepared: bool, stage: bool) -> (f32, f32) {
    let i = plug_in_with_stage(stage);
    let mut e = jammer(prepared);
    let (mut s, state) = sender(prepared);
    connect(&i, &state);
    let chord: &[(i16, i16)] = if blue_note_only {
        &[(3, -5)]
    } else {
        &[(0, 0), (3, -5), (1, 1)]
    };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let run = |words: Vec<u32>,
               e: &mut ModalEngine,
               blocks: usize,
               a: &mut Vec<f32>,
               b: &mut Vec<f32>| {
        for k in 0..blocks {
            let (l, r) = block(&i, if k == 0 { &words } else { &[] });
            b.extend(l);
            b.extend(r);
            let (l, r) = render_in_app(e);
            a.extend(l);
            a.extend(r);
        }
    };
    let mut start = Vec::new();
    for (k, (p, g)) in chord.iter().enumerate() {
        start.extend(s.note_on(note(*p, *g), 0.9, k as u64 + 1));
        e.note_on_2032_auto(note(*p, *g), in_app_strength(0.9))
            .unwrap();
    }
    run(start, &mut e, 40, &mut a, &mut b);
    let moved = ExpressionSnapshotDto {
        arousal: 0.4,
        blue_axis: 0.8,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    };
    e.set_arousal(0.4).unwrap();
    e.set_blue_axis(0.8).unwrap();
    e.set_motion_vibrato_intensity(0.0).unwrap();
    e.set_tremolo_intensity(0.0).unwrap();
    let words = s.expression(moved);
    run(words, &mut e, 20, &mut a, &mut b);
    e.transpose_reference_by_lattice_interval(0, 1).unwrap();
    let words = s.tuning(&e);
    run(words, &mut e, 20, &mut a, &mut b);
    let shaking = ExpressionSnapshotDto {
        motion_vibrato_intensity: 0.6,
        tremolo_intensity: 0.5,
        ..moved
    };
    e.set_arousal(0.4).unwrap();
    e.set_blue_axis(0.8).unwrap();
    e.set_motion_vibrato_intensity(0.6).unwrap();
    e.set_tremolo_intensity(0.5).unwrap();
    let words = s.expression(shaking);
    run(words, &mut e, 20, &mut a, &mut b);
    let mut end = Vec::new();
    for (k, (p, g)) in chord.iter().enumerate() {
        end.extend(s.note_off(note(*p, *g), k as u64 + 1));
        e.note_off_2032_auto(note(*p, *g)).unwrap();
    }
    run(end, &mut e, 40, &mut a, &mut b);
    assert_eq!(
        i.native().refused_blocks.load(Ordering::Relaxed),
        0,
        "every block of words was read"
    );
    let difference = a
        .iter()
        .zip(&b)
        .fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    let peak = a.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    (difference, peak)
}

/// One step of a 24-bit sample at full scale (2^-23): the same samples.
const SAME_SAMPLES: f32 = 1.0 / 8_388_608.0;

/// The largest sample difference that counts as the same sound when the
/// in-app synthesizer starts its notes at the sender's own strength. The
/// strength travels as the 16-bit velocity of the MIDI 2.0 Note On
/// (`round(strength x 65535)`), so the plug-in's strength differs from the
/// sender's by at most 1/131070; the strength shapes the loudness and the
/// brightness of a note, and the samples move by up to about 3 x 10^-5 at
/// the peaks measured here. The tolerance is three times that. The control
/// below shows that nothing else differs: with the in-app synthesizer at the
/// strength the wire carries, the samples are the same.
const SAMPLE_TOLERANCE: f32 = 1.0e-4;

/// The comparison is made twice. With the output stage switched off the
/// plug-in is as it was before the stage: its engine at the whole master
/// gain, as the in-app synthesizer's. With the stage switched on the engine
/// runs at an eighth of that gain and the stage multiplies by 8; the
/// performance stays below the stage's ceiling (checked), where the gain is
/// 1, and the samples are the same ones: 8 is a power of two.
fn parity(blue_note_only: bool, name: &str) {
    for (stage, staged) in [(false, "stage off"), (true, "stage on")] {
        for (prepared, how) in [(true, "prepared"), (false, "free play")] {
            let (difference, peak) = perform(blue_note_only, |strength| strength, prepared, stage);
            println!(
                "parity, {name}, {how}, {staged}: largest sample difference {difference:e}, in-app peak {peak}"
            );
            assert!(peak > 1e-2);
            assert!(
                peak < melopresto_synth_aap::stage::STAGE_CEILING,
                "the performance passes the ceiling, where the staged output is not the engine's: {peak}"
            );
            assert!(difference <= SAMPLE_TOLERANCE, "{difference}");
            let (difference, _) = perform(blue_note_only, on_the_wire, prepared, stage);
            println!("parity, {name}, {how}, {staged}, in-app at the strength on the wire: largest sample difference {difference:e}");
            assert!(difference <= SAME_SAMPLES, "{difference}");
        }
    }
}

#[test]
fn melopresto_support_sounds_as_the_in_app_synthesizer() {
    parity(false, "chord");
}

#[test]
fn a_held_blue_note_follows_the_blue_axis_and_a_held_note_follows_a_key_change() {
    parity(true, "held Blue Note");
}

/// The two held-note figures, read back: a held Blue Note (Me, at lattice
/// position (3, -5)) bends by the Blue Axis it is sent, as far as the
/// in-app synthesizer bends it; a held note follows a key change of one
/// generator (the Reference Pitch up a fifth) by that generator.
#[test]
fn held_notes_follow_the_blue_axis_and_the_key_change_by_the_in_app_amounts() {
    let i = plug_in();
    let mut e = in_app();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    block(&i, &s.note_on(note(3, -5), 0.9, 1));
    let before = i.with_audio(|a| a.synth.note_frequency(3, -5)).unwrap();
    let up = ExpressionSnapshotDto {
        arousal: 0.5,
        blue_axis: 1.0,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    };
    block(&i, &s.expression(up));
    e.set_blue_axis(1.0).unwrap();
    let bend = i.with_audio(|a| a.synth.blue_axis_delta_cents(-5));
    println!(
        "held Blue Note bend: plug-in {bend} cents, in-app {} cents",
        e.blue_axis_delta_cents(-5)
    );
    assert!(bend.abs() > 50.0);
    assert!((bend - e.blue_axis_delta_cents(-5)).abs() < 0.01);
    e.transpose_reference_by_lattice_interval(0, 1).unwrap();
    block(&i, &s.tuning(&e));
    let after = i.with_audio(|a| a.synth.note_frequency(3, -5)).unwrap();
    let generator = f64::from(e.tuning_generator_cents().unwrap());
    println!(
        "held note after a key change of one generator: {} cents (generator {generator} cents)",
        cents(before, after)
    );
    assert!((cents(before, after) - generator).abs() < 0.01);
    assert!((after - e.note_frequency(3, -5).unwrap()).abs() / after < 1e-9);
}

#[test]
fn reading_melopresto_support_asks_for_no_memory() {
    let i = plug_in();
    let mut e = in_app();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    let mut blocks = Vec::new();
    let mut chord = Vec::new();
    for k in 0..12u64 {
        chord.extend(s.note_on(note((k % 3) as i16 - 1, (k % 9) as i16 - 4), 0.8, k + 1));
    }
    blocks.push(chord);
    blocks.push(s.expression(ExpressionSnapshotDto {
        arousal: 0.3,
        blue_axis: -0.7,
        motion_vibrato_intensity: 0.2,
        tremolo_intensity: 0.1,
    }));
    e.transpose_reference_by_lattice_interval(0, 1).unwrap();
    blocks.push(s.tuning(&e));
    let mut end = Vec::new();
    for k in 0..12u64 {
        end.extend(s.note_off(note((k % 3) as i16 - 1, (k % 9) as i16 - 4), k + 1));
    }
    blocks.push(end);
    let mut l = vec![0.0f32; BLOCK];
    let mut r = vec![0.0f32; BLOCK];
    ALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    for words in &blocks {
        i.render(words, &mut [&mut l[..], &mut r[..]], BLOCK);
    }
    for _ in 0..4 {
        i.render(&[], &mut [&mut l[..], &mut r[..]], BLOCK);
    }
    ARMED.with(|a| a.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
    assert_eq!(i.native().refused_blocks.load(Ordering::Relaxed), 0);
}

#[test]
fn without_melopresto_support_the_mpe_path_still_plays() {
    let i = plug_in();
    let (l, _) = block(&i, &[0x20B0_6500, 0x20B0_6406, 0x20B0_060F, 0x2091_4564]);
    assert!(l.iter().any(|v| v.abs() > 1e-4));
    assert!(!i.with_audio(|a| a.native_ready()));
}

/// A block that meets a held exclusion (the native worker preparing a
/// stated state, or `prepare`) is silence, and its notes are read at the
/// start of the next block: late by a block, not lost.
#[test]
fn a_note_sent_while_the_worker_holds_the_instance_is_played_a_block_later() {
    let i = plug_in();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    let words = s.note_on(note(0, 0), 0.9, 1);
    let mut l = vec![0.0f32; BLOCK];
    let mut r = vec![0.0f32; BLOCK];
    let held = i.with_audio(|_| i.render(&words, &mut [&mut l[..], &mut r[..]], BLOCK));
    assert!(!held, "the block met the held exclusion");
    assert!(l.iter().all(|v| *v == 0.0));
    let (l, _) = block(&i, &[]);
    assert!(l.iter().any(|v| v.abs() > 1e-4), "the kept note sounds");
    assert_eq!(i.excluded_blocks(), 1);
    assert_eq!(i.lost_words(), 0);
    assert_eq!(i.native().refused_blocks.load(Ordering::Relaxed), 0);
}

// --- what a stream of real playing can hold ------------------------------------------

fn ops(i: &Instance) -> Vec<SynthOp> {
    i.with_audio(|a| a.last_ops().iter().map(|op| op.op).collect())
}

fn ended(ops: &[SynthOp]) -> usize {
    ops.iter()
        .filter(|op| matches!(op, SynthOp::NoteEnd { .. }))
        .count()
}

#[test]
fn a_note_started_and_ended_in_one_host_block_does_not_stay_held() {
    let i = plug_in();
    let (mut sender, state) = sender(true);
    connect(&i, &state);
    let mut words = sender.note_on(note(0, 0), 0.8, 1);
    words.extend(sender.note_off(note(0, 0), 1));
    block(&i, &words);
    for _ in 0..1000 { block(&i, &[]); }
    assert_eq!(i.with_audio(|a| a.synth.active_voice_count()), 0);
}

#[test]
fn rapid_wire_slot_reuse_preserves_the_last_start_and_its_release() {
    let i = plug_in();
    let (mut sender, state) = sender(true);
    connect(&i, &state);
    for token in 1..=64 {
        let mut words = sender.note_on(note(0, 0), 0.3, token * 2);
        words.extend(sender.note_off(note(0, 0), token * 2));
        words.extend(sender.note_on(note(0, 1), 0.9, token * 2 + 1));
        block(&i, &words);
        // The last start is audible; unlike a host-pitch voice, a lattice
        // voice is counted in the engine's active voices, including tails.
        let (held, _) = block(&i, &[]);
        assert!(held.iter().any(|sample| sample.abs() > 1e-4));
        block(&i, &sender.note_off(note(0, 1), token * 2 + 1));
    }
    for _ in 0..1000 { block(&i, &[]); }
    assert_eq!(i.with_audio(|a| a.synth.active_voice_count()), 0);
}

#[test]
fn a_plain_midi_note_started_and_ended_in_one_block_is_released() {
    let i = plug_in();
    block(&i, &[0x2090_4564, 0x2080_4500]);
    for _ in 0..1000 { block(&i, &[]); }
    assert_eq!(i.with_audio(|a| a.synth.active_voice_count()), 0);
}

fn started(ops: &[SynthOp]) -> Vec<f32> {
    ops.iter()
        .filter_map(|op| match op {
            SynthOp::LatticeNoteStart { strength, .. } => Some(*strength),
            _ => None,
        })
        .collect()
}

/// Renders empty blocks, gathering their operations, until the installed port states `revision`
/// (at most two seconds): what was kept while the worker held the instance is read meanwhile.
fn wait_for_state_rendering(i: &Instance, revision: u64, played: &mut Vec<SynthOp>) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        if i.with_audio(|a| a.native_state().map(|s| s.revision)) == Some(revision) {
            return true;
        }
        block(i, &[]);
        played.extend(ops(i));
        std::thread::yield_now();
    }
    false
}

/// Waits (rendering nothing) until the installed port states `revision`.
fn wait_for_state(i: &Instance, revision: u64) -> bool {
    for _ in 0..1000 {
        if i.with_audio(|a| a.native_state().map(|s| s.revision)) == Some(revision) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    false
}

/// A note start the plug-in never received (its words lost on the way)
/// and a note it holds end in one block: the end of the held note is read,
/// though the other end is refused.
#[test]
fn a_refused_message_costs_only_itself() {
    let i = plug_in();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    let _lost = s.note_on(note(0, 0), 0.9, 1);
    block(&i, &s.note_on(note(0, 1), 0.9, 2));
    assert_eq!(started(&ops(&i)).len(), 1);
    let mut both = s.note_off(note(0, 0), 1);
    both.extend(s.note_off(note(0, 1), 2));
    block(&i, &both);
    assert_eq!(ended(&ops(&i)), 1, "the held note ends: {:?}", ops(&i));
    assert_eq!(i.native().refused_messages.load(Ordering::Relaxed), 1);
}

/// The first notes, sent right behind the stated state, before the plug-in
/// has prepared it: kept, and played once it is prepared.
#[test]
fn notes_sent_while_the_state_is_prepared_are_played_once_it_is() {
    // The worker may prepare the state before or after the second block; either way the note
    // starts once and ends once, its start first, over the blocks after the state was sent.
    let i = plug_in();
    let (mut s, mut words) = sender(true);
    words.extend(s.note_on(note(0, 0), 0.9, 1));
    let mut played = Vec::new();
    block(&i, &words);
    played.extend(ops(&i));
    let off = s.note_off(note(0, 0), 1);
    block(&i, &off);
    played.extend(ops(&i));
    assert!(wait_for_state(&i, 1));
    block(&i, &[]);
    played.extend(ops(&i));
    assert_eq!((started(&played).len(), ended(&played)), (1, 1), "{played:?}");
    let start = played.iter().position(|op| matches!(op, SynthOp::LatticeNoteStart { .. }));
    let end = played.iter().position(|op| matches!(op, SynthOp::NoteEnd { .. }));
    assert!(start < end, "the note ended before it started: {played:?}");
    assert_eq!(i.native().refused_messages.load(Ordering::Relaxed), 0);
}

/// A second stated state sent right behind the first, before the worker has
/// taken the first, wins; and a note sent against it is played under it.
#[test]
fn the_newest_whole_state_wins_and_its_notes_are_played() {
    let i = plug_in();
    let (_, first) = sender(true);
    let second_state = DtSnapshotDto {
        revision: 2,
        ..stated_state()
    };
    let (mut s2, second) = Sender::new(second_state, true);
    let mut played = Vec::new();
    block(&i, &first);
    played.extend(ops(&i));
    let mut words = second.clone();
    words.extend(s2.note_on(note(0, 1), 0.9, 1));
    block(&i, &words);
    played.extend(ops(&i));
    // If the worker held the instance while that block came (preparing the first state), its
    // words were kept for the next block: blocks go on being rendered while the second state is
    // awaited, so that they are read in either ordering.
    assert!(
        wait_for_state_rendering(&i, 2, &mut played),
        "the plug-in stayed on {:?}",
        i.with_audio(|a| a.native_state().map(|s| s.revision))
    );
    block(&i, &[]);
    played.extend(ops(&i));
    assert_eq!(started(&played).len(), 1, "{played:?}");
    assert_eq!(i.native().refused_messages.load(Ordering::Relaxed), 0);
}

/// A state cut short (its start lost, or a new start before its end) is
/// never assembled with another; the next whole state is prepared.
#[test]
fn a_state_cut_short_is_never_joined_to_another() {
    let i = plug_in();
    let (_, first) = sender(true);
    let (_, second) = Sender::new(
        DtSnapshotDto {
            revision: 3,
            ..stated_state()
        },
        true,
    );
    // The tail of the first alone, then the head of the first followed by the whole second.
    block(&i, &first[first.len() / 2..]);
    let mut words = first[..first.len() / 2].to_vec();
    words.extend(&second);
    block(&i, &words);
    assert!(wait_for_state(&i, 3));
    assert_eq!(i.native().refused_states.load(Ordering::Relaxed), 0);
}

/// Two notes started on one wire slot in one block keep their own strengths.
#[test]
fn each_note_start_keeps_its_own_strength() {
    let i = plug_in();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    let mut words = s.note_on(note(0, 0), 0.3, 1);
    words.extend(s.note_off(note(0, 0), 1));
    words.extend(s.note_on(note(0, 1), 0.9, 2));
    block(&i, &words);
    let strengths = started(&ops(&i));
    assert_eq!(strengths.len(), 2);
    assert!(
        (strengths[0] - 0.3).abs() < 1e-4 && (strengths[1] - 0.9).abs() < 1e-4,
        "{strengths:?}"
    );
}

/// A block that meets the held instance and ends inside a packet keeps only
/// whole packets: the next block's words are read as they were sent.
#[test]
fn a_kept_block_keeps_whole_packets_only() {
    let i = plug_in();
    let (l, r) = (&mut vec![0.0f32; BLOCK][..], &mut vec![0.0f32; BLOCK][..]);
    // MIDI 1.0 Note On, then the first word of a MIDI 2.0 Note On cut short.
    let cut = [0x2090_4564u32, 0x4090_3C00];
    i.with_audio(|_| i.render(&cut, &mut [&mut *l, &mut *r], BLOCK));
    block(&i, &[0x2080_4500]);
    assert_eq!(ended(&ops(&i)), 1, "the Note Off is read: {:?}", ops(&i));
}

/// Reading a refused run one message at a time, assembling and handing over
/// a stated state, keeping notes while it is prepared and reading them once
/// it is: none of it asks for memory on the audio thread.
#[test]
fn refused_runs_states_and_kept_notes_ask_for_no_memory() {
    let i = plug_in();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    let _lost = s.note_on(note(0, 0), 0.9, 1);
    let held = s.note_on(note(0, 1), 0.9, 2);
    let mut both = s.note_off(note(0, 0), 1);
    both.extend(s.note_off(note(0, 1), 2));
    let (mut s2, mut restated) = Sender::new(
        DtSnapshotDto {
            revision: 5,
            ..stated_state()
        },
        true,
    );
    restated.extend(s2.note_on(note(1, 1), 0.5, 1));
    let late_off = s2.note_off(note(1, 1), 1);
    let mut l = vec![0.0f32; BLOCK];
    let mut r = vec![0.0f32; BLOCK];
    let played = std::cell::RefCell::new(Vec::new());
    let render = |words: &[u32], l: &mut [f32], r: &mut [f32]| {
        ARMED.with(|a| a.set(true));
        let before = ALLOCS.load(Ordering::SeqCst);
        i.render(words, &mut [l, r], BLOCK);
        let after = ALLOCS.load(Ordering::SeqCst);
        ARMED.with(|a| a.set(false));
        played.borrow_mut().extend(ops(&i));
        after - before
    };
    assert_eq!(render(&held, &mut l, &mut r), 0);
    assert_eq!(render(&both, &mut l, &mut r), 0, "a refused run read again");
    assert_eq!(i.native().refused_messages.load(Ordering::Relaxed), 1);
    assert_eq!(
        render(&restated, &mut l, &mut r),
        0,
        "a state handed over, a note kept"
    );
    // Over the blocks from the restated state on: the kept note starts once and ends once.
    played.borrow_mut().clear();
    assert_eq!(render(&late_off, &mut l, &mut r), 0, "a note end kept");
    assert!(wait_for_state(&i, 5));
    assert_eq!(render(&[], &mut l, &mut r), 0, "the kept notes read");
    let played = played.into_inner();
    assert_eq!(started(&played).len(), 1, "{played:?}");
    assert_eq!(ended(&played), 1, "{played:?}");
}

/// A stated-state message the worker cannot read: the header, then text that is not a state.
fn unreadable_state() -> Vec<u32> {
    melo_api::sysex8_encode_bytes(
        b"MeloPresto state 1\n{not a state",
        NATIVE_GROUP,
        melo_realtime_session::MELO_SUPPORT_STATE_STREAM,
    )
    .unwrap()
    .iter()
    .flat_map(|p| {
        p.chunks(4)
            .map(|w| u32::from_be_bytes([w[0], w[1], w[2], w[3]]))
            .collect::<Vec<_>>()
    })
    .collect()
}

fn wait_for_refusals(i: &Instance, count: u64) -> bool {
    for _ in 0..1000 {
        if i.native().refused_states.load(Ordering::Relaxed) >= count {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    false
}

/// After a first state the worker refuses, MeloPresto Support's notes sound
/// nothing (never the key's standard pitch through the MPE path) until a
/// whole state is accepted; then they sound.
#[test]
fn notes_after_a_refused_first_state_sound_nothing_until_a_state_is_accepted() {
    let i = plug_in();
    let (mut s, state) = sender(true);
    let mut words = unreadable_state();
    words.extend(s.note_on(note(0, 0), 0.9, 1));
    block(&i, &words);
    assert!(wait_for_refusals(&i, 1));
    block(&i, &s.note_off(note(0, 0), 1));
    block(&i, &s.note_on(note(0, 1), 0.9, 2));
    let played = ops(&i);
    assert!(played.is_empty(), "nothing sounds: {played:?}");
    assert!(i.native().words_without_a_state.load(Ordering::Relaxed) > 0);
    block(&i, &s.note_off(note(0, 1), 2));
    // A whole state accepted: notes sound again.
    let (mut s2, state2) = Sender::new(
        DtSnapshotDto {
            revision: 7,
            ..stated_state()
        },
        true,
    );
    let _ = (state, &mut s);
    block(&i, &state2);
    assert!(wait_for_state(&i, 7));
    block(&i, &s2.note_on(note(0, 0), 0.9, 1));
    assert_eq!(started(&ops(&i)).len(), 1);
}

/// When a restated state is refused, the words kept for it are dropped, not
/// read by the port installed before it, and nothing sounds until a whole
/// state is accepted.
#[test]
fn the_words_kept_for_a_refused_state_are_dropped() {
    let i = plug_in();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    let mut words = unreadable_state();
    words.extend(s.note_on(note(0, 0), 0.9, 1));
    block(&i, &words);
    assert!(wait_for_refusals(&i, 1));
    block(&i, &[]);
    block(&i, &s.note_off(note(0, 0), 1));
    let played = ops(&i);
    assert!(played.is_empty(), "nothing sounds: {played:?}");
}

/// Note ends of voices that are not held cost nothing and take no place: a held note's end always
/// reaches the synthesizer, whatever else the block holds.
#[test]
fn the_end_of_a_held_note_is_never_crowded_out_by_ends_of_notes_not_held() {
    let i = plug_in();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    block(&i, &s.note_on(note(0, 0), 0.9, 1));
    let held = ops(&i)
        .iter()
        .find_map(|op| match op {
            SynthOp::LatticeNoteStart { voice, .. } => Some(*voice),
            _ => None,
        })
        .expect("the held note started");
    // One block: more note starts than the cap, each with its end, then the held note's end.
    let mut words = Vec::new();
    for token in 2..1400u64 {
        words.extend(s.note_on(note(0, 1), 0.9, token));
        words.extend(s.note_off(note(0, 1), token));
    }
    words.extend(s.note_off(note(0, 0), 1));
    block(&i, &words);
    let ops = ops(&i);
    assert!(
        ops.iter().any(|op| matches!(op, SynthOp::NoteEnd { voice } if *voice == held)),
        "the held note's end was dropped"
    );
    let starts = ops.iter().filter(|op| matches!(op, SynthOp::LatticeNoteStart { .. })).count();
    assert!(ended(&ops) <= starts + 1, "note ends of notes that were not held took places");
}

/// A panic in the native worker while it prepares a stated state refuses that state and leaves the
/// worker running: the next whole state is prepared.
#[test]
fn a_panic_while_the_worker_prepares_a_state_refuses_it_and_the_worker_goes_on() {
    let i = plug_in();
    let (_, state) = sender(true);
    i.arm_fault_for_tests(melopresto_synth_aap::plugin::test_faults::PANIC_IN_WORKER);
    block(&i, &state);
    assert!(wait_for_refusals(&i, 1), "the state prepared in the panic was not refused");
    let (_, again) = Sender::new(DtSnapshotDto { revision: 9, ..stated_state() }, true);
    block(&i, &again);
    let mut played = Vec::new();
    assert!(wait_for_state_rendering(&i, 9, &mut played), "the worker ended with the panic");
}

/// A panic in the native worker while it holds the audio side (notes stopped, the synthesizer
/// re-prepared from the new state, the new port not installed) leaves the audio side in a known
/// state: no port, and silent, MeloPresto Support's notes and the MPE path alike, until the next whole
/// state is prepared; then it sounds again.
#[test]
fn a_panic_while_the_worker_holds_the_audio_side_leaves_it_silent_until_the_next_whole_state() {
    let i = plug_in();
    let (mut s, state) = sender(true);
    connect(&i, &state);
    let (l, _) = block(&i, &s.note_on(note(0, 1), 0.9, 1));
    assert!(l.iter().any(|v| v.abs() > 1e-4), "the note sounds before the panic");
    block(&i, &s.note_off(note(0, 1), 1));
    i.arm_fault_for_tests(melopresto_synth_aap::plugin::test_faults::PANIC_IN_WORKER_HOLDING_AUDIO);
    let (mut s9, nine) = Sender::new(DtSnapshotDto { revision: 9, ..stated_state() }, true);
    block(&i, &nine);
    assert!(wait_for_refusals(&i, 1), "the state prepared in the panic was not refused");
    assert!(!i.with_audio(|a| a.native_ready()), "a port was left installed beside a synthesizer prepared from another state");
    let mut sounded = false;
    for token in 2..6u64 {
        let (l, r) = block(&i, &s9.note_on(note(0, 1), 0.9, token));
        sounded |= l.iter().chain(r.iter()).any(|v| v.abs() > 1e-6);
        let (l, r) = block(&i, &s.note_on(note(0, 2), 0.9, token));
        sounded |= l.iter().chain(r.iter()).any(|v| v.abs() > 1e-6);
        let (l, r) = block(&i, &[0x2090_3C64]);
        sounded |= l.iter().chain(r.iter()).any(|v| v.abs() > 1e-6);
    }
    assert!(!sounded, "the half-replaced audio side sounded after the panic");
    let (mut s10, ten) = Sender::new(DtSnapshotDto { revision: 10, ..stated_state() }, true);
    block(&i, &ten);
    assert!(wait_for_state(&i, 10), "the next whole state was not prepared");
    let (l, _) = block(&i, &s10.note_on(note(0, 1), 0.9, 7));
    assert!(l.iter().any(|v| v.abs() > 1e-4), "the next whole state did not sound again");
}
