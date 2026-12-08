// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The neutral typed operations of MeloPresto Synth (`SynthOp`): every plug-in
//! shell (the desktop VST3 instrument, the AAP plug-in in MeloPresto
//! Jammer's package) translates its
//! own wire format into these, and the adapter knows no format. The VST3
//! translation itself is pinned by `tests/melo_synth_adapter.rs`.

use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melo_synth_bridge::melo_synth::registry::{
    PARAM_AROUSAL, PARAM_BLUE_AXIS, PARAM_OUTPUT_VOLUME,
};
use melo_synth_bridge::melo_synth::{MeloSynth, SynthOp, TimedOp, MAX_VOICES};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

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
        if armed() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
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

fn library() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    library_text_from_dir(&dir).expect("Sounds/library reads")
}

fn synth() -> MeloSynth {
    let mut s = MeloSynth::new(&library(), false).expect("adapter");
    s.prepare(48_000.0, 1024).expect("prepare");
    s
}

fn at(sample_offset: u32, op: SynthOp) -> TimedOp {
    TimedOp { sample_offset, op }
}

fn run(
    s: &mut MeloSynth,
    ops: &[TimedOp],
    frames: usize,
) -> melo_synth_bridge::melo_synth::ProcessInfo {
    let mut l = vec![0.0f32; frames];
    let mut r = vec![0.0f32; frames];
    s.process(ops, &mut l, &mut r, frames).expect("process")
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (b / a).log2()
}

#[test]
fn a_note_start_sounds_the_stated_frequency_exactly() {
    let mut s = synth();
    for (voice, hz) in [(1u32, 220.0f64), (2, 293.664_768), (3, 8372.018)] {
        run(
            &mut s,
            &[at(
                0,
                SynthOp::NoteStart {
                    voice,
                    frequency_hz: hz,
                    strength: 0.8,
                },
            )],
            16,
        );
        let v = s.host_voice(voice).expect("voice");
        assert_eq!(v.base_hz, hz as f32);
        assert!(cents(hz, f64::from(v.sounding_hz)).abs() < 0.01);
    }
}

#[test]
fn a_held_note_takes_a_pitch_offset_and_a_lattice_position() {
    let mut s = synth();
    run(
        &mut s,
        &[at(
            0,
            SynthOp::NoteStart {
                voice: 5,
                frequency_hz: 330.0,
                strength: 0.8,
            },
        )],
        16,
    );
    let info = run(
        &mut s,
        &[
            at(
                0,
                SynthOp::NotePitchOffset {
                    voice: 5,
                    cents: -35.0,
                },
            ),
            at(
                0,
                SynthOp::NoteLattice {
                    voice: 5,
                    n_per: 1,
                    n_gen: -4,
                },
            ),
        ],
        16,
    );
    assert_eq!(info.rejected_events, 0);
    let v = s.host_voice(5).unwrap();
    assert_eq!(
        v.lattice,
        Some(melo_api::HostVoiceLatticeDto { nPer: 1, nGen: -4 })
    );
    assert!((cents(330.0, f64::from(v.sounding_hz)) + 35.0).abs() < 0.01);
}

#[test]
fn operations_on_an_unknown_voice_and_unknown_parameters_are_refused_and_counted() {
    let mut s = synth();
    let info = run(
        &mut s,
        &[
            at(0, SynthOp::NoteEnd { voice: 77 }),
            at(
                0,
                SynthOp::NotePitchOffset {
                    voice: 77,
                    cents: 1.0,
                },
            ),
            at(
                0,
                SynthOp::NoteLattice {
                    voice: 77,
                    n_per: 0,
                    n_gen: 0,
                },
            ),
            at(
                0,
                SynthOp::Param {
                    id: 0xDEAD,
                    plain: 0.0,
                },
            ),
            at(
                0,
                SynthOp::NoteStart {
                    voice: 1,
                    frequency_hz: f64::NAN,
                    strength: 0.8,
                },
            ),
        ],
        16,
    );
    assert_eq!(info.rejected_events, 5);
}

