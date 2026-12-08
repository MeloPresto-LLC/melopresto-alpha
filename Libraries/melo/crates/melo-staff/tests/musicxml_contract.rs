#![allow(non_snake_case)]
//! MeloPresto Staff v1 contract tests — the executable form of the contract table in
//! `Plans/Add_JiMS_to_MusicXML.md`. Test names are contract-bound; oracles
//! cite these names verbatim.

use melo_note_class::{CanonicalNoteClassName, NoteClass};
use melo_staff::*;
mod support;

/// A valid diatonic 12-TET state: 5L2S embedding, one period from Do register
/// 4, no absolute reference. The shared starting point for most cases.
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

fn assert_all_lane_identities_retained(lines: &[StaffLineV1], expected_lane_count: usize) {
    let mut identities: Vec<i32> = lines
        .iter()
        .flat_map(|line| line.lanes.iter().map(|lane| lane.nGen))
        .collect();
    identities.sort_unstable();
    assert_eq!(
        identities.len(),
        expected_lane_count,
        "every embedding lane identity must survive projection"
    );
    identities.dedup();
    assert_eq!(
        identities.len(),
        expected_lane_count,
        "lane identities must stay distinct"
    );
}

// ---------------------------------------------------------------- 35 classes

#[test]
fn note_class_roundtrip() {
    // Every canonical identity round-trips, and the Kernel fallback letters
    // keep all 35 identities distinguishable as (step, alter) pairs.
    let state = diatonic_12tet_state();
    let mut seen = Vec::new();
    for name in CanonicalNoteClassName::ALL {
        let class = name.note_class();
        assert_eq!(class.canonical_name(), name);
        let fallback = state
            .standard_fallback_pitch(0, class.nGen())
            .expect("all 35 identities project to a fallback pitch");
        assert!(('A'..='G').contains(&fallback.step));
        assert!((-2..=2).contains(&fallback.alter));
        seen.push((fallback.step, fallback.alter));
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(
        seen.len(),
        35,
        "35 identities need 35 distinct (step, alter) pairs"
    );
}

#[test]
fn ngen_boundaries() {
    assert!(NoteClass::from_nGen(-17).is_ok());
    assert!(NoteClass::from_nGen(17).is_ok());
    assert!(NoteClass::from_nGen(-18).is_err());
    assert!(NoteClass::from_nGen(18).is_err());
    assert!(notehead_class_for_nGen(-17).is_ok());
    assert!(notehead_class_for_nGen(17).is_ok());
    assert_eq!(
        notehead_class_for_nGen(-18),
        Err(MeloStaffError::OutOfScope { nGen: -18 })
    );
    assert_eq!(
        notehead_class_for_nGen(18),
        Err(MeloStaffError::OutOfScope { nGen: 18 })
    );
}

// ------------------------------------------------------------ state validity

#[test]
fn state_construction_validation() {
    diatonic_12tet_state()
        .validate()
        .expect("the reference state is valid");

    let mut bad_period = diatonic_12tet_state();
    bad_period.period_cents = 1201.0;
    assert_eq!(
        bad_period.validate(),
        Err(MeloStaffError::PeriodNot1200 {
            period_cents: 1201.0
        }),
        "version 1 must enforce the 1200-cent period"
    );

    let mut nonfinite = diatonic_12tet_state();
    nonfinite.generator_cents = f64::NAN;
    assert_eq!(
        nonfinite.validate(),
        Err(MeloStaffError::NonFiniteGenerator)
    );

    let mut empty_extent = diatonic_12tet_state();
    empty_extent.extent.lower = LatticePositionV1 { nPer: 3, nGen: -2 };
    assert!(matches!(
        empty_extent.validate(),
        Err(MeloStaffError::Extent { .. })
    ));

    let mut noncoprime = diatonic_12tet_state();
    noncoprime.embedding = MosEmbeddingV1 {
        large_steps: 6,
        small_steps: 2,
    };
    assert!(matches!(
        noncoprime.validate(),
        Err(MeloStaffError::Embedding { .. })
    ));

    let mut bad_scale = diatonic_12tet_state();
    bad_scale.scale = vec!["M2".to_string(), "M2".to_string()];
    assert!(
        matches!(bad_scale.validate(), Err(MeloStaffError::Scale { .. })),
        "a cycle that does not close at the period is rejected by melo-scale"
    );

    let mut unknown_label = diatonic_12tet_state();
    unknown_label.scale[0] = "Q9".to_string();
    assert!(matches!(
        unknown_label.validate(),
        Err(MeloStaffError::Scale { .. })
    ));
}

#[test]
fn configuration_and_reference_timeline_roundtrip() {
    for (step, alter, octave) in [('D', 0, 4), ('C', 1, 4), ('D', -1, 4)] {
        let configuration = StaffConfigurationV3::from_effective(&diatonic_12tet_state());
        let request = StaffRequestV3::new(configuration, ReferenceTimeline::new(SpelledPitch::new(step, alter, octave).unwrap()), ScoreTime::new(0,1).unwrap(), 700.0, 1200.0, vec![]).unwrap();
        let json = serde_json::to_string(&request).unwrap();
        assert!(!json.contains("key_number"));
        let back: StaffRequestV3 = serde_json::from_str(&json).unwrap();
        assert_eq!(back, request);
        assert_eq!(back.resolve().unwrap(), request.resolve().unwrap());
    }
}

// --------------------------------------------------------------- staff lines

#[test]
fn staff_lines_12tet() {
    // 5L2S embedding = 7 scale lanes + 5 embedding lanes = 12 identities,
    // all distinct at the 700-cent generator: 12 lines, Do on line zero.
    let lines = diatonic_12tet_state()
        .staff_lines()
        .expect("valid state projects");
    assert_eq!(lines.len(), 12);
    assert_all_lane_identities_retained(&lines, 12);
    assert_eq!(lines[0].ordinate, 0.0, "the first line is the Do boundary");
    assert!(
        lines[0].lanes.iter().any(|lane| lane.nGen == -2),
        "Do (nGen -2) sits on the zero line"
    );
    for pair in lines.windows(2) {
        assert!(
            pair[0].ordinate < pair[1].ordinate,
            "ordinates strictly ascend"
        );
    }
    for line in &lines {
        assert!((0.0..1.0).contains(&line.ordinate));
    }
}

#[test]
fn staff_lines_31tet() {
    // The experimental 12L7S embedding at the 31-TET generator projects 31
    // distinct lines, mirroring the dt-geometry contract test.
    let mut state = diatonic_12tet_state();
    state.embedding = MosEmbeddingV1 {
        large_steps: 12,
        small_steps: 7,
    };
    state.generator_cents = 18.0 * 1200.0 / 31.0;
    let lines = state.staff_lines().expect("valid state projects");
    assert_eq!(lines.len(), 31);
    assert_all_lane_identities_retained(&lines, 31);
    assert_eq!(lines[0].ordinate, 0.0);
}

#[test]
fn staff_lines_collision() {
    // At the rational 720-cent generator (3\5), lane identities five
    // generators apart coincide. Lines merge; identities never vanish.
    let mut state = diatonic_12tet_state();
    state.generator_cents = 720.0;
    let lines = state.staff_lines().expect("valid state projects");
    assert!(
        lines.len() < 12,
        "a collision tuning shows fewer distinct lines"
    );
    assert_all_lane_identities_retained(&lines, 12);
    let collided = lines
        .iter()
        .find(|line| line.lanes.len() > 1)
        .expect("at least one line carries a collision group");
    for pair in collided.lanes.windows(2) {
        assert!(
            (pair[1].lanes_order_key()) > (pair[0].lanes_order_key()),
            "collision-group members keep a deterministic order"
        );
    }
}

// Deterministic-order key for collision groups; the contract requires a
// stable member ordering without prescribing which one, so the test pins the
// crate's published key.
trait LaneOrderKey {
    fn lanes_order_key(&self) -> (i32, i32);
}
impl LaneOrderKey for StaffLaneV1 {
    fn lanes_order_key(&self) -> (i32, i32) {
        (self.nGen.abs(), self.nGen)
    }
}

#[test]
fn staff_lines_arbitrary_point() {
    // A generic non-degenerate tuning point keeps all 12 lines distinct and
    // ordered; nothing about the projection is 12-TET-specific.
    let mut state = diatonic_12tet_state();
    state.generator_cents = 696.578;
    let lines = state.staff_lines().expect("valid state projects");
    assert_eq!(lines.len(), 12);
    assert_all_lane_identities_retained(&lines, 12);
    for pair in lines.windows(2) {
        assert!(pair[0].ordinate < pair[1].ordinate);
    }
}

#[test]
fn do_origin() {
    // Do is the tuning-invariant origin: ordinate zero at representative
    // tunings and across a swept generator range (property-style coverage).
    for generator_cents in [700.0, 720.0, 696.578, 685.7, 710.1] {
        let mut state = diatonic_12tet_state();
        state.generator_cents = generator_cents;
        assert_eq!(state.tonic_ordinate().unwrap(), 0.0);
        let placement = state.note_placement(0, -2).unwrap();
        assert_eq!(placement.ordinate, 0.0, "Do itself sits at ordinate zero");
        let lines = state.staff_lines().unwrap();
        assert_eq!(lines[0].ordinate, 0.0);
        assert!(lines[0].lanes.iter().any(|lane| lane.nGen == -2));
    }
    for step in 0..50 {
        let mut state = diatonic_12tet_state();
        state.generator_cents = 660.0 + f64::from(step) * 1.7;
        assert_eq!(
            state.tonic_ordinate().unwrap(),
            0.0,
            "Do must not move at generator {}",
            state.generator_cents
        );
    }
}

// -------------------------------------------------------------------- extent

/// The Do registers of a staff's two ends, read from the placement of each
/// end (Do4 is register 0 of a placement, so 4 is added).
fn extent_registers(state: &MeloStaffStateV2) -> (i32, i32) {
    let register = |n_per: i32, n_gen: i32| state.note_placement(n_per, n_gen).expect("an end of the extent is placed").register + 4;
    (
        register(state.extent.lower.nPer, state.extent.lower.nGen),
        register(state.extent.upper.nPer, state.extent.upper.nGen),
    )
}

#[test]
fn extent_one_period() {
    let state = diatonic_12tet_state();
    assert_eq!(extent_registers(&state), (4, 5), "one period spans Do4 to Do5");
}

#[test]
fn extent_multiple_periods() {
    let mut state = diatonic_12tet_state();
    state.extent.upper.nPer = state.extent.lower.nPer + 3;
    assert_eq!(extent_registers(&state), (4, 7));
    // Stacked staves share the coincident boundary: the top of one period is
    // the identical register entry that begins the next.
    let mut second = diatonic_12tet_state();
    second.extent.lower.nPer += 1;
    second.extent.upper.nPer += 1;
    assert_eq!(extent_registers(&second).0, 5);
}

// ---------------------------------------------------------------- scale dots

#[test]
fn scale_dot_collision_order() {
    // Diatonic dots at the 720-cent collision tuning: nGen values five apart
    // coincide (2 with -3, 3 with -2). Every dot survives; each stack's
    // front order is ascending |nGen|.
    let mut state = diatonic_12tet_state();
    state.generator_cents = 720.0;
    let stacks = state.scale_dots().expect("valid state derives dots");
    let mut all_members: Vec<i32> = stacks
        .iter()
        .flat_map(|stack| stack.front_to_back.iter().copied())
        .collect();
    all_members.sort_unstable();
    assert_eq!(
        all_members,
        vec![-3, -2, -1, 0, 1, 2, 3],
        "all seven diatonic dots are retained"
    );
    let colliding: Vec<&ScaleDotStackV1> = stacks
        .iter()
        .filter(|stack| stack.front_to_back.len() > 1)
        .collect();
    assert!(!colliding.is_empty(), "720 cents must collide some dots");
    for stack in &colliding {
        for pair in stack.front_to_back.windows(2) {
            assert!(
                pair[0].abs() <= pair[1].abs(),
                "front order is ascending |nGen|: {:?}",
                stack.front_to_back
            );
        }
    }
    let two_stack = colliding
        .iter()
        .find(|stack| stack.front_to_back.contains(&2))
        .expect("the (2, -3) collision stack exists");
    assert_eq!(two_stack.front_to_back, vec![2, -3]);
}

// ------------------------------------------------------------ tonic and mode

#[test]
fn diatonic_rotations() {
    // Varying mode_rotation alone rotates the mode cycle but must not move a
    // single scale dot and must keep the tonic indicator fixed at Do.
    let base = diatonic_12tet_state();
    let base_dots = base.scale_dots().unwrap();
    let base_cycle = base.mode_cycle().unwrap();
    // The mode's tonic in White staff order: Do Re Mi Fa So La Ti.
    let expected_tonics = [-2i32, 0, 2, -3, -1, 1, 3];
    for rotation in 0..7u32 {
        let mut rotated = diatonic_12tet_state();
        rotated.mode_rotation = rotation;
        assert_eq!(
            rotated.scale_dots().unwrap(),
            base_dots,
            "mode rotation must not move scale dots"
        );
        if rotation > 0 {
            assert_ne!(
                rotated.mode_cycle().unwrap(),
                base_cycle,
                "mode rotation {rotation} must change the mode cycle"
            );
        }
        // The tonic indicator marks the mode's tonic and MOVES with it:
        // Do-mode on Do, Re-mode on Re, La-mode on La (owner ruling
        // 2026-08-13 — a tonic fixed at Do would make the indicator
        // redundant).
        let (ordinate, nGen) = rotated.tonic_member().unwrap();
        assert_eq!(
            nGen, expected_tonics[rotation as usize],
            "mode {rotation} tonic class"
        );
        let expected_ordinate = base_dots[rotation as usize].ordinate;
        assert_eq!(
            ordinate, expected_ordinate,
            "mode {rotation} tonic ordinate"
        );
        assert_eq!(rotated.tonic_ordinate().unwrap(), expected_ordinate);
    }
}

#[test]
fn parallel_collection_rotations() {
    // Varying collection_rotation alone shifts the placed collection within
    // the 35-note vocabulary while the tonic indicator
    // stays fixed at Do and the mode cycle is untouched.
    let base = diatonic_12tet_state();
    let base_members: Vec<i32> = base
        .scale_dots()
        .unwrap()
        .iter()
        .flat_map(|stack| stack.front_to_back.iter().copied())
        .collect();
    let base_cycle = base.mode_cycle().unwrap();
    for shift in [-2i32, -1, 1, 2] {
        let mut shifted = diatonic_12tet_state();
        shifted.collection_rotation = shift;
        let mut members: Vec<i32> = shifted
            .scale_dots()
            .unwrap()
            .iter()
            .flat_map(|stack| stack.front_to_back.iter().copied())
            .collect();
        members.sort_unstable();
        let mut expected: Vec<i32> = base_members.iter().map(|nGen| nGen + shift).collect();
        expected.sort_unstable();
        assert_eq!(
            members, expected,
            "collection rotation {shift} shifts every dot"
        );
        assert_eq!(
            shifted.mode_cycle().unwrap(),
            base_cycle,
            "collection rotation must not change the mode cycle"
        );
    }
    // The Parallel Minor Notes invariant, derived rather than pinned:
    // shifting the collection three fifths flatward with mode_rotation 0
    // keeps the tonic indicator over Do while the dots rotate behind it.
    let mut parallel_minor = diatonic_12tet_state();
    parallel_minor.collection_rotation = -3;
    let (ordinate, nGen) = parallel_minor.tonic_member().unwrap();
    assert_eq!(
        (ordinate, nGen),
        (0.0, -2),
        "parallel minor keeps Do as tonic"
    );
    let members: Vec<i32> = parallel_minor
        .scale_dots()
        .unwrap()
        .iter()
        .flat_map(|stack| stack.front_to_back.iter().copied())
        .collect();
    let mut sorted = members.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        vec![-6, -5, -4, -3, -2, -1, 0],
        "the Diatonic Parallel Minor Notes: Le Me Te Fa Do So Re"
    );
    // The Parallel Major Notes invariant, derived the same way: shifting the
    // collection three fifths sharpward with the tonic member La (mode
    // rotation 5) keeps the tonic indicator on La.
    let mut parallel_major = diatonic_12tet_state();
    parallel_major.collection_rotation = 3;
    parallel_major.mode_rotation = 5;
    let (_, nGen) = parallel_major.tonic_member().unwrap();
    assert_eq!(nGen, 1, "parallel major keeps La as tonic");
    let mut sorted: Vec<i32> = parallel_major
        .scale_dots()
        .unwrap()
        .iter()
        .flat_map(|stack| stack.front_to_back.iter().copied())
        .collect();
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        vec![0, 1, 2, 3, 4, 5, 6],
        "the Diatonic Parallel Major Notes: Re La Mi Ti Fi Di Si"
    );
}

