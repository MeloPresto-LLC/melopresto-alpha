//! Milestone 5 — change-indicator model (owner notation rulings 2026-08-16).
//! The Kernel receives old/new states and returns the complete, ready-to-
//! paint model: classification, endpoints, arrow direction, precedence.
//! The renderer never diffs states or decides anything musical.
use melo_staff::*;
mod support;

fn base() -> MeloStaffStateV2 {
    MeloStaffStateV2 {
        scale: ["M2", "m2", "M2", "M2", "M2", "m2", "M2"]
            .iter()
            .map(|s| s.to_string())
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
        reference: support::reference(('D', 0, 4)), // Re0 = D4
    }
}

const DO: i32 = -2;
const RE: i32 = 0;
const SO: i32 = -1;
const LA: i32 = 1;

fn labels(v: &[IndicatorPointV1]) -> Vec<i32> {
    v.iter().map(|p| p.n_gen).collect()
}

#[test]
fn same_state_yields_no_indicator() {
    let m = base().change_indicator(&base()).unwrap();
    assert_eq!(m.schema, "melo.change-indicator.v2");
    assert!(m.kinds.is_empty());
    assert!(m.mode_change.is_none() && m.key_change.is_none() && m.scale_change.is_none());
    assert!(
        m.terrain.dot_stacks.is_empty()
            && m.terrain.tonic_indicators.is_empty()
            && m.terrain.arrows.is_empty()
    );
}

#[test]
fn tuning_extent_and_presentation_only_differences_yield_no_indicator() {
    let mut tuned = base();
    tuned.generator_cents = 705.882;
    let mut wide = base();
    wide.extent.upper.nPer = wide.extent.lower.nPer + 2;
    let mut token = base();
    token.tonic_ambit = Some(TonicAmbitV1::TonicCentered);
    for other in [tuned, wide, token] {
        let m = base().change_indicator(&other).unwrap();
        assert!(
            m.kinds.is_empty(),
            "tuning/extent/presentation-only must not indicate"
        );
        assert!(m.terrain.arrows.is_empty());
    }
}

#[test]
fn atomic_mode_change_fewest_degrees_down_do_to_la() {
    let mut new = base();
    new.mode_rotation = 5; // La-mode
    let m = base().change_indicator(&new).unwrap();
    assert_eq!(m.kinds, vec![ChangeKind::Mode]);
    let mc = m.mode_change.as_ref().unwrap();
    assert_eq!(mc.old_tonic.n_gen, DO);
    assert_eq!(mc.new_tonic.n_gen, LA);
    // No dots; two tonic indicators; one arrow, DOWN (Do-Ti-La = 2 degrees).
    assert!(m.terrain.dot_stacks.is_empty());
    assert_eq!(labels(&m.terrain.tonic_indicators), vec![DO, LA]);
    assert_eq!(m.terrain.arrows.len(), 1);
    let a = &m.terrain.arrows[0];
    assert_eq!(a.kind, ChangeKind::Mode);
    assert_eq!(a.direction, ArrowDirection::Down);
    assert_eq!(a.from.n_gen, DO);
    assert_eq!(a.to.n_gen, LA);
    assert!(a.trumps.is_none());
    // Drawn within the period: old Do on the UPPER Do-line (offset +1) above La (offset 0).
    assert_eq!(a.from.period_offset, 1);
    assert_eq!(a.to.period_offset, 0);
    assert!((a.to.ordinate - 900.0 / 1200.0).abs() < 1e-9);
}

#[test]
fn atomic_mode_change_fewest_degrees_up_do_to_re() {
    let mut new = base();
    new.mode_rotation = 1; // Re-mode
    let m = base().change_indicator(&new).unwrap();
    let a = &m.terrain.arrows[0];
    assert_eq!(a.direction, ArrowDirection::Up);
    assert_eq!(a.from.period_offset, 0);
    assert_eq!(a.to.period_offset, 0);
    assert_eq!(a.to.n_gen, RE);
}

