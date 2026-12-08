#![allow(non_snake_case)]
//! Frame-derivation contract (MeloStaff Milestone 2, Phase 2 — the
//! owner's partial-staves ruling, 2026-08-14, resolving gap J4.001):
//! MeloPresto has NO ledger lines. Out-of-frame notes get a partial stave
//! extending only to a cut just beyond the note; the crescent clef is
//! sliced horizontally at the cut and closed there; lines up to the cut
//! draw, beyond it they don't. Whole stacked periods remain the
//! degenerate full-ambitus case. The frame derives from the melody's
//! ambitus and the tonic-ambit analysis, all Kernel-owned.
//!
//! Automatic bounds follow the current owner-confirmed half-P8 rule;
//! explicit ratio-line overrides retain their separate validation below.

use melo_staff::*;
mod support;

fn ratio(n: f64, d: f64) -> f64 {
    1200.0 * (n / d).log2()
}
fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-7, "{actual} != {expected}");
}

fn state_with(mode_rotation: u32) -> MeloStaffStateV2 {
    MeloStaffStateV2 {
        scale: ["M2", "m2", "M2", "M2", "M2", "m2", "M2"]
            .iter()
            .map(|label| label.to_string())
            .collect(),
        collection_rotation: 0,
        mode_rotation,
        generator_cents: 700.0,
        period_cents: PERIOD_CENTS_V1,
        embedding: MosEmbeddingV1 {
            large_steps: 5,
            small_steps: 2,
        },
        extent: StaffExtentV1 {
            lower: LatticePositionV1 { nPer: 1, nGen: -2 },
            upper: LatticePositionV1 { nPer: 3, nGen: -2 },
        },
        tonic_ambit: None,
        tone_diamond: None,
        reference: support::reference(('D', 0, 4)),
    }
}

fn melody(notes: &[(i32, i32)]) -> MelodyV1 {
    MelodyV1 {
        notes: notes
            .iter()
            .map(|(nPer, nGen)| MelodyNoteV1 {
                nPer: *nPer,
                nGen: *nGen,
            })
            .collect(),
    }
}

// Lattice arithmetic (12-TET): absolute cents = 1200*nPer + 700*nGen;
// cents relative to the register-4 origin C4 (lattice (1,-2), absolute
// -200) = absolute + 200. Verified pairs used below:
// C4 (1,-2) rel 0; A3 (-1,1) rel -300; A4 (0,1) rel 900; B4 (-1,3) rel
// 1100; C5 (2,-2) rel 1200; D5 (1,0) rel 1400; A5 (1,1) rel 2100;
// D6 (2,0) rel 2600; C6 (3,-2) rel 2400; G4 (1,-1) rel 700.

#[test]
fn full_ambitus_regression_yields_whole_stacked_periods() {
    // The Milestone-1 case: a melody filling the two-period extent keeps
    // the degenerate whole-period frame - two whole staves, no cuts.
    let state = state_with(0);
    let tune = melody(&[(1, -2), (1, -1), (2, -2), (3, -2)]); // C4 G4 C5 C6
    let frame = state
        .frame_for_melody(&tune, TonicAmbitV1::TonicCentered)
        .unwrap();
    assert_eq!(frame.segments.len(), 2);
    for (index, segment) in frame.segments.iter().enumerate() {
        assert!(segment.whole, "segment {index} is a whole stave");
        assert!((segment.lower_cents - 1200.0 * index as f64).abs() < 1e-9);
        assert!((segment.upper_cents - 1200.0 * (index as f64 + 1.0)).abs() < 1e-9);
    }
    assert_eq!(frame.tonic_ambit, TonicAmbitV1::TonicCentered);
}

#[test]
fn la_mode_bounds_enclose_written_extremes_on_ratio_lines() {
    let mut state = state_with(5);
    state.extent = StaffExtentV1 {
        lower: LatticePositionV1 { nPer: 0, nGen: 1 },
        upper: LatticePositionV1 { nPer: 1, nGen: 1 },
    };
    let frame = state
        .frame_for_melody(
            &melody(&[(0, 1), (-1, 3), (2, -2), (1, 0), (1, 1)]),
            TonicAmbitV1::TonicBounded,
        )
        .unwrap();
    assert_eq!(frame.segments.len(), 2);
    near(frame.segments[0].lower_cents, ratio(5.0, 3.0) - 900.0);
    assert_eq!(frame.segments[0].upper_cents, 300.0);
    assert_eq!(frame.segments[1].lower_cents, 300.0);
    near(frame.segments[1].upper_cents, ratio(15.0, 8.0) + 300.0);
    assert!(frame.segments.iter().all(|s| !s.whole));
}

