// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! How loud the singer is. The core ends every sample with `tanh`, so no
//! sample's magnitude passes 1 before the level, and none passes the level
//! after it: at the default level 0.8 the output stays within 0.8, for one
//! voice and for all 32, at the firmest touch. The peaks are printed.
mod common;
use common::*;
use melosinger_support::{DEFAULT_LEVEL, VOICES};

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |peak, v| peak.max(v.abs()))
}

#[test]
fn no_sample_passes_the_level_for_one_voice_or_all_of_them() {
    assert_eq!((DEFAULT_LEVEL, VOICES), (0.8, 32));
    // One voice at the firmest touch: every natural note-button of the default button-field.
    let mut loudest_one = (0.0f32, String::new());
    for (name, n_per, n_gen) in note_buttons() {
        let mut singer = singer();
        if singer.note_start(1, n_per, n_gen, 1.0).is_err() {
            continue;
        }
        let one = peak(&render(&mut singer, 1.5));
        assert!(one <= DEFAULT_LEVEL, "{name}: one voice peaks at {one}");
        if one > loudest_one.0 {
            loudest_one = (one, name);
        }
    }
    // 32 voices at the firmest touch: 32 different note-buttons, and 32 notes at one pitch (their
    // waves add in step, the most the core can be asked for).
    let mut singer = singer();
    let mut held = 0;
    for (_, n_per, n_gen) in note_buttons() {
        if held < VOICES
            && singer
                .note_start(held as u16 + 1, n_per, n_gen, 1.0)
                .is_ok()
        {
            held += 1;
        }
    }
    assert_eq!(held, VOICES);
    let spread = peak(&render(&mut singer, 1.5));
    let mut singer = common::singer();
    for id in 0..VOICES as u16 {
        singer.note_start_at_pitch(id + 1, 440.0, 1.0).unwrap();
    }
    assert_eq!(singer.held_notes(), VOICES);
    let stacked = peak(&render(&mut singer, 1.5));
    // At the highest level the parameter allows, the same 32 notes reach the core's own bound.
    singer.set_level(1.0);
    let at_full_level = peak(&render(&mut singer, 0.5));
    eprintln!(
        "PEAKS at level {DEFAULT_LEVEL}, strength 1.0: one voice {:.4} (loudest: {}), 32 note-buttons {spread:.4}, 32 notes at one pitch {stacked:.4}; at level 1.0, 32 notes at one pitch {at_full_level:.6}",
        loudest_one.0, loudest_one.1
    );
    assert!(
        loudest_one.0 > 0.05,
        "one voice is heard: {}",
        loudest_one.0
    );
    assert!(
        spread <= DEFAULT_LEVEL && stacked <= DEFAULT_LEVEL,
        "{spread} {stacked}"
    );
    assert!(at_full_level <= 1.0, "{at_full_level}");
}