#[test]
fn atomic_key_change_up_do0_so0() {
    // The authored interval is the new reference minus the old reference.
    let mut new = base();
    new.reference = support::relative(700.0, 0, 1);
    let m = base().change_indicator(&new).unwrap();
    assert_eq!(m.kinds, vec![ChangeKind::Key]);
    let kc = m.key_change.as_ref().unwrap();
    assert_eq!(kc.delta.n_gen, 1, "So0 - Do0 = one generator up");
    assert_eq!(kc.delta.n_per, 0);
    assert_eq!(kc.direction, ArrowDirection::Up);
    assert_eq!(kc.old_dot.n_gen, DO);
    assert_eq!(kc.new_dot.n_gen, SO);
    // Terrain: two dots, no tonic indicator, one arrow up from lower Do (offset 0) to So.
    assert_eq!(m.terrain.dot_stacks.len(), 2);
    assert!(m.terrain.tonic_indicators.is_empty());
    let a = &m.terrain.arrows[0];
    assert_eq!(a.kind, ChangeKind::Key);
    assert_eq!(a.direction, ArrowDirection::Up);
    assert_eq!(a.from.period_offset, 0);
    assert_eq!(a.to.period_offset, 0);
}

#[test]
fn atomic_key_change_down_do0_so_minus1() {
    // The authored interval is the new reference minus the old reference.
    let mut new = base();
    new.reference = support::relative(700.0, -1, 1);
    let m = base().change_indicator(&new).unwrap();
    let kc = m.key_change.as_ref().unwrap();
    assert_eq!(kc.direction, ArrowDirection::Down);
    assert_eq!(
        (kc.delta.n_per, kc.delta.n_gen),
        (-1, 1),
        "So-1 - Do0 = (-1 period, +1 generator)"
    );
    let a = &m.terrain.arrows[0];
    assert_eq!(a.direction, ArrowDirection::Down);
    // Within the period: Do on the UPPER Do-line, So below it.
    assert_eq!(a.from.period_offset, 1);
    assert_eq!(a.to.period_offset, 0);
    assert_eq!(a.to.n_gen, SO);
}

#[test]
fn key_change_larger_than_a_period_is_valid_and_does_not_panic() {
    // The authored interval is the new reference minus the old reference.
    let mut new = base();
    new.reference = support::relative(700.0, 1, 1);
    let m = base().change_indicator(&new).unwrap();
    let kc = m.key_change.as_ref().unwrap();
    assert_eq!((kc.delta.n_per, kc.delta.n_gen), (1, 1));
    assert_eq!(kc.direction, ArrowDirection::Up);
    assert_eq!(m.terrain.arrows[0].to.period_offset, 1);
}

#[test]
fn key_change_larger_than_a_period_down_places_the_true_octave() {
    // The authored interval is the new reference minus the old reference.
    // so the key shift is a M12 DOWN (-1900 cents). The new dot must land
    // the full two periods down, not one period shallow.
    let mut new = base();
    new.reference = support::relative(700.0, -1, -1);
    let m = base().change_indicator(&new).unwrap();
    let kc = m.key_change.as_ref().unwrap();
    assert_eq!((kc.delta.n_per, kc.delta.n_gen), (-1, -1));
    assert_eq!(kc.direction, ArrowDirection::Down);
    assert_eq!(m.terrain.arrows[0].to.period_offset, -2);
}

#[test]
fn parallel_minor_is_scale_change_not_key_plus_mode() {
    let mut new = base();
    new.collection_rotation = -3; // Mi->Me, La->Le, Ti->Te (Parallel Minor Notes)
    let m = base().change_indicator(&new).unwrap();
    assert_eq!(m.kinds, vec![ChangeKind::Scale]);
    let sc = m.scale_change.as_ref().unwrap();
    assert_eq!(sc.new_stack.len(), 7);
    assert_eq!(sc.tonic.n_gen, DO, "tonic stays Do");
    // MusicXML V3 (2026-08-16): the summary transports each state's own
    // collection rotation — a Kernel-populated fact, never an XML-layer diff.
    assert_eq!(sc.old_collection_rotation, 0);
    assert_eq!(sc.new_collection_rotation, -3);
    // Terrain: full new stack, tonic indicator on Do, NO arrows.
    assert_eq!(m.terrain.dot_stacks.len(), 7);
    assert_eq!(labels(&m.terrain.tonic_indicators), vec![DO]);
    assert!(m.terrain.arrows.is_empty());
    // The new stack contains Me (-4? no: Mi=2 -> Me=-5), Le, Te — i.e. rotated members.
    let members: Vec<i32> = sc
        .new_stack
        .iter()
        .flat_map(|s| s.members.iter().map(|p| p.n_gen))
        .collect();
    assert!(members.contains(&(2 - 7)), "Me present"); // Mi(2) rotated by a full chain step of 7 -> Me(-5)
    assert!(!members.contains(&2), "Mi absent");
}

