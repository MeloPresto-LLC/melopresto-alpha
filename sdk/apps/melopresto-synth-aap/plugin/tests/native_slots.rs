// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The hand-over of whole stated states from the audio thread to the
//! plug-in's MeloPresto Support worker: the newest whole state is never lost.

use melopresto_synth_aap::native::NativeShared;
use std::sync::Arc;

/// The audio thread hands state 4 over into the slot of an older state at
/// the worst moment for the worker, which has just taken state 3 from the
/// other slot and is looking at the older one. State 4 must still be taken.
#[test]
fn a_state_handed_over_while_the_worker_takes_another_is_taken() {
    let shared = NativeShared::new();
    let audio = Arc::clone(&shared);
    // State 1 goes into the first slot; while the worker holds it, state 3
    // goes into the second.
    shared.publish(b"one", 1);
    let first = shared.take_newest_between(&mut |point| {
        if point == 0 {
            audio.publish(b"three", 3);
        }
    });
    assert_eq!(first.map(|(generation, _)| generation), Some(1));
    // The worker takes state 3; after it hands that slot back, state 4 goes into the first slot.
    let mut published = false;
    let second = shared.take_newest_between(&mut |point| {
        if point == 1 && !published {
            published = true;
            audio.publish(b"four", 4);
        }
    });
    assert_eq!(second.map(|(generation, _)| generation), Some(3));
    assert!(published, "the interleaving point was reached");
    let third = shared.take_newest();
    assert_eq!(
        third.map(|(generation, bytes)| (generation, bytes)),
        Some((4, b"four".to_vec())),
        "state 4 was lost"
    );
}
