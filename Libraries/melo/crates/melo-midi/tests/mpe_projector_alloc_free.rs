// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The MPE projector runs on an audio thread, so projecting notes must not
//! allocate (`RT-001`).

use melo_midi::{MpeEnable, MpePolicy, MpeProjector};
use melo_realtime_export::VoiceId;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct CountingAllocator;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn record() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record();
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

#[test]
fn ten_thousand_projected_notes_allocate_nothing() {
    let policy = MpePolicy::new(15, 4800, true, MpeEnable::ConfigurationMessage, true).unwrap();
    let mut projector = MpeProjector::new(policy);
    let voices: Vec<VoiceId> = (1..=10_000_u64).map(|token| VoiceId::new(token).unwrap()).collect();
    let mut checksum = 0_usize;

    ALLOCATIONS.with(|count| count.set(0));
    ARMED.with(|armed| armed.set(true));
    checksum += projector.setup().unwrap().as_slice().len();
    for (index, voice) in voices.iter().enumerate() {
        let cents = (index % 99) as f64 - 49.0;
        let start = projector.note_on(*voice, 60 + (index % 24) as u8, cents, 0.7, None).unwrap();
        checksum += start.at_note_on.as_slice().len() + start.after_note_on.as_slice().len();
        checksum += projector.pitch_update(*voice, -cents).unwrap().as_slice().len();
        // Keep up to fourteen notes held so that channel choice is exercised.
        if index >= 14 {
            checksum += projector.note_off(voices[index - 14]).unwrap().as_slice().len();
        }
    }
    ARMED.with(|armed| armed.set(false));

    assert_eq!(ALLOCATIONS.with(Cell::get), 0, "the projection path allocated");
    assert!(checksum > 30_000);
}
