// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0
//! RT-001 / RT-003 receipt: once a `ModalEngine` is constructed and prepared
//! (sample rate set, instrument selected), the live lanes — note on/off, per
//! voice retune, Blue Axis / arousal / tuning / volume edits, and rendering —
//! perform **zero** heap allocations. A counting global allocator is the
//! instrument; the engine is driven through the public API only.
//!
//! This file deliberately uses only the long-standing legacy entry points
//! (`note_on` / `note_off` / `set_blue_axis` / ... / `render`) in
//! `legacy_lanes_do_not_allocate_after_prepare`, so it compiles against the
//! pre-change engine too: there it fails (the red receipt recorded in the
//! MeloPresto Synth VST3 final report), here it passes. The host-voice lane has its
//! own zero-allocation assertion in `host_voices.rs`.

use melo_sound::ModalEngine;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

struct CountingAlloc;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static DEALLOCS: AtomicUsize = AtomicUsize::new(0);
static REALLOCS: AtomicUsize = AtomicUsize::new(0);
// Per-thread arming: cargo runs tests on parallel threads, so a global flag
// would count other tests' allocations. A const-initialised thread_local
// needs no allocation of its own.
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
            DEALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if armed() {
            REALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn arm() {
    ALLOCS.store(0, Ordering::SeqCst);
    DEALLOCS.store(0, Ordering::SeqCst);
    REALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
}

fn disarm() -> (usize, usize, usize) {
    ARMED.with(|a| a.set(false));
    (
        ALLOCS.load(Ordering::SeqCst),
        DEALLOCS.load(Ordering::SeqCst),
        REALLOCS.load(Ordering::SeqCst),
    )
}

fn lib_dir() -> String {
    format!(
        "{}/../../../../Sounds/library",
        env!("CARGO_MANIFEST_DIR")
    )
}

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

fn prepared_engine() -> ModalEngine {
    let mut engine = load_library(lib_dir());
    engine
        .set_instrument("Harpsichord")
        .expect("known instrument");
    engine
        .set_sample_rate(48_000.0)
        .expect("48 kHz is in range");
    engine
}

#[test]
fn legacy_lanes_do_not_allocate_after_prepare() {
    let mut engine = prepared_engine();
    let mut left = vec![0.0f32; 256];
    let mut right = vec![0.0f32; 256];

    // Warm-up render so nothing lazily initialized in the first block counts
    // as a live-lane allocation (there is none today, but the contract is
    // about the steady state).
    engine.render(&mut left, &mut right);

    arm();
    engine.note_on(220.0, 0.8);
    engine.note_on(330.0, 0.7);
    engine.note_on(220.0, 0.6); // equal-frequency unison on the legacy lane
    engine.render(&mut left, &mut right);
    engine.set_blue_axis(0.6).expect("blue axis");
    engine.set_arousal(0.4).expect("arousal");
    engine.set_tuning_generator_cents(701.0).expect("generator");
    engine.set_tuning_period_cents(1201.0).expect("period");
    engine.set_output_volume(0.7).expect("volume");
    // A value outside a live control's range is refused without asking for
    // memory, so the refusal may happen on the audio thread (`RT-001`).
    assert!(engine.set_tuning_period_cents(3000.0).is_err());
    assert!(engine.set_blue_axis(-1.5).is_err());
    assert!(engine.set_arousal(2.0).is_err());
    engine.render(&mut left, &mut right);
    engine.note_off(330.0);
    engine.render(&mut left, &mut right);
    engine.all_off();
    for _ in 0..16 {
        engine.render(&mut left, &mut right);
    }
    let (allocs, deallocs, reallocs) = disarm();

    assert_eq!(
        (allocs, deallocs, reallocs),
        (0, 0, 0),
        "live engine lanes must not touch the heap after prepare (allocs {allocs}, deallocs {deallocs}, reallocs {reallocs})"
    );
    assert!(left.iter().all(|v| v.is_finite()));
}