#[test]
fn wide_melody_gets_ratio_bounded_partial_edges_and_whole_middle() {
    let frame = state_with(0)
        .frame_for_melody(
            &melody(&[(-1, 1), (1, 0), (2, -2), (2, 0)]),
            TonicAmbitV1::TonicCentered,
        )
        .unwrap();
    assert_eq!(frame.segments.len(), 4);
    near(frame.segments[0].lower_cents, ratio(5.0, 3.0) - 1200.0);
    near(frame.segments[3].upper_cents, ratio(9.0, 8.0) + 2400.0);
    assert!(!frame.segments[0].whole && !frame.segments[3].whole);
    assert!(frame.segments[1].whole && frame.segments[2].whole);
    for pair in frame.segments.windows(2) {
        assert_eq!(pair[0].upper_cents, pair[1].lower_cents);
    }
}

#[test]
fn a_note_near_do_uses_do_when_it_is_the_nearest_outward_ratio() {
    let mut state = state_with(0);
    state.extent = StaffExtentV1 {
        lower: LatticePositionV1 { nPer: 1, nGen: 0 },
        upper: LatticePositionV1 { nPer: 3, nGen: -2 },
    };
    let frame = state
        .frame_for_melody(
            &melody(&[(1, 0), (1, 1), (3, -2)]),
            TonicAmbitV1::TonicBounded,
        )
        .unwrap();
    near(frame.segments[0].lower_cents, -200.0);
    assert!(frame.segments[0].whole);
    assert_eq!(frame.segments.last().unwrap().upper_cents, 1000.0);
}

#[test]
fn empty_legacy_default_encloses_its_centred_half_period_minimum() {
    let state = state_with(0);
    let frame = state
        .frame_for_melody(&melody(&[]), TonicAmbitV1::TonicCentered)
        .unwrap();
    assert_eq!(frame.schema, "melo.frame.v2");
    assert_eq!(frame.tonic_ambit, TonicAmbitV1::TonicCentered);
    assert_eq!(frame.extent_lower, state.extent.lower);
    assert_eq!(frame.segments.len(), 2);
    near(frame.segments[0].lower_cents, ratio(5.0, 3.0));
    near(frame.segments[1].upper_cents, 1200.0 + ratio(5.0, 4.0));
    assert!(frame.segments.iter().all(|s| !s.whole));
}

#[test]
fn nonempty_single_note_encloses_half_period_centred_on_the_note() {
    let mut state = state_with(0);
    let so = LatticePositionV1 { nPer: 1, nGen: -1 };
    state.extent = StaffExtentV1 {
        lower: so,
        upper: so,
    };
    let frame = state
        .frame_for_melody(&melody(&[(so.nPer, so.nGen)]), TonicAmbitV1::TonicBounded)
        .unwrap();
    near(
        frame.segments.first().unwrap().lower_cents,
        ratio(5.0, 4.0) - 700.0,
    );
    near(
        frame.segments.last().unwrap().upper_cents,
        ratio(15.0, 8.0) - 700.0,
    );
}

#[test]
fn empty_melody_on_invalid_state_is_still_rejected() {
    // Negative coverage retained: state validation precedes the
    // empty-frame shortcut, so a malformed state never yields a frame.
    let mut state = state_with(0);
    state.period_cents = 1100.0;
    assert!(state
        .frame_for_melody(&melody(&[]), TonicAmbitV1::TonicBounded)
        .is_err());
}

#[test]
fn frame_is_versioned_and_serializable() {
    let state = state_with(0);
    let tune = melody(&[(1, -2), (2, -2)]);
    let frame = state
        .frame_for_melody(&tune, TonicAmbitV1::TonicBounded)
        .unwrap();
    let json = serde_json::to_string(&frame).unwrap();
    assert!(json.contains("\"schema\":\"melo.frame.v2\""));
    assert!(json.contains("segments"));
}

// The stored extent remains authoritative during an edit session. Reload-time
// auto-fit is the transition that can contract it to the written-note bounds;
// the non-empty half-period minimum then applies to frame derivation.
#[test]
fn a_narrow_melody_never_contracts_the_stored_extent() {
    let state = state_with(0);
    // The stored two-period extent is the edit-session minimum even when the
    // current melody has narrowed to one note.
    let one = melody(&[(-1, 2)]);
    let frame = state
        .frame_for_melody(&one, TonicAmbitV1::TonicBounded)
        .unwrap();
    let span =
        frame.segments.last().unwrap().upper_cents - frame.segments.first().unwrap().lower_cents;
    assert!(
        (span - 2400.0).abs() < 1e-9,
        "stored extent preserved, got {span}"
    );
    assert_eq!(frame.segments.len(), 2);
    assert!(frame.segments.iter().all(|segment| segment.whole));
    assert!((frame.segments[0].lower_cents - 0.0).abs() < 1e-9);
    assert!((frame.segments[1].upper_cents - 2400.0).abs() < 1e-9);
}

