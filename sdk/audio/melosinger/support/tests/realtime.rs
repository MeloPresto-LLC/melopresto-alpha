// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The render path asks for no memory, takes no lock and waits for nothing.
//! Allocations are counted on the calling thread, as
//! `melo-api/tests/stated_state_no_allocation.rs` and MeloSinger's own
//! `tests/realtime.rs` count them: note starts and ends, refused notes, key
//! changes, Blue Axis moves and rendering, after the state is prepared.
mod common;
use common::*;
use melo_api::{DtTuningDto, ExpressionSnapshotDto};
use melosinger_support::Refused;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}
fn count() {
    if ARMED.try_with(|armed| armed.get()).unwrap_or(false) {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
    }
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        System.realloc(ptr, layout, size)
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn axis(blue_axis: f32) -> ExpressionSnapshotDto {
    ExpressionSnapshotDto {
        arousal: 0.0,
        blue_axis,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    }
}

#[test]
fn the_render_path_asks_for_no_memory() {
    // Made on the control thread, before the count: the singer, the notes
    // to play, and the tunings of the key changes.
    let mut singer = singer();
    let buttons = note_buttons();
    let keys: Vec<DtTuningDto> = [(0, 1), (-1, 2), (1, -2), (0, 0)]
        .iter()
        .map(|(n_per, n_gen)| DtTuningDto {
            reference_tone_hz: melo_api::transposed_reference_pitch(
                *n_per,
                *n_gen,
                &default_state(),
                &syntonic(),
            )
            .unwrap(),
            ..default_tuning()
        })
        .chain([
            DtTuningDto {
                generator_cents: 696.58,
                ..default_tuning()
            },
            default_tuning(),
        ])
        .collect();
    let mut block = [0.0f32; 192];
    let (mut energy, mut refusals) = (0.0f32, 0);
    COUNT.with(|c| c.set(0));
    ARMED.with(|armed| armed.set(true));
    for round in 0..600usize {
        // A note-button down every block, 12 held at a time; Blue Notes among them.
        let (_, n_per, n_gen) = &buttons[round * 7 % buttons.len()];
        let id = (round % 12) as u16;
        let _ = singer.note_end(id);
        refusals += usize::from(
            singer
                .note_start(id, *n_per, *n_gen, 0.3 + 0.05 * (round % 14) as f32)
                .is_err(),
        );
        let _ = singer.note_start(40 + (round % 3) as u16, 0, [-5, -4, 4][round % 3], 0.6);
        // The Blue Axis moves every block; the key changes every 50.
        singer.express(axis(((round as f32) * 0.05).sin())).unwrap();
        if round % 50 == 49 {
            singer
                .restate(keys[round / 50 % keys.len()], 2 + round as u64)
                .unwrap();
        }
        // Refused without a word to the Kernel: not a note-class, a place
        // the note table does not hold, no strength, a note not held.
        refusals += usize::from(
            singer.note_start(99, 0, 18, 0.7) == Err(Refused::NotANoteClass { n_gen: 18 }),
        );
        refusals += usize::from(
            singer.note_start(99, 1000, 0, 0.7)
                == Err(Refused::PlaceNotHeld {
                    n_per: 1000,
                    n_gen: 0,
                }),
        );
        refusals += usize::from(singer.note_start(99, 0, 0, 0.0) == Err(Refused::Strength));
        refusals += usize::from(singer.note_end(98) == Err(Refused::UnknownNote));
        // A change of tuning that arrived late, at a revision already passed.
        refusals += usize::from(matches!(
            singer.restate(keys[0], 1),
            Err(Refused::StaleRevision { .. })
        ));
        // Refused by MeloSinger's range: Re₄, if the note table holds it.
        refusals += usize::from(matches!(
            singer.note_start(99, 4, 0, 0.7),
            Err(Refused::PitchOutOfRange { .. }) | Err(Refused::PlaceNotHeld { .. })
        ));
        singer.render(&mut block);
        energy += block.iter().map(|v| v.abs()).sum::<f32>();
    }
    // Thirty-two voices, then the 33rd.
    singer.all_notes_off();
    for id in 0..33u16 {
        let (_, n_per, n_gen) = &buttons[10 + id as usize % 20];
        refusals +=
            usize::from(singer.note_start(id, *n_per, *n_gen, 0.5) == Err(Refused::NoVoice));
    }
    // With every voice busy, a note pressed again under its id takes its voice.
    let (_, n_per, n_gen) = &buttons[12];
    singer.note_start(5, *n_per, *n_gen, 0.6).unwrap();
    for _ in 0..50 {
        singer.render(&mut block);
        energy += block.iter().map(|v| v.abs()).sum::<f32>();
    }
    ARMED.with(|armed| armed.set(false));
    let allocations = COUNT.with(|c| c.get());
    assert!(energy > 100.0, "nothing was sung: {energy}");
    assert!(
        refusals >= 600 * 5 + 1,
        "the refusals were not refused: {refusals}"
    );
    assert_eq!(allocations, 0, "the render path asked for memory");
}

#[test]
fn the_crate_names_no_lock_no_thread_and_no_growable_storage() {
    // It takes no lock and waits for nothing: it names none of the means.
    let source = include_str!("../src/lib.rs");
    for word in [
        "Mutex", "RwLock", "Atomic", "Condvar", "mpsc", "thread::", "sleep", "park", "Vec<",
        "vec!", "Box", "Rc<", "Arc<", "HashMap", "unsafe",
    ] {
        assert_eq!(source.matches(word).count(), 0, "{word} in the crate");
    }
    // `String` only as the reason a control-thread call gives.
    let code: String = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        code.matches("String").count(),
        2,
        "String outside `new` and `prepare`"
    );
}
