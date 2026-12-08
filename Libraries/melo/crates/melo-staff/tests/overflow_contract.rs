#![allow(non_snake_case)]
//! Octave-overflow contract: extreme `nPer` reaching the Do-register
//! arithmetic must surface as an error, never wrap or panic (adversarial
//! review 2026-08-25, octave-overflow family). `note_placement` validates
//! `nGen` but accepts any `nPer` by the Kernel's documented contract.

use melo_staff::*;
mod support;

/// A valid diatonic 12-TET state: 5L2S embedding, one period from Do register
/// 4, no absolute reference — the same shape `musicxml_contract.rs` uses.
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
fn note_placement_survives_extreme_nPer() {
    let state = diatonic_12tet_state();
    assert_eq!(
        state.note_placement(i32::MIN, 0),
        Err(MeloStaffError::OctaveOverflow { nPer: i32::MIN })
    );
    assert_eq!(
        state.note_placement(i32::MAX, 17),
        Err(MeloStaffError::OctaveOverflow { nPer: i32::MAX })
    );
}

#[test]
fn standard_fallback_pitch_survives_extreme_nPer() {
    let state = diatonic_12tet_state();
    assert_eq!(
        state.standard_fallback_pitch(i32::MIN, 0),
        Err(MeloStaffError::OctaveOverflow { nPer: i32::MIN })
    );
    assert_eq!(
        state.standard_fallback_pitch(i32::MAX, 0),
        Err(MeloStaffError::OctaveOverflow { nPer: i32::MAX })
    );
}

#[test]
fn standard_fallback_pitch_domain_is_exactly_an_i32_key_number() {
    // Re0 = 62, nGen = 14 (alter = 2): key number 62 + 12·nPer + 7·14 lands
    // exactly on i32::MIN for nPer = -178_956_984. The 12·nPer product and
    // the natural-pitch subtraction both leave i32, but the key number
    // itself fits, so the spelling must succeed — the error domain is the
    // key number, not any intermediate.
    let state = diatonic_12tet_state();
    let boundary = state
        .standard_fallback_pitch(-178_956_984, 14)
        .expect("i32::MIN key number is inside the fallback domain");
    assert_eq!(boundary.step, 'D');
    assert_eq!(boundary.alter, 2);
    assert_eq!(boundary.octave, -178_956_972);
    // One period lower leaves i32 and must report the overflow.
    assert_eq!(
        state.standard_fallback_pitch(-178_956_985, 14),
        Err(MeloStaffError::OctaveOverflow { nPer: -178_956_985 })
    );
}

#[test]
fn conventional_entry_survives_extreme_octave() {
    // Extreme conventional octaves must be refused before arithmetic can overflow.
    let state = diatonic_12tet_state();
    for octave in [i32::MIN, -178_956_971, 178_956_970, i32::MAX] {
        assert!(melo_staff::SpelledPitch::new('C', 0, octave)
            .and_then(|tonic| melo_staff::StaffRequestV3::standard_diatonic_for_tonic(tonic, 0)).is_err());
        for result in [
            state.note_from_standard_pitch('C', 0, octave, &dt_tuning::Dtf0JiMap::default()).map(|_| ()),

        ] {
            match result {
                Err(MeloStaffError::Reference(
                    ReferenceError::PitchOctaveNoFrequency { .. }
                    | ReferenceError::RelativeFrequencyNoFrequency { .. },
                )) => {}
                other => panic!("octave {octave} produced {other:?}"),
            }
        }
    }
}

#[test]
fn tonic_pitch_label_survives_extreme_period_index() {
    let state = diatonic_12tet_state();
    assert!(matches!(
        state.tonic_pitch_label_in_period(i32::MAX),
        Err(MeloStaffError::OctaveOverflow { .. })
    ));
    assert!(matches!(
        state.tonic_pitch_label_in_period(i32::MIN),
        Err(MeloStaffError::OctaveOverflow { .. })
    ));
}
