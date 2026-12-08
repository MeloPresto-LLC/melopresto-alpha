// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Regenerates the checked MeloPresto Staff conformance fixture (`GEN-003`,
//! `KERN-015`), from `Libraries/melo`:
//! `cargo run -p melo-api --example staff_conformance > crates/melo-staff/tests/fixtures/musicxml_conformance_v1.json`
//!
//! The expected values come from the Kernel's own staff derivations in
//! `melo-staff`. The test `staff_conformance_fixture` checks that this
//! program prints the fixture byte for byte.
#![allow(non_snake_case)]

use melo_staff::*;
use serde::Serialize;

fn main() {
    println!("{}", conformance_vectors_json());
}

/// The conformance vectors as the fixture's pretty-printed JSON.
pub fn conformance_vectors_json() -> String {
    serde_json::to_string_pretty(&conformance_vectors()).expect("conformance vectors serialize")
}

/// Machine-readable conformance vectors: inputs plus expected derived
/// outputs, with units, ordering, tolerance, and contract version, for
/// consumption by `musicxml-melo` and the later MuseScore work.
#[derive(Serialize)]
pub struct ConformanceVectorsV1 {
    pub contract_version: String,
    /// Exact regeneration command for the checked fixture (`GEN-003`).
    pub regenerate_with: String,
    /// Unit statements for every numeric family in the vectors.
    pub units: Vec<String>,
    pub cents_tolerance: f64,
    pub coincidence_epsilon: f64,
    /// Provenance note for the fallback anchor convention.
    pub fallback_anchor_provenance: String,
    pub staff_line_cases: Vec<StaffLineCaseV1>,
    pub scale_dot_cases: Vec<ScaleDotCaseV1>,
    pub tonic_cases: Vec<TonicCaseV1>,
    pub notehead_classes: Vec<(i32, NoteheadClassV1)>,
    pub fallback_cases: Vec<FallbackCaseV1>,
    pub note_projection_cases: Vec<NoteProjectionCaseV1>,
    pub trajectory_samples: Vec<TrajectorySampleV1>,
}

#[derive(Serialize)]
pub struct StaffLineCaseV1 {
    pub label: String,
    pub state: StaffRequestV3,
    pub expected_lines: Vec<StaffLineV1>,
}

#[derive(Serialize)]
pub struct ScaleDotCaseV1 {
    pub label: String,
    pub state: StaffRequestV3,
    pub expected_stacks: Vec<ScaleDotStackV1>,
}

#[derive(Serialize)]
pub struct TonicCaseV1 {
    pub label: String,
    pub state: StaffRequestV3,
    pub expected_ordinate: f64,
    pub expected_nGen: i32,
}

#[derive(Serialize)]
pub struct FallbackCaseV1 {
    pub label: String,
    pub nPer: i32,
    pub nGen: i32,
    pub expected: FallbackPitchV1,
}

#[derive(Serialize)]
pub struct NoteProjectionCaseV1 {
    pub label: String,
    pub state: StaffRequestV3,
    pub nPer: i32,
    pub nGen: i32,
    pub expected: ExpectedSoundingPitchV1,
}

/// A note's sounding pitch as the fixture states it: the Kernel's
/// `NoteSoundingPitchV1`, with its conventional key number written as the
/// MIDI key `midi_key` that MeloPresto Score plays and the MusicXML side
/// exports. Every case is inside the MIDI keys 0 to 127.
#[derive(Serialize)]
pub struct ExpectedSoundingPitchV1 {
    pub schema: String,
    pub nPer: i32,
    pub nGen: i32,
    pub frequency_hz: f64,
    pub midi_key: i32,
    pub cents_offset: f64,
    pub step: char,
    pub alter: i32,
    pub octave: i32,
    pub reference_key_number: i32,
    pub reference_frequency_hz: f64,
    pub anchor: FallbackAnchorV1,
}

impl From<NoteSoundingPitchV1> for ExpectedSoundingPitchV1 {
    fn from(pitch: NoteSoundingPitchV1) -> Self {
        assert!((0..=127).contains(&pitch.key_number), "a conformance case is inside the MIDI keys");
        Self {
            schema: pitch.schema,
            nPer: pitch.nPer,
            nGen: pitch.nGen,
            frequency_hz: pitch.frequency_hz,
            midi_key: pitch.key_number,
            cents_offset: pitch.cents_offset,
            step: pitch.step,
            alter: pitch.alter,
            octave: pitch.octave,
            reference_key_number: pitch.reference_key_number,
            reference_frequency_hz: pitch.reference_frequency_hz,
            anchor: pitch.anchor,
        }
    }
}

