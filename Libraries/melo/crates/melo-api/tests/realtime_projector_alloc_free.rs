// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The shared projector runs on an audio thread, so projecting must not
//! allocate on any route (`RT-001`).

use melo_api::{
    melo_realtime_projector_prepare, melo_realtime_projector_project, MpeEnable, MpePolicy, NoteIdentity,
    RealtimeProjectorInput, RealtimeProjectorPolicy, RealtimeProjectorRecord, RealtimeProjectorRoute,
    REALTIME_PROJECTOR_SETUP_RECORDS,
};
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
fn ten_thousand_notes_on_every_route_allocate_nothing() {
    let mpe = MpePolicy::new(15, 4800, true, MpeEnable::ConfigurationMessage, true).unwrap();
    let routes = [
        (RealtimeProjectorRoute::Vst3TuningExpression, NoteIdentity::NoteId, true),
        (RealtimeProjectorRoute::Vst3NoteOnTuning, NoteIdentity::Key, false),
        (RealtimeProjectorRoute::ClapTuningExpression, NoteIdentity::NoteId, true),
        (RealtimeProjectorRoute::Mpe(mpe), NoteIdentity::ChannelAndKey, true),
        (RealtimeProjectorRoute::KeyNumberOnly, NoteIdentity::Unknown, false),
        (RealtimeProjectorRoute::KeyTablePerAccidentalClass { held_notes_follow: true }, NoteIdentity::NoteId, true),
        (RealtimeProjectorRoute::KeyTablePerAccidentalClass { held_notes_follow: false }, NoteIdentity::ChannelAndKey, false),
    ];
    let mut projectors = routes.map(|(route, identity, moves)| {
        (melo_realtime_projector_prepare(RealtimeProjectorPolicy { route, identity }), moves)
    });
    let mut records = [RealtimeProjectorRecord::default(); REALTIME_PROJECTOR_SETUP_RECORDS];
    let mut checksum = 0_usize;

    ALLOCATIONS.with(|count| count.set(0));
    ARMED.with(|armed| armed.set(true));
    for (projector, moves) in &mut projectors {
        checksum += melo_realtime_projector_project(projector, RealtimeProjectorInput::setup(), &mut records).unwrap();
        for index in 0..10_000_u64 {
            let token = index + 1;
            let cents = (index % 99) as f64 - 49.0;
            let key_number = 48 + (index % 36) as i16;
            // Every note states its generators from Re; only the key-table routes read them.
            let generators_from_re = (index % 35) as i32 - 17;
            checksum += melo_realtime_projector_project(
                projector,
                RealtimeProjectorInput::note_start_with_generators(token, key_number, cents, 0.7, generators_from_re),
                &mut records,
            )
            .unwrap();
            if *moves {
                checksum += melo_realtime_projector_project(
                    projector,
                    RealtimeProjectorInput::pitch_change(token, -cents),
                    &mut records,
                )
                .unwrap();
            }
            // Keep up to twelve notes held so that voice tables are exercised.
            if index >= 12 {
                checksum +=
                    melo_realtime_projector_project(projector, RealtimeProjectorInput::note_end(token - 12), &mut records)
                        .unwrap();
            }
        }
        checksum += melo_realtime_projector_project(projector, RealtimeProjectorInput::reset(), &mut records).unwrap();
    }
    ARMED.with(|armed| armed.set(false));

    assert_eq!(ALLOCATIONS.with(Cell::get), 0, "the projection path allocated");
    assert!(checksum > 100_000, "{checksum}");
}
