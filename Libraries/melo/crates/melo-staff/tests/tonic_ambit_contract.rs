#![allow(non_snake_case)]
//! A tonic-centered melody reaches substantially to both sides of a tonic.
//! The balance can be quite uneven. Every other melody is tonic-bounded.
//! Neither category constrains staff extent or the number of tonic crossings.
//!
//! Lattice arithmetic used in the fixtures (12-TET, generator 700, period
//! 1200; pitch cents = 1200·nPer + 700·nGen):
//! Do(0,-2) = -1400; the octave up to Do(1,-2) = -200 walks
//! Re(-1,0) = -1200, Mi(-2,2) = -1000, Fa(1,-3) = -900, So(0,-1) = -700,
//! La(-1,1) = -500, Ti(-2,3) = -300.

use melo_staff::*;
mod support;

/// The shared valid diatonic 12-TET state from the v1 contract suite.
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

// ------------------------------------------------------------ bounded cases

#[test]
fn do_mode_octave_walk_is_tonic_bounded() {
    // Wandering between a low Do(0,-2) and the high Do(1,-2) one period
    // above it, without substantial reach on both sides of either.
    let state = diatonic_12tet_state();
    let tune = melody(&[(0, -2), (-1, 0), (-2, 2), (0, -1), (-1, 1), (1, -2)]);
    let extent = state.tonic_ambit(&tune).expect("valid melody");
    assert_eq!(extent, TonicAmbitV1::TonicBounded);
}

#[test]
fn interior_melody_never_touching_tonic_is_tonic_bounded() {
    // Wandering strictly between two tonic instances still bounds the
    // melody by those instances even when neither is sounded:
    // Re(-1,0) -1200 through La(-1,1) -500 sit inside [Do -1400, Do -200].
    let state = diatonic_12tet_state();
    let tune = melody(&[(-1, 0), (-2, 2), (0, -1), (-1, 1)]);
    let extent = state.tonic_ambit(&tune).expect("valid melody");
    assert_eq!(extent, TonicAmbitV1::TonicBounded);
}

#[test]
fn la_mode_melody_bounded_by_la_instances_crosses_do_yet_is_bounded() {
    // Movable tonic: with mode_rotation selecting La as tonic, a melody
    // spanning La(-1,1) = -500 up to La(0,1) = 700 crosses Do(1,-2) = -200
    // without becoming centered — the bounding instances are the TONIC's,
    // not Do's.
    let mut state = diatonic_12tet_state();
    state.mode_rotation = 5; // staff-order index of La in the White set
    let (_, tonic_nGen) = state.tonic_member().expect("valid state");
    assert_eq!(tonic_nGen, 1, "mode_rotation 5 selects La");
    let tune = melody(&[(-1, 1), (-2, 3), (1, -2), (0, 0), (-1, 2), (0, 1)]);
    let extent = state.tonic_ambit(&tune).expect("valid melody");
    assert_eq!(extent, TonicAmbitV1::TonicBounded);
}

// ------------------------------------------------------------ centered cases

#[test]
fn wander_around_a_middle_tonic_is_tonic_centered() {
    // Happy-Birthday shape: So(-1,-1) = -1900 and La(-2,1) = -1700 below
    // the tonic Do(0,-2) = -1400, then Re(-1,0) = -1200 and Fa(1,-3) = -900
    // above it. The melody moves freely around Do.
    let state = diatonic_12tet_state();
    let tune = melody(&[(-1, -1), (-2, 1), (0, -2), (-1, 0), (1, -3)]);
    let extent = state.tonic_ambit(&tune).expect("valid melody");
    assert_eq!(extent, TonicAmbitV1::TonicCentered);
}

#[test]
fn broad_and_asymmetric_melodies_can_be_centered() {
    let state = diatonic_12tet_state();
    for notes in [
        vec![(-1, -2), (0, 0), (2, -2)],
        // Reach seven semitones below Do and three above, without sounding Do.
        vec![(0, -3), (-1, -1), (-1, 0), (2, -5)],
        // A compact melody may also be centered.
        vec![(-3, 3), (0, -2), (-1, 0)],
    ] {
        assert_eq!(
            state.tonic_ambit(&melody(&notes)).unwrap(),
            TonicAmbitV1::TonicCentered
        );
    }
}

