// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0
//! `ModalEngine::note_frequency`: the pitch, as a frequency in Hz, of a note
//! under the current tuning of the Kernel's sound-production component
//! (`ModalEngine`). It is the `f0_hz` of the note-on and note-off replies for
//! that note; a Blue Axis bend is a transitory effect and is not included,
//! though the voice sounds with it. It starts and releases nothing, it asks
//! for no memory, and it refuses a lattice position the component cannot
//! start.

use dt_tuning::{dtf0_jk_pair_2032, dtf0_note_for_jk_2032};
use melo_sound::{MeloSoundError, ModalEngine};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

// --- allocation instrument (same as host_voices.rs) ------------------------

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

// --- helpers ---------------------------------------------------------------

fn lib_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}/../../../../Sounds/library", env!("CARGO_MANIFEST_DIR")))
}

/// Reads the library directory (file-name order) and builds the component.
fn load_library(with_sounds: bool) -> ModalEngine {
    let dir = lib_dir();
    let files = |sub: &str, ext: &str| -> Vec<std::path::PathBuf> {
        let mut paths: Vec<_> = std::fs::read_dir(dir.join(sub))
            .expect("read library subdirectory")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(ext))
            .collect();
        paths.sort();
        paths
    };
    let text = |p: &std::path::PathBuf| std::fs::read_to_string(p).expect("read library file");
    let temperaments = files("temperaments", "json")
        .iter()
        .map(|p| melo_sound::read_temperament_str(&text(p)).expect("temperament"))
        .collect();
    let bodies = files("bodies", "json")
        .iter()
        .map(|p| melo_sound::read_body_str(&text(p)).expect("body"))
        .collect();
    let sounds = if with_sounds {
        files("sounds", "melosound")
            .iter()
            .map(|p| melo_sound::read_melo_sound_str(&text(p)).expect("sound"))
            .collect()
    } else {
        Vec::new()
    };
    let mut engine = ModalEngine::from_parts(temperaments, bodies, sounds).expect("library loads");
    engine.set_sample_rate(48_000.0).expect("48 kHz is in range");
    engine
}

/// One tuning of the grid: generator, period, Reference Pitch, Tone Diamond
/// point and Blue Axis position. `None` keeps the sound's own value.
struct GridTuning {
    generator_cents: Option<f32>,
    period_cents: Option<f32>,
    reference_tone: Option<f32>,
    tone_diamond: Option<(f32, f32)>,
    blue_axis: f32,
}

const GRID: [GridTuning; 5] = [
    // The sound's own tuning, Blue Axis in the middle.
    GridTuning { generator_cents: None, period_cents: None, reference_tone: None, tone_diamond: None, blue_axis: 0.0 },
    // A meantone generator and another Reference Pitch.
    GridTuning {
        generator_cents: Some(696.578),
        period_cents: Some(1200.0),
        reference_tone: Some(261.6256),
        tone_diamond: Some((100.0, 0.0)),
        blue_axis: 0.0,
    },
    // A stretched period, a Tone Diamond point pulling toward just intonation
    // and the Blue Axis at its top.
    GridTuning {
        generator_cents: Some(702.0),
        period_cents: Some(1205.0),
        reference_tone: Some(440.0),
        tone_diamond: Some((50.0, 60.0)),
        blue_axis: 1.0,
    },
    // The other just-intonation side, the Blue Axis below its middle.
    GridTuning {
        generator_cents: Some(700.0),
        period_cents: Some(1200.0),
        reference_tone: Some(293.6648),
        tone_diamond: Some((60.0, -80.0)),
        blue_axis: -0.5,
    },
    // A generator far from a fifth, a short period and a high Reference Pitch.
    GridTuning {
        generator_cents: Some(380.0),
        period_cents: Some(1100.0),
        reference_tone: Some(1000.0),
        tone_diamond: Some((60.0, 30.0)),
        blue_axis: 0.25,
    },
];

fn apply(engine: &mut ModalEngine, tuning: &GridTuning) {
    if let Some(value) = tuning.generator_cents {
        engine.set_tuning_generator_cents(value).expect("generator");
    }
    if let Some(value) = tuning.period_cents {
        engine.set_tuning_period_cents(value).expect("period");
    }
    if let Some(value) = tuning.reference_tone {
        engine.set_tuning_reference_tone(value).expect("Reference Pitch");
    }
    if let Some((x, y)) = tuning.tone_diamond {
        engine.set_tone_diamond(x, y).expect("Tone Diamond point");
    }
    engine.set_blue_axis(tuning.blue_axis).expect("Blue Axis");
}

/// Every lattice position the 2032 note table holds.
fn table_positions() -> Vec<(u16, i32, i32)> {
    (0u16..)
        .map_while(|note| dtf0_jk_pair_2032(note).map(|(j, k)| (note, i32::from(j), i32::from(k))))
        .collect()
}

