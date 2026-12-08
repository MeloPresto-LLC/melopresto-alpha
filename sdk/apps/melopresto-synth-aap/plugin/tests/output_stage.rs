// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The plug-in's output stage: after the engine's render and before the
//! copy into the host's buffers, a limiter that cannot pass its ceiling, for
//! whichever engine the instance holds.
//!
//! The five passages are those of the level options the owner listened to
//! (`Temp/jammer-aap-evidence/one-apk/level-options/`, option F): the
//! plug-in's own path, the sound Pipes, prepared from the free-play state by
//! MeloPresto Support words, neutral expression, 48 kHz, blocks of 240
//! frames, each passage starting with half a second of silence.

use melo_api::{DtSnapshotDto, ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto, ModalEngine, NativeMidi2Port};
use melo_realtime_session::{melo_support_state_words, melo_support_unprepared_state};
use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melopresto_synth_aap::aap::AndroidAudioPluginHost;
use melopresto_synth_aap::native::{NATIVE_DEVICE, NATIVE_GROUP, NATIVE_PITCH_BEND_RANGE};
use melopresto_synth_aap::plugin::{Instance, MASTER_GAIN};
use melopresto_synth_aap::singer::{SingerEngine, SINGER_UNIQUE_ID};
use melopresto_synth_aap::stage::{synth_engine_gain, OutputStage, OUTPUT_STAGE, STAGE_CEILING, STAGE_RELEASE_SECONDS, SYNTH_STAGE_GAIN};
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

const RATE: f64 = 48_000.0;
/// 240 frames: half a second, 0.2 s and 0.3 s fall on block edges.
const BLOCK: usize = 240;
const SECOND: usize = 200;
const CEILING: f32 = 0.95;
/// The plug-in's master gain, as MeloPresto Jammer's in-app synthesizer sets it.
const WHOLE_MASTER_GAIN: f32 = 3.0;

/// Lattice places as (nPer, nGen), from the note-button table of `run_part3_jammer.py`.
const RE: (i16, i16) = (0, 0);
const ME: (i16, i16) = (3, -5);
const DO: (i16, i16) = (1, -2);
const MI: (i16, i16) = (-1, 2);
const SO: (i16, i16) = (1, -1);

fn library() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    library_text_from_dir(&dir).expect("Sounds/library reads")
}

fn no_host() -> AndroidAudioPluginHost {
    AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None }
}

/// The tuning the Pipes sound states, which MeloPresto Jammer plays in free play.
fn free_play_state() -> DtSnapshotDto {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library/sounds");
    let pipes = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| std::fs::read_to_string(entry.unwrap().path()).ok())
        .filter_map(|text| melo_api::read_melo_sound_json_str(&text).ok())
        .find(|sound| sound.meta.name == "Pipes")
        .expect("the library has Pipes");
    melo_support_unprepared_state(&pipes.tuning).unwrap()
}

fn words(packets: Vec<Vec<u8>>) -> Vec<u32> {
    packets.iter().flat_map(|p| p.chunks(4).map(|w| u32::from_be_bytes([w[0], w[1], w[2], w[3]])).collect::<Vec<_>>()).collect()
}

/// The sending end, as MeloPresto Jammer's hosted output is: the free-play
/// state, the port that writes every later word, and an engine of the
/// Kernel's whose note events it encodes.
struct Sender {
    port: NativeMidi2Port,
    snapshot: DtSnapshotDto,
    sequence: u64,
    engine: ModalEngine,
}

impl Sender {
    fn new() -> (Self, Vec<u32>) {
        let snapshot = free_play_state();
        let mut port = NativeMidi2Port::new(None, true, NATIVE_DEVICE, NATIVE_GROUP, NATIVE_PITCH_BEND_RANGE).unwrap();
        port.prepare(snapshot.clone()).unwrap();
        let state = melo_support_state_words(&snapshot, NATIVE_GROUP).unwrap();
        let mut engine = ModalEngine::from_library_text(&library()).unwrap();
        engine.set_instrument("Pipes").unwrap();
        engine.set_sample_rate(RATE as f32).unwrap();
        let sequence = snapshot.effective_sequence;
        (Self { port, snapshot, sequence, engine }, state)
    }

