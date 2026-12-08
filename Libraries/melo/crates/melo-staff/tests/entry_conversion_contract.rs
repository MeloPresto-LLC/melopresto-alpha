#![allow(non_snake_case)]
//! Note-entry conversion contract (MeloStaff Milestone 1 Decision 7a):
//! conventional step/alter/octave input converts to a validated lattice
//! identity, and the conversion is the exact inverse of the Kernel's
//! standard fallback projection — round-trip parity across the whole
//! 35-class vocabulary and several registers, no drift.

use melo_staff::*;
mod support;

fn diatonic_12tet_state() -> MeloStaffStateV2 {
    MeloStaffStateV2 {
        scale: ["M2", "m2", "M2", "M2", "M2", "m2", "M2"]
            .iter()
            .map(|label| label.to_string())
            .collect(),
        collection_rotation: 0,
        mode_rotation: 0,
        generator_cents: 700.0,
        period_cents: PERIOD_CENTS_V1,
        embedding: MosEmbeddingV1 {
            large_steps: 5,
            small_steps: 2,
        },
        extent: StaffExtentV1 {
            lower: LatticePositionV1 { nPer: 1, nGen: -2 },
            upper: LatticePositionV1 { nPer: 2, nGen: -2 },
        },
        tonic_ambit: None,
        tone_diamond: None,
        reference: support::reference(('D', 0, 4)),
    }
}

#[test]
fn every_class_and_register_round_trips_through_the_fallback_projection() {
    let state = diatonic_12tet_state();
    for nGen in -17..=17 {
        for nPer in -3..=3 {
            let pitch = state
                .standard_fallback_pitch(nPer, nGen)
                .expect("in-scope identity has a structural fallback spelling");
            if state.note_sounding_pitch(nPer, nGen, &dt_tuning::Dtf0JiMap::default()).is_err() {
                continue;
            }
            let back = state
                .note_from_standard_pitch(pitch.step, pitch.alter, pitch.octave, &dt_tuning::Dtf0JiMap::default())
                .expect("projected pitch converts back");
            assert_eq!(
                (back.nPer, back.nGen),
                (nPer, nGen),
                "round-trip parity for step {} alter {} octave {}",
                pitch.step,
                pitch.alter,
                pitch.octave
            );
        }
    }
}

#[test]
fn known_anchor_pitches_convert_to_their_pinned_identities() {
    let state = diatonic_12tet_state();
    // Pinned against the shipped conformance fixture melo-12tet-diatonic:
    // C3 is (0,-2) Do, D4 is (0,0) Re, E5 is (0,2) Mi, F2 is (0,-3) Fa,
    // C4 is (1,-2) the Do one period up.
    for (step, alter, octave, expected) in [
        ('C', 0, 3, (0, -2)),
        ('D', 0, 4, (0, 0)),
        ('E', 0, 5, (0, 2)),
        ('F', 0, 2, (0, -3)),
        ('C', 0, 4, (1, -2)),
    ] {
        let projection = state.note_from_standard_pitch(step, alter, octave, &dt_tuning::Dtf0JiMap::default()).unwrap();
        assert_eq!((projection.nPer, projection.nGen), expected);
    }
}

#[test]
fn out_of_vocabulary_spellings_are_rejected() {
    let state = diatonic_12tet_state();
    // Quadruple alterations fall outside the 35-class vocabulary.
    assert!(state.note_from_standard_pitch('C', 4, 4, &dt_tuning::Dtf0JiMap::default()).is_err());
    assert!(state.note_from_standard_pitch('B', -4, 4, &dt_tuning::Dtf0JiMap::default()).is_err());
    // Unknown letters are rejected outright.
    assert!(state.note_from_standard_pitch('H', 0, 4, &dt_tuning::Dtf0JiMap::default()).is_err());
}
