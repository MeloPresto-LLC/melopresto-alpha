// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloPresto Singer, the library's second plug-in, through the plug-in's own
//! `render`: the words a sender writes with `melo_api::NativeMidi2Port` (and
//! the stated state with `melo_realtime_session::melo_support_state_words`)
//! are read by the same decoder as MeloPresto Synth's, and the singer sings
//! each note at the Kernel's pitch for its lattice position, on the syllable
//! of its note-class. What is sung is held to MeloSinger's core told the
//! Kernel's pitch (the same samples), and measured on the rendered audio by
//! the gated measure of `melosinger-support`'s tests.

#[path = "../../../../audio/melosinger/support/tests/common/mod.rs"]
mod common;

use common::{cents, default_state, default_tuning, level, sung_error_cents, syntonic, LEVEL_FLOOR};
use melo_api::{DtSnapshotDto, DtTuningDto, ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto, NativeMidi2Port};
use melo_realtime_session::melo_support_state_words;
use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melo_synth_bridge::melo_synth::{SynthOp, TimedOp};
use melopresto_synth_aap::aap::*;
use melopresto_synth_aap::engine::{Control, Engine};
use melopresto_synth_aap::native::{NATIVE_DEVICE, NATIVE_GROUP, NATIVE_PITCH_BEND_RANGE};
use melopresto_synth_aap::plugin::{set_library_text, singer_voice_ready, GetAndroidAudioPluginFactory};
use melopresto_synth_aap::singer::{SingerEngine, SINGER_UNIQUE_ID, SINGER_VOICES};
use melosinger::Singer;
use melosinger_support::DEFAULT_LEVEL;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::{c_char, c_void, CString};
use std::sync::atomic::{AtomicUsize, Ordering};

/// An instance of MeloPresto Singer.
type Instance = melopresto_synth_aap::plugin::Instance<SingerEngine>;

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
const RATE: f64 = 48_000.0;

fn library() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    library_text_from_dir(&dir).expect("Sounds/library reads")
}

fn no_host() -> AndroidAudioPluginHost {
    AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None }
}

fn words(packets: Vec<Vec<u8>>) -> Vec<u32> {
    packets
        .iter()
        .flat_map(|p| p.chunks(4).map(|w| u32::from_be_bytes([w[0], w[1], w[2], w[3]])).collect::<Vec<_>>())
        .collect()
}

fn axis(blue_axis: f32) -> ExpressionSnapshotDto {
    ExpressionSnapshotDto { arousal: 0.0, blue_axis, motion_vibrato_intensity: 0.0, tremolo_intensity: 0.0 }
}

/// The sending end, as MeloPresto Jammer's hosted output is: the stated
/// state, the port that writes every later word, and each note's record from
/// the Kernel's stateless functions.
struct Sender {
    port: NativeMidi2Port,
    snapshot: DtSnapshotDto,
    expression: ExpressionSnapshotDto,
    sequence: u64,
}

impl Sender {
    fn new(snapshot: DtSnapshotDto) -> (Self, Vec<u32>) {
        let mut port = NativeMidi2Port::new(None, true, NATIVE_DEVICE, NATIVE_GROUP, NATIVE_PITCH_BEND_RANGE).unwrap();
        port.prepare(snapshot.clone()).unwrap();
        let state = melo_support_state_words(&snapshot, NATIVE_GROUP).unwrap();
        let sequence = snapshot.effective_sequence;
        (Self { port, snapshot, expression: axis(0.0), sequence }, state)
    }

