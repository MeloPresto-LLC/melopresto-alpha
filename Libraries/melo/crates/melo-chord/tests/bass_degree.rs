// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

use melo_chord::{BassDegree, BassDegreeError, ChordModeFrame};
use melo_note_class::NoteClass;

fn note(ngen: i32) -> NoteClass {
    NoteClass::from_nGen(ngen).unwrap()
}

#[test]
fn applied_so_mode_third_on_re_is_fi() {
    let frame = ChordModeFrame::new(note(-1), note(0)).unwrap();
    assert_eq!(frame.resolve(BassDegree::new(3).unwrap()).unwrap(), note(4));
    assert_eq!(frame.degree_of(note(4)).unwrap().get(), 3);
}

#[test]
fn modal_species_is_not_a_generic_member_degree() {
    let frame = ChordModeFrame::new(note(-1), note(-2)).unwrap();
    assert_eq!(
        frame.resolve(BassDegree::new(7).unwrap()).unwrap(),
        note(-4)
    );
    assert_eq!(
        frame.degree_of(note(3)),
        Err(BassDegreeError::OutsideMode { n_gen: 3 })
    );
}

#[test]
fn all_native_modes_follow_the_independent_diatonic_spelling() {
    let cycle = [-2, 0, 2, -3, -1, 1, 3];
    for (start, root) in cycle.iter().enumerate() {
        let frame = ChordModeFrame::new(note(*root), note(*root)).unwrap();
        for degree in 1..=7 {
            let expected = note(cycle[(start + degree as usize - 1) % 7]);
            let degree = BassDegree::new(degree).unwrap();
            assert_eq!(frame.resolve(degree).unwrap(), expected);
            assert_eq!(frame.degree_of(expected).unwrap(), degree);
        }
    }
}

#[test]
fn full_namespace_transplants_preserve_exact_generator_difference() {
    let cycle = [-2, 0, 2, -3, -1, 1, 3];
    for base in -17..=17 {
        for (start, root) in cycle.iter().enumerate() {
            let frame = ChordModeFrame::new(note(*root), note(base)).unwrap();
            for degree in 1..=7 {
                let expected = cycle[(start + degree as usize - 1) % 7] - root + base;
                let degree = BassDegree::new(degree).unwrap();
                let result = frame.resolve(degree);
                if (-17..=17).contains(&expected) {
                    assert_eq!(result.unwrap(), note(expected));
                    assert_eq!(frame.degree_of(note(expected)).unwrap(), degree);
                } else {
                    assert_eq!(result, Err(BassDegreeError::OutOfScope { n_gen: expected }));
                }
            }
        }
    }
}

#[test]
fn invalid_degrees_and_nondiatonic_shape_roots_are_rejected() {
    for invalid in [0, 8, 9, 255] {
        assert_eq!(
            BassDegree::new(invalid),
            Err(BassDegreeError::InvalidDegree { degree: invalid, min: 1, max: 7 })
        );
    }
    assert_eq!(
        ChordModeFrame::new(note(4), note(0)),
        Err(BassDegreeError::NonDiatonicShape { n_gen: 4 })
    );
}
