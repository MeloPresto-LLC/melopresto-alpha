// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Parity of MeloPresto Synth with the in-app synthesizer of MeloPresto
//! Jammer. MeloPresto Jammer drives the Kernel's sound-production component
//! (`ModalEngine`) directly: it loads the library, sounds "Pipes", sets the
//! master gain to 3.0, prepares a stated tuning state, starts each note by
//! its 2032 note, moves the Blue Axis, arousal, motion vibrato and tremolo
//! with the motion of the phone, and changes key by moving the Reference
//! Pitch. MeloPresto Synth receives the same as operations: the stated
//! tuning state at preparation, each note's lattice position, the tuning
//! after a key change, and the four motion values. The two must sound the
//! same: the same pitch within 0.01 cent, and the same samples within the
//! tolerance stated in `SAMPLE_TOLERANCE`.

use melo_api::{DtTuningDto, ModalEngine};
use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melo_synth_bridge::melo_synth::registry::{
    PARAM_AROUSAL, PARAM_BLUE_AXIS, PARAM_GENERATOR_CENTS, PARAM_INSTRUMENT,
};
use melo_synth_bridge::melo_synth::{MeloSynth, SynthOp, TimedOp};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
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

const SR: f32 = 48_000.0;
const BLOCK: usize = 512;
/// MeloPresto Jammer's master gain (`JAMMER_MASTER_GAIN` in its engine).
const JAMMER_MASTER_GAIN: f32 = 3.0;
/// The largest difference between two samples that counts as the same
/// sample. Both sides run the same component with the same calls, so the
/// output is expected to be identical; the tolerance is one step of a
/// 24-bit sample at full scale (2^-23), far below anything audible and far
/// above a floating-point rounding difference, so that a real difference in
/// the calls (a different gain, pitch or sound) fails at once.
const SAMPLE_TOLERANCE: f32 = 1.0 / 8_388_608.0;

fn library() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    library_text_from_dir(&dir).expect("Sounds/library reads")
}

