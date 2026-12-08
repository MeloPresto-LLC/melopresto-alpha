// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Code that renders sound receives MeloPresto Support messages (the native
//! MIDI 2.0 messages) in its audio callback, and real-time audio code must
//! not ask for new memory (`RT-001`, `KERN-021`). This test counts the
//! allocations of one `NativeMidi2Port::receive` call on the calling thread
//! for each kind of input and each refusal.
use melo_api::{
    ApiError, DtSnapshotDto, DtTuningDto, ExportEventDto, ExportEventKindDto,
    ExpressionSnapshotDto, LatticePointDto, NativeMidi2Port, NativeMidiEventDto,
    NativeMidiReceiveError, SoundingPitchDto,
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

fn initial() -> DtSnapshotDto {
    let mut state: DtSnapshotDto =
        (&melo_api::realtime_export_conformance_snapshot(1, false).unwrap()).into();
    state.effective_sequence = 1;
    state
}

fn ports() -> (NativeMidi2Port, NativeMidi2Port) {
    let mut sender = NativeMidi2Port::new(None, true, 0x7f, 0, 96).unwrap();
    let mut receiver = NativeMidi2Port::new(None, true, 0x7f, 0, 96).unwrap();
    sender.prepare(initial()).unwrap();
    receiver.prepare(initial()).unwrap();
    (sender, receiver)
}

fn note(sequence: u64, kind: ExportEventKindDto, voice: u64, revision: u64) -> ExportEventDto {
    ExportEventDto {
        sequence,
        kind,
        voice_token: Some(voice),
        lattice: Some(LatticePointDto { nPer: 0, nGen: 1 }),
        sounding_pitch: Some(SoundingPitchDto { frequency_hz: 440.0 }),
        strength: Some(0.8),
        expression: None,
        snapshot_revision: revision,
    }
}

fn expression(sequence: u64, revision: u64) -> ExportEventDto {
    ExportEventDto {
        sequence,
        kind: ExportEventKindDto::Expression,
        voice_token: None,
        lattice: None,
        sounding_pitch: None,
        strength: None,
        expression: Some(ExpressionSnapshotDto {
            arousal: 0.25,
            blue_axis: -0.5,
            motion_vibrato_intensity: 0.75,
            tremolo_intensity: 0.125,
        }),
        snapshot_revision: revision,
    }
}

fn next_state(revision: u64, effective_sequence: u64) -> DtSnapshotDto {
    let mut next = initial();
    next.revision = revision;
    next.effective_sequence = effective_sequence;
    next.tuning.reference_tone_hz *= 1.5;
    next.tuning.tone_diamond_x = 55.0;
    next
}

const UNUSED: NativeMidiEventDto = NativeMidiEventDto::NoteOff { voice: 0 };

/// The number of allocations one receive call made, and whether it succeeded.
fn count(receiver: &mut NativeMidi2Port, input: &[u8]) -> (usize, bool) {
    let mut events = [UNUSED; 64];
    arm();
    let result = receiver.receive(input, &mut events);
    let allocations = disarm();
    (allocations, result.is_ok())
}

/// The events one call passes on, in storage with room for all of them.
fn received(port: &mut NativeMidi2Port, input: &[u8]) -> Result<Vec<NativeMidiEventDto>, NativeMidiReceiveError> {
    let mut events = vec![UNUSED; input.len() / 8];
    let written = port.receive(input, &mut events)?;
    events.truncate(written);
    Ok(events)
}

#[test]
fn receiving_asks_for_no_memory_on_any_path() {
    let mut measured = Vec::new();
    {
        let (mut sender, mut receiver) = ports();
        let start = sender.encode(note(1, ExportEventKindDto::NoteStart, 1, 1)).unwrap().concat();
        measured.push(("note start", count(&mut receiver, &start), true));
        let end = sender.encode(note(2, ExportEventKindDto::NoteEnd, 1, 1)).unwrap().concat();
        measured.push(("note end", count(&mut receiver, &end), true));
        let tuning = sender.update(next_state(2, 3)).unwrap().concat();
        measured.push(("tuning update", count(&mut receiver, &tuning), true));
        let shaped = sender.encode(expression(4, 2)).unwrap().concat();
        measured.push(("expression update", count(&mut receiver, &shaped), true));
        measured.push(("empty input", count(&mut receiver, &[]), true));
        measured.push(("truncated packet", count(&mut receiver, &start[..4]), false));
        measured.push(("unsupported packet type", count(&mut receiver, &[0x10, 0, 0, 0]), false));
        let stale = initial_tuning_bytes();
        measured.push(("stale tuning", count(&mut receiver, &stale), false));
        measured.push(("unmatched note end", count(&mut receiver, &end), false));
        let three = [
            sender.encode(note(5, ExportEventKindDto::NoteStart, 2, 2)).unwrap().concat(),
            sender.encode(note(6, ExportEventKindDto::NoteEnd, 2, 2)).unwrap().concat(),
            sender.encode(note(7, ExportEventKindDto::NoteStart, 3, 2)).unwrap().concat(),
        ]
        .concat();
        let mut small = [UNUSED; 1];
        arm();
        let result = receiver.receive(&three, &mut small);
        let allocations = disarm();
        measured.push(("more events than storage", (allocations, result.is_ok()), false));
    }
    let mut failures = Vec::new();
    for (name, (allocations, succeeded), expected_success) in &measured {
        println!("{name}: {allocations} allocations, succeeded {succeeded}");
        if *allocations != 0 || succeeded != expected_success {
            failures.push(*name);
        }
    }
    assert!(failures.is_empty(), "receive asked for memory or answered wrongly: {failures:?}");
}

/// The tuning transaction of revision 1, which a receiver at revision 2 refuses as stale.
fn initial_tuning_bytes() -> Vec<u8> {
    let mut sender = NativeMidi2Port::new(None, true, 0x7f, 0, 96).unwrap();
    sender.prepare(initial()).unwrap().concat()
}

/// A note start, a tuning update, an expression and a note end, as the sender
/// encodes them, each with what the receiver must pass on. The note start,
/// tuning and note end values are what the function before the rebuild gave
/// for the same messages (recorded 2026-11-24); that function dropped the
/// expression.
#[test]
fn a_recorded_sequence_passes_on_every_kind_value_for_value() {
    let (mut sender, mut receiver) = ports();
    let start = sender.encode(note(1, ExportEventKindDto::NoteStart, 7, 1)).unwrap().concat();
    assert_eq!(
        received(&mut receiver, &start).unwrap(),
        [NativeMidiEventDto::NoteOn { voice: 1, n_per: 0, n_gen: 1, frequency_hz: 440.0, state_revision: 1 }]
    );
    let next = next_state(2, 2);
    let tuning = sender.update(next.clone()).unwrap().concat();
    assert_eq!(
        received(&mut receiver, &tuning).unwrap(),
        [NativeMidiEventDto::Tuning {
            state_revision: 2,
            effective_sequence: 2,
            tuning: DtTuningDto {
                period_cents: 1200.0,
                generator_cents: 700.0,
                reference_tone_hz: 440.49,
                tone_diamond_x: 55.0,
                tone_diamond_y: 0.0,
            },
        }]
    );
    assert_eq!(receiver.snapshot(), Some(&next));
    assert_eq!(receiver.snapshot(), Some(&melo_api::validate_realtime_snapshot(next).unwrap()));
    let shaped = sender.encode(expression(3, 2)).unwrap().concat();
    assert_eq!(
        received(&mut receiver, &shaped).unwrap(),
        [NativeMidiEventDto::Expression {
            state_revision: 2,
            expression: ExpressionSnapshotDto {
                arousal: 0.25,
                blue_axis: -0.5,
                motion_vibrato_intensity: 0.75,
                tremolo_intensity: 0.125,
            },
        }]
    );
    let end = sender.encode(note(4, ExportEventKindDto::NoteEnd, 7, 2)).unwrap().concat();
    assert_eq!(received(&mut receiver, &end).unwrap(), [NativeMidiEventDto::NoteOff { voice: 1 }]);
    assert!(received(&mut receiver, &tuning).unwrap().is_empty(), "a repeated tuning passes on nothing");
}

/// Storage that is too small refuses the call, states the room it needs, and
/// commits nothing: the same input then succeeds in storage of that size.
#[test]
fn storage_that_is_too_small_refuses_the_call_and_commits_nothing() {
    let (mut sender, mut receiver) = ports();
    let input = [
        sender.encode(note(1, ExportEventKindDto::NoteStart, 1, 1)).unwrap().concat(),
        sender.update(next_state(2, 2)).unwrap().concat(),
        sender.encode(expression(3, 2)).unwrap().concat(),
    ]
    .concat();
    let mut small = [UNUSED; 2];
    let refused = receiver.receive(&input, &mut small).unwrap_err();
    assert_eq!(refused, NativeMidiReceiveError::StorageFull { needed: 3, capacity: 2 });
    assert_eq!(ApiError::from(refused).code_text(), "midi.queue.full");
    assert_eq!(receiver.snapshot(), Some(&initial()));
    let mut room = [UNUSED; 3];
    assert_eq!(receiver.receive(&input, &mut room), Ok(3));
    assert!(matches!(room[0], NativeMidiEventDto::NoteOn { .. }));
    assert!(matches!(room[1], NativeMidiEventDto::Tuning { state_revision: 2, .. }));
    assert!(matches!(room[2], NativeMidiEventDto::Expression { state_revision: 2, .. }));
}

/// A call that fails part-way commits nothing: a note start and a tuning
/// update followed by a refused packet leave the port as it was.
#[test]
fn a_call_that_fails_part_way_commits_nothing() {
    let (mut sender, mut receiver) = ports();
    let start = sender.encode(note(1, ExportEventKindDto::NoteStart, 1, 1)).unwrap().concat();
    let tuning = sender.update(next_state(2, 2)).unwrap().concat();
    let stale = initial_tuning_bytes();
    let refused = received(&mut receiver, &[start.clone(), tuning.clone(), stale].concat()).unwrap_err();
    assert_eq!(ApiError::from(refused).code_text(), "realtime.revision.stale");
    assert_eq!(receiver.snapshot(), Some(&initial()));
    let refused = received(&mut receiver, &[start.clone(), start[..4].to_vec()].concat()).unwrap_err();
    assert_eq!(refused, NativeMidiReceiveError::UmpTruncated { offset: start.len() });
    assert_eq!(received(&mut receiver, &start).unwrap().len(), 1, "the note start was not committed before");
    assert_eq!(received(&mut receiver, &tuning).unwrap().len(), 1, "the tuning was not committed before");
}
