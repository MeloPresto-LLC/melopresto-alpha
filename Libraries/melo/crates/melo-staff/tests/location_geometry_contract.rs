#![allow(non_snake_case)]
//! Location-geometry contract (MeloStaff Milestone 2, Phase 1 — owner
//! ruling 2026-08-14, Open Decision 1): the staff is a CONTINUOUS cents
//! axis. There is no discrete location count; the 35 named note-classes
//! are the fixed, tuning-invariant vocabulary, and tuning changes only
//! their cents values — hence their staff heights and their enharmonic
//! collisions. Every assertion below is a cents position; none is a
//! count.
//!
//! Money pins: the enharmonic flip. On the wide-fifth side of the
//! syntonic continuum (17-TET, generator 705.8824 cents) sharps sound
//! ABOVE their flat neighbors (Ri above Me); on the narrow-fifth side
//! (19-TET, 694.7368 cents) they sound BELOW (Ri below Me); at 12-TET
//! they collide exactly.

use melo_staff::*;
mod support;

fn state_with_generator(generator_cents: f64) -> MeloStaffStateV2 {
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
        reference: support::reference(('D', 0, 4)),
    }
}

const G12: f64 = 700.0;
const G17: f64 = 1200.0 * 10.0 / 17.0; // 705.882352...
const G19: f64 = 1200.0 * 11.0 / 19.0; // 694.736842...

fn class_cents(model: &MeloStaffRenderModelV1, nGen: i32) -> f64 {
    model
        .class_cents
        .iter()
        .find(|entry| entry.nGen == nGen)
        .unwrap_or_else(|| panic!("class nGen {nGen} missing from render model"))
        .cents_above_do
}

#[test]
fn render_model_carries_all_35_classes_at_every_tuning() {
    for generator in [G12, G17, G19] {
        let model = state_with_generator(generator).render_model().unwrap();
        assert_eq!(model.class_cents.len(), 35, "the vocabulary is fixed");
        assert!((model.generator_cents - generator).abs() < 1e-12);
        assert!((model.period_cents - 1200.0).abs() < 1e-12);
    }
}

#[test]
fn diatonic_cents_positions_are_pinned_at_three_tunings() {
    // Hand-computed: class cents above Do = wrap((nGen + 2) * g, 1200).
    // Do = -2, Re = 0, Mi = 2, So = -1, Ti = 3.
    let cases: [(f64, i32, f64); 9] = [
        (G12, 0, 200.0),           // Re at 12-TET
        (G12, 2, 400.0),           // Mi
        (G12, -1, 700.0),          // So
        (G17, 0, 211.7647058824),  // Re at 17-TET
        (G17, 2, 423.5294117647),  // Mi
        (G17, 3, 1129.4117647059), // Ti
        (G19, 0, 189.4736842105),  // Re at 19-TET
        (G19, 2, 378.9473684211),  // Mi
        (G19, -1, 694.7368421053), // So
    ];
    for (generator, nGen, expected) in cases {
        let model = state_with_generator(generator).render_model().unwrap();
        let actual = class_cents(&model, nGen);
        assert!(
            (actual - expected).abs() < 1e-6,
            "nGen {nGen} at generator {generator}: got {actual}, want {expected}"
        );
    }
}

#[test]
fn the_enharmonic_flip_is_real_and_signed() {
    // Ri (nGen 7) vs Me (nGen -5): collide at 12-TET, Ri above Me at
    // 17-TET (wide fifths), Ri below Me at 19-TET (narrow fifths).
    let at = |generator: f64| {
        let model = state_with_generator(generator).render_model().unwrap();
        (class_cents(&model, 7), class_cents(&model, -5))
    };
    let (ri, me) = at(G12);
    assert!(
        (ri - 300.0).abs() < 1e-9 && (me - 300.0).abs() < 1e-9,
        "12-TET collision at 300"
    );
    let (ri, me) = at(G17);
    assert!((ri - 352.9411764706).abs() < 1e-6, "17-TET Ri: {ri}");
    assert!((me - 282.3529411765).abs() < 1e-6, "17-TET Me: {me}");
    assert!(ri > me, "wide fifths put the sharp above the flat");
    let (ri, me) = at(G19);
    assert!((ri - 252.6315789474).abs() < 1e-6, "19-TET Ri: {ri}");
    assert!((me - 315.7894736842).abs() < 1e-6, "19-TET Me: {me}");
    assert!(ri < me, "narrow fifths put the sharp below the flat");
}

#[test]
fn render_model_bundles_ji_lines_and_tonic_coherently() {
    // One coherent response (binding requirement): lines, tonic position,
    // and class cents must come from the same call, not drift-prone
    // separate queries.
    let model = state_with_generator(G19).render_model().unwrap();
    assert_eq!(model.ji_lines.len(), 12);
    assert!(
        (model.tonic_cents_above_do - 0.0).abs() < 1e-9,
        "Do-mode tonic on Do"
    );
    assert!(model.schema.starts_with("melo.render-model."));
}

#[test]
fn vtr_boundary_at_exactly_19tet_is_deterministic() {
    // Phase-0-confirmed policy: crossings are computed as
    // 1200 * k / (mapping - c) in f64 and compared with raw strict
    // inequalities, and the 19-TET generator 1200*11/19 is bit-identical
    // to the 11-limit lower crossing it produces — so lines gated by that
    // crossing are HIDDEN at exactly 19-TET, visible just above it, per
    // the strict-semantics ruling (2a lineage of 2026-08-14).
    let exactly = state_with_generator(G19).ji_lines().unwrap();
    let above = state_with_generator(G19 + 0.01).ji_lines().unwrap();
    let below = state_with_generator(G19 - 0.01).ji_lines().unwrap();
    let vis = |lines: &Vec<JiLineV1>, ratio: &str| {
        lines.iter().find(|l| l.ratio == ratio).unwrap().visible
    };
    // 11/8 maps to -13 generators; its order-consistency window has a
    // crossing at exactly 1200*11/19 (difference -19 with c = 6).
    assert!(!vis(&exactly, "11/8"), "11/8 hides at exactly 19-TET");
    assert!(vis(&above, "11/8"), "11/8 visible just above the crossing");
    assert!(!vis(&below, "11/8"), "11/8 hidden below the crossing");
    // 5-limit lines are indifferent to the boundary.
    for lines in [&exactly, &above, &below] {
        assert!(
            vis(lines, "3/2") && vis(lines, "5/4"),
            "low limits always show"
        );
    }
}