fn render(engine: &mut ModalEngine, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0f32; frames];
    let mut r = vec![0.0f32; frames];
    engine.render(&mut l, &mut r);
    (l, r)
}

// --- the frequency is the one the note-on and note-off replies state -------

#[test]
fn the_frequency_is_the_one_the_note_on_and_note_off_replies_state() {
    let mut engine = load_library(true);
    let instruments = engine.instruments().to_vec();
    let positions = table_positions();
    let mut temperaments = std::collections::BTreeSet::new();
    let mut compared = 0usize;
    let mut blue_moved = 0usize;
    for instrument in &instruments {
        engine.set_instrument(instrument).expect("instrument");
        temperaments.insert(engine.current_temperament().expect("temperament").to_string());
        for tuning in &GRID {
            apply(&mut engine, tuning);
            // Every third position of the table keeps the grid fast; the
            // first sound is checked at every position.
            let step = if instrument == &instruments[0] { 1 } else { 3 };
            for &(note, n_per, n_gen) in positions.iter().step_by(step) {
                let asked = engine.note_frequency(n_per, n_gen).expect("startable position");
                let started = engine.note_on_2032(note, 0.8).expect("note on");
                let released = engine.note_off_2032(note).expect("note off");
                assert_eq!(
                    asked.to_bits(),
                    started.f0_hz.to_bits(),
                    "{instrument} ({n_per}, {n_gen}): asked {asked} Hz, note-on reply {} Hz",
                    started.f0_hz
                );
                assert_eq!(asked.to_bits(), released.f0_hz.to_bits(), "{instrument} ({n_per}, {n_gen}) note-off reply");
                // The voice sounds at the bent frequency; only Me, Te and Fi
                // away from the Blue Axis's centre differ from the stated pitch.
                let sounded = engine.note_on_2032_with_sounding_pitch(note, 0.8).expect("note on");
                assert_eq!(asked.to_bits(), sounded.trace.f0_hz.to_bits(), "{instrument} ({n_per}, {n_gen}) decode");
                if engine.blue_axis_delta_cents(started.k as i8) != 0.0 {
                    assert_ne!(asked, sounded.f0_hz, "{instrument} ({n_per}, {n_gen}) sounds bent");
                    blue_moved += 1;
                } else {
                    assert_eq!(asked.to_bits(), sounded.f0_hz.to_bits(), "{instrument} ({n_per}, {n_gen}) unbent");
                }
                engine.all_off();
                compared += 1;
            }
        }
    }
    assert_eq!(instruments.len(), 30, "every sound of the library");
    assert!(temperaments.len() >= 5, "more than one temperament: {temperaments:?}");
    assert!(blue_moved > 0, "the grid moves some notes with the Blue Axis");
    assert!(compared > 30_000, "{compared} comparisons");
}

// --- a Blue Axis bend is not part of a note's pitch ------------------------

#[test]
fn a_blue_axis_bend_changes_no_stated_frequency() {
    // The Blue Axis bends only Me, Te and Fi, and the bend is a transitory
    // effect: the frequency the component states for a note is the same at
    // every Blue Axis position as at the axis's centre.
    let mut engine = load_library(true);
    let instruments = engine.instruments().to_vec();
    let positions = table_positions();
    let mut bent = 0usize;
    for instrument in instruments.iter().step_by(5) {
        engine.set_instrument(instrument).expect("instrument");
        for tuning in &GRID {
            apply(&mut engine, tuning);
            for &(_, n_per, n_gen) in &positions {
                let at_position = engine.note_frequency(n_per, n_gen).expect("startable position");
                let moved = engine.blue_axis_delta_cents(n_gen as i8) != 0.0;
                engine.set_blue_axis(0.0).expect("Blue Axis centre");
                let at_centre = engine.note_frequency(n_per, n_gen).expect("startable position");
                engine.set_blue_axis(tuning.blue_axis).expect("Blue Axis");
                assert_eq!(
                    at_position.to_bits(),
                    at_centre.to_bits(),
                    "{instrument} ({n_per}, {n_gen}) at Blue Axis {}: {at_position} Hz, at the centre {at_centre} Hz",
                    tuning.blue_axis
                );
                if moved {
                    bent += 1;
                }
            }
        }
    }
    assert!(bent > 0, "the grid bends some notes with the Blue Axis");
}

// --- asking changes nothing --------------------------------------------------

