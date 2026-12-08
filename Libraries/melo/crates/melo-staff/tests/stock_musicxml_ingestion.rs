// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

use melo_staff::{LatticePositionV1, StaffRequestV3, SpelledPitch};

#[test]
fn conventional_tonic_constructor_is_kernel_owned() {
    let state = StaffRequestV3::standard_diatonic_for_tonic(SpelledPitch::new('G', 0, 4).unwrap(), 0).unwrap().resolve()
        .expect("G4 Do-mode state");
    let label = state.tonic_pitch_label().expect("tonic label");
    assert_eq!(label.label, "G4");
    assert_eq!(state.mode_rotation, 0);
    state.validate().expect("valid state");
}

#[test]
fn extent_fitting_covers_the_complete_melody() {
    let state = StaffRequestV3::standard_diatonic_for_tonic(SpelledPitch::new('C', 0, 4).unwrap(), 0).unwrap().resolve()
        .expect("C4 Do-mode state");
    let notes: Vec<LatticePositionV1> = [('B', 0, 2), ('C', 0, 5)]
        .into_iter()
        .map(|(step, alter, octave)| {
            let pitch = state.note_from_standard_pitch(step, alter, octave, &dt_tuning::Dtf0JiMap::default()).unwrap();
            LatticePositionV1 {
                nPer: pitch.nPer,
                nGen: pitch.nGen,
            }
        })
        .collect();
    let fitted = state
        .fit_extent_to_notes(&notes)
        .expect("valid notes")
        .expect("non-empty extent");
    assert_eq!(fitted.lower, notes[0]);
    assert_eq!(fitted.upper, notes[1]);
}