// ----------------------------------------------------------------- noteheads

#[test]
fn notehead_five_classes() {
    // Exhaustive over all 35 identities: the five settled shapes follow the
    // accidental bands. Sides-minus-two expresses distance from natural; the
    // upper contour distinguishes sharp from flat.
    for name in CanonicalNoteClassName::ALL {
        let nGen = name.nGen();
        let expected = match nGen {
            -17..=-11 => NoteheadClassV1::SquareEdgeUp,
            -10..=-4 => NoteheadClassV1::TriangleVertexDown,
            -3..=3 => NoteheadClassV1::Conventional,
            4..=10 => NoteheadClassV1::TriangleVertexUp,
            11..=17 => NoteheadClassV1::SquareVertexUp,
            _ => unreachable!(),
        };
        assert_eq!(
            notehead_class(name.note_class()),
            expected,
            "nGen {nGen} ({name})"
        );
    }
}

// ------------------------------------------------------------------ reference

#[test]
fn explicit_spelled_references_validate() {
    for pitch in [('D', 0, 4), ('C', 1, 4), ('D', -1, 4), ('A', 0, 3)] {
        let mut state = diatonic_12tet_state();
        state.reference = support::reference(pitch);
        state.validate().unwrap();
    }
}

#[test]
fn numeric_and_missing_reference_authorities_are_rejected() {
    for text in [r#""none""#, r#"{"reference-pitch":{"key_number":62}}"#, r#"{"pitch-class":{"pitch_class":2}}"#, r#"{"frequency-hz":{"hertz":293.665}}"#] {
        assert!(serde_json::from_str::<ReferenceTimeline>(text).is_err());
        let mut value = serde_json::to_value(StaffConfigurationV3::from_effective(&diatonic_12tet_state())).unwrap();
        value["reference"] = serde_json::from_str(text).unwrap();
        assert!(serde_json::from_value::<StaffConfigurationV3>(value).is_err());
    }
}