#[test]
fn compound_key_mode_arrow_trumps_worked_example() {
    // The authored interval is the new reference minus the old reference.
    let mut new = base();
    new.mode_rotation = 5;
    new.reference = support::relative(700.0, -1, 3);
    let m = base().change_indicator(&new).unwrap();
    assert_eq!(m.kinds, vec![ChangeKind::Key, ChangeKind::Mode]);
    // Two dots (Do, La), each wrapped by a tonic indicator, ONE arrow up (key trumps mode).
    assert_eq!(m.terrain.dot_stacks.len(), 2);
    assert_eq!(labels(&m.terrain.tonic_indicators), vec![DO, LA]);
    assert_eq!(m.terrain.arrows.len(), 1);
    let a = &m.terrain.arrows[0];
    assert_eq!(a.kind, ChangeKind::Key);
    assert_eq!(a.direction, ArrowDirection::Up);
    assert_eq!(a.trumps, Some(ChangeKind::Mode));
    assert_eq!(a.from.n_gen, DO);
    assert_eq!(a.to.n_gen, LA);
}

#[test]
fn compound_key_mode_distinct_endpoints_both_arrows_survive() {
    // Key Do0->So0 (62->55) with mode Do->Re (rotation 1): endpoints differ.
    let mut new = base();
    new.mode_rotation = 1;
    new.reference = support::relative(700.0, 0, 1);
    let m = base().change_indicator(&new).unwrap();
    assert_eq!(m.terrain.arrows.len(), 2);
    let kinds: Vec<ChangeKind> = m.terrain.arrows.iter().map(|a| a.kind).collect();
    assert_eq!(kinds, vec![ChangeKind::Key, ChangeKind::Mode]);
    assert!(m.terrain.arrows.iter().all(|a| a.trumps.is_none()));
    // Tonic indicators on Do (old) and Re (new); the Re indicator stands without a dot.
    assert_eq!(labels(&m.terrain.tonic_indicators), vec![DO, RE]);
    assert_eq!(m.terrain.dot_stacks.len(), 2); // Do and So dots only
}

#[test]
fn compound_scale_plus_key_uses_stack_as_base_with_arrow_overlaid() {
    let mut new = base();
    new.collection_rotation = -3;
    new.reference = support::relative(700.0, 0, 1);
    let m = base().change_indicator(&new).unwrap();
    assert_eq!(m.kinds, vec![ChangeKind::Key, ChangeKind::Scale]);
    assert_eq!(m.terrain.dot_stacks.len(), 7, "full new stack is the base");
    assert_eq!(m.terrain.arrows.len(), 1);
    assert_eq!(m.terrain.arrows[0].kind, ChangeKind::Key);
    assert_eq!(labels(&m.terrain.tonic_indicators), vec![DO]);
}

#[test]
fn unrelated_initial_spellings_are_not_modulations() {
    for name in [('F', 0, 3), ('C', 1, 4), ('D', -1, 4)] {
        let mut other = base();
        other.reference = support::reference(name);
        assert!(base().change_indicator(&other).is_err());
    }
}

#[test]
fn invalid_states_are_rejected() {
    let mut bad = base();
    bad.period_cents = 1100.0;
    assert!(base().change_indicator(&bad).is_err());
    assert!(bad.change_indicator(&base()).is_err());
}

#[test]
fn mode_change_up_to_do_lifts_do_to_the_upper_do_line() {
    // La-mode -> Do-mode: La-Ti-Do is 2 degrees UP (vs 5 down). Within the
    // period the arrow runs from La (offset 0) UP to Do on the UPPER Do-line
    // (offset +1) — never La dropped a period below (owner Do-line rule).
    let mut old = base();
    old.mode_rotation = 5; // La-mode
    let m = old.change_indicator(&base()).unwrap();
    let a = &m.terrain.arrows[0];
    assert_eq!(a.direction, ArrowDirection::Up);
    assert_eq!(a.from.n_gen, LA);
    assert_eq!(a.from.period_offset, 0);
    assert_eq!(a.to.n_gen, DO);
    assert_eq!(a.to.period_offset, 1, "Do goes to the upper Do-line");
}
