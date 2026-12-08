#![allow(non_snake_case)]
//! Banded-frame contract (MeloStaff Milestone 8 — octave-band elision,
//! "hollow stacks"; owner-approved plan 2026-08-18). The Kernel alone
//! decides which periods survive, each band's bounds, each band's label
//! input, and how many periods were omitted; the fork only slices the
//! melody per system and draws. The option is ADDITIVE: with
//! `elide_empty_periods` false (or omitted at the JSON seam) the result is
//! today's frame, byte for byte, wrapped as exactly one band.
//!
//! Elision rule (owner rulings 2026-08-17/18, plan §3.2): a period of the
//! derived frame is elidable only when no note of the melody lies in it
//! (a note exactly on a shared Do line occupies BOTH neighbours) and it is
//! not needed to keep some band at least `min_band_periods` (default 1)
//! whole periods tall; only INTERIOR runs of empty periods are elided —
//! the outer edges keep today's partial-cut / ±100¢ (EPS 1e-6) promotion
//! behaviour untouched — and every gap edge is a whole-period boundary.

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

fn elide() -> FrameOptionsV1 {
    FrameOptionsV1 {
        elide_empty_periods: true,
        min_band_periods: 1,
        extra_cents: Vec::new(),
        retain_written_extent: false,
        ratio_extent: None,
    }
}

fn no_elide() -> FrameOptionsV1 {
    FrameOptionsV1 {
        elide_empty_periods: false,
        min_band_periods: 1,
        extra_cents: Vec::new(),
        retain_written_extent: false,
        ratio_extent: None,
    }
}

// Lattice arithmetic (12-TET, Re0 = D4 = 62): cents above the register-4
// lower Do (C4 = lattice (1,-2)) = 1200*nPer + 700*nGen + 200 (verified
// pairs: C4 (1,-2) 0; D4 (0,0) 200; B4 (-1,3) 1100; C5 (2,-2) 1200;
// D6 (2,0) 2600). Period index k covers [1200k, 1200(k+1)).
// The two-hand fixture: LH Re/La in period -2 (lattice (-2,0) = -2200,
// (-2,1) = -1500), RH Re/Ti in period 2 ((2,0) = 2600, (1,3) = 3500). Both
// outer notes lie within 200¢ of their Do lines, so both outer cuts
// promote to whole periods (today's rule) and the frame is periods -2..=2.
const TWO_HAND: [(i32, i32); 4] = [(-2, 0), (-2, 1), (2, 0), (1, 3)];

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn elision_off_wraps_todays_frame_as_exactly_one_band() {
    // Every existing frame fixture, by name: the false-options path is the
    // unbanded frame, segment for segment (the JSON seam is byte-tested in
    // melo-api's frame_bands_contract).
    let state = state();
    let fixtures: [(&str, MelodyV1); 6] = [
        (
            "full_ambitus",
            melody(&[(1, -2), (1, -1), (2, -2), (3, -2)]),
        ),
        ("la_mode_bounded", melody(&[(0, 1), (1, 1), (1, -1)])),
        ("wide_melody", melody(&[(-1, 1), (2, 0)])),
        ("near_boundary_promotion", melody(&[(1, -1), (2, -2)])),
        ("empty", melody(&[])),
        ("two_hand", melody(&TWO_HAND)),
    ];
    for (name, tune) in fixtures.iter() {
        let plain = state
            .frame_for_melody(tune, TonicAmbitV1::TonicBounded)
            .unwrap();
        let banded = state
            .frame_for_melody_banded(tune, TonicAmbitV1::TonicBounded, no_elide())
            .unwrap();
        assert_eq!(banded.schema, "melo.frame-bands.v1", "{name}");
        assert_eq!(
            banded.bands.len(),
            1,
            "{name}: one band when elision is off"
        );
        assert_eq!(banded.bands[0].segments, plain.segments, "{name}");
        assert_eq!(banded.omitted_period_count, 0, "{name}");
        assert_eq!(banded.extent_lower, plain.extent_lower, "{name}");
        assert_eq!(banded.tonic_ambit, plain.tonic_ambit, "{name}");
        assert!(close(
            banded.bands[0].lower_cents,
            plain.segments.first().unwrap().lower_cents
        ));
        assert!(close(
            banded.bands[0].upper_cents,
            plain.segments.last().unwrap().upper_cents
        ));
    }
}