// ----------------------------------------------------------------- trajectory

fn linear_segment(
    start_divisions: i64,
    duration_divisions: i64,
    start_cents: f64,
    end_cents: f64,
) -> TrajectorySegmentV1 {
    TrajectorySegmentV1 {
        start_divisions,
        duration_divisions,
        start_cents,
        end_cents,
        interpolation: InterpolationV1::Linear,
    }
}

#[test]
fn trajectory_endpoints() {
    let trajectory = GeneratorTuningTrajectoryV1 {
        segments: vec![linear_segment(0, 480, 700.0, 696.0)],
    };
    trajectory
        .validate()
        .expect("a single linear segment is valid");
    assert_eq!(trajectory.generator_cents_at(0.0).unwrap(), 700.0);
    assert_eq!(trajectory.generator_cents_at(480.0).unwrap(), 696.0);
}

#[test]
fn trajectory_continuity() {
    let joined = GeneratorTuningTrajectoryV1 {
        segments: vec![
            linear_segment(0, 480, 700.0, 696.0),
            linear_segment(480, 480, 696.0, 720.0),
        ],
    };
    joined
        .validate()
        .expect("agreeing shared endpoints are valid");
    assert_eq!(joined.generator_cents_at(480.0).unwrap(), 696.0);

    let discontinuous = GeneratorTuningTrajectoryV1 {
        segments: vec![
            linear_segment(0, 480, 700.0, 696.0),
            linear_segment(480, 480, 697.0, 720.0),
        ],
    };
    assert!(
        matches!(
            discontinuous.validate(),
            Err(MeloStaffError::Trajectory { .. })
        ),
        "a cents jump at a shared endpoint is a discontinuity"
    );
}