#[test]
fn a_parameter_operation_states_its_plain_value() {
    let mut s = synth();
    run(
        &mut s,
        &[
            at(
                0,
                SynthOp::Param {
                    id: PARAM_AROUSAL,
                    plain: 0.5,
                },
            ),
            at(
                0,
                SynthOp::Param {
                    id: PARAM_BLUE_AXIS,
                    plain: -1.0,
                },
            ),
            at(
                0,
                SynthOp::Param {
                    id: PARAM_OUTPUT_VOLUME,
                    plain: 0.25,
                },
            ),
        ],
        16,
    );
    assert_eq!(s.param_plain(PARAM_AROUSAL), Some(0.5));
    assert_eq!(s.param_plain(PARAM_BLUE_AXIS), Some(-1.0));
    assert_eq!(s.param_plain(PARAM_OUTPUT_VOLUME), Some(0.25));
}

#[test]
fn same_offset_operations_apply_ends_first_then_parameters_then_starts() {
    let mut s = synth();
    run(
        &mut s,
        &[at(
            0,
            SynthOp::NoteStart {
                voice: 7,
                frequency_hz: 220.0,
                strength: 0.9,
            },
        )],
        16,
    );
    let info = run(
        &mut s,
        &[
            at(
                0,
                SynthOp::NotePitchOffset {
                    voice: 8,
                    cents: 25.0,
                },
            ),
            at(
                0,
                SynthOp::NoteLattice {
                    voice: 8,
                    n_per: 1,
                    n_gen: -4,
                },
            ),
            at(
                0,
                SynthOp::NoteStart {
                    voice: 8,
                    frequency_hz: 330.0,
                    strength: 0.9,
                },
            ),
            at(0, SynthOp::NoteEnd { voice: 7 }),
        ],
        16,
    );
    assert_eq!(info.rejected_events, 0, "{info:?}");
    assert!(s.host_voice(7).unwrap().releasing);
    let v = s.host_voice(8).unwrap();
    assert_eq!(
        v.lattice,
        Some(melo_api::HostVoiceLatticeDto { nPer: 1, nGen: -4 })
    );
}

#[test]
fn all_notes_off_keeps_tails_and_reset_silences() {
    let mut s = synth();
    run(
        &mut s,
        &[at(
            0,
            SynthOp::NoteStart {
                voice: 1,
                frequency_hz: 220.0,
                strength: 0.9,
            },
        )],
        64,
    );
    run(&mut s, &[at(0, SynthOp::AllNotesOff)], 64);
    assert!(s.host_voice(1).unwrap().releasing);
    let info = run(&mut s, &[at(0, SynthOp::Reset)], 64);
    assert_eq!(info.host_voices, 0);
    assert_eq!(info.active_voices, 0);
}

#[test]
fn operations_do_not_allocate_after_prepare() {
    let mut s = synth();
    let mut ops = Vec::new();
    for i in 0..MAX_VOICES as u32 + 1 {
        ops.push(at(
            i * 5,
            SynthOp::NoteStart {
                voice: i,
                frequency_hz: 110.0 * f64::from(i + 1),
                strength: 0.8,
            },
        ));
        ops.push(at(
            i * 5,
            SynthOp::NoteLattice {
                voice: i,
                n_per: 0,
                n_gen: -4,
            },
        ));
    }
    ops.push(at(
        300,
        SynthOp::NotePitchOffset {
            voice: 3,
            cents: 20.0,
        },
    ));
    ops.push(at(
        400,
        SynthOp::Param {
            id: PARAM_BLUE_AXIS,
            plain: 0.7,
        },
    ));
    ops.push(at(700, SynthOp::NoteEnd { voice: 3 }));
    ops.push(at(900, SynthOp::AllNotesOff));
    ops.push(at(1000, SynthOp::Reset));
    let mut l = vec![0.0f32; 1024];
    let mut r = vec![0.0f32; 1024];
    s.process(&[], &mut l, &mut r, 1024).unwrap();
    ALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    s.process(&ops, &mut l, &mut r, 1024).unwrap();
    for _ in 0..4 {
        s.process(&[], &mut l, &mut r, 1024).unwrap();
    }
    ARMED.with(|a| a.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
}