#[test]
fn small_excursions_past_both_tonics_can_remain_bounded() {
    let state = diatonic_12tet_state();
    // Ti below Do through Re above the next Do.
    let tune = melody(&[
        (-3, 3),
        (0, -2),
        (-1, 0),
        (-2, 2),
        (0, -1),
        (-1, 1),
        (1, -2),
        (0, 0),
    ]);
    assert_eq!(
        state.tonic_ambit(&tune).unwrap(),
        TonicAmbitV1::TonicBounded
    );
    assert_eq!(
        state.tonic_ambit(&melody(&[(0, -2)])).unwrap(),
        TonicAmbitV1::TonicBounded
    );
}

#[test]
fn whole_song_uses_the_same_balance_and_keeps_the_entire_range() {
    let state = diatonic_12tet_state();
    let spans: Vec<_> = [-20, 0, 20]
        .into_iter()
        .map(|p| MelodySpanV1 {
            state: state.clone(),
            duration: 1,
            melody: melody(&[(p, -2)]),
        })
        .collect();
    assert_eq!(
        songwide_tonic_ambit(&spans).unwrap(),
        TonicAmbitV1::TonicCentered
    );
}

#[test]
fn empty_melody_is_rejected() {
    let state = diatonic_12tet_state();
    assert!(state.tonic_ambit(&melody(&[])).is_err());
}

#[test]
fn out_of_scope_note_class_is_rejected() {
    let state = diatonic_12tet_state();
    let tune = melody(&[(0, 99)]);
    assert!(state.tonic_ambit(&tune).is_err());
}

// ------------------------------------------------------------- token pinning

#[test]
fn tokens_serialize_to_exactly_the_two_owner_words() {
    let bounded = serde_json::to_string(&TonicAmbitV1::TonicBounded).unwrap();
    let centered = serde_json::to_string(&TonicAmbitV1::TonicCentered).unwrap();
    assert_eq!(bounded, "\"tonic-bounded\"");
    assert_eq!(centered, "\"tonic-centered\"");
}

#[test]
fn tonic_ambit_is_first_class_in_v3_configuration_and_optional() {
    // M2 Phase 4: the token is a first-class optional field of the V2
    // state — serialized when authored (derive-and-save), omitted when
    // absent, and round-tripping either way.
    let mut state = diatonic_12tet_state();
    let bare = serde_json::to_string(&StaffConfigurationV3::from_effective(&state)).unwrap();
    assert!(!bare.contains("tonic_ambit"), "absent token stays omitted");
    state.tonic_ambit = Some(TonicAmbitV1::TonicCentered);
    let authored = serde_json::to_string(&StaffConfigurationV3::from_effective(&state)).unwrap();
    assert!(authored.contains("\"tonic_ambit\":\"tonic-centered\""));
    let back: StaffConfigurationV3 = serde_json::from_str(&authored).unwrap();
    assert_eq!(back.tonic_ambit, Some(TonicAmbitV1::TonicCentered));
}

#[test]
fn legacy_tonic_extent_key_is_rejected() {
    let mut state = diatonic_12tet_state();
    state.tonic_ambit = Some(TonicAmbitV1::TonicBounded);
    let modern = serde_json::to_string(&StaffConfigurationV3::from_effective(&state)).unwrap();
    let legacy = modern.replace("\"tonic_ambit\"", "\"tonic_extent\"");
    assert!(legacy.contains("\"tonic_extent\":\"tonic-bounded\""));
    assert!(serde_json::from_str::<StaffConfigurationV3>(&legacy).is_err());
}

// ---------------------------------------------------- staff-frame ordinates