// Float noise from lattice arithmetic (D4 = (0,0) evaluates to
// 200.00000000000009 cents, not 200) must not defeat the near-boundary
// promotion: a cut within the margin of a Do line, up to rounding, is
// promoted to it. Found live during the Milestone 6 gate (2026-08-17).
#[test]
fn exact_boundaries_tolerate_lattice_float_noise() {
    let mut state = state_with(0);
    state.extent = StaffExtentV1 {
        lower: LatticePositionV1 { nPer: 0, nGen: 0 },
        upper: LatticePositionV1 { nPer: 3, nGen: -3 },
    };
    // E4 D4 F4 G4 | C5 D5 E5 F5 — lowest D4 (200 + noise), highest F5 (1700).
    let tune = melody(&[
        (-1, 2),
        (0, 0),
        (2, -3),
        (1, -1),
        (2, -2),
        (1, 0),
        (0, 2),
        (3, -3),
    ]);
    let f = state
        .frame_for_melody(&tune, TonicAmbitV1::TonicBounded)
        .unwrap();
    assert_eq!(f.segments.len(), 2);
    assert!(
        (f.segments[0].lower_cents + 200.0).abs() < 1e-9,
        "bottom follows the actual lowest note: {}",
        f.segments[0].lower_cents
    );
    assert!(f.segments[0].whole, "the nearest outward lower ratio is Do");
    assert!((f.segments[1].upper_cents - (1000.0 + ratio(3.0, 2.0))).abs() < 1e-6);
}

// Owner rule 2026-08-19 (7b): a frame can be asked to COVER extra cents (a
// change indicator no Do-line keeps on the staff), with a note's margin and
// cut rules; an empty list is exactly frame_for_melody.
#[test]
fn covering_extra_cents_extends_the_frame_like_a_note_would() {
    let state = state_with(0);
    // Do4..Do5 whole-period melody (C4 = (1,-2), C5 = (2,-2)).
    let m = melody(&[(1, -2), (2, -2)]);
    let plain = state
        .frame_for_melody(&m, TonicAmbitV1::TonicBounded)
        .unwrap();
    let same = state
        .frame_for_melody_covering(&m, TonicAmbitV1::TonicBounded, &[])
        .unwrap();
    assert_eq!(same.segments, plain.segments, "no extras: identical frame");
    // Cover La3 (300 cents below the lower Do): the frame gains a partial
    // segment below, resolved outward from its margin cut to the fixed 3/2 line.
    let covered = state
        .frame_for_melody_covering(&m, TonicAmbitV1::TonicBounded, &[-300.0])
        .unwrap();
    let lowest = covered.segments.first().unwrap();
    assert!(
        (lowest.lower_cents - (ratio(5.0, 3.0) - 1200.0)).abs() < 1e-6,
        "lower cut includes the exact extra coverage: {}",
        lowest.lower_cents
    );
    assert!(!lowest.whole, "the added coverage is a partial stave");
    // Non-finite coverage is refused.
    assert!(state
        .frame_for_melody_covering(&m, TonicAmbitV1::TonicBounded, &[f64::NAN])
        .is_err());
    // Banded: options.extra_cents covers AND keeps the covered period.
    let opts = FrameOptionsV1 {
        elide_empty_periods: true,
        min_band_periods: 1,
        extra_cents: vec![-300.0],
        retain_written_extent: false,
        ratio_extent: None,
    };
    let bands = state
        .frame_for_melody_banded(&m, TonicAmbitV1::TonicBounded, opts)
        .unwrap();
    let bottom = bands.bands.first().unwrap();
    assert!(
        bottom.lower_cents <= -300.0 + 1e-6,
        "the banded frame covers the extra cents: {}",
        bottom.lower_cents
    );
}