    fn next(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    fn send(&mut self, event: &Event) -> Vec<u32> {
        let sequence = self.next();
        let revision = self.snapshot.revision;
        let record = match *event {
            Event::On((n_per, n_gen), strength, token) => {
                let note = melo_api::dtf0_note_for_period_generator(n_per, n_gen).unwrap();
                self.engine.realtime_note_on_2032(note, strength, sequence, token, revision).unwrap()
            }
            Event::Off((n_per, n_gen), token) => {
                let note = melo_api::dtf0_note_for_period_generator(n_per, n_gen).unwrap();
                self.engine.realtime_note_off_2032(note, sequence, token, revision).unwrap()
            }
            Event::Arousal(arousal) => ExportEventDto {
                sequence,
                kind: ExportEventKindDto::Expression,
                voice_token: None,
                lattice: None,
                sounding_pitch: None,
                strength: None,
                expression: Some(ExpressionSnapshotDto { arousal, blue_axis: 0.0, motion_vibrato_intensity: 0.0, tremolo_intensity: 0.0 }),
                snapshot_revision: revision,
            },
        };
        words(self.port.encode(record).unwrap())
    }
}

#[derive(Clone, Copy)]
enum Event {
    On((i16, i16), f32, u64),
    Off((i16, i16), u64),
    Arousal(f32),
}

/// A passage: its events, each at the start of a block, and its length in blocks.
struct Passage {
    name: &'static str,
    events: Vec<(usize, Event)>,
    blocks: usize,
    /// The held part, in blocks (for the taps, the whole tap section).
    held: (usize, usize),
}

fn held(name: &'static str, places: &[(i16, i16)]) -> Passage {
    let (on, off) = (SECOND / 2, SECOND / 2 + 5 * SECOND);
    let mut events = Vec::new();
    for (k, place) in places.iter().enumerate() {
        events.push((on, Event::On(*place, 0.9, k as u64 + 1)));
        events.push((off, Event::Off(*place, k as u64 + 1)));
    }
    Passage { name, events, blocks: off + SECOND, held: (on, off) }
}

fn passages() -> Vec<Passage> {
    // iv. Eight taps of Re₀ at strength 0.9, each 0.2 s on and 0.3 s off, then eight at 0.4.
    let mut taps = Vec::new();
    let (down, up) = (SECOND / 5, 3 * SECOND / 10);
    for tap in 0..16 {
        let at = SECOND / 2 + tap * (down + up);
        let strength = if tap < 8 { 0.9 } else { 0.4 };
        taps.push((at, Event::On(RE, strength, tap as u64 + 1)));
        taps.push((at + down, Event::Off(RE, tap as u64 + 1)));
    }
    let taps_end = SECOND / 2 + 16 * (down + up);
    // v. Re₀ held; arousal 0 for 1.5 s, up to 1 over 1 s, down to 0 over 1 s, a message in every block of the ramp.
    let mut swell = held("v", &[RE]);
    let ramp = SECOND / 2 + 3 * SECOND / 2;
    for block in 0..=2 * SECOND {
        let arousal = if block <= SECOND { block as f32 / SECOND as f32 } else { (2 * SECOND - block) as f32 / SECOND as f32 };
        swell.events.push((ramp + block, Event::Arousal(arousal)));
    }
    vec![
        held("i", &[RE]),
        held("ii", &[ME]),
        held("iii", &[DO, MI, SO]),
        Passage { name: "iv", events: taps, blocks: taps_end + SECOND, held: (SECOND / 2, taps_end) },
        swell,
    ]
}

fn block(i: &Instance, words: &[u32]) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0f32; BLOCK];
    let mut r = vec![0.0f32; BLOCK];
    i.render(words, &mut [&mut l[..], &mut r[..]], BLOCK);
    (l, r)
}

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