#[derive(Serialize)]
pub struct TrajectorySampleV1 {
    pub label: String,
    pub trajectory: GeneratorTuningTrajectoryV1,
    pub at_divisions: f64,
    pub expected_cents: f64,
}

/// The canonical conformance-vector set for this contract version, built
/// from the live Kernel derivations so consuming repositories never copy
/// algorithms. The checked fixture must match this exactly.
fn conformance_vectors() -> ConformanceVectorsV1 {
    let diatonic_12tet = StaffRequestV3::standard_diatonic_for_tonic(SpelledPitch::new('C', 0, 4).unwrap(), 0).unwrap();
    let mut experimental_31tet = diatonic_12tet.clone();
    experimental_31tet.configuration.embedding = MosEmbeddingV1 { large_steps: 12, small_steps: 7 };
    experimental_31tet.configuration.generator_cents = 18.0 * 1200.0 / 31.0;
    experimental_31tet.initial_generator_cents = experimental_31tet.configuration.generator_cents;
    let mut collision_720 = diatonic_12tet.clone();
    collision_720.retune(720.0).unwrap();
    let mut collision_7tet = diatonic_12tet.clone();
    collision_7tet.retune(4800.0 / 7.0).unwrap();

    let staff_line_cases = [
        ("diatonic-5L2S-12tet", &diatonic_12tet),
        ("experimental-12L7S-31tet", &experimental_31tet),
        ("diatonic-5L2S-collision-720", &collision_720),
        ("diatonic-5L2S-7tet", &collision_7tet),
    ]
    .into_iter()
    .map(|(label, state)| StaffLineCaseV1 {
        label: label.to_string(),
        state: state.clone(),
        expected_lines: state.resolve().unwrap().staff_lines().expect("conformance states are valid"),
    })
    .collect();

    let scale_dot_cases = [
        ("diatonic-12tet-dots", &diatonic_12tet),
        ("diatonic-collision-720-dots", &collision_720),
        ("diatonic-7tet-dots", &collision_7tet),
    ]
    .into_iter()
    .map(|(label, state)| ScaleDotCaseV1 {
        label: label.to_string(),
        state: state.clone(),
        expected_stacks: state.resolve().unwrap().scale_dots().expect("conformance states are valid"),
    })
    .collect();

    let tonic_cases = [
        ("white-do-mode", 0i32, 0u32),
        ("white-re-mode", 0, 1),
        ("white-la-mode", 0, 5),
        ("parallel-minor-do-tonic", -3, 0),
    ]
    .into_iter()
    .map(|(label, collection_rotation, mode_rotation)| {
        let mut state = diatonic_12tet.clone();
        state.configuration.collection_rotation = collection_rotation;
        state.configuration.mode_rotation = mode_rotation;
        let (expected_ordinate, expected_nGen) = state.resolve().unwrap()
            .tonic_member()
            .expect("conformance tonic states are valid");
        TonicCaseV1 {
            label: label.to_string(),
            state,
            expected_ordinate,
            expected_nGen,
        }
    })
    .collect();

    let notehead_classes = (melo_note_class::MIN_NGEN..=melo_note_class::MAX_NGEN)
        .map(|nGen| {
            (
                nGen,
                notehead_class_for_nGen(nGen).expect("in-scope coordinate"),
            )
        })
        .collect();

    let fallback_points = [
        ("re0-anchor", 0, 0),
        ("do-below-anchor", 0, -2),
        ("do-raised-one-period", 1, -2),
        ("mi-two-fifths-up", 0, 2),
        ("fi-sharp-edge-of-naturals", 0, 4),
        ("te-flat-edge-of-naturals", 0, -4),
        ("tw-double-sharp-edge", 0, 17),
        ("fu-double-flat-edge", 0, -17),
    ];
    let fallback_cases = fallback_points
        .into_iter()
        .map(|(label, nPer, nGen)| FallbackCaseV1 {
            label: label.to_string(),
            nPer,
            nGen,
            expected: diatonic_12tet.resolve().unwrap()
                .standard_fallback_pitch(nPer, nGen)
                .expect("conformance fallback points are in scope"),
        })
        .collect();

    let key_start = diatonic_12tet.clone();
    let relative_request = |n_per, n_gen, mode| {
        let mut request = diatonic_12tet.clone();
        let at = ScoreTime::new(1, 1).unwrap();
        request.reference_timeline.set_change(at, LatticeDeltaV1 { n_per, n_gen }).unwrap();
        request.at = at;
        request.configuration.mode_rotation = mode;
        request.resolve().unwrap();
        request
    };
    let key_down = relative_request(-1, 1, 0);
    let key_up = relative_request(0, 1, 0);
    let key_mode = relative_request(-1, 3, 5);
    let note_projection_cases = [
        ("base-fa", &diatonic_12tet, 0, -3),
        ("base-do", &diatonic_12tet, 0, -2),
        ("base-sol", &diatonic_12tet, 0, -1),
        ("base-re", &diatonic_12tet, 0, 0),
        ("base-la", &diatonic_12tet, 0, 1),
        ("base-mi", &diatonic_12tet, 0, 2),
        ("base-ti", &diatonic_12tet, 0, 3),
        ("base-upper-do", &diatonic_12tet, 1, -2),
        ("base-chromatic-high-a", &diatonic_12tet, -6, 12),
        ("base-chromatic-high-b", &diatonic_12tet, -2, 4),
        ("base-chromatic-low-a", &diatonic_12tet, 2, -4),
        ("base-chromatic-low-b", &diatonic_12tet, 6, -12),
        ("key-down-before-a", &key_start, -4, 7),
        ("key-down-before-b", &key_start, 3, -5),
        ("key-down-after-a", &key_down, -4, 7),
        ("key-down-after-b", &key_down, 3, -5),
        ("key-down-after-do", &key_down, 1, -2),
        ("key-down-after-re", &key_down, 0, 0),
        ("key-down-after-mi", &key_down, -1, 2),
        ("key-down-after-fa", &key_down, 2, -3),
        ("key-down-after-upper-do", &key_down, 2, -2),
        ("key-up-after-a", &key_up, -4, 7),
        ("key-up-after-b", &key_up, 3, -5),
        ("key-up-after-do", &key_up, 1, -2),
        ("key-up-after-re", &key_up, 0, 0),
        ("key-up-after-mi", &key_up, -1, 2),
        ("key-up-after-fa", &key_up, 2, -3),
        ("key-up-after-upper-do", &key_up, 2, -2),
        ("key-mode-after-a", &key_mode, -4, 7),
        ("key-mode-after-b", &key_mode, 3, -5),
        ("key-mode-after-do", &key_mode, 1, -2),
        ("key-mode-after-re", &key_mode, 0, 0),
        ("key-mode-after-mi", &key_mode, -1, 2),
        ("key-mode-after-fa", &key_mode, 2, -3),
        ("key-mode-after-upper-do", &key_mode, 2, -2),
    ]
    .into_iter()
    .map(|(label, state, nPer, nGen)| NoteProjectionCaseV1 {
        label: label.to_string(),
        state: state.clone(),
        nPer,
        nGen,
        expected: state.resolve().unwrap()
            // These states state no Tone Diamond point, so no note is pulled
            // toward a just-intonation table.
            .note_sounding_pitch(nPer, nGen, &dt_tuning::Dtf0JiMap::default())
            .expect("stateful conformance point projects")
            .into(),
    })
    .collect();

    let linear = GeneratorTuningTrajectoryV1 {
        segments: vec![TrajectorySegmentV1 {
            start_divisions: 0,
            duration_divisions: 480,
            start_cents: 700.0,
            end_cents: 696.0,
            interpolation: InterpolationV1::Linear,
        }],
    };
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
    let trajectory_samples = [
        ("linear-midpoint", &linear, 240.0),
        ("linear-end", &linear, 480.0),
        ("cubic-symmetric-midpoint", &cubic, 240.0),
    ]
    .into_iter()
    .map(|(label, trajectory, at_divisions)| TrajectorySampleV1 {
        label: label.to_string(),
        trajectory: trajectory.clone(),
        at_divisions,
        expected_cents: trajectory
            .generator_cents_at(at_divisions)
            .expect("conformance trajectories are valid"),
    })
    .collect();

    ConformanceVectorsV1 {
        contract_version: MELO_STAFF_CONTRACT_VERSION.to_string(),
        regenerate_with:
            "cargo run -p melo-api --example staff_conformance > crates/melo-staff/tests/fixtures/musicxml_conformance_v1.json"
                .to_string(),
        units: vec![
            "ordinate: normalized period fraction, Do-relative, in [0, 1)".to_string(),
            "cents: hundredths of the 1200-cent version-1 period".to_string(),
            "score time: MusicXML divisions".to_string(),
            "collision front order: ascending |nGen|, ties by ascending nGen".to_string(),
        ],
        cents_tolerance: CENTS_TOLERANCE_V1,
        coincidence_epsilon: COINCIDENCE_EPSILON_V1,
        fallback_anchor_provenance: "Explicit authored Re0 D4 (Middle C = C4); relative events store signed lattice intervals. Conventional display and MIDI values are disposable projections.".to_string(),
        staff_line_cases,
        scale_dot_cases,
        tonic_cases,
        notehead_classes,
        fallback_cases,
        note_projection_cases,
        trajectory_samples,
    }
}
