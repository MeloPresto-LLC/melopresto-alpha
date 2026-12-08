#![allow(non_snake_case)]

use melo_staff::*;
mod support;

fn state() -> MeloStaffStateV2 {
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
        tonic_ambit: Some(TonicAmbitV1::TonicBounded),
        tone_diamond: None,
        reference: support::reference(('D', 0, 4)),
    }
}

#[test]
fn extent_wire_shape_is_two_lattice_positions_and_rejects_inversion() {
    let state = state();
    state.validate().expect("ordered two-bound extent");
    let json = serde_json::to_string(&state.extent).unwrap();
    assert_eq!(
        json,
        r#"{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}}"#
    );
    assert!(!json.contains("lower_do_register"));
    assert!(!json.contains("period_count"));

    let mut inverted = state;
    inverted.extent.lower = LatticePositionV1 { nPer: 2, nGen: -2 };
    inverted.extent.upper = LatticePositionV1 { nPer: 1, nGen: -2 };
    assert!(inverted.validate().is_err());
}

#[test]
fn fit_and_widen_keep_extent_kernel_owned() {
    let state = state();
    let middle = LatticePositionV1 { nPer: 0, nGen: 0 };
    assert_eq!(
        state.widen_extent(state.extent, middle).unwrap(),
        state.extent
    );

    let low = LatticePositionV1 { nPer: 0, nGen: -2 };
    let widened = state.widen_extent(state.extent, low).unwrap();
    assert_eq!(widened.lower, low);
    assert_eq!(widened.upper, state.extent.upper);

    let notes = [
        LatticePositionV1 { nPer: 0, nGen: 0 },
        LatticePositionV1 { nPer: 1, nGen: 0 },
        LatticePositionV1 { nPer: -1, nGen: 1 },
    ];
    let fitted = state.fit_extent_to_notes(&notes).unwrap().unwrap();
    assert_eq!(fitted.lower, notes[2]);
    assert_eq!(fitted.upper, notes[1]);
    assert_eq!(state.fit_extent_to_notes(&[]).unwrap(), None);
}

#[test]
fn frame_never_contracts_inside_the_stored_edit_session_extent() {
    let mut state = state();
    state.extent = StaffExtentV1 {
        lower: LatticePositionV1 { nPer: -1, nGen: 0 },
        upper: LatticePositionV1 { nPer: 2, nGen: 0 },
    };
    let inward_melody = MelodyV1 {
        notes: vec![MelodyNoteV1 { nPer: 0, nGen: 0 }],
    };
    let frame = state
        .frame_for_melody(&inward_melody, TonicAmbitV1::TonicBounded)
        .unwrap();
    assert_eq!(frame.segments.first().unwrap().lower_cents, -200.0);
    assert!(
        (frame.segments.last().unwrap().upper_cents - (3400.0 + 1200.0 * (9.0_f64 / 8.0).log2()))
            .abs()
            < 1e-7
    );
}

#[test]
fn every_vocal_default_stays_centred_on_its_declared_range() {
    let state = state();
    let soprano = state
        .default_extent_for_vocal_range(60, 79, VocalPartRoleV1::Soprano)
        .unwrap();
    let alto = state
        .default_extent_for_vocal_range(55, 74, VocalPartRoleV1::Alto)
        .unwrap();
    let tenor = state
        .default_extent_for_vocal_range(48, 69, VocalPartRoleV1::Tenor)
        .unwrap();
    let bass = state
        .default_extent_for_vocal_range(41, 60, VocalPartRoleV1::Bass)
        .unwrap();

    for (extent, centre) in [
        (soprano, LatticePositionV1 { nPer: 0, nGen: 1 }),
        (alto, LatticePositionV1 { nPer: -1, nGen: 2 }),
        (tenor, LatticePositionV1 { nPer: -2, nGen: 3 }),
        (bass, LatticePositionV1 { nPer: -1, nGen: 0 }),
    ] {
        assert_eq!(
            extent,
            StaffExtentV1 {
                lower: centre,
                upper: centre
            }
        );
    }

    let mut transposed = state.clone();
    transposed.reference = support::reference(('G', 0, 3));
    for (low, high, role) in [
        (60, 79, VocalPartRoleV1::Soprano),
        (55, 74, VocalPartRoleV1::Alto),
        (48, 69, VocalPartRoleV1::Tenor),
        (41, 60, VocalPartRoleV1::Bass),
    ] {
        assert_eq!(
            transposed
                .default_extent_for_vocal_range(low, high, role)
                .unwrap(),
            state
                .default_extent_for_vocal_range(low, high, role)
                .unwrap(),
            "Moveable Do: key changes preserve the centre-note lattice identity"
        );
    }
}

