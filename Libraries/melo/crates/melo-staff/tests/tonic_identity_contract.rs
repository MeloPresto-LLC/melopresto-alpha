//! Tonic identity is tuning-invariant (owner finding 2026-08-16, second
//! raising): the La-mode tonic is the note-class La at EVERY generator in
//! the closed diatonic range, including exactly 720 cents where Ti's
//! ordinate wraps onto Do's and a cents-rank would slip to So.
use melo_staff::*;
mod support;

fn state(generator_cents: f64, mode_rotation: u32) -> MeloStaffStateV2 {
    MeloStaffStateV2 {
        scale: ["M2", "m2", "M2", "M2", "M2", "m2", "M2"]
            .iter()
            .map(|label| label.to_string())
            .collect(),
        collection_rotation: 0,
        mode_rotation,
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
        reference: support::reference(('D', 0, 4)),
    }
}

const LA_NGEN: i32 = 1;
const SO_NGEN: i32 = -1;

#[test]
fn la_mode_tonic_is_la_at_every_generator_including_720() {
    for g in [
        DIATONIC_GENERATOR_RANGE_V1.0,
        690.9,
        700.0,
        709.1,
        719.999,
        720.0,
        DIATONIC_GENERATOR_RANGE_V1.1,
    ] {
        let s = state(g, 5); // La-mode
        let (ordinate, n_gen) = s.tonic_member().expect("tonic member");
        assert_eq!(n_gen, LA_NGEN, "La-mode tonic identity slipped at {g}");
        assert_ne!(n_gen, SO_NGEN);
        // La sits three generators above Do: 3g mod 1200.
        let expected = (3.0 * g).rem_euclid(1200.0);
        assert!(
            (ordinate * 1200.0 - expected).abs() < 1e-6,
            "La ordinate at {g}: got {} expected {expected}",
            ordinate * 1200.0
        );
        assert!((s.tonic_cents_above_do().unwrap() - expected).abs() < 1e-6);
    }
}

#[test]
fn every_diatonic_mode_keeps_its_degree_identity_at_720() {
    // Do Re Mi Fa So La Ti in step order -> nGen (Re-centred chain).
    let expected = [-2, 0, 2, -3, -1, 1, 3];
    for (rotation, want) in expected.iter().enumerate() {
        let (_, n_gen) = state(720.0, rotation as u32).tonic_member().unwrap();
        assert_eq!(n_gen, *want, "mode_rotation {rotation} at 720 cents");
        let (_, n_gen_700) = state(700.0, rotation as u32).tonic_member().unwrap();
        assert_eq!(n_gen_700, *want, "mode_rotation {rotation} at 700 cents");
    }
}