#[test]
fn single_octave_melody_is_one_band_unchanged() {
    // C4 D4 E4 F4 G4 A4 B4 C5 (a scale in one period): elision on changes
    // nothing — the frame has no interior empty period.
    let state = state();
    let scale = melody(&[
        (1, -2),
        (0, 0),
        (-1, 2),
        (2, -3),
        (1, -1),
        (0, 1),
        (-1, 3),
        (2, -2),
    ]);
    let plain = state
        .frame_for_melody(&scale, TonicAmbitV1::TonicBounded)
        .unwrap();
    let banded = state
        .frame_for_melody_banded(&scale, TonicAmbitV1::TonicBounded, elide())
        .unwrap();
    assert_eq!(banded.bands.len(), 1);
    assert_eq!(banded.bands[0].segments, plain.segments);
    assert_eq!(banded.omitted_period_count, 0);
}

#[test]
fn ratio_outer_cuts_leave_three_omitted_periods() {
    let b = state()
        .frame_for_melody_banded(&melody(&TWO_HAND), TonicAmbitV1::TonicBounded, elide())
        .unwrap();
    assert_eq!(b.bands.len(), 2);
    assert_eq!(b.omitted_period_count, 3);
    for (band, lo, hi, index) in [
        (&b.bands[0], -2400.0, -1200.0, -2),
        (&b.bands[1], 2400.0, 3600.0, 2),
    ] {
        assert!(close(band.lower_cents, lo) && close(band.upper_cents, hi));
        assert_eq!(band.segments.len(), 1);
        assert!(band.segments[0].whole);
        assert_eq!(
            (band.lowest_period_index, band.highest_period_index),
            (index, index)
        );
    }
}

#[test]
fn per_band_labels_carry_distinct_octave_numbers() {
    // The tonic (Do = C) in period -2 is C2 (key 36); in period 2 it is C6
    // (key 84). Today's whole-staff label names the extent's period 0 (C4);
    // each band's label is the Kernel's, for that band's own lowest tonic
    // row.
    let banded = state()
        .frame_for_melody_banded(&melody(&TWO_HAND), TonicAmbitV1::TonicBounded, elide())
        .unwrap();
    assert_eq!(banded.bands[0].label_period_index, -2);
    assert_eq!(banded.bands[0].tonic_label.label, "C2");
    assert_eq!(banded.bands[0].tonic_label.key_number, 36);
    assert_eq!(banded.bands[1].label_period_index, 2);
    assert_eq!(banded.bands[1].tonic_label.label, "C6");
    assert_eq!(banded.bands[1].tonic_label.key_number, 84);
    // And the period-0 variant is exactly today's label.
    let today = state().tonic_pitch_label().unwrap();
    assert_eq!(state().tonic_pitch_label_in_period(0).unwrap(), today);
    assert_eq!(today.label, "C4");
}

#[test]
fn every_octave_touched_is_one_band() {
    // One note per period across the two-hand span: nothing to elide.
    let tune = melody(&[(-2, 0), (-1, 0), (0, 0), (1, 0), (2, 0)]);
    let banded = state()
        .frame_for_melody_banded(&tune, TonicAmbitV1::TonicBounded, elide())
        .unwrap();
    assert_eq!(banded.bands.len(), 1);
    assert_eq!(banded.omitted_period_count, 0);
    assert_eq!(banded.bands[0].segments.len(), 5);
}

#[test]
fn a_note_on_a_shared_do_line_keeps_both_neighbours() {
    let mut notes = TWO_HAND.to_vec();
    notes.push((2, -2));
    let b = state()
        .frame_for_melody_banded(&melody(&notes), TonicAmbitV1::TonicBounded, elide())
        .unwrap();
    // The shared Do occupies periods 0 and 1, which join the upper band;
    // period -1 remains empty between the bottom and upper bands.
    assert_eq!(b.omitted_period_count, 1);
    assert_eq!(b.bands.len(), 2);
    assert!(close(b.bands[0].lower_cents, -2400.0));
    assert!(close(b.bands[1].lower_cents, 0.0));
    assert!(close(b.bands[1].upper_cents, 3600.0));
    assert_eq!(b.bands[1].segments.len(), 3);
}

#[test]
fn interior_notes_and_requested_band_minimum_do_not_move_outer_cuts() {
    let mut notes = TWO_HAND.to_vec();
    notes.push((-1, 3));
    let b = state()
        .frame_for_melody_banded(&melody(&notes), TonicAmbitV1::TonicBounded, elide())
        .unwrap();
    assert_eq!(b.bands.len(), 3);
    assert_eq!(b.omitted_period_count, 2);
    assert!(close(b.bands[0].lower_cents, -2400.0));
    assert!(close(b.bands[2].upper_cents, 3600.0));
}