#[test]
fn cents_above_extent_lower_pins_the_re0_d4_anchor() {
    // The staff-frame projection is Kernel-owned: extent registers are
    // MusicXML-anchored (Re0-to-D4, MeloPresto octave 0 = MusicXML octave 4),
    // so the staff whose lower Do register is 4 starts at C4 = (1,-2).
    let state = diatonic_12tet_state();
    let c4 = state.note_cents_above_extent_lower(1, -2).unwrap();
    assert!((c4 - 0.0).abs() < 1e-9, "C4 sits on the lower Do: {c4}");
    let g4 = state.note_cents_above_extent_lower(1, -1).unwrap();
    assert!((g4 - 700.0).abs() < 1e-9, "G4 sits 700 cents up: {g4}");
    let c5 = state.note_cents_above_extent_lower(2, -2).unwrap();
    assert!(
        (c5 - 1200.0).abs() < 1e-9,
        "C5 is the next Do boundary: {c5}"
    );
    let c3 = state.note_cents_above_extent_lower(0, -2).unwrap();
    assert!((c3 + 1200.0).abs() < 1e-9, "C3 sits one period below: {c3}");
}

#[test]
fn tonic_cents_above_do_follows_the_mode() {
    // The tonic indicator's position is Kernel-owned for every mode, not
    // just Do-mode: Do-mode puts the tonic on Do (0 cents); mode_rotation
    // 5 selects La at 900 cents above Do in 12-TET.
    let state = diatonic_12tet_state();
    let tonic = state.tonic_cents_above_do().unwrap();
    assert!((tonic - 0.0).abs() < 1e-9, "Do-mode tonic on Do: {tonic}");
    let mut la_mode = diatonic_12tet_state();
    la_mode.mode_rotation = 5;
    let tonic = la_mode.tonic_cents_above_do().unwrap();
    assert!(
        (tonic - 900.0).abs() < 1e-9,
        "La-mode tonic at 900 cents: {tonic}"
    );
}

// ------------------------------------------------------- JI scaffold + VTR

#[test]
fn ji_lines_carry_all_twelve_ratios_with_limits() {
    let state = diatonic_12tet_state();
    let lines = state.ji_lines().unwrap();
    assert_eq!(lines.len(), 12, "12 ratio lines per period");
    let l74 = lines.iter().find(|l| l.ratio == "7/4").unwrap();
    assert!((l74.cents - 968.826).abs() < 0.01);
    assert_eq!(l74.limit, 7);
    let l118 = lines.iter().find(|l| l.ratio == "11/8").unwrap();
    assert!((l118.cents - 551.318).abs() < 0.01);
    assert_eq!(l118.limit, 11);
}

#[test]
fn vtr_gating_is_strict_at_exactly_12tet() {
    // Owner rulings 1a/2a (2026-08-14): the 7- and 11-limit mappings all
    // conflate with simpler chromatic degrees at exactly g = 700 (the
    // 12-note chain closes, +10 = -2, -13 = -1), so every Blue Axis line
    // hides there; the 5-limit-and-below scaffold always shows.
    let state = diatonic_12tet_state();
    for line in state.ji_lines().unwrap() {
        if line.limit <= 5 {
            assert!(line.visible, "{} must show at 12-TET", line.ratio);
        } else {
            assert!(!line.visible, "{} must hide at exactly 12-TET", line.ratio);
        }
    }
}

#[test]
fn vtr_opens_the_septimal_lines_in_quarter_comma_meantone() {
    // At g = 696.6 (quarter-comma meantone) the +10-generator mapping
    // renders 7/4 almost exactly (the historical German-sixth-as-
    // harmonic-seventh fact), and the mappings are order-distinct from
    // the chromatic gamut: the Blue Axis lines come back on.
    let mut state = diatonic_12tet_state();
    state.generator_cents = 696.6;
    let lines = state.ji_lines().unwrap();
    let l74 = lines.iter().find(|l| l.ratio == "7/4").unwrap();
    assert!(l74.visible, "7/4 visible in quarter-comma meantone");
    for line in &lines {
        if line.limit <= 5 {
            assert!(line.visible, "{} shows in meantone", line.ratio);
        }
    }
}