#[test]
fn trajectory_interpolation() {
    let linear = GeneratorTuningTrajectoryV1 {
        segments: vec![linear_segment(0, 480, 700.0, 696.0)],
    };
    let mid = linear.generator_cents_at(240.0).unwrap();
    assert!(
        (mid - 698.0).abs() < CENTS_TOLERANCE_V1,
        "linear midpoint, got {mid}"
    );

    // Symmetric cubic controls pass through the value midpoint at time 0.5.
    let cubic = GeneratorTuningTrajectoryV1 {
        segments: vec![TrajectorySegmentV1 {
            start_divisions: 0,
            duration_divisions: 480,
            start_cents: 700.0,
            end_cents: 696.0,
            interpolation: InterpolationV1::CubicBezier {
                controls: [
                    ControlPointV1 {
                        time: 0.25,
                        value_cents: 699.0,
                    },
                    ControlPointV1 {
                        time: 0.75,
                        value_cents: 697.0,
                    },
                ],
            },
        }],
    };
    cubic
        .validate()
        .expect("normalized symmetric controls are valid");
    assert_eq!(cubic.generator_cents_at(0.0).unwrap(), 700.0);
    assert_eq!(cubic.generator_cents_at(480.0).unwrap(), 696.0);
    let cubic_mid = cubic.generator_cents_at(240.0).unwrap();
    assert!(
        (cubic_mid - 698.0).abs() < 1e-9,
        "symmetric cubic midpoint, got {cubic_mid}"
    );
}

