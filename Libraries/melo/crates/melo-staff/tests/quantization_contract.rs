#![allow(non_snake_case)]
//! Drag-quantization contract (MeloStaff Milestone 2, Phase 3 — Open
//! Decision 5 resolved, plus owner rulings 2026-08-14): a vertical drag
//! quantizes to the NEAREST REALIZABLE LATTICE PITCH BY CENTS — an
//! actual note of the current tuning; there is no location grid. At an
//! exact midpoint, retain the current identity when it is one of the
//! tied candidates, otherwise apply the Kernel's established front-order
//! rule. Results carry a compatibility pitch so renderers never derive
//! stock pitch fields themselves.

use melo_staff::*;
mod support;

fn state(generator_cents: f64) -> MeloStaffStateV2 {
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
            upper: LatticePositionV1 { nPer: 3, nGen: -2 },
        },
        tonic_ambit: None,
        tone_diamond: None,
        reference: support::reference(('D', 0, 4)),
    }
}

#[test]
fn quantizes_to_nearest_class_by_cents_at_12tet() {
    // 460 cents above the lower Do: Fa (500, nGen -3) beats Mi (400).
    let hit = state(700.0).nearest_lattice_pitch(460.0, None).unwrap();
    assert_eq!(hit.nGen, -3);
    assert!((hit.cents_above_extent_lower - 500.0).abs() < 1e-9);
    assert_eq!(hit.compatibility_pitch.step, 'F');
    assert_eq!(hit.compatibility_pitch.alter, 0);
}

#[test]
fn quantization_is_tuning_true_not_100_cent_grid() {
    // At 17-TET (705.882) a drag to 360 cents lands on Ri (352.94,
    // nGen 7), NOT on a 100-cent grid point; at 19-TET (694.737) the
    // same 360 cents lands on Me (315.79, nGen -5)?? No: |360-315.8|=44
    // vs Mi (378.9): |360-378.9|=19 -> Mi (nGen 2). The same physical
    // drag lands on different classes in different tunings.
    let hit17 = state(1200.0 * 10.0 / 17.0)
        .nearest_lattice_pitch(360.0, None)
        .unwrap();
    assert_eq!(hit17.nGen, 7, "17-TET: Ri at 352.94");
    let hit19 = state(1200.0 * 11.0 / 19.0)
        .nearest_lattice_pitch(360.0, None)
        .unwrap();
    assert_eq!(hit19.nGen, 2, "19-TET: Mi at 378.95");
}

#[test]
fn exact_midpoint_retains_eligible_current_identity() {
    // 350 cents at 12-TET is the exact midpoint between the 300-cent
    // classes (Ri/Me collide there) and Mi at 400. A current identity of
    // Mi is one of the tied candidates -> retained.
    let current = MelodyNoteV1 { nPer: -2, nGen: 2 }; // Mi just above C4
    let hit = state(700.0)
        .nearest_lattice_pitch(350.0, Some(current))
        .unwrap();
    assert_eq!(hit.nGen, 2, "eligible current identity is retained");
}

#[test]
fn exact_midpoint_without_eligible_current_uses_front_order() {
    // Same midpoint, but the current identity (So) is not among the
    // tied candidates: the Kernel's front-order rule picks the winner —
    // ascending |nGen| puts Mi (|2|) ahead of Ri (|7|) and Me (|-5|).
    let current = MelodyNoteV1 { nPer: 0, nGen: -1 };
    let hit = state(700.0)
        .nearest_lattice_pitch(350.0, Some(current))
        .unwrap();
    assert_eq!(hit.nGen, 2, "front-order rule: smallest |nGen| among ties");
}

#[test]
fn cross_period_drags_bump_the_period_coordinate() {
    // 1230 cents: nearest is the Do one period up (1200).
    let hit = state(700.0).nearest_lattice_pitch(1230.0, None).unwrap();
    assert_eq!(hit.nGen, -2);
    assert!((hit.cents_above_extent_lower - 1200.0).abs() < 1e-9);
    assert_eq!(
        hit.compatibility_pitch.octave, 5,
        "C5, one period above the C4 origin"
    );
}

#[test]
fn shape_first_entry_selects_each_identity_at_its_height() {
    for tuning in [691.0, 700.0, 706.0] {
        for rotation in [0, -3] {
            let mut s = state(tuning);
            s.collection_rotation = rotation;
            for nGen in [6, -6, 12, -12, 0] {
                let shape = notehead_class_for_nGen(nGen).unwrap();
                let target = s.note_cents_above_extent_lower(0, nGen).unwrap();
                let hit = s
                    .nearest_lattice_pitch_with_notehead(target, None, Some(shape))
                    .unwrap();
                assert_eq!(
                    (hit.nPer, hit.nGen),
                    (0, nGen),
                    "{tuning}, {rotation}, {shape:?}"
                );
                assert!((hit.cents_above_extent_lower - target).abs() < 1e-7);
            }
        }
    }
}

#[test]
fn selected_shape_overrides_a_coincident_current_identity() {
    let s = state(700.0);
    let target = s.note_cents_above_extent_lower(0, 6).unwrap();
    let flat = s
        .nearest_lattice_pitch_with_notehead(
            target,
            None,
            Some(NoteheadClassV1::TriangleVertexDown),
        )
        .unwrap();
    let current = MelodyNoteV1 {
        nPer: flat.nPer,
        nGen: flat.nGen,
    };
    let sharp = s
        .nearest_lattice_pitch_with_notehead(
            target,
            Some(current),
            Some(NoteheadClassV1::TriangleVertexUp),
        )
        .unwrap();
    assert_eq!(sharp.nGen, 6);
    assert!((sharp.cents_above_extent_lower - flat.cents_above_extent_lower).abs() < 1e-7);
    let free = s
        .nearest_lattice_pitch_with_notehead(target, Some(current), None)
        .unwrap();
    assert_eq!(free.nGen, flat.nGen);
}