    fn next(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    /// The Kernel's pitch of the note now, bent by the Blue Axis.
    fn hz(&self, n_per: i32, n_gen: i32) -> f64 {
        let pitch = melo_api::note_frequency(n_per, n_gen, &self.snapshot, &syntonic()).unwrap().frequency_hz;
        pitch * 2f64.powf(melo_api::blue_axis_bend_cents(n_gen, self.expression.blue_axis).unwrap() / 1200.0)
    }

    fn note_on(&mut self, n_per: i32, n_gen: i32, strength: f32, token: u64) -> Vec<u32> {
        let sequence = self.next();
        let event = melo_api::note_start_event(n_per, n_gen, strength, &self.expression, &self.snapshot, &syntonic(), sequence, token).unwrap();
        words(self.port.encode(event).unwrap())
    }

    fn note_off(&mut self, token: u64) -> Vec<u32> {
        let event = ExportEventDto {
            sequence: self.next(),
            kind: ExportEventKindDto::NoteEnd,
            voice_token: Some(token),
            lattice: None,
            sounding_pitch: None,
            strength: None,
            expression: None,
            snapshot_revision: self.snapshot.revision,
        };
        words(self.port.encode(event).unwrap())
    }

    fn expression(&mut self, expression: ExpressionSnapshotDto) -> Vec<u32> {
        self.expression = expression;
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

    fn tuning(&mut self, tuning: DtTuningDto) -> Vec<u32> {
        let sequence = self.next();
        let next = melo_api::captured_realtime_snapshot(self.snapshot.clone(), tuning, self.snapshot.revision + 1, sequence).unwrap();
        let out = words(self.port.update(next.clone()).unwrap());
        self.snapshot = next;
        out
    }
}

/// The strength a 16-bit MIDI 2.0 Note On velocity carries.
fn on_the_wire(strength: f32) -> f32 {
    (strength * 65_535.0).round() / 65_535.0
}

fn plug_in() -> Instance {
    let i = Instance::new_singer(&library(), CString::new(SINGER_UNIQUE_ID).unwrap(), no_host()).unwrap();
    i.prepare(RATE, BLOCK as u32).unwrap();
    i.activate();
    i
}

fn block(i: &Instance, words: &[u32]) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0f32; BLOCK];
    let mut r = vec![0.0f32; BLOCK];
    i.render(words, &mut [&mut l[..], &mut r[..]], BLOCK);
    (l, r)
}

/// The left channel of `blocks` blocks, the first given `words`; the right
/// channel is checked to be the same.
fn run(i: &Instance, words: &[u32], blocks: usize) -> Vec<f32> {
    let mut out = Vec::new();
    for k in 0..blocks {
        let (l, r) = block(i, if k == 0 { words } else { &[] });
        assert!(l.iter().zip(&r).all(|(a, b)| a.to_bits() == b.to_bits()), "the two outputs differ");
        out.extend(l);
    }
    out
}

/// Hand the stated state over in one block and wait for the native worker
/// to prepare the singer and install the port.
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

fn connected() -> (Instance, Sender) {
    let i = plug_in();
    let (s, state) = Sender::new(default_state());
    connect(&i, &state);
    (i, s)
}

