// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! A sound-producing component outside the Kernel places its own partials
//! while it renders audio, and real-time audio code must not ask for new
//! memory. This test counts allocations on the calling thread, the same way
//! the spectral experiment's own test does.
use melo_api::{
    DtSnapshotDto, DtTuningDto, NotePartialsStorage, PartialShapingDto, TemperamentData,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct CountingAllocator;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn record_allocation() {
    if ARMED.try_with(|armed| armed.get()).unwrap_or(false) {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation();
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation();
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn arm() {
    ALLOCATIONS.with(|count| count.set(0));
    ARMED.with(|armed| armed.set(true));
}

fn disarm() -> usize {
    ARMED.with(|armed| armed.set(false));
    ALLOCATIONS.with(|count| count.get())
}

fn syntonic() -> TemperamentData {
    let text = std::fs::read_to_string(format!(
        "{}/../../../../Sounds/library/temperaments/syntonic.temperament.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("temperament file");
    TemperamentData::from_json(&text).expect("temperament data")
}

fn state(generator_cents: f64) -> DtSnapshotDto {
    melo_api::syntonic_realtime_snapshot(
        DtTuningDto {
            period_cents: 1200.0,
            generator_cents,
            reference_tone_hz: 293.6647679174076,
            tone_diamond_x: 60.0,
            tone_diamond_y: 40.0,
        },
        1,
        11,
    )
    .expect("state")
}

const SHAPING: PartialShapingDto = PartialShapingDto {
    pluck_position: 80.0,
    pluck_size: 60.0,
    brightness: 40.0,
    material: 50.0,
    decay: 100.0,
};

#[test]
fn asking_for_a_notes_partials_allocates_nothing() {
    let temperament = syntonic();
    let states = [state(696.578), state(700.0), state(702.0)];
    let mut storage = NotePartialsStorage::new();
    arm();
    let mut frequencies = 0.0_f32;
    for round in 0..32 {
        let stated = &states[round % states.len()];
        for shaping in [None, Some(&SHAPING)] {
            let partials =
                melo_api::note_partials(220.0, stated, &temperament, shaping, &mut storage)
                    .expect("partials");
            frequencies += partials.iter().map(|partial| partial.frequency_hz).sum::<f32>();
        }
    }
    let allocations = disarm();
    assert!(frequencies > 0.0);
    assert_eq!(allocations, 0);
}

#[test]
fn asking_for_a_notes_frequency_allocates_nothing() {
    let temperament = syntonic();
    let states = [state(696.578), state(700.0), state(702.0)];
    arm();
    let mut total = 0.0_f64;
    for round in 0..32 {
        let stated = &states[round % states.len()];
        for n_gen in -6..=6 {
            total += melo_api::note_frequency(0, n_gen, stated, &temperament)
                .expect("frequency")
                .frequency_hz;
        }
    }
    let allocations = disarm();
    assert!(total > 0.0);
    assert_eq!(allocations, 0);
}

#[test]
fn asking_where_the_reference_pitch_moves_allocates_nothing() {
    let temperament = syntonic();
    let states = [state(696.578), state(700.0), state(702.0)];
    arm();
    let mut total = 0.0_f64;
    for round in 0..32 {
        let stated = &states[round % states.len()];
        for delta_n_gen in -6..=6 {
            total += melo_api::transposed_reference_pitch(0, delta_n_gen, stated, &temperament)
                .expect("Reference Pitch");
        }
    }
    let allocations = disarm();
    assert!(total > 0.0);
    assert_eq!(allocations, 0);
}

#[test]
fn asking_how_far_the_blue_axis_bends_allocates_nothing() {
    arm();
    let mut total = 0.0_f64;
    for step in 0..=40 {
        let blue_axis = -1.0 + step as f32 * 0.05;
        for n_gen in -17..=17 {
            total += melo_api::blue_axis_bend_cents(n_gen, blue_axis.min(1.0))
                .expect("bend")
                .abs();
        }
    }
    let allocations = disarm();
    assert!(total > 0.0);
    assert_eq!(allocations, 0);
}

#[test]
fn writing_the_record_of_a_note_starting_allocates_nothing() {
    let temperament = syntonic();
    let states = [state(696.578), state(700.0), state(702.0)];
    let expressions = [-1.0, 0.0, 0.6].map(|blue_axis| melo_api::ExpressionSnapshotDto {
        arousal: 0.2,
        blue_axis,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    });
    arm();
    let mut total = 0.0_f64;
    for round in 0..32 {
        let stated = &states[round % states.len()];
        let expression = &expressions[round % expressions.len()];
        for n_gen in -6..=6 {
            let record = melo_api::note_start_event(
                0, n_gen, 0.8, expression, stated, &temperament, round as u64, 5,
            )
            .expect("record");
            total += record.sounding_pitch.expect("pitch").frequency_hz;
        }
    }
    let allocations = disarm();
    assert!(total > 0.0);
    assert_eq!(allocations, 0);
}