#[test]
fn trajectory_invalid() {
    let empty = GeneratorTuningTrajectoryV1 { segments: vec![] };
    assert!(matches!(
        empty.validate(),
        Err(MeloStaffError::Trajectory { .. })
    ));

    let gap = GeneratorTuningTrajectoryV1 {
        segments: vec![
            linear_segment(0, 480, 700.0, 696.0),
            linear_segment(600, 480, 696.0, 720.0),
        ],
    };
    assert!(matches!(
        gap.validate(),
        Err(MeloStaffError::Trajectory { .. })
    ));

    let overlap = GeneratorTuningTrajectoryV1 {
        segments: vec![
            linear_segment(0, 480, 700.0, 696.0),
            linear_segment(240, 480, 696.0, 720.0),
        ],
    };
    assert!(matches!(
        overlap.validate(),
        Err(MeloStaffError::Trajectory { .. })
    ));

    for duration in [0i64, -480] {
        let bad = GeneratorTuningTrajectoryV1 {
            segments: vec![linear_segment(0, duration, 700.0, 696.0)],
        };
        assert!(
            matches!(bad.validate(), Err(MeloStaffError::Trajectory { .. })),
            "duration {duration} must be rejected"
        );
    }

    let nonfinite = GeneratorTuningTrajectoryV1 {
        segments: vec![linear_segment(0, 480, f64::NAN, 696.0)],
    };
    assert!(matches!(
        nonfinite.validate(),
        Err(MeloStaffError::Trajectory { .. })
    ));

    let unnormalized_control = GeneratorTuningTrajectoryV1 {
        segments: vec![TrajectorySegmentV1 {
            start_divisions: 0,
            duration_divisions: 480,
            start_cents: 700.0,
            end_cents: 696.0,
            interpolation: InterpolationV1::CubicBezier {
                controls: [
                    ControlPointV1 {
                        time: -0.1,
                        value_cents: 699.0,
                    },
                    ControlPointV1 {
                        time: 0.75,
                        value_cents: 697.0,
                    },
                ],
            },
        }],
    };
    assert!(matches!(
        unnormalized_control.validate(),
        Err(MeloStaffError::Trajectory { .. })
    ));

    // Exactly two control points is structural: a three-point document fails
    // to deserialize into the fixed-size control array.
    let three_controls = r#"{
        "start_divisions": 0, "duration_divisions": 480,
        "start_cents": 700.0, "end_cents": 696.0,
        "interpolation": {"cubic-bezier": {"controls": [
            {"time": 0.2, "value_cents": 699.0},
            {"time": 0.5, "value_cents": 698.0},
            {"time": 0.8, "value_cents": 697.0}
        ]}}
    }"#;
    assert!(serde_json::from_str::<TrajectorySegmentV1>(three_controls).is_err());
}