/// A quick touch can start and end before the host renders its next block.
#[test]
fn a_note_started_and_ended_in_one_host_block_does_not_stay_held() {
    let (i, mut sender) = connected();
    let mut words = sender.note_on(0, 0, 0.8, 1);
    words.extend(sender.note_off(1));
    block(&i, &words);
    assert_eq!(i.with_audio(|a| a.synth.held_notes()), 0);
    let tail = run(&i, &[], 200);
    assert!(tail[tail.len() - BLOCK..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn rapid_wire_slot_reuse_preserves_the_last_start_and_its_release() {
    let (i, mut sender) = connected();
    for token in 1..=64 {
        let mut words = sender.note_on(0, 0, 0.3, token * 2);
        words.extend(sender.note_off(token * 2));
        words.extend(sender.note_on(0, 1, 0.9, token * 2 + 1));
        block(&i, &words);
        assert_eq!(i.with_audio(|a| a.synth.held_notes()), 1);
        block(&i, &sender.note_off(token * 2 + 1));
        assert_eq!(i.with_audio(|a| a.synth.held_notes()), 0);
    }
    let tail = run(&i, &[], 200);
    assert!(tail[tail.len() - BLOCK..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_plain_midi_note_started_and_ended_in_one_block_is_released() {
    let i = plug_in();
    block(&i, &[0x2090_4564, 0x2080_4500]);
    assert_eq!(i.with_audio(|a| a.synth.held_notes()), 0);
}

/// The core told `hz` and note-class `n_gen`, as many samples as `like`.
fn core_render(core: &mut Singer, like: &[f32]) -> Vec<f32> {
    like.iter().map(|_| core.sample() * DEFAULT_LEVEL).collect()
}

fn same(a: &[f32], b: &[f32], what: &str) {
    assert_eq!(a.len(), b.len());
    if let Some(at) = (0..a.len()).find(|&k| a[k].to_bits() != b[k].to_bits()) {
        panic!("{what}: sample {at} is {} and {}", a[at], b[at]);
    }
}

#[test]
fn a_lattice_note_is_sung_at_the_kernels_pitch_on_its_syllable_through_the_wire() {
    // Do₁, Mi₀, So₀, Ti₋₁ and the Blue Note Me₀, each alone for 2.2 s.
    for (n_per, n_gen) in [(2, -2), (-1, 2), (0, -1), (-2, 3), (3, -5)] {
        let (i, mut s) = connected();
        let want = s.hz(n_per, n_gen);
        let x = run(&i, &s.note_on(n_per, n_gen, 0.7, 1), (2.2 * RATE) as usize / BLOCK + 1);
        // The same samples as the core singing that note-class at the
        // Kernel's pitch, at the strength the wire carries.
        let mut core = Singer::new(RATE);
        core.on_pitch(0, want, n_gen, on_the_wire(0.7)).unwrap();
        same(&x, &core_render(&mut core, &x), &format!("({n_per}, {n_gen})"));
        let error = sung_error_cents(&x, want, 1.0).unwrap_or_else(|why| panic!("({n_per}, {n_gen}) at {want:.3} Hz: {why}"));
        eprintln!("WIRE ({n_per}, {n_gen}) {want:.3} Hz: sung {error:+.3} cents from the Kernel's pitch");
        // Its end: the release, then silence.
        run(&i, &s.note_off(1), 20);
        assert!(run(&i, &[], 4).iter().all(|v| *v == 0.0), "({n_per}, {n_gen}) is stuck");
        assert_eq!(i.native().refused_blocks.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn held_notes_follow_a_key_change_and_the_blue_axis_and_no_other_note_moves() {
    let (i, mut s) = connected();
    let mut core = Singer::new(RATE);
    let notes = [(1u64, 0, -1), (2, 3, -5), (3, 2, -2)];
    let mut words = Vec::new();
    for (token, n_per, n_gen) in notes {
        core.on_pitch(token as i32, s.hz(n_per, n_gen), n_gen, on_the_wire(0.6)).unwrap();
        words.extend(s.note_on(n_per, n_gen, 0.6, token));
    }
    let x = run(&i, &words, 40);
    same(&x, &core_render(&mut core, &x), "three notes");
    // The Blue Axis to its top: only Me₀ (note-class -5) is told a new pitch.
    let words = s.expression(axis(1.0));
    core.set_pitch(2, s.hz(3, -5)).unwrap();
    let x = run(&i, &words, 40);
    same(&x, &core_render(&mut core, &x), "after the Blue Axis moved");
    // A key change up a major second: every held note follows.
    let reference_tone_hz = melo_api::transposed_reference_pitch(-1, 2, &s.snapshot, &syntonic()).unwrap();
    let words = s.tuning(DtTuningDto { reference_tone_hz, ..default_tuning() });
    for (token, n_per, n_gen) in notes {
        core.set_pitch(token as i32, s.hz(n_per, n_gen)).unwrap();
    }
    let x = run(&i, &words, 60);
    same(&x, &core_render(&mut core, &x), "after the key change");
    assert!(level(&x) > LEVEL_FLOOR);
    assert_eq!(i.with_audio(|a| a.synth.held_notes()), 3);
    assert_eq!(i.with_audio(|a| a.synth.singer().unwrap().state().tuning.reference_tone_hz), reference_tone_hz);
}

#[test]
fn a_state_that_cannot_be_read_is_refused_whole_and_nothing_sounds_until_a_whole_state_arrives() {
    let i = plug_in();
    let (mut s, state) = Sender::new(default_state());
    let unreadable = words(
        melo_api::sysex8_encode_bytes(b"MeloPresto state 1\n{not a state", NATIVE_GROUP, melo_realtime_session::MELO_SUPPORT_STATE_STREAM).unwrap(),
    );
    let mut first = unreadable.clone();
    first.extend(s.note_on(1, -2, 0.7, 1));
    let mut x = run(&i, &first, 1);
    for _ in 0..1000 {
        if i.native().refused_states.load(Ordering::Relaxed) >= 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(i.native().refused_states.load(Ordering::Relaxed), 1);
    x.extend(run(&i, &s.note_on(0, 2, 0.7, 2), 20));
    assert!(x.iter().all(|v| *v == 0.0), "a note sounded under no stated state");
    assert_eq!(i.with_audio(|a| a.synth.held_notes()), 0);
    assert!(i.native().words_without_a_state.load(Ordering::Relaxed) > 0);
    // A whole state: the next note is sung.
    let (mut s2, state2) = Sender::new(DtSnapshotDto { revision: 7, ..default_state() });
    let _ = state;
    connect(&i, &state2);
    let x = run(&i, &s2.note_on(1, -2, 0.7, 1), 20);
    assert!(level(&x) > LEVEL_FLOOR, "nothing is sung after a whole state");
    // A state of a temperament the library does not hold the definition of
    // is refused by the singer itself (the 11-limit syntonic state is held).
    let before = i.native().refused_states.load(Ordering::Relaxed);
    let mut other = default_state();
    other.definition.canonical_mapping = "[[1,0,0,0,0],[0,1,0,0,0]]".into();
    if let Ok(state) = melo_support_state_words(&other, NATIVE_GROUP) {
        std::thread::sleep(std::time::Duration::from_millis(60));
        run(&i, &state, 1);
        for _ in 0..1000 {
            if i.native().refused_states.load(Ordering::Relaxed) > before {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(i.native().refused_states.load(Ordering::Relaxed), before + 1, "a state of another definition was taken");
    }
}

#[test]
fn thirty_two_notes_are_sung_and_the_thirty_third_is_not() {
    assert_eq!(SINGER_VOICES, 32);
    let (i, mut s) = connected();
    // 33 places inside MeloSinger's range.
    let places: Vec<(i32, i32)> = (-16..=16)
        .map(|n_gen| ((-12..12).find(|p| melo_api::note_frequency(*p, n_gen, &default_state(), &syntonic()).is_ok_and(|f| f.frequency_hz >= 293.0)).unwrap(), n_gen))
        .collect();
    let mut words = Vec::new();
    for (k, (n_per, n_gen)) in places.iter().enumerate().take(32) {
        words.extend(s.note_on(*n_per, *n_gen, 0.5, k as u64 + 1));
    }
    run(&i, &words, 40);
    assert_eq!(i.with_audio(|a| a.synth.held_notes()), 32);
    let before = run(&i, &[], 1);
    assert!(level(&before) > LEVEL_FLOOR);
    // The 33rd is refused by the singer: nothing changes, nothing is stolen.
    let refused = i.with_audio(|a| a.synth.singer().unwrap().refused());
    run(&i, &s.note_on(places[32].0, places[32].1, 0.5, 33), 10);
    assert_eq!(i.with_audio(|a| (a.synth.held_notes(), a.synth.singer().unwrap().refused())), (32, refused + 1));
    // Its end costs nothing, and every one of the 32 ends: nothing is stuck.
    let mut words = s.note_off(33);
    for token in 1..=32u64 {
        words.extend(s.note_off(token));
    }
    run(&i, &words, 40);
    assert_eq!(i.with_audio(|a| a.synth.held_notes()), 0);
    assert!(run(&i, &[], 2).iter().all(|v| *v == 0.0), "a note is stuck");
    // With voices free the next note is sung.
    assert!(level(&run(&i, &s.note_on(places[32].0, places[32].1, 0.5, 34), 20)) > LEVEL_FLOOR);
}

#[test]
fn a_note_with_no_note_class_is_sung_on_do_at_the_pitch_its_words_give() {
    // A host that sends plain MIDI and never states a state: MIDI 1.0 Note On
    // for key 69 (440 Hz) and key 60, and MIDI 2.0 Note On with a pitch
    // attribute. The VST3 instrument sings a note with no note-class on its
    // fallback syllable, Do; so does MeloPresto Singer.
    // Key 79.5 as a MIDI 2.0 pitch attribute (7 bits of key, 9 of fraction).
    let pitch79_5: u32 = (79 << 9) | 256;
    for (words, hz) in [
        (vec![0x2090_4564u32], 440.0),
        (vec![0x2090_3C64], 440.0 * 2f64.powf(-9.0 / 12.0)),
        (vec![0x4090_4503, (0xC000 << 16) | pitch79_5], 440.0 * 2f64.powf(10.5 / 12.0)),
    ] {
        let i = plug_in();
        let mut x = run(&i, &words, 1);
        let started = i.with_audio(|a| a.last_ops().to_vec());
        x.extend(run(&i, &[], (2.2 * RATE) as usize / BLOCK));
        let Some(SynthOp::NoteStart { frequency_hz, strength, .. }) = started.first().map(|op| op.op) else {
            panic!("no note by pitch in {started:?}");
        };
        assert!(cents(frequency_hz, hz).abs() < 0.01, "the words give {frequency_hz} Hz, not {hz}");
        let mut core = Singer::new(RATE);
        core.on_pitch(0, frequency_hz, melosinger::singer_default_class(), strength).unwrap();
        same(&x, &core_render(&mut core, &x), "a note by pitch");
        assert_eq!(melo_api::canonical_note_class_name(melosinger::singer_default_class()).unwrap(), "Do");
        sung_error_cents(&x, frequency_hz, 1.0).unwrap();
    }
}

#[test]
fn each_operation_is_applied_at_its_sample_offset() {
    // The engine alone: a note start 100 frames into a block of 256, its end
    // 40 frames into the next. The note begins exactly there.
    let (mut engine, _control) = SingerEngine::new(&library()).unwrap();
    engine.prepare(RATE, BLOCK as u32).unwrap();
    let (mut l, mut r) = (vec![1.0f32; BLOCK], vec![1.0f32; BLOCK]);
    let start = TimedOp { sample_offset: 100, op: SynthOp::NoteStart { voice: 5, frequency_hz: 330.0, strength: 0.7 } };
    assert!(engine.render(&[start], &mut l, &mut r, BLOCK));
    let mut core = Singer::new(RATE);
    let mut want = vec![0.0f32; 100];
    core.on_pitch(0, 330.0, -2, 0.7).unwrap();
    want.extend((100..BLOCK).map(|_| core.sample() * DEFAULT_LEVEL));
    same(&l, &want, "the block of the start");
    same(&r, &want, "its right channel");
    // Operations of one offset keep the sender's order: the end of the old
    // note, then the start of the new one under the same voice.
    let ops = [
        TimedOp { sample_offset: 40, op: SynthOp::NoteEnd { voice: 5 } },
        TimedOp { sample_offset: 40, op: SynthOp::NoteStart { voice: 5, frequency_hz: 440.0, strength: 0.7 } },
    ];
    assert!(engine.render(&ops, &mut l, &mut r, BLOCK));
    let mut want: Vec<f32> = (0..40).map(|_| core.sample() * DEFAULT_LEVEL).collect();
    core.off(0, 0);
    core.on_pitch(1, 440.0, -2, 0.7).unwrap();
    want.extend((40..BLOCK).map(|_| core.sample() * DEFAULT_LEVEL));
    same(&l, &want, "the block of the end and the new start");
    assert_eq!(engine.held_notes(), 1);
}

#[test]
fn the_level_is_the_state_and_the_parameter_and_starts_at_the_vst3_wrappers_volume() {
    let i = plug_in();
    assert_eq!(DEFAULT_LEVEL, 0.8);
    assert_eq!(i.control().level(), 0.8);
    assert_eq!(i.control().state_bytes(), 0.8f32.to_le_bytes());
    // A state of another level is taken at the next block; any other is refused whole.
    assert!(Control::state_apply(i.control(), &0.4f32.to_le_bytes()).is_ok());
    for bad in [&[0u8; 3][..], &[0u8; 5], &2.0f32.to_le_bytes(), &f32::NAN.to_le_bytes(), &(-0.1f32).to_le_bytes()] {
        assert!(Control::state_apply(i.control(), bad).is_err(), "{bad:?}");
    }
    assert_eq!(i.control().state_bytes(), 0.4f32.to_le_bytes());
    let x = run(&i, &[0x2090_4564], 40);
    let mut core = Singer::new(RATE);
    core.on_pitch(0, 440.0, -2, 100.0 / 127.0).unwrap();
    let want: Vec<f32> = x.iter().map(|_| core.sample() * 0.4).collect();
    same(&x, &want, "at the level of the state");
    // The parameter (AAP index 0, by AAP's parameter message): level 1.
    let x = run(&i, &[0x500F_007E, 0x7F00_0000, 0, 0xFFFF_FFFF], 4);
    let want: Vec<f32> = x.iter().map(|_| core.sample() * 1.0).collect();
    same(&x, &want, "at the level of the parameter");
    assert_eq!(i.control().level(), 1.0);
    // No presets.
    assert!(Control::request_preset(i.control(), 0).is_err());
}

#[test]
fn process_asks_for_no_memory_for_the_singer() {
    let (i, mut s) = connected();
    // Made before the count: the words of a performance.
    let fifth = melo_api::transposed_reference_pitch(0, 1, &s.snapshot, &syntonic()).unwrap();
    let mut blocks: Vec<Vec<u32>> = Vec::new();
    for round in 0..40u64 {
        let mut words = s.note_on(1, -2, 0.7, 1 + round * 4);
        words.extend(s.note_on(3, -5, 0.6, 2 + round * 4));
        blocks.push(words);
        blocks.push(s.expression(axis((round as f32 * 0.3).sin())));
        if round % 10 == 9 {
            blocks.push(s.tuning(DtTuningDto { reference_tone_hz: if round % 20 == 9 { fifth } else { default_tuning().reference_tone_hz }, ..default_tuning() }));
        }
        let mut words = s.note_off(1 + round * 4);
        words.extend(s.note_off(2 + round * 4));
        blocks.push(words);
    }
    blocks.push(vec![0x2090_4564]);
    let (mut l, mut r) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let mut energy = 0.0f32;
    ALLOCS.store(0, Ordering::Relaxed);
    ARMED.with(|a| a.set(true));
    for words in &blocks {
        for k in 0..6 {
            i.render(if k == 0 { words } else { &[] }, &mut [&mut l[..], &mut r[..]], BLOCK);
            energy += l.iter().map(|v| v.abs()).sum::<f32>();
        }
    }
    ARMED.with(|a| a.set(false));
    assert!(energy > 100.0, "nothing was sung: {energy}");
    assert_eq!(ALLOCS.load(Ordering::Relaxed), 0, "process asked for memory");
    assert_eq!(i.native().refused_blocks.load(Ordering::Relaxed), 0);
}

#[test]
fn the_voices_pages_are_read_when_a_singer_instance_is_made_and_never_again() {
    let _ = plug_in();
    let first = singer_voice_ready();
    let _ = plug_in();
    assert_eq!(singer_voice_ready(), first, "the voice was read again");
    assert_eq!(melosinger_support::voice_bytes(), 44_101_824);
}

/// The C entry points give a Singer for its id and a Synth for the other,
/// from one factory, and refuse any other id.
#[test]
fn one_factory_makes_either_plug_in_by_its_id() {
    set_library_text(library());
    let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
    let mut host = no_host();
    let singer = (factory.instantiate)(factory, b"urn:org.melopresto/singer\0".as_ptr() as *const c_char, &mut host);
    let synth = (factory.instantiate)(factory, b"urn:org.melopresto/synth\0".as_ptr() as *const c_char, &mut host);
    let neither = (factory.instantiate)(factory, b"urn:org.melopresto/other\0".as_ptr() as *const c_char, &mut host);
    assert!(!singer.is_null() && !synth.is_null() && neither.is_null());
    use melopresto_synth_aap::plugin::{instance_for_tests, singer_for_tests};
    assert!(singer_for_tests(singer).is_some() && instance_for_tests(singer).is_none());
    assert!(instance_for_tests(synth).is_some() && singer_for_tests(synth).is_none());
    // The Singer states no presets and a state of four bytes.
    let presets = (unsafe { &*singer }.get_extension)(singer, b"urn://androidaudioplugin.org/extensions/presets/v4\0".as_ptr() as *const c_char) as *mut aap_presets_extension_t;
    assert_eq!((unsafe { &*presets }.get_preset_count)(presets, singer), 0);
    let state = (unsafe { &*singer }.get_extension)(singer, b"urn://androidaudioplugin.org/extensions/state/v4\0".as_ptr() as *const c_char) as *mut aap_state_extension_t;
    let e = unsafe { &*state };
    assert_eq!((e.get_state_size)(state, singer), 4);
    let mut bytes = [0u8; 4];
    let mut record = aap_state_t { data: bytes.as_mut_ptr() as *mut c_void, data_size: 4 };
    (e.get_state)(state, singer, &mut record);
    assert_eq!((record.data_size, f32::from_le_bytes(bytes)), (4, 0.8));
    (factory.release)(factory, singer);
    (factory.release)(factory, synth);
}

/// The metadata lists both plug-ins in one service, each naming the one
/// library, and the Singer's one parameter and two extensions.
#[test]
fn the_metadata_lists_melopresto_singer_beside_melopresto_synth() {
    let synth = melopresto_synth_aap::plugin::configured_synth(&library(), false).unwrap();
    let xml = melopresto_synth_aap::metadata::aap_metadata_xml(&synth, "0.1.0");
    assert_eq!(xml.matches("<plugin ").count(), 2);
    assert_eq!(xml.matches("library=\"libmelopresto_synth_aap.so\"").count(), 2);
    let singer = &xml[xml.find("name=\"MeloPresto Singer\"").expect("MeloPresto Singer is listed")..];
    assert!(singer.contains("unique-id=\"urn:org.melopresto/singer\""));
    assert!(singer.contains("category=\"Instrument\""));
    assert!(singer.contains("urn://androidaudioplugin.org/extensions/midi2/v3"));
    assert!(singer.contains("urn://androidaudioplugin.org/extensions/state/v4"));
    assert!(!singer.contains("presets"));
    assert!(singer.contains("<port direction=\"input\" content=\"midi2\" name=\"MIDI In\" />"));
    assert_eq!(singer.matches("<port direction=\"output\" content=\"audio\"").count(), 2);
    assert!(singer.contains("<parameter id=\"0\" name=\"Level\" minimum=\"0\" maximum=\"1\" default=\"0.8\" />"));
    assert_eq!(singer.matches("<parameter ").count(), 1);
    assert_eq!(melopresto_synth_aap::metadata::singer_params().len(), 1);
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

fn wait_for_state(i: &Instance, revision: u64) -> bool {
    for _ in 0..1000 {
        if i.with_audio(|a| a.native_state().map(|s| s.revision)) == Some(revision) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    false
}

/// As for MeloPresto Synth (`aap_native.rs`): a panic in the native worker while it prepares a stated
/// state refuses that state and leaves the worker running; the next whole state is prepared.
#[test]
fn a_panic_while_the_worker_prepares_a_state_refuses_it_and_the_worker_goes_on() {
    let i = plug_in();
    let (_, state) = Sender::new(default_state());
    i.arm_fault_for_tests(melopresto_synth_aap::plugin::test_faults::PANIC_IN_WORKER);
    block(&i, &state);
    assert!(wait_for_refusals(&i, 1), "the state prepared in the panic was not refused");
    std::thread::sleep(std::time::Duration::from_millis(60));
    let (_, again) = Sender::new(DtSnapshotDto { revision: 9, ..default_state() });
    block(&i, &again);
    assert!(wait_for_state(&i, 9), "the worker ended with the panic");
}

/// As for MeloPresto Synth: a panic in the native worker while it holds the audio side (notes ended,
/// the singer prepared from the new state, the new port not installed) leaves the audio side silent,
/// MeloPresto Support's notes and notes by pitch alike, until the next whole state is prepared; then
/// it sings again.
#[test]
fn a_panic_while_the_worker_holds_the_audio_side_leaves_it_silent_until_the_next_whole_state() {
    let (i, mut s) = connected();
    assert!(level(&run(&i, &s.note_on(1, -2, 0.9, 1), 20)) > LEVEL_FLOOR, "the note is sung before the panic");
    run(&i, &s.note_off(1), 20);
    i.arm_fault_for_tests(melopresto_synth_aap::plugin::test_faults::PANIC_IN_WORKER_HOLDING_AUDIO);
    let (mut s9, nine) = Sender::new(DtSnapshotDto { revision: 9, ..default_state() });
    block(&i, &nine);
    assert!(wait_for_refusals(&i, 1), "the state prepared in the panic was not refused");
    assert!(!i.with_audio(|a| a.native_ready()), "a port was left installed beside a singer prepared from another state");
    let mut sounded = false;
    for token in 2..6u64 {
        for words in [s9.note_on(1, -2, 0.9, token), s.note_on(0, 2, 0.9, token), vec![0x2090_3C64]] {
            let (l, r) = block(&i, &words);
            sounded |= l.iter().chain(r.iter()).any(|v| v.abs() > 1e-6);
        }
    }
    assert!(!sounded, "the half-replaced audio side sounded after the panic");
    let (mut s10, ten) = Sender::new(DtSnapshotDto { revision: 10, ..default_state() });
    block(&i, &ten);
    assert!(wait_for_state(&i, 10), "the next whole state was not prepared");
    assert!(level(&run(&i, &s10.note_on(1, -2, 0.9, 7), 20)) > LEVEL_FLOOR, "the next whole state did not sing again");
}
