// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The audio path asks for no memory: starting, retuning, gliding across a
//! crossover and rendering allocate nothing. Counted per thread, so other
//! tests cannot disturb the count. The core takes no lock: it holds no
//! `Mutex`, `RwLock` or atomic, and every call takes `&mut Singer`.
use melosinger::Singer;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;
thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        System.realloc(ptr, layout, size)
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn audio_path_allocates_nothing() {
    let mut s = Singer::new(48000.0);
    let before = COUNT.with(|c| c.get());
    let mut energy = 0.0f32;
    s.on(1, 64, 0.0, 0.7);
    s.identity(1, 19.0 / 34.0);
    s.on_pitch(2, 392.0, -1, 0.6).unwrap();
    // Below the bank: key 60 read at an eighth of its rate and faster.
    s.on_pitch(3, 40.0, 2, 0.6).unwrap();
    // Above the bank: key 79 read up to 3.36 times faster, low-passed, its
    // consonant sung at its recorded length, then glided into the bank.
    s.on_pitch(4, 2636.0, 1, 0.6).unwrap();
    // Host notes below and above the recorded range, one with a tuning.
    s.on(5, 43, 0.0, 0.6);
    s.identity(5, 16.0 / 34.0);
    s.on(6, 91, -29.1, 0.6);
    for i in 0..48000 {
        // A 108-cent glide of note 2, crossing a crossover each way.
        let cents = 108.0 * (std::f64::consts::PI * i as f64 / 48000.0).sin();
        s.set_pitch(2, 392.0 * 2f64.powf(cents / 1200.0)).unwrap();
        s.set_pitch(3, 40.0 * 2f64.powf(cents / 100.0)).unwrap();
        s.set_pitch(4, 2636.0 * 2f64.powf(-(cents + 108.0) / 100.0))
            .unwrap();
        energy += s.sample().abs();
    }
    assert_eq!(s.rejected, 0);
    s.off(1, 64);
    s.off(5, 43);
    s.sustain(true);
    s.off(2, 67);
    s.sustain(false);
    for _ in 0..4800 {
        energy += s.sample().abs();
    }
    assert_eq!(
        COUNT.with(|c| c.get()),
        before,
        "the audio path asked for memory"
    );
    assert!(energy > 1.0);
    // Outside its tests, the core names no lock, no growable storage, and
    // one heap allocation: the singer itself, in `singer_new`.
    let source = include_str!("../src/lib.rs");
    let core = source.split("#[cfg(test)]\nmod tests").next().unwrap();
    for word in ["Mutex", "RwLock", "Atomic", "Vec", "String", "Box::new"] {
        let allowed = usize::from(word == "Box::new");
        assert_eq!(core.matches(word).count(), allowed, "{word} in the core");
    }
}