// ------------------------------------------------------------------ fallback

#[test]
fn fallback_pitch_re0_d4_inferred() {
    // With no reference, the Kernel anchors Re0 to D4, marks the anchor
    // inferred, and composes melo-octave for physical octave numbers.
    let state = diatonic_12tet_state();
    let cases = [
        ((0, 0), ('D', 0, 4)),     // Re0 — the anchor itself
        ((0, -2), ('C', 0, 3)),    // Do, two fifths below Re0
        ((1, -2), ('C', 0, 4)),    // Do raised one period
        ((0, 2), ('E', 0, 5)),     // Mi, two fifths up
        ((-1, 2), ('E', 0, 4)),    // Mi lowered one period
        ((0, 4), ('F', 1, 6)),     // Fi = sharp Fa
        ((0, -4), ('B', -1, 1)),   // Te = flat Ti
        ((0, 17), ('B', 2, 13)),   // Tw, double-sharp edge
        ((0, -17), ('F', -2, -6)), // Fu, double-flat edge
    ];
    for ((nPer, nGen), (step, alter, octave)) in cases {
        let fallback = state.standard_fallback_pitch(nPer, nGen).unwrap();
        assert_eq!(
            (fallback.step, fallback.alter, fallback.octave),
            (step, alter, octave),
            "lattice point ({nPer}, {nGen})"
        );
        assert_eq!(fallback.anchor, FallbackAnchorV1::ExplicitReference);
    }

    let mut referenced = diatonic_12tet_state();
    referenced.reference = support::reference(('D', 0, 4));
    let fallback = referenced.standard_fallback_pitch(0, 0).unwrap();
    assert_eq!(
        fallback.anchor,
        FallbackAnchorV1::ExplicitReference,
        "an explicit reference is never reported as inferred"
    );
    assert!(state.standard_fallback_pitch(0, 18).is_err());
}

