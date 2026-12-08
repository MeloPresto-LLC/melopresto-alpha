// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_vst3::profile::{KernelTuningProfileV1, Vst3ProfileReceiver};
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
fn complete_profile_validation_and_publication_allocate_nothing() {
    let profile = KernelTuningProfileV1::new(
        1,
        0,
        -64,
        63,
        -17,
        17,
        0,
        0,
        293.664_767_917_407_6,
        1.0,
        (3.0_f64 / 2.0).log2(),
    )
    .unwrap();
    let points = profile.parameter_points(1, 7, 64).unwrap();
    let next = profile.parameter_points(0, 8, 17).unwrap();
    let mut receiver = Vst3ProfileReceiver::new();

    ALLOCATIONS.with(|count| count.set(0));
    ARMED.with(|armed| armed.set(true));
    receiver.apply_block(&points).unwrap();
    receiver.apply_block(&next).unwrap();
    std::hint::black_box(receiver.current());
    ARMED.with(|armed| armed.set(false));

    assert_eq!(ALLOCATIONS.with(Cell::get), 0);
}
