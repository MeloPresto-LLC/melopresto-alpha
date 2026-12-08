#![allow(non_snake_case)]

use melo_staff::*;
mod support;

fn state(reference: ReferenceProjection, generator_cents: f64) -> MeloStaffStateV2 {
    MeloStaffStateV2 {
        scale: ["M2", "m2", "M2", "M2", "M2", "m2", "M2"]
            .iter()
            .map(|label| label.to_string())
            .collect(),
        collection_rotation: 0,
        mode_rotation: 0,
        generator_cents,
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
        reference,
    }
}

#[test]
fn forward_projection_uses_the_effective_reference_for_every_conventional_field() {
    let projected = state(support::reference(('G', 0, 4)), 700.0)
        .note_sounding_pitch(0, 0, &dt_tuning::Dtf0JiMap::default())
        .unwrap();

    assert_eq!(projected.key_number, 67);
    assert_eq!(
        (projected.step, projected.alter, projected.octave),
        ('G', 0, 4)
    );
    assert!(projected.cents_offset.abs() < 1e-9);
}

#[test]
fn reverse_entry_uses_the_effective_reference_at_the_note_position() {
    let projected = state(support::reference(('G', 0, 4)), 700.0)
        .note_from_standard_pitch('G', 0, 4, &dt_tuning::Dtf0JiMap::default())
        .unwrap();

    assert_eq!((projected.nPer, projected.nGen), (0, 0));
    assert_eq!(projected.key_number, 67);
}

#[test]
fn sustained_note_observation_uses_the_harmony_reference_without_folding() {
    let onset = state(support::reference(('D', 0, 4)), 700.0);
    let later = state(support::reference(('G', 0, 4)), 700.0);
    let result = later.reframe_note(&onset, 0, 0, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!((result.nPer, result.nGen), (-1, 1));
    assert!((result.frequency_hz - onset.note_sounding_pitch(0, 0, &dt_tuning::Dtf0JiMap::default()).unwrap().frequency_hz).abs() < 1e-9);
    // A twelve-fifth excursion coincides in 12-TET sound, but retains its path.
    let far = state(support::relative(700.0, 7, -12), 700.0);
    let outward = far.reframe_note(&onset, 0, 0, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!((outward.nPer, outward.nGen), (-7, 12));
    let returned = onset.reframe_note(&far, outward.nPer, outward.nGen, &dt_tuning::Dtf0JiMap::default()).unwrap();
    assert_eq!((returned.nPer, returned.nGen), (0, 0));
}

#[test]
fn full_tie_continuation_finds_only_an_exact_new_state_identity() {
    let old = state(support::reference(('D', 0, 4)), 700.0)
        .note_sounding_pitch(0, 0, &dt_tuning::Dtf0JiMap::default())
        .unwrap();
    let new_state = state(support::reference(('G', 0, 4)), 700.0);
    let continuation = new_state
        .note_continuation_for_frequency(old.frequency_hz, &dt_tuning::Dtf0JiMap::default())
        .unwrap();

    assert_eq!((continuation.nPer, continuation.nGen), (-1, 1));
    assert!((continuation.frequency_hz - old.frequency_hz).abs() < 1e-9);

    let inexact = state(
        support::reference(('G', 0, 4)),
        1200.0 * 10.0 / 17.0,
    );
    assert!(matches!(
        inexact.note_continuation_for_frequency(old.frequency_hz, &dt_tuning::Dtf0JiMap::default()),
        Err(MeloStaffError::ImpossibleContinuation { .. })
    ));
}