/// The passage through `i`: both of the plug-in's output channels, and the
/// least gain the output stage applied, in decibels (0 with the stage off).
fn play(i: &Instance, passage: &Passage) -> (Vec<f32>, Vec<f32>, f64) {
    i.prepare(RATE, BLOCK as u32).unwrap();
    i.activate();
    let (mut sender, state) = Sender::new();
    connect(i, &state);
    let (mut left, mut right, mut least) = (Vec::new(), Vec::new(), 1.0f64);
    for at in 0..passage.blocks {
        let mut sent = Vec::new();
        for (_, event) in passage.events.iter().filter(|(block, _)| *block == at) {
            sent.extend(sender.send(event));
        }
        let (l, r) = block(i, &sent);
        left.extend(l);
        right.extend(r);
        least = least.min(i.with_audio(|a| a.stage_gain()).unwrap_or(1.0));
    }
    (left, right, 20.0 * least.log10())
}

fn id() -> CString {
    CString::new("urn:org.melopresto/synth").unwrap()
}

/// MeloPresto Synth as the plug-in makes it.
fn synth() -> Instance {
    Instance::new(&library(), id(), no_host()).unwrap()
}

/// MeloPresto Synth with the output stage switched on or off, as the switch builds it.
fn synth_with_stage(on: bool) -> Instance {
    Instance::new_with_output_stage(&library(), id(), no_host(), on).unwrap()
}

/// The strength a 16-bit MIDI 2.0 Note On velocity carries.
fn on_the_wire(strength: f32) -> f32 {
    (strength * 65_535.0).round() / 65_535.0
}

/// The passage in MeloPresto Jammer's in-app synthesizer: the Kernel's
/// sound-production component, Pipes at the whole master gain, in free
/// play, told what the words tell the plug-in, block for block.
fn in_app(passage: &Passage) -> (Vec<f32>, Vec<f32>) {
    let mut e = ModalEngine::from_library_text(&library()).unwrap();
    e.set_instrument("Pipes").unwrap();
    e.set_sample_rate(RATE as f32).unwrap();
    e.set_master(WHOLE_MASTER_GAIN).unwrap();
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for at in 0..passage.blocks {
        for (_, event) in passage.events.iter().filter(|(block, _)| *block == at) {
            match *event {
                Event::On((n_per, n_gen), strength, _) => {
                    e.note_on_2032_auto(melo_api::dtf0_note_for_period_generator(n_per, n_gen).unwrap(), on_the_wire(strength)).unwrap();
                }
                Event::Off((n_per, n_gen), _) => {
                    e.note_off_2032_auto(melo_api::dtf0_note_for_period_generator(n_per, n_gen).unwrap()).unwrap();
                }
                Event::Arousal(arousal) => {
                    e.set_arousal(arousal).unwrap();
                    e.set_blue_axis(0.0).unwrap();
                    e.set_motion_vibrato_intensity(0.0).unwrap();
                    e.set_tremolo_intensity(0.0).unwrap();
                }
            }
        }
        let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        e.render_stereo(&mut l, &mut r);
        left.extend(l);
        right.extend(r);
    }
    (left, right)
}

/// The first sample at which `a` and `b` are not the same bits.
fn first_difference(a: &[f32], b: &[f32]) -> Option<(usize, f32, f32)> {
    assert_eq!(a.len(), b.len());
    (0..a.len()).find(|&k| a[k].to_bits() != b[k].to_bits()).map(|k| (k, a[k], b[k]))
}

fn decibels(ratio: f64) -> f64 {
    10.0 * ratio.log10()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |peak, v| peak.max(v.abs()))
}

/// Samples at or beyond ±0.999, over both channels.
fn clipped(l: &[f32], r: &[f32]) -> usize {
    l.iter().chain(r).filter(|v| v.abs() >= 0.999).count()
}