#[test]
fn empty_vocal_frames_expose_their_non_do_period_origins() {
    let base = state();
    let cases = [
        (60, 79, VocalPartRoleV1::Soprano, 300.0),
        (55, 74, VocalPartRoleV1::Alto, 800.0),
        (48, 69, VocalPartRoleV1::Tenor, 100.0),
        (41, 60, VocalPartRoleV1::Bass, 1000.0),
    ];
    for (low, high, role, expected_do_cents) in cases {
        let mut vocal = base.clone();
        vocal.extent = base
            .default_extent_for_vocal_range(low, high, role)
            .unwrap();
        assert_eq!(
            vocal.do_cents_above_extent_lower().unwrap(),
            expected_do_cents
        );
        assert_eq!(
            vocal.tonic_cents_above_extent_lower().unwrap(),
            expected_do_cents,
            "the fixture is in Do mode, so its tonic and Do origins coincide"
        );
    }
}

#[test]
fn songwide_ambit_uses_cumulative_primary_state_and_whole_melody() {
    let mut home = state();
    home.mode_rotation = 4;
    let mut other = home.clone();
    other.mode_rotation = 1;
    let span = |state: MeloStaffStateV2, duration, notes| MelodySpanV1 {
        state,
        duration,
        melody: MelodyV1 { notes },
    };
    let (_, tonic) = home.tonic_member().unwrap();
    let notes = vec![
        MelodyNoteV1 {
            nPer: 0,
            nGen: tonic,
        },
        MelodyNoteV1 {
            nPer: 1,
            nGen: tonic,
        },
    ];
    assert_eq!(
        home.tonic_ambit(&MelodyV1 {
            notes: notes.clone()
        })
        .unwrap(),
        TonicAmbitV1::TonicBounded
    );
    assert_eq!(
        other
            .tonic_ambit(&MelodyV1 {
                notes: notes.clone()
            })
            .unwrap(),
        TonicAmbitV1::TonicCentered
    );
    let expected = home
        .tonic_ambit(&MelodyV1 {
            notes: notes.clone(),
        })
        .unwrap();
    let spans = vec![
        span(home.clone(), 3, vec![notes[0]]),
        span(other, 5, vec![notes[1]]),
        span(home, 3, vec![]),
    ];
    assert_eq!(songwide_tonic_ambit(&spans).unwrap(), expected);
    assert!(songwide_tonic_ambit(&[]).is_err());
    let mut longer_other = spans.clone();
    longer_other[1].duration = 7;
    assert_eq!(
        songwide_tonic_ambit(&longer_other).unwrap(),
        TonicAmbitV1::TonicCentered
    );
    longer_other[1].duration = 6;
    assert_eq!(
        songwide_tonic_ambit(&longer_other).unwrap(),
        expected,
        "ties retain the first tonal state"
    );
    let mut shifted = spans.clone();
    shifted[1].state.reference = support::reference(('D', 0, 5));
    shifted[1].melody.notes[0].nPer -= 1;
    assert_eq!(
        songwide_tonic_ambit(&shifted).unwrap(),
        expected,
        "reference changes preserve sounding range"
    );
    let mut invalid = spans;
    invalid[0].duration = 0;
    assert!(songwide_tonic_ambit(&invalid).is_err());
}