#[test]
fn every_band_is_at_least_one_period_and_short_outer_bands_absorb_a_neighbour() {
    // The upper Re ratio forms a short outer segment. Retain the empty
    // period below it to reach the requested one-period band minimum.
    let tune = melody(&[(-2, 0), (-2, 1), (2, 0)]);
    let banded = state()
        .frame_for_melody_banded(&tune, TonicAmbitV1::TonicBounded, elide())
        .unwrap();
    assert_eq!(banded.bands.len(), 2, "{banded:?}");
    assert_eq!(banded.omitted_period_count, 2);
    let high = &banded.bands[1];
    assert!(close(high.lower_cents, 1200.0), "{high:?}");
    assert!(
        close(high.upper_cents, 2400.0 + 1200.0 * (9.0_f64 / 8.0).log2()),
        "{high:?}"
    );
    assert!(high.upper_cents - high.lower_cents >= 1200.0 - 1e-9);
    assert_eq!(high.segments.len(), 2);
    assert!(high.segments[0].whole && !high.segments[1].whole);
    for band in &banded.bands {
        assert!(band.upper_cents - band.lower_cents >= 1200.0 - 1e-9);
    }
}

#[test]
fn min_band_periods_grows_bands_and_zero_is_rejected() {
    let state = state();
    let two = FrameOptionsV1 {
        elide_empty_periods: true,
        min_band_periods: 2,
        extra_cents: Vec::new(),
        retain_written_extent: false,
        ratio_extent: None,
    };
    let banded = state
        .frame_for_melody_banded(&melody(&TWO_HAND), TonicAmbitV1::TonicBounded, two)
        .unwrap();
    // Each whole-period band absorbs one interior neighbour: [-2,-1] and
    // [1,2]; only period 0 is omitted.
    assert_eq!(banded.bands.len(), 2);
    assert_eq!(banded.omitted_period_count, 1);
    assert!(close(banded.bands[1].upper_cents, 3600.0));
    assert!(close(banded.bands[0].lower_cents, -2400.0));
    let zero = FrameOptionsV1 {
        elide_empty_periods: true,
        min_band_periods: 0,
        extra_cents: Vec::new(),
        retain_written_extent: false,
        ratio_extent: None,
    };
    assert!(matches!(
        state.frame_for_melody_banded(&melody(&TWO_HAND), TonicAmbitV1::TonicBounded, zero),
        Err(MeloStaffError::Analysis { .. })
    ));
}

#[test]
fn empty_legacy_octave_default_is_centred_on_its_octave_middle() {
    // An older saved default carries a whole-octave extent (Do4..Do5) and
    // no notes: it keeps that extent's centre without its height (owner
    // 2026-09-06), and like every empty default is range-centred and
    // ratio-expanded (owner 2026-09-15, 1a): half a period on the octave's
    // middle, Re (9/8) to La (5/3), with no Do row inside.
    let s = state();
    let b = s
        .frame_for_melody_banded(&melody(&[]), TonicAmbitV1::TonicBounded, elide())
        .unwrap();
    assert_eq!(b.bands.len(), 1);
    assert_eq!(b.omitted_period_count, 0);
    let band = &b.bands[0];
    assert_eq!(band.segments.len(), 1);
    assert!(!band.segments[0].whole);
    assert!(
        close(band.lower_cents, 1200.0 * (9.0_f64 / 8.0).log2())
            && close(band.upper_cents, 1200.0 * (5.0_f64 / 3.0).log2()),
        "{:?}",
        (band.lower_cents, band.upper_cents)
    );
}

#[test]
fn invalid_state_is_rejected_by_the_banded_path_too() {
    let mut bad = state();
    bad.extent.lower.nPer = bad.extent.upper.nPer + 1;
    assert!(matches!(
        bad.frame_for_melody_banded(&melody(&TWO_HAND), TonicAmbitV1::TonicBounded, elide()),
        Err(MeloStaffError::Extent { .. })
    ));
}

#[test]
fn banded_frame_is_versioned_and_serializable() {
    let banded = state()
        .frame_for_melody_banded(&melody(&TWO_HAND), TonicAmbitV1::TonicBounded, elide())
        .unwrap();
    let json = serde_json::to_string(&banded).unwrap();
    let back: MeloStaffFrameBandsV1 = serde_json::from_str(&json).unwrap();
    assert_eq!(back, banded);
    assert!(json.contains("\"schema\":\"melo.frame-bands.v1\""));
    assert!(json.contains("\"omitted_period_count\":3"));
}