#[test]
fn no_passage_passes_the_ceiling() {
    for passage in passages() {
        let (l, r, least) = play(&synth(), &passage);
        let (top, over) = (peak(&l).max(peak(&r)), clipped(&l, &r));
        eprintln!("PASSAGE {}: peak {top:.4}, samples at or beyond 0.999: {over}, least gain {least:.1} dB", passage.name);
        assert!(top <= CEILING, "passage {}: peak {top}, {over} samples at or beyond 0.999", passage.name);
        assert!(top > 0.05, "passage {} sounds: peak {top}", passage.name);
    }
}

/// The figures of the option acted on (F of the level options): each held
/// passage is held at the ceiling by a lowered gain; the taps are untouched.
#[test]
fn the_passages_are_the_level_options_figures() {
    assert!(OUTPUT_STAGE, "the stage is switched on");
    assert_eq!((STAGE_CEILING, STAGE_RELEASE_SECONDS, SYNTH_STAGE_GAIN, MASTER_GAIN), (CEILING, 0.2, 8.0, WHOLE_MASTER_GAIN));
    assert_eq!(synth_engine_gain(MASTER_GAIN, true), 0.375);
    assert_eq!(synth_engine_gain(MASTER_GAIN, false), 3.0);
    let figures = [("i", 0.950, -3.9), ("ii", 0.950, -7.2), ("iii", 0.950, -12.4), ("iv", 0.183, 0.0), ("v", 0.950, -6.5)];
    for (passage, (name, peak_wanted, least_wanted)) in passages().iter().zip(figures) {
        assert_eq!(passage.name, name);
        let (l, r, _) = play(&synth(), passage);
        let top = peak(&l).max(peak(&r));
        assert!((top - peak_wanted).abs() < 0.0006, "passage {name}: peak {top}, the figure {peak_wanted}");
        // The least gain applied to any sample: the staged sample over the unlimited one, wherever
        // the unlimited one is beyond the ceiling (the left channel; the two are the same here).
        let (u, _) = unlimited(passage);
        let least = l.iter().zip(&u).filter(|(_, u)| u.abs() > CEILING).map(|(y, u)| f64::from(y / u)).fold(1.0f64, f64::min);
        let least = 20.0 * least.log10();
        eprintln!("FIGURES passage {name}: peak {top:.3}, least gain {least:.1} dB");
        assert!((least - least_wanted).abs() < 0.06, "passage {name}: least gain {least:.2} dB, the figure {least_wanted}");
    }
}

/// The passage unlimited, at the whole master gain: the engine at the staged
/// share of the master gain, where its own clip never acts, times the
/// stage's own gain (a power of two, so exact).
fn unlimited(passage: &Passage) -> (Vec<f32>, Vec<f32>) {
    let i = synth_with_stage(false);
    i.with_audio(|a| a.synth.set_master_gain(synth_engine_gain(MASTER_GAIN, true))).unwrap();
    let (l, r, _) = play(&i, passage);
    assert!(peak(&l).max(peak(&r)) < 0.999, "the reference is not clipped: {}", peak(&l));
    (l.iter().map(|v| v * SYNTH_STAGE_GAIN).collect(), r.iter().map(|v| v * SYNTH_STAGE_GAIN).collect())
}

/// The switch off is the output as it was before the stage, sample for
/// sample: the in-app synthesizer's render at the whole master gain, its own
/// clip at ±1 and all, rendered on the same computer (that comparison holds
/// on every platform). The counts of clipped samples are those measured
/// before the stage existed (row A of the level options), on macOS on Apple
/// silicon, where they are held exactly; another platform's mathematics
/// library differs in the last bit of a sample here and there, which moves a
/// sample across the count's threshold (passage v counted 38,019 on Linux),
/// so there each count is held within a thousandth of the figure.
#[test]
fn with_the_stage_switched_off_each_passage_is_the_in_app_synthesizers_render() {
    let clipped_before: [usize; 5] = [33_720, 127_255, 102_766, 0, 38_018];
    for (passage, wanted) in passages().iter().zip(clipped_before) {
        let (l, r, least) = play(&synth_with_stage(false), passage);
        let (a, b) = in_app(passage);
        assert_eq!(first_difference(&l, &a), None, "passage {}, left", passage.name);
        assert_eq!(first_difference(&r, &b), None, "passage {}, right", passage.name);
        let counted = clipped(&l, &r);
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            assert_eq!(counted, wanted, "passage {}", passage.name);
        } else {
            assert!(counted.abs_diff(wanted) * 1000 <= wanted, "passage {}: {counted} clipped samples, the figure {wanted}", passage.name);
        }
        assert_eq!(least, 0.0);
    }
}

