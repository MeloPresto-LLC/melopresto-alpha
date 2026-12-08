// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

use dt_tuning::DtTuning;
use melo_sound::{HostVoiceLattice, ModalEngine};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct CountingAlloc;
thread_local! {
    static COUNTS: Cell<Option<(usize, usize, usize)>> = const { Cell::new(None) };
}
fn count(kind: usize) {
    let _ = COUNTS.try_with(|c| {
        if let Some((a, d, r)) = c.get() {
            c.set(Some((a + usize::from(kind == 0), d + usize::from(kind == 1), r + usize::from(kind == 2))));
        }
    });
}
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 { count(0); System.alloc(layout) }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) { count(1); System.dealloc(ptr, layout) }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 { count(2); System.realloc(ptr, layout, size) }
}
#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

/// Reads the library directory (file-name order, `.json` / `.melosound` only) and builds the engine from the parsed text.
fn load_library(lib_dir: impl AsRef<std::path::Path>) -> ModalEngine {
    let dir = lib_dir.as_ref();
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
    let sounds = files("sounds", "melosound")
        .iter()
        .map(|p| melo_sound::read_melo_sound_str(&text(p)).expect("sound"))
        .collect();
    ModalEngine::from_parts(temperaments, bodies, sounds).expect("library loads")
}

fn engine() -> ModalEngine {
    let mut engine = load_library(format!("{}/../../../../Sounds/library", env!("CARGO_MANIFEST_DIR")));
    engine.set_instrument("Harpsichord").unwrap();
    engine.set_sample_rate(48_000.0).unwrap();
    engine.set_tuning_snapshot("syntonic", 700.0, 1200.0, 293.66476, 1.0, 0.0, 0.0).unwrap();
    engine
}

#[test]
fn prepared_numeric_tuning_retunes_held_voice_without_heap_or_restrike() {
    let mut engine = engine();
    let preset = DtTuning::new(1200.0, 720.0, f64::from(329.62756_f32), 50.0, 0.0).unwrap();
    engine.host_voice_start(17, 293.66476, 0.8, Some(HostVoiceLattice { n_per: 0, n_gen: 1 })).unwrap();
    let before_hz = engine.host_voice(17).unwrap().sounding_hz;
    let mut left = [0.0; 512];
    let mut right = [0.0; 512];
    engine.render(&mut left, &mut right);
    COUNTS.with(|c| c.set(Some((0, 0, 0))));
    let accepted = engine.apply_prepared_numeric_tuning(&preset);
    engine.render(&mut left, &mut right);
    let counts = COUNTS.with(|c| c.replace(None).unwrap());
    accepted.unwrap();
    assert_eq!(counts, (0, 0, 0), "prepared tuning and rendering must not allocate, free, or reallocate");
    assert_eq!(engine.host_voice_count(), 1);
    assert!(!engine.host_voice(17).unwrap().releasing);
    // Host voices carry an absolute onset reference; their lattice follows the
    // generator/period delta, while the native DTf0 lane also follows Re0.
    let expected_hz = before_hz * 2.0_f32.powf(20.0 / 1200.0);
    assert!((engine.host_voice(17).unwrap().sounding_hz - expected_hz).abs() < 0.001);
    let actual = engine.tuning_snapshot().unwrap();
    assert_eq!((actual.1, actual.2, actual.3, actual.5, actual.6), (720.0, 1200.0, 329.62756, 50.0, 0.0));
    assert!(left.iter().all(|v| v.is_finite()));
    assert!(left.iter().any(|v| v.abs() > 1e-7));
    engine.host_voice_release(17).unwrap();
    assert!(engine.host_voice(17).unwrap().releasing);
}

#[test]
fn native_held_tone_render_follows_the_new_reference() {
    let mut engine = engine();
    let onset = engine.note_on_2032(62, 0.8).unwrap();
    assert!((onset.f0_hz - 293.66476).abs() < 0.001);
    let mut left = vec![0.0; 48_000];
    let mut right = vec![0.0; 48_000];
    engine.render(&mut left[..512], &mut right[..512]);
    engine.apply_prepared_numeric_tuning(&DtTuning::new(1200.0, 720.0, f64::from(329.62756_f32), 50.0, 0.0).unwrap()).unwrap();
    engine.render(&mut left, &mut right);
    // Scan the audible signal across both old and new fundamentals. The
    // harpsichord has noise excitation, so independent waveforms are not equal.
    let peak = (2800..3500).map(|step| {
        let hz = f64::from(step) / 10.0;
        let coefficient = 2.0 * (std::f64::consts::TAU * hz / 48_000.0).cos();
        let (mut s1, mut s2) = (0.0, 0.0);
        for &sample in &left[4096..] {
            let s0 = f64::from(sample) + coefficient * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        (s1*s1 + s2*s2 - coefficient*s1*s2, hz)
    }).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
    println!("held native Re0 spectral peak: {peak} Hz; expected 329.62756 Hz");
    assert!((peak - 329.62756).abs() < 1.0, "held fundamental measured {peak} Hz");
    assert_eq!(engine.active_voice_count(), 1);
    assert!((engine.note_off_2032(62).unwrap().f0_hz - 329.62756).abs() < 0.001);
}

#[test]
fn invalid_presets_cannot_partially_change_the_engine() {
    let mut engine = engine();
    let before = engine.tuning_snapshot().unwrap();
    // The current tuning refuses these when it is made.
    for values in [
        [f64::NAN, 720.0, 300.0, 50.0, 0.0],
        [0.0, 720.0, 300.0, 50.0, 0.0],
        [1200.0, 720.0, f64::INFINITY, 50.0, 0.0],
        [1200.0, 720.0, 300.0, 0.0, 100.0],
        [1200.0, 720.0, 300.0, 100.0, -100.0],
    ] {
        assert!(DtTuning::new(values[0], values[1], values[2], values[3] as f32, values[4] as f32).is_err());
    }
    // The engine refuses these, which lie outside its own narrower limits.
    for (values, message) in [
        ([1200.0, 2000.5, 300.0], "prepared generator is outside its finite range"),
        ([0.5, 720.0, 300.0], "prepared period is outside its finite range"),
        ([2400.5, 720.0, 300.0], "prepared period is outside its finite range"),
        ([1200.0, 720.0, 19.5], "prepared reference is outside its finite range"),
        ([1200.0, 720.0, 4000.5], "prepared reference is outside its finite range"),
    ] {
        let tuning = DtTuning::new(values[0], values[1], values[2], 50.0, 0.0).unwrap();
        let error = engine.apply_prepared_numeric_tuning(&tuning).unwrap_err();
        assert!(matches!(error, melo_sound::MeloSoundError::PreparedOutOfRange { .. }));
        assert_eq!(error.to_string(), message);
        assert_eq!(engine.tuning_snapshot().unwrap(), before);
    }
    assert!(DtTuning::new(1200.0, 720.0, 300.0, 50.0, 100.0).is_ok());
}