fn stated_state() -> melo_api::DtSnapshotDto {
    melo_api::syntonic_realtime_snapshot(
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
    .expect("stated state")
}

/// MeloPresto Jammer's in-app synthesizer, set up as its engine sets it up.
fn in_app(sound: &str) -> ModalEngine {
    let mut engine = ModalEngine::from_library_text(&library()).expect("engine");
    engine.set_instrument(sound).expect("sound");
    engine.set_sample_rate(SR).expect("rate");
    engine.set_master(JAMMER_MASTER_GAIN).expect("master");
    melo_api::prepare_modal_realtime_snapshot(&mut engine, stated_state()).expect("prepared");
    engine
}

/// MeloPresto Synth set up as the AAP plug-in sets it up.
fn plug_in(sound: &str) -> MeloSynth {
    let mut s = MeloSynth::new(&library(), false).expect("adapter");
    s.set_master_gain(JAMMER_MASTER_GAIN).expect("master");
    let index = s
        .instrument_names()
        .iter()
        .position(|n| n == sound)
        .expect("catalog sound") as u32;
    s.select_instrument(index).expect("sound");
    s.prepare(f64::from(SR), BLOCK as u32).expect("prepare");
    s.prepare_snapshot(stated_state()).expect("prepared");
    s
}

fn at(op: SynthOp) -> TimedOp {
    TimedOp {
        sample_offset: 0,
        op,
    }
}

fn render_in_app(e: &mut ModalEngine, blocks: usize, out: &mut Vec<f32>) {
    let mut l = [0.0f32; BLOCK];
    let mut r = [0.0f32; BLOCK];
    for _ in 0..blocks {
        l.fill(0.0);
        r.fill(0.0);
        e.render_stereo(&mut l, &mut r);
        out.extend_from_slice(&l);
        out.extend_from_slice(&r);
    }
}

fn render_plug_in(s: &mut MeloSynth, ops: &[TimedOp], blocks: usize, out: &mut Vec<f32>) {
    let mut l = [0.0f32; BLOCK];
    let mut r = [0.0f32; BLOCK];
    for b in 0..blocks {
        let ops = if b == 0 { ops } else { &[] };
        s.process(ops, &mut l, &mut r, BLOCK).expect("process");
        out.extend_from_slice(&l);
        out.extend_from_slice(&r);
    }
}

fn largest_difference(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .fold(0.0f32, |m, (x, y)| m.max((x - y).abs()))
}

fn peak(a: &[f32]) -> f32 {
    a.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

/// The scripted performance: a chord of three notes, the Blue Axis and the
/// arousal moved while they are held, a key change (the Reference Pitch
/// moves by one generator), the motion vibrato and tremolo, a release.
fn compare(sound: &str) -> (f32, f32) {
    let notes: [(i32, i32); 3] = [(0, 0), (0, -4), (1, 1)];
    let mut e = in_app(sound);
    let mut s = plug_in(sound);
    let mut a = Vec::new();
    let mut b = Vec::new();
    // Start.
    let mut starts = Vec::new();
    for (voice, (n_per, n_gen)) in notes.iter().enumerate() {
        let note = melo_api::dtf0_note_for_period_generator(*n_per as i16, *n_gen as i16)
            .expect("2032 note");
        let reply = e.note_on_2032_auto(note, 0.9).expect("note on");
        let stated = s.note_frequency(*n_per, *n_gen).expect("pitch");
        let cents: f64 = 1200.0 * (stated / reply.f0_hz).log2();
        println!(
            "pitch {sound} ({n_per},{n_gen}): {stated} Hz vs {} Hz, {cents:e} cents",
            reply.f0_hz
        );
        assert!(cents.abs() < 0.01, "{sound}: {n_per},{n_gen}");
        starts.push(at(SynthOp::LatticeNoteStart {
            voice: voice as u32 + 1,
            n_per: *n_per,
            n_gen: *n_gen,
            strength: 0.9,
        }));
    }
    render_in_app(&mut e, 20, &mut a);
    render_plug_in(&mut s, &starts, 20, &mut b);
    // Motion while held.
    e.set_blue_axis(0.8).unwrap();
    e.set_arousal(0.4).unwrap();
    render_in_app(&mut e, 10, &mut a);
    render_plug_in(
        &mut s,
        &[
            at(SynthOp::Param {
                id: PARAM_BLUE_AXIS,
                plain: 0.8,
            }),
            at(SynthOp::Param {
                id: PARAM_AROUSAL,
                plain: 0.4,
            }),
        ],
        10,
        &mut b,
    );
    // Key change: the Reference Pitch moves by one generator.
    e.transpose_reference_by_lattice_interval(0, 1).unwrap();
    let tuning = e.realtime_tuning_snapshot().unwrap();
    render_in_app(&mut e, 10, &mut a);
    render_plug_in(&mut s, &[at(SynthOp::Tuning(tuning))], 10, &mut b);
    // Motion vibrato and tremolo.
    e.set_motion_vibrato_intensity(0.6).unwrap();
    e.set_tremolo_intensity(0.5).unwrap();
    render_in_app(&mut e, 10, &mut a);
    render_plug_in(
        &mut s,
        &[at(SynthOp::MotionVibrato(0.6)), at(SynthOp::Tremolo(0.5))],
        10,
        &mut b,
    );
    // Release.
    for (voice, (n_per, n_gen)) in notes.iter().enumerate() {
        let note = melo_api::dtf0_note_for_period_generator(*n_per as i16, *n_gen as i16).unwrap();
        e.note_off_2032_auto(note).unwrap();
        let _ = voice;
    }
    render_in_app(&mut e, 20, &mut a);
    let ends: Vec<_> = (1..=3)
        .map(|voice| at(SynthOp::NoteEnd { voice }))
        .collect();
    render_plug_in(&mut s, &ends, 20, &mut b);
    (largest_difference(&a, &b), peak(&a))
}

#[test]
fn melopresto_synth_sounds_as_the_in_app_synthesizer_for_every_catalog_sound() {
    let names = MeloSynth::new(&library(), false)
        .unwrap()
        .instrument_names();
    assert!(names.iter().any(|n| n == "Pipes"));
    for name in &names {
        let (difference, peak) = compare(name);
        println!("parity {name}: largest sample difference {difference:e}, peak {peak}");
        assert!(peak > 1.0e-3, "{name} sounds ({peak})");
        assert!(
            difference <= SAMPLE_TOLERANCE,
            "{name}: largest sample difference {difference}"
        );
    }
}

#[test]
fn a_lattice_note_held_through_a_key_change_follows_the_new_tuning() {
    let mut s = plug_in("Pipes");
    let mut l = [0.0f32; BLOCK];
    let mut r = [0.0f32; BLOCK];
    s.process(
        &[at(SynthOp::LatticeNoteStart {
            voice: 9,
            n_per: 0,
            n_gen: 1,
            strength: 0.9,
        })],
        &mut l,
        &mut r,
        BLOCK,
    )
    .unwrap();
    let before = s.note_frequency(0, 1).unwrap();
    let mut e = in_app("Pipes");
    e.transpose_reference_by_lattice_interval(0, 1).unwrap();
    let tuning = e.realtime_tuning_snapshot().unwrap();
    s.process(&[at(SynthOp::Tuning(tuning))], &mut l, &mut r, BLOCK)
        .unwrap();
    let after = s.note_frequency(0, 1).unwrap();
    assert!(
        (1200.0 * (after / before).log2() - 696.578).abs() < 0.05,
        "{before} -> {after}"
    );
}

#[test]
fn lattice_notes_tuning_and_motion_do_not_allocate_after_prepare() {
    let mut s = plug_in("Pipes");
    let mut e = in_app("Pipes");
    e.transpose_reference_by_lattice_interval(0, 1).unwrap();
    let tuning = e.realtime_tuning_snapshot().unwrap();
    let mut l = [0.0f32; BLOCK];
    let mut r = [0.0f32; BLOCK];
    s.process(&[], &mut l, &mut r, BLOCK).unwrap();
    let mut ops = Vec::new();
    for voice in 0..20u32 {
        ops.push(TimedOp {
            sample_offset: voice * 10,
            op: SynthOp::LatticeNoteStart {
                voice,
                n_per: (voice % 3) as i32 - 1,
                n_gen: (voice % 9) as i32 - 4,
                strength: 0.8,
            },
        });
    }
    ops.push(TimedOp {
        sample_offset: 300,
        op: SynthOp::Tuning(tuning),
    });
    ops.push(TimedOp {
        sample_offset: 301,
        op: SynthOp::MotionVibrato(0.3),
    });
    ops.push(TimedOp {
        sample_offset: 302,
        op: SynthOp::Tremolo(0.3),
    });
    ops.push(TimedOp {
        sample_offset: 303,
        op: SynthOp::Param {
            id: PARAM_BLUE_AXIS,
            plain: -0.7,
        },
    });
    for voice in 0..20u32 {
        ops.push(TimedOp {
            sample_offset: 400 + voice,
            op: SynthOp::NoteEnd { voice },
        });
    }
    ALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    s.process(&ops, &mut l, &mut r, BLOCK).unwrap();
    for _ in 0..4 {
        s.process(&[], &mut l, &mut r, BLOCK).unwrap();
    }
    ARMED.with(|a| a.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
}

#[test]
fn the_last_tuning_is_kept_when_another_sound_is_chosen() {
    let mut s = plug_in("Pipes");
    let mut e = in_app("Pipes");
    e.transpose_reference_by_lattice_interval(0, 1).unwrap();
    let tuning = e.realtime_tuning_snapshot().unwrap();
    let mut l = [0.0f32; BLOCK];
    let mut r = [0.0f32; BLOCK];
    s.process(&[at(SynthOp::Tuning(tuning))], &mut l, &mut r, BLOCK)
        .unwrap();
    let tuned = s.note_frequency(0, 0).unwrap();
    // Chosen between blocks, prepared off the audio thread, adopted at a block.
    let capiano = s
        .instrument_names()
        .iter()
        .position(|n| n == "Capiano")
        .unwrap() as u32;
    s.request_instrument(capiano).unwrap();
    s.process(&[], &mut l, &mut r, BLOCK).unwrap();
    assert!(
        (1200.0 * (s.note_frequency(0, 0).unwrap() / tuned).log2()).abs() < 0.01,
        "after an adopted sound"
    );
    // Chosen at once, off the audio thread.
    let pipes = s
        .instrument_names()
        .iter()
        .position(|n| n == "Pipes")
        .unwrap() as u32;
    s.select_instrument(pipes).unwrap();
    assert!(
        (1200.0 * (s.note_frequency(0, 0).unwrap() / tuned).log2()).abs() < 0.01,
        "after a selected sound"
    );
}

/// A Blue Note held for a while, rendered: the sound itself, not a readback.
fn blue_note(s: &mut MeloSynth) -> Vec<f32> {
    let mut out = Vec::new();
    render_plug_in(
        s,
        &[at(SynthOp::LatticeNoteStart {
            voice: 1,
            n_per: 3,
            n_gen: -5,
            strength: 0.9,
        })],
        20,
        &mut out,
    );
    out
}

/// The state of a plug-in that sounds `sound` with the Blue Axis at its top.
fn state_with_blue_axis_up(sound: &str) -> Vec<u8> {
    let mut s = plug_in(sound);
    let mut l = [0.0f32; BLOCK];
    let mut r = [0.0f32; BLOCK];
    s.process(
        &[at(SynthOp::Param {
            id: PARAM_BLUE_AXIS,
            plain: 1.0,
        })],
        &mut l,
        &mut r,
        BLOCK,
    )
    .unwrap();
    s.state_bytes()
}

/// The Blue Note on `sound` with the Blue Axis at `blue_axis`, set directly.
fn reference(sound: &str, blue_axis: f64) -> Vec<f32> {
    let mut s = plug_in(sound);
    let mut l = [0.0f32; BLOCK];
    let mut r = [0.0f32; BLOCK];
    s.process(
        &[at(SynthOp::Param {
            id: PARAM_BLUE_AXIS,
            plain: blue_axis,
        })],
        &mut l,
        &mut r,
        BLOCK,
    )
    .unwrap();
    blue_note(&mut s)
}

fn rms_difference(a: &[f32], b: &[f32]) -> f64 {
    (a.iter()
        .zip(b)
        .map(|(x, y)| f64::from(x - y).powi(2))
        .sum::<f64>()
        / a.len() as f64)
        .sqrt()
}

/// `heard` is the rendering `like` and not one of `unlike`: its difference
/// from `like` is under a quarter of its difference from each of the others.
/// (The adoption of a staged change at the first block differs from a value
/// set directly by a few thousandths, a whole Blue Axis bend by far more.)
fn sounds_like(heard: &[f32], like: &[f32], unlike: &[&[f32]], what: &str) {
    let near = rms_difference(heard, like);
    for other in unlike {
        let far = rms_difference(heard, other);
        assert!(
            near * 4.0 < far,
            "{what}: {near} from the expected sound, {far} from another"
        );
    }
}

fn index_of(s: &MeloSynth, sound: &str) -> u32 {
    s.instrument_names()
        .iter()
        .position(|n| n == sound)
        .unwrap() as u32
}

#[test]
fn a_state_restored_and_then_a_preset_chosen_before_any_block_keeps_the_states_values() {
    let state = state_with_blue_axis_up("Capiano");
    let mut s = plug_in("Pipes");
    s.state_apply(&state).unwrap();
    let pipes = index_of(&s, "Pipes");
    s.request_instrument(pipes).unwrap();
    let heard = blue_note(&mut s);
    sounds_like(
        &heard,
        &reference("Pipes", 1.0),
        &[&reference("Pipes", 0.0), &reference("Capiano", 1.0)],
        "Pipes with the restored Blue Axis",
    );
}

#[test]
fn a_state_restored_after_a_sound_was_asked_for_by_parameter_is_the_one_that_sounds() {
    let state = state_with_blue_axis_up("Capiano");
    let mut s = plug_in("Pipes");
    let bass = f64::from(index_of(&s, "Finger bass"));
    let mut l = [0.0f32; BLOCK];
    let mut r = [0.0f32; BLOCK];
    s.process(
        &[at(SynthOp::Param {
            id: PARAM_INSTRUMENT,
            plain: bass,
        })],
        &mut l,
        &mut r,
        BLOCK,
    )
    .unwrap();
    s.state_apply(&state).unwrap();
    s.poll_off_thread(); // the worker prepares the sound asked for before the state
    let heard = blue_note(&mut s);
    sounds_like(
        &heard,
        &reference("Capiano", 1.0),
        &[&reference("Capiano", 0.0), &reference("Finger bass", 1.0)],
        "the restored state's sound and Blue Axis",
    );
    assert_eq!(
        s.param_plain(PARAM_INSTRUMENT),
        Some(f64::from(index_of(&s, "Capiano")))
    );
}

#[test]
fn the_tuning_kept_across_a_sound_change_is_the_current_one() {
    let mut s = plug_in("Pipes");
    let mut l = [0.0f32; BLOCK];
    let mut r = [0.0f32; BLOCK];
    // A stated tuning, then a later generator change by parameter.
    let mut e = in_app("Pipes");
    e.transpose_reference_by_lattice_interval(0, 1).unwrap();
    let tuning = e.realtime_tuning_snapshot().unwrap();
    s.process(&[at(SynthOp::Tuning(tuning))], &mut l, &mut r, BLOCK)
        .unwrap();
    s.process(
        &[at(SynthOp::Param {
            id: PARAM_GENERATOR_CENTS,
            plain: 700.0,
        })],
        &mut l,
        &mut r,
        BLOCK,
    )
    .unwrap();
    let before = s.note_frequency(0, 1).unwrap();
    let capiano = index_of(&s, "Capiano");
    s.request_instrument(capiano).unwrap();
    s.process(&[], &mut l, &mut r, BLOCK).unwrap();
    let after = s.note_frequency(0, 1).unwrap();
    assert!(
        (1200.0 * (after / before).log2()).abs() < 0.01,
        "{before} -> {after}"
    );
}