/// Below the ceiling, with the gain at 1, the staged output is the engine's
/// render at the whole master gain, bit for bit: the engine runs at 3/8 and
/// the stage multiplies by 8, a power of two, so the two roundings agree.
/// The taps (passage iv) never reach the ceiling: their peaks are as before.
#[test]
fn below_the_ceiling_the_output_is_the_render_at_the_whole_master_gain_bit_for_bit() {
    let taps = &passages()[3];
    let (l, r, least) = play(&synth_with_stage(true), taps);
    let (l_off, r_off, _) = play(&synth_with_stage(false), taps);
    let (a, b) = in_app(taps);
    assert_eq!(least, 0.0, "the stage never lowered the gain");
    assert_eq!(first_difference(&l, &l_off), None);
    assert_eq!(first_difference(&r, &r_off), None);
    assert_eq!(first_difference(&l, &a), None);
    assert_eq!(first_difference(&r, &b), None);
    // The eight taps at strength 0.9 and the eight at 0.4, by their peaks.
    let half = BLOCK * (SECOND / 2 + 8 * SECOND / 2);
    let (firm, soft) = (peak(&l[..half]).max(peak(&r[..half])), peak(&l[half..]).max(peak(&r[half..])));
    eprintln!("TAPS: peak {firm:.4} at strength 0.9, {soft:.4} at strength 0.4");
    assert!((firm - 0.183).abs() < 0.0006 && (soft - 0.083).abs() < 0.0006, "{firm} {soft}");
}

/// A held note keeps its waveform under the limiter: over the last second of
/// the hold, the unlimited render scaled to the staged output by a
/// least-squares fit leaves at most about -30 dB of the staged signal.
#[test]
fn a_held_notes_waveform_under_the_limiter_differs_from_the_unlimited_one_by_about_minus_thirty_decibels() {
    let all = passages();
    for (index, at_most) in [(0, -33.0), (1, -33.0), (4, -30.0)] {
        let passage = &all[index];
        let (y, _, _) = play(&synth_with_stage(true), passage);
        let (u, _) = unlimited(passage);
        let window = BLOCK * (passage.held.1 - SECOND)..BLOCK * passage.held.1;
        let (y, u) = (&y[window.clone()], &u[window]);
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, z)| f64::from(*x) * f64::from(*z)).sum::<f64>();
        let scale = dot(y, u) / dot(u, u);
        let left_over: f64 = y.iter().zip(u).map(|(x, z)| (f64::from(*x) - scale * f64::from(*z)).powi(2)).sum();
        let figure = decibels(left_over / dot(y, y));
        eprintln!("WAVEFORM passage {}: what the limiter changes is {figure:.1} dB below the staged signal", passage.name);
        assert!(figure <= at_most, "passage {}: {figure:.1} dB", passage.name);
    }
}

/// The audio thread's part asks for no memory while the stage limits.
#[test]
fn a_block_under_the_limiter_asks_for_no_memory() {
    let i = synth();
    i.prepare(RATE, BLOCK as u32).unwrap();
    i.activate();
    let (mut sender, state) = Sender::new();
    connect(&i, &state);
    let mut sent = Vec::new();
    for (k, place) in [DO, MI, SO].iter().enumerate() {
        sent.extend(sender.send(&Event::On(*place, 0.9, k as u64 + 1)));
    }
    block(&i, &sent);
    for _ in 0..2 * SECOND {
        block(&i, &[]);
    }
    assert!(i.with_audio(|a| a.stage_gain()).unwrap() < 0.9, "the stage is limiting");
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    ARMED.with(|a| a.set(true));
    let before = ALLOCS.load(Ordering::SeqCst);
    for _ in 0..SECOND {
        i.render(&[], &mut [&mut l[..], &mut r[..]], BLOCK);
    }
    let after = ALLOCS.load(Ordering::SeqCst);
    ARMED.with(|a| a.set(false));
    assert_eq!(after - before, 0, "the limited blocks asked for memory");
    assert!(peak(&l) > 0.9 && peak(&l) <= CEILING);
}