#[test]
fn asking_changes_nothing_and_a_held_note_keeps_sounding() {
    // A Do: generator count -2 from Re.
    let tonic = dtf0_note_for_jk_2032(0, -2).expect("the table holds (0, -2)");
    let run = |ask: bool| {
        let mut engine = load_library(true);
        engine.set_instrument("Harpsichord").expect("instrument");
        engine.set_blue_axis(0.5).expect("Blue Axis");
        engine.note_on_2032(tonic, 0.8).expect("note on");
        let mut left = Vec::new();
        let mut right = Vec::new();
        let mut voices = Vec::new();
        let mut tunings = Vec::new();
        for block in 0..32 {
            if ask && block == 16 {
                for (_, n_per, n_gen) in table_positions() {
                    engine.note_frequency(n_per, n_gen).expect("startable position");
                }
                engine.note_frequency(0, -2).expect("the held note's position");
            }
            let (l, r) = render(&mut engine, 256);
            left.extend(l);
            right.extend(r);
            voices.push(engine.active_voice_count());
            tunings.push((
                engine.tuning_generator_cents().unwrap().to_bits(),
                engine.tuning_period_cents().unwrap().to_bits(),
                engine.tuning_reference_tone().unwrap().to_bits(),
                engine.tone_diamond_x().unwrap().to_bits(),
                engine.tone_diamond_y().unwrap().to_bits(),
                engine.blue_axis().unwrap().to_bits(),
                engine.prime_limit().unwrap().to_bits(),
            ));
        }
        (left, right, voices, tunings)
    };
    let quiet = run(false);
    let asked = run(true);
    assert!(quiet.0.iter().skip(16 * 256).any(|s| s.abs() > 1e-6), "the held note sounds after the call");
    assert_eq!(quiet.2, asked.2, "active voice count");
    assert_eq!(quiet.3, asked.3, "every tuning value");
    assert!(quiet.2.iter().all(|&count| count == 1), "the held note stays the one voice");
    let bits = |v: &[f32]| v.iter().map(|s| s.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&quiet.0), bits(&asked.0), "left samples");
    assert_eq!(bits(&quiet.1), bits(&asked.1), "right samples");
}

#[test]
fn asking_asks_for_no_memory() {
    let mut engine = load_library(true);
    engine.set_instrument("Magic harp").expect("instrument");
    engine.set_tone_diamond(50.0, 60.0).expect("Tone Diamond point");
    engine.set_blue_axis(1.0).expect("Blue Axis");
    let positions = table_positions();
    ALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    let mut sum = 0.0f64;
    for &(_, n_per, n_gen) in &positions {
        sum += engine.note_frequency(n_per, n_gen).expect("startable position");
    }
    ARMED.with(|a| a.set(false));
    assert!(sum.is_finite());
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0, "a successful call asks for no memory");
}

// --- refusals ----------------------------------------------------------------

#[test]
fn a_position_the_component_cannot_start_is_refused() {
    let engine = load_library(true);
    let positions = table_positions();
    let n_gen_min = positions.iter().map(|p| p.2).min().unwrap();
    let n_gen_max = positions.iter().map(|p| p.2).max().unwrap();
    assert_eq!((n_gen_min, n_gen_max), (-18, 17));
    // For every generator count, the table holds one unbroken run of period
    // counts, so the refusal's range is the set the component can start.
    for n_gen in n_gen_min..=n_gen_max {
        let column: Vec<i32> = positions.iter().filter(|p| p.2 == n_gen).map(|p| p.1).collect();
        let (min, max) = (*column.iter().min().unwrap(), *column.iter().max().unwrap());
        assert_eq!(column.len() as i32, max - min + 1, "n_gen {n_gen}: one unbroken run");
        for n_per in [min - 1, max + 1, i32::MIN, i32::MAX] {
            if let Ok(j) = i16::try_from(n_per) {
                assert_eq!(dtf0_note_for_jk_2032(j, n_gen as i16), None, "({n_per}, {n_gen}) has no note");
            }
            assert!(
                matches!(
                    engine.note_frequency(n_per, n_gen),
                    Err(MeloSoundError::LatticeOutOfRange { name: "n_per", value, min: lo, max: hi })
                        if value == n_per && lo == min && hi == max
                ),
                "({n_per}, {n_gen}): {:?}",
                engine.note_frequency(n_per, n_gen)
            );
        }
    }
    for n_gen in [n_gen_min - 1, n_gen_max + 1, i32::MIN, i32::MAX] {
        assert!(
            matches!(
                engine.note_frequency(0, n_gen),
                Err(MeloSoundError::LatticeOutOfRange { name: "n_gen", value, min: -18, max: 17 }) if value == n_gen
            ),
            "(0, {n_gen}): {:?}",
            engine.note_frequency(0, n_gen)
        );
    }
}

#[test]
fn without_a_sound_the_call_is_refused_as_note_on_is() {
    let mut engine = load_library(false);
    let note = dtf0_note_for_jk_2032(0, 0).expect("Re0 is in the table");
    assert!(matches!(engine.note_frequency(0, 0), Err(MeloSoundError::NoInstrument)));
    assert!(matches!(engine.note_on_2032(note, 0.8), Err(MeloSoundError::NoInstrument)));
}