// Owner correction 2026-08-30: visible staff bounds are fixed ratio-lines,
// never moving lattice-note positions. The lattice extent remains the
// edit-session note-coverage authority; an explicit ratio extent is the
// presentation authority for a deliberately trimmed staff.
#[test]
fn ratio_extent_forms_a_fixed_so_to_do_subperiod_staff() {
    let mut state = state_with(0);
    state.extent = StaffExtentV1 {
        lower: LatticePositionV1 { nPer: -2, nGen: -1 }, // So1
        upper: LatticePositionV1 { nPer: -1, nGen: -2 }, // Do2
    };
    let ratio_extent = RatioLineExtentV1 {
        lower: RatioLineBoundaryV1 {
            period: -1,
            ratio: "3/2".into(),
        },
        upper: RatioLineBoundaryV1 {
            period: 0,
            ratio: "1/1".into(),
        },
    };
    let frame = state
        .frame_for_melody_ratio_extent(
            &melody(&[(-2, -1)]),
            TonicAmbitV1::TonicBounded,
            &[],
            &ratio_extent,
        )
        .expect("the So-to-Do ratio extent is a valid subperiod frame");
    assert_eq!(frame.segments.len(), 1);
    assert!(!frame.segments[0].whole);
    let span = frame.segments[0].upper_cents - frame.segments[0].lower_cents;
    assert!((span - 1200.0 * (4.0_f64 / 3.0).log2()).abs() < 1e-9);
}

#[test]
fn ratio_extent_is_generator_invariant_and_retains_fa_above_my() {
    let state: MeloStaffStateV2 = support::state_from_configuration(
        r#"{"collection_rotation":0,"embedding":{"large_steps":5,"small_steps":2},"extent":{"lower":{"nPer":0,"nGen":-1},"upper":{"nPer":-5,"nGen":9}},"generator_cents":696.882590647,"mode_rotation":0,"period_cents":1200.0,"scale":["M2","m2","M2","M2","M2","m2","M2"],"tonic_ambit":"tonic-bounded","schema":"melostaff-v3"}"#,
    )
    .expect("the study's upper-staff state deserializes");
    let ratio_extent = RatioLineExtentV1 {
        lower: RatioLineBoundaryV1 {
            period: -1,
            ratio: "3/2".into(),
        },
        upper: RatioLineBoundaryV1 {
            period: 0,
            ratio: "3/2".into(),
        },
    };
    let frame = state
        .frame_for_melody_ratio_extent(
            &melody(&[(0, -1), (-2, 3), (0, 0), (-5, 9)]),
            TonicAmbitV1::TonicBounded,
            &[],
            &ratio_extent,
        )
        .expect("the fixed So-to-So ratio extent contains the final chord");
    let lower = frame.segments.first().unwrap().lower_cents;
    let upper = frame.segments.last().unwrap().upper_cents;
    assert!((upper - lower - 1200.0).abs() < 1e-9);

    let fa = state.note_cents_above_extent_lower(2, -3).unwrap();
    assert!(fa > state.note_cents_above_extent_lower(-5, 9).unwrap());
    assert!(
        fa >= lower && fa <= upper,
        "Fa at {fa} must remain inside [{lower}, {upper}]"
    );

    let mut wide = state.clone();
    wide.generator_cents = 720.0;
    let wide_frame = wide
        .frame_for_melody_ratio_extent(
            &melody(&[(0, -1), (-2, 3), (0, 0), (-5, 9)]),
            TonicAmbitV1::TonicBounded,
            &[],
            &ratio_extent,
        )
        .expect("the same ratio extent survives the wide-fifth attack");
    let wide_lower = wide_frame.segments.first().unwrap().lower_cents;
    let wide_upper = wide_frame.segments.last().unwrap().upper_cents;
    assert!((wide_upper - wide_lower - 1200.0).abs() < 1e-9);
}

#[test]
fn ratio_extent_rejects_unknown_or_inverted_boundary_lines() {
    let mut state = state_with(0);
    state.extent = StaffExtentV1 {
        lower: LatticePositionV1 { nPer: -2, nGen: -1 },
        upper: LatticePositionV1 { nPer: -1, nGen: -2 },
    };
    for ratio_extent in [
        RatioLineExtentV1 {
            lower: RatioLineBoundaryV1 {
                period: -1,
                ratio: "13/8".into(),
            },
            upper: RatioLineBoundaryV1 {
                period: 0,
                ratio: "1/1".into(),
            },
        },
        RatioLineExtentV1 {
            lower: RatioLineBoundaryV1 {
                period: 0,
                ratio: "3/2".into(),
            },
            upper: RatioLineBoundaryV1 {
                period: 0,
                ratio: "1/1".into(),
            },
        },
    ] {
        assert!(state
            .frame_for_melody_ratio_extent(
                &melody(&[(-2, -1)]),
                TonicAmbitV1::TonicBounded,
                &[],
                &ratio_extent,
            )
            .is_err());
    }
}