/// A preparation starts the stage afresh: the gain is 1 again.
#[test]
fn a_preparation_resets_the_gain() {
    let i = synth();
    let chord = &passages()[2];
    let short = Passage { name: "iii, two seconds", events: chord.events.iter().copied().filter(|(at, _)| *at < 2 * SECOND).collect(), blocks: 2 * SECOND, held: (0, 0) };
    let (_, _, least) = play(&i, &short);
    assert!(least < -6.0, "{least}");
    assert!(i.with_audio(|a| a.stage_gain()).unwrap() < 0.9);
    i.prepare(RATE, BLOCK as u32).unwrap();
    assert_eq!(i.with_audio(|a| a.stage_gain()), Some(1.0));
    assert_eq!(synth_with_stage(false).with_audio(|a| a.stage_gain()), None);
}

// --- the stage by itself ------------------------------------------------------

fn staged(stage: &mut OutputStage, left: &[f32], right: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (left.to_vec(), right.to_vec());
    stage.run(&mut l, &mut r);
    (l, r)
}

#[test]
fn no_sample_leaves_the_stage_beyond_the_ceiling_whatever_enters() {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut noise = |scale: f32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        ((state >> 40) as f32 / (1u64 << 23) as f32 - 1.0) * scale
    };
    for makeup in [1.0f32, 8.0] {
        let mut stage = OutputStage::new(makeup);
        for scale in [0.01f32, 0.5, 1.0, 3.0, 1.0e6, 1.0e30, f32::MAX] {
            let left: Vec<f32> = (0..4800).map(|_| noise(scale)).collect();
            let right: Vec<f32> = (0..4800).map(|_| noise(scale)).collect();
            let (l, r) = staged(&mut stage, &left, &right);
            assert!(l.iter().chain(&r).all(|v| v.abs() <= CEILING), "makeup {makeup}, scale {scale}");
        }
        // What is not a number, or has no bound, leaves as silence and does not move the gain.
        stage.reset();
        let (l, r) = staged(&mut stage, &[f32::NAN, f32::INFINITY, 0.1, f32::NEG_INFINITY], &[0.1, 0.1, f32::NAN, 0.1]);
        assert_eq!((l, r), (vec![0.0; 4], vec![0.0; 4]));
        assert_eq!(stage.gain(), 1.0);
    }
}

#[test]
fn below_the_ceiling_a_sample_leaves_as_it_entered_times_the_stages_own_gain() {
    for makeup in [1.0f32, 8.0] {
        let mut stage = OutputStage::new(makeup);
        let left: Vec<f32> = (0..4800).map(|k| (k as f32 * 0.37).sin() * CEILING / makeup).collect();
        let right: Vec<f32> = left.iter().map(|v| -v * 0.5).collect();
        let (l, r) = staged(&mut stage, &left, &right);
        for k in 0..left.len() {
            assert_eq!(l[k].to_bits(), (left[k] * makeup).to_bits(), "sample {k}");
            assert_eq!(r[k].to_bits(), (right[k] * makeup).to_bits(), "sample {k}");
        }
        assert_eq!(stage.gain(), 1.0);
    }
}

#[test]
fn the_gain_falls_at_once_and_rises_with_the_release_and_is_one_for_both_channels() {
    for rate in [44_100.0f64, 48_000.0, 96_000.0] {
        let mut stage = OutputStage::new(1.0);
        stage.prepare(rate);
        // One sample at twice the ceiling in the left channel alone: the gain is a half at once, for both channels.
        let (l, r) = staged(&mut stage, &[2.0 * CEILING], &[0.4]);
        assert_eq!((l[0], r[0]), (CEILING, 0.2));
        assert_eq!(stage.gain(), 0.5);
        // Then quiet: after one time constant the gain has covered 1 - 1/e of the way back to 1.
        let quiet = vec![0.1f32; (STAGE_RELEASE_SECONDS * rate) as usize];
        staged(&mut stage, &quiet, &quiet);
        let covered = (stage.gain() - 0.5) / 0.5;
        assert!((covered - (1.0 - (-1.0f64).exp())).abs() < 1.0e-3, "{rate} Hz: {covered}");
        // And within four seconds a sample leaves exactly as it entered again.
        let quiet = vec![0.1f32; (4.0 * rate) as usize];
        let (l, _) = staged(&mut stage, &quiet, &quiet);
        assert_eq!(l.last().unwrap().to_bits(), 0.1f32.to_bits(), "{rate} Hz: gain {}", stage.gain());
        // A level held above the ceiling is held at the ceiling.
        let loud = vec![3.0f32; 4800];
        let (l, _) = staged(&mut stage, &loud, &loud);
        assert!(l.iter().all(|v| *v == CEILING));
    }
}

// --- MeloPresto Singer through the same stage ---------------------------------

type Singer = melopresto_synth_aap::plugin::Instance<SingerEngine>;

/// 32 notes with no note-class (sung on Do), two octaves of A on sixteen
/// channels, at the firmest touch, at `level`; the peak of two seconds.
fn singer_peak(stage: bool, level: Option<f32>) -> (f32, f64) {
    let i: Singer = Singer::new_singer_with_output_stage(&library(), CString::new(SINGER_UNIQUE_ID).unwrap(), no_host(), stage).unwrap();
    i.prepare(RATE, BLOCK as u32).unwrap();
    i.activate();
    if let Some(level) = level {
        // The level parameter (AAP index 0), by AAP's parameter message.
        let value = (f64::from(level) * f64::from(u32::MAX)).round() as u32;
        let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        i.render(&[0x500F_007E, 0x7F00_0000, 0, value], &mut [&mut l[..], &mut r[..]], BLOCK);
        assert_eq!(i.control().level(), level);
    }
    let notes: Vec<u32> = (0..16u32).flat_map(|channel| [0x2090_457F | channel << 16, 0x2090_397F | channel << 16]).collect();
    let (mut top, mut least) = (0.0f32, 1.0f64);
    for at in 0..2 * SECOND {
        let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        i.render(if at == 0 { &notes } else { &[] }, &mut [&mut l[..], &mut r[..]], BLOCK);
        top = top.max(peak(&l)).max(peak(&r));
        least = least.min(i.with_audio(|a| a.stage_gain()).unwrap_or(1.0));
    }
    assert_eq!(i.with_audio(|a| a.synth.held_notes()), 32);
    (top, least)
}

/// MeloPresto Singer's own `tanh` keeps it within its level, 0.8 unless a
/// host raises it: the stage is in its path all the same and acts only
/// above the ceiling.
#[test]
fn the_stage_acts_on_melopresto_singer_only_above_the_ceiling() {
    let (at_default, least) = singer_peak(true, None);
    let (unstaged, _) = singer_peak(false, None);
    eprintln!("SINGER, 32 notes at the default level: peak {at_default:.4} staged, {unstaged:.4} unstaged");
    assert_eq!(at_default.to_bits(), unstaged.to_bits());
    assert!(at_default <= 0.8 && at_default > 0.7, "{at_default}");
    assert_eq!(least, 1.0, "the stage never lowered the gain at the default level");
    let (raised, least) = singer_peak(true, Some(1.0));
    let (raised_unstaged, _) = singer_peak(false, Some(1.0));
    eprintln!("SINGER, 32 notes at level 1.0: peak {raised:.4} staged (least gain {:.2} dB), {raised_unstaged:.4} unstaged", 20.0 * least.log10());
    assert!(raised_unstaged > CEILING && raised_unstaged <= 1.0, "{raised_unstaged}");
    assert!(raised <= CEILING && least < 1.0, "{raised} {least}");
}
