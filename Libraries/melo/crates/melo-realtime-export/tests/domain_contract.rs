// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

use melo_realtime_export::{
    DomainError, DomainReason, DtDefinition, DtSnapshot, DtTuning, ExportDiagnosticCode, ExportEvent, ExportEventKind,
    ExportScheduler, ExportState, ExpressionSnapshot, LatticePoint, SchedulerPolicy, SoundingPitch,
    VoiceId,
};

fn syntonic_definition(name: &str) -> DtDefinition {
    DtDefinition::new(
        name,
        [2, 3, 5, 7, 11],
        [1, 0, 0, 0, 0],
        [-1, 1, 0, 0, 0],
        vec![[-4, 4, -1, 0, 0]],
        Vec::new(),
        "[[1,1,0,-3,11];[0,1,4,10,-13]]",
        11,
    )
    .expect("valid syntonic definition")
}

fn tuning() -> DtTuning {
    DtTuning::new(1200.0, 700.0, 293.66, 0.0, 0.0).expect("valid tuning")
}

fn expression() -> ExpressionSnapshot {
    ExpressionSnapshot::new(0.25, -0.5, 0.75, 0.125).expect("valid expression")
}

fn note_start(sequence: u64, voice: u64) -> ExportEvent {
    ExportEvent::note_start(
        sequence,
        VoiceId::new(voice).expect("nonzero voice"),
        LatticePoint::new(0, 1),
        SoundingPitch::from_frequency_hz(440.0).expect("valid pitch"),
        0.8,
        expression(),
        1,
    )
    .expect("valid start")
}

#[test]
fn canonical_identity_string_is_stable() {
    let definition = syntonic_definition("Syntonic");
    assert_eq!(
        definition.fingerprint().canonical_identity(),
        "melo-dt-definition/v1|basis=2,3,5,7,11|period=1,0,0,0,0|generator=-1,1,0,0,0|commas=-4,4,-1,0,0|subgroup=|mapping=[[1,1,0,-3,11];[0,1,4,10,-13]]|prime_limit=11"
    );
}

#[test]
fn from_frequency_hz_rejects_non_positive_and_non_finite_input() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -1.0] {
        let error = SoundingPitch::from_frequency_hz(bad).expect_err("must reject bad frequency");
        assert_eq!(
            error.detail(),
            "frequency must be finite and positive",
            "unexpected error for input {bad}"
        );
    }
}

#[test]
fn fingerprint_is_exact_deterministic_and_name_independent() {
    let first = syntonic_definition("Syntonic");
    let renamed = syntonic_definition("Meantone continuum");
    assert_eq!(first.fingerprint(), renamed.fingerprint());
    assert_eq!(first.fingerprint().sha256().len(), 32);
    assert!(first
        .fingerprint()
        .canonical_identity()
        .contains("mapping=[[1,1,0,-3,11];[0,1,4,10,-13]]"));
    let digest = first
        .fingerprint()
        .sha256()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(
        digest,
        "d343804ee23d4971f54eb47d3a29e89ec62bf31fed0b7808d23c49f0db4c950f"
    );
}

#[test]
fn invalid_domain_values_are_rejected_without_substitution() {
    assert_eq!(
        DtTuning::new(600.0, 0.0, 293.66, 0.0, 0.0)
            .unwrap()
            .generator_cents(),
        0.0
    );
    assert_eq!(
        DomainError::from(DtTuning::new(1200.0, 700.0, f64::NAN, 0.0, 0.0).unwrap_err()).code(),
        ExportDiagnosticCode::SnapshotFieldOutOfRange
    );
    assert_eq!(
        DomainError::from(DtTuning::new(1200.0, 700.0, 293.66, 101.0, 0.0).unwrap_err()).code(),
        ExportDiagnosticCode::SnapshotFieldOutOfRange
    );
    let refused = DomainError::from(DtTuning::new(1200.0, 700.0, 293.66, 10.0, 80.0).unwrap_err());
    assert_eq!(refused.detail(), "Tone Diamond point lies outside the diamond");
    assert_eq!(
        SoundingPitch::from_frequency_hz(0.0).unwrap_err().code(),
        ExportDiagnosticCode::SnapshotFieldOutOfRange
    );
    assert_eq!(
        ExpressionSnapshot::new(0.0, 0.0, 1.1, 0.0)
            .unwrap_err()
            .code(),
        ExportDiagnosticCode::SnapshotFieldOutOfRange
    );
    assert_eq!(
        DtDefinition::new(
            "malformed",
            [2, 3, 5, 7, 11],
            [1, 0, 0, 0, 0],
            [-1, 1, 0, 0, 0],
            vec![[-4, 4, -1, 0, 0]],
            Vec::new(),
            "[1,1,0,-3,11;0,1,4,10,-13]",
            11,
        )
        .unwrap_err()
        .code(),
        ExportDiagnosticCode::SnapshotFieldOutOfRange
    );
}

#[test]
fn received_snapshot_recomputes_and_rejects_a_wrong_fingerprint() {
    let definition = syntonic_definition("Syntonic");
    let mut wrong = *definition.fingerprint().sha256();
    wrong[0] ^= 0xff;
    assert_eq!(
        DtSnapshot::from_received(1, 7, definition, tuning(), 99, wrong)
            .unwrap_err()
            .code(),
        ExportDiagnosticCode::FingerprintMismatch
    );
}

#[test]
fn snapshot_staging_never_publishes_partial_or_stale_state() {
    let current = DtSnapshot::new(1, 1, syntonic_definition("Syntonic"), tuning(), 1)
        .expect("current snapshot");
    let mut state: ExportState<4> = ExportState::new(expression());
    state.stage_snapshot(current.clone()).expect("stage");
    state.commit_staged_snapshot().expect("commit");
    assert_eq!(state.active_snapshot(), Some(&current));

    let stale = DtSnapshot::new(1, 1, syntonic_definition("Syntonic"), tuning(), 2)
        .expect("stale candidate");
    assert_eq!(
        state.stage_snapshot(stale).unwrap_err().code(),
        ExportDiagnosticCode::StaleRevision
    );
    assert!(state.pending_snapshot().is_none());
    assert_eq!(state.active_snapshot(), Some(&current));
}

#[test]
fn a_prepared_state_may_round_three_numbers_to_binary32_and_nothing_else() {
    let snapshot = |tuning: DtTuning, revision: u64| {
        DtSnapshot::new(1, revision, syntonic_definition("Syntonic"), tuning, 1).expect("valid snapshot")
    };
    let (period, generator, reference) = (1200.1_f64, 696.578_f64, 293.664_767_917_407_6_f64);
    let round = |value: f64| f64::from(value as f32);
    let requested = snapshot(DtTuning::new(period, generator, reference, 60.0, 20.0).unwrap(), 7);
    assert!(requested.is_prepared_as(&requested));
    let rounded = snapshot(DtTuning::new(round(period), round(generator), round(reference), 60.0, 20.0).unwrap(), 7);
    assert!(requested.is_prepared_as(&rounded));
    let mixed = snapshot(DtTuning::new(period, round(generator), reference, 60.0, 20.0).unwrap(), 7);
    assert!(requested.is_prepared_as(&mixed));
    // The rounded state is not prepared as the unrounded one: preparation only narrows.
    assert!(!rounded.is_prepared_as(&requested));
    for other in [
        snapshot(DtTuning::new(period, generator + 1e-9, reference, 60.0, 20.0).unwrap(), 7),
        snapshot(DtTuning::new(period, generator, reference, 60.5, 20.0).unwrap(), 7),
        snapshot(DtTuning::new(period, generator, reference, 60.0, 20.5).unwrap(), 7),
        snapshot(DtTuning::new(period, generator, reference, 60.0, 20.0).unwrap(), 8),
        DtSnapshot::new(1, 7, syntonic_definition("Syntonic"), DtTuning::new(period, generator, reference, 60.0, 20.0).unwrap(), 2).unwrap(),
    ] {
        assert!(!requested.is_prepared_as(&other));
    }
}

#[test]
fn voice_identity_pairs_one_start_with_one_end() {
    let mut state: ExportState<2> = ExportState::new(expression());
    let start = note_start(1, 10);
    state.apply_event(&start).expect("start");
    assert_eq!(state.active_voice_count(), 1);

    let end = ExportEvent::note_end(2, VoiceId::new(10).unwrap(), 1);
    state.apply_event(&end).expect("end");
    assert_eq!(state.active_voice_count(), 0);
    let unmatched = ExportEvent::note_end(3, VoiceId::new(10).unwrap(), 1);
    assert_eq!(
        state.apply_event(&unmatched).unwrap_err().code(),
        ExportDiagnosticCode::UnmatchedNoteOff
    );
}

#[test]
fn scheduler_reserves_lifecycle_capacity_and_coalesces_continuous_values() {
    let policy =
        SchedulerPolicy::new(4, 2, 2, 2, 60.0, 120.0, 1_000_000, 4, 0.001).expect("valid policy");
    let mut scheduler: ExportScheduler<4, 2, 2> = ExportScheduler::new(policy).unwrap();

    scheduler.enqueue_note_start(note_start(1, 1)).unwrap();
    scheduler.enqueue_note_start(note_start(2, 2)).unwrap();
    assert_eq!(
        scheduler
            .enqueue_note_start(note_start(3, 3))
            .unwrap_err()
            .code(),
        ExportDiagnosticCode::QueueOverflow
    );

    scheduler
        .enqueue_release(ExportEvent::note_end(4, VoiceId::new(1).unwrap(), 1))
        .expect("reserved release one");
    scheduler
        .enqueue_release(ExportEvent::note_end(5, VoiceId::new(2).unwrap(), 1))
        .expect("reserved release two");

    let first = ExportEvent::expression_update(6, expression(), 1);
    let replacement =
        ExportEvent::expression_update(7, ExpressionSnapshot::new(0.5, 0.0, 0.0, 0.0).unwrap(), 1);
    scheduler.enqueue_continuous(12, first).unwrap();
    scheduler.enqueue_continuous(12, replacement).unwrap();
    assert_eq!(scheduler.continuous_len(), 1);
    assert_eq!(scheduler.coalesced_count(), 1);
    assert_eq!(scheduler.take_continuous(12), Some(replacement));

    let unchanged = ExportEvent::expression_update(8, expression(), 1);
    scheduler.enqueue_continuous(13, unchanged).unwrap();
    scheduler
        .enqueue_continuous(13, ExportEvent::expression_update(9, expression(), 1))
        .unwrap();
    assert_eq!(scheduler.suppressed_count(), 1);

    let mismatched: Result<ExportScheduler<5, 2, 2>, _> = ExportScheduler::new(policy);
    assert_eq!(
        mismatched.unwrap_err().code(),
        ExportDiagnosticCode::ConfigurationFailed
    );
}

#[test]
fn event_constructors_freeze_the_required_shape() {
    let start = note_start(9, 1);
    assert_eq!(start.kind(), ExportEventKind::NoteStart);
    assert_eq!(start.lattice(), Some(LatticePoint::new(0, 1)));
    assert_eq!(start.sounding_pitch().unwrap().frequency_hz(), 440.0);
    assert_eq!(start.expression(), Some(expression()));
    assert_eq!(start.snapshot_revision(), 1);
}

#[test]
fn full_lattice_edges_and_exact_frequency_bits_are_preserved() {
    let low = LatticePoint::new(i32::MIN, i32::MAX);
    let high = LatticePoint::new(i32::MAX, i32::MIN);
    assert_eq!((low.n_per(), low.n_gen()), (i32::MIN, i32::MAX));
    assert_eq!((high.n_per(), high.n_gen()), (i32::MAX, i32::MIN));

    for frequency_hz in [f64::MIN_POSITIVE, 8.175_798_915_643_707, 440.0, f64::MAX] {
        let pitch = SoundingPitch::from_frequency_hz(frequency_hz).unwrap();
        assert_eq!(pitch.frequency_hz().to_bits(), frequency_hz.to_bits());
    }
}

#[test]
fn event_sequence_gaps_and_duplicates_do_not_mutate_state() {
    let mut state: ExportState<2> = ExportState::new(expression());
    state.apply_event(&note_start(10, 1)).unwrap();
    assert_eq!(state.last_sequence(), Some(10));

    let gap = ExportEvent::expression_update(12, expression(), 1);
    assert_eq!(
        state.apply_event(&gap).unwrap_err().code(),
        ExportDiagnosticCode::SnapshotSequenceGap
    );
    assert_eq!(state.last_sequence(), Some(10));

    let duplicate = ExportEvent::expression_update(10, expression(), 1);
    assert_eq!(
        state.apply_event(&duplicate).unwrap_err().code(),
        ExportDiagnosticCode::SnapshotSequenceGap
    );
    assert_eq!(state.last_sequence(), Some(10));
}

#[test]
fn active_voice_capacity_is_bounded_without_implicit_stealing() {
    let mut state: ExportState<1> = ExportState::new(expression());
    state.apply_event(&note_start(1, 1)).unwrap();
    let refused = state.apply_event(&note_start(2, 2)).unwrap_err();
    assert_eq!(refused.code(), ExportDiagnosticCode::VoiceCapacityExhausted);
    assert_eq!(refused.reason(), DomainReason::VoiceTableFull { max: 1 });
    assert_eq!(state.active_voice_count(), 1);
    assert_eq!(state.last_sequence(), Some(1));
}

#[test]
fn hot_path_values_are_copy_only_and_domain_source_has_no_blocking_primitives() {
    fn assert_copy<T: Copy>() {}
    assert_copy::<LatticePoint>();
    assert_copy::<VoiceId>();
    assert_copy::<SoundingPitch>();
    assert_copy::<ExpressionSnapshot>();
    assert_copy::<ExportEvent>();

    let source = include_str!("../src/lib.rs");
    for forbidden in [
        "Mutex<",
        "RwLock<",
        "Condvar",
        "thread::sleep",
        "std::sync::mpsc",
    ] {
        assert!(
            !source.contains(forbidden),
            "blocking primitive: {forbidden}"
        );
    }
}

#[test]
fn the_protocol_neutral_domain_names_no_wire_protocol() {
    // KERN-013: protocol numbers, ranges and identifiers live in the codec
    // crates. A sounding pitch here is a frequency; the nearest MIDI note and
    // the offset from it are the MIDI codec's arithmetic.
    let source = include_str!("../src/lib.rs");
    for word in ["MIDI", "midi", "OSC", "VST3", "440.0", "69.0"] {
        assert!(
            !source.contains(word),
            "melo-realtime-export/src/lib.rs names {word}"
        );
    }
}

/// The scheduler policy check before it gave one reason per cause; the oracle
/// that the set of refused policies did not change.
#[allow(clippy::too_many_arguments)]
fn policy_refused_before(
    life_cycle: usize,
    continuous: usize,
    configuration: usize,
    reserve: usize,
    preferred: f32,
    maximum: f32,
    burst: u16,
    threshold: f32,
) -> bool {
    life_cycle == 0
        || continuous == 0
        || configuration == 0
        || reserve == 0
        || reserve >= life_cycle
        || !preferred.is_finite()
        || !maximum.is_finite()
        || preferred <= 0.0
        || maximum < preferred
        || burst == 0
        || !threshold.is_finite()
        || threshold < 0.0
}

#[test]
fn each_scheduler_policy_cause_is_its_own_reason_with_its_values() {
    use melo_realtime_export::DomainReason as R;
    let reason = |l, c, k, r, p, m, b, t| SchedulerPolicy::new(l, c, k, r, p, m, 0, b, t).unwrap_err().reason();
    assert_eq!(reason(0, 2, 2, 1, 60.0, 120.0, 4, 0.0), R::SchedulerCapacityZero { name: "life_cycle_capacity" });
    assert_eq!(reason(4, 0, 2, 1, 60.0, 120.0, 4, 0.0), R::SchedulerCapacityZero { name: "continuous_slots" });
    assert_eq!(reason(4, 2, 0, 1, 60.0, 120.0, 4, 0.0), R::SchedulerCapacityZero { name: "configuration_capacity" });
    assert_eq!(reason(4, 2, 2, 0, 60.0, 120.0, 4, 0.0), R::SchedulerCapacityZero { name: "reserved_release_capacity" });
    assert_eq!(
        reason(4, 2, 2, 4, 60.0, 120.0, 4, 0.0),
        R::SchedulerReleaseReserveNotSmaller { reserved_release_capacity: 4, life_cycle_capacity: 4 }
    );
    assert_eq!(reason(4, 2, 2, 1, 0.0, 120.0, 4, 0.0), R::SchedulerRateNotPositive { name: "preferred_rate", value: 0.0 });
    assert!(matches!(
        reason(4, 2, 2, 1, 60.0, f32::NAN, 4, 0.0),
        R::SchedulerRateNotPositive { name: "maximum_rate", .. }
    ));
    assert_eq!(
        reason(4, 2, 2, 1, 60.0, 30.0, 4, 0.0),
        R::SchedulerMaximumRateBelowPreferred { preferred_rate: 60.0, maximum_rate: 30.0 }
    );
    assert_eq!(reason(4, 2, 2, 1, 60.0, 120.0, 0, 0.0), R::SchedulerBurstZero);
    assert_eq!(reason(4, 2, 2, 1, 60.0, 120.0, 4, -0.5), R::SchedulerUnchangedThresholdInvalid { value: -0.5 });
    for l in [0, 1, 2, 4] {
        for r in [0, 1, 2, 4] {
            for (p, m) in [(60.0, 120.0), (0.0, 1.0), (-1.0, 1.0), (f32::NAN, 1.0), (1.0, f32::INFINITY), (2.0, 1.0), (1.0, -1.0)] {
                for b in [0, 1] {
                    for t in [0.0, -0.1, f32::NAN, f32::INFINITY, 0.5] {
                        for (c, k) in [(1, 1), (0, 1), (1, 0)] {
                            let result = SchedulerPolicy::new(l, c, k, r, p, m, 0, b, t);
                            assert_eq!(result.is_err(), policy_refused_before(l, c, k, r, p, m, b, t));
                            if let Err(error) = result {
                                assert_eq!(error.code(), ExportDiagnosticCode::SnapshotFieldOutOfRange);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The snapshot checks Arousal, vibrato intensity and tremolo intensity
/// against their one definition in `melo-defaults` (`KERN-010`).
#[test]
fn expression_snapshot_ranges_are_the_melo_defaults_definitions() {
    use melo_defaults::expression_controls::{
        AROUSAL_CONTROL, TREMOLO_INTENSITY_CONTROL, VIBRATO_INTENSITY_CONTROL,
    };
    use melo_realtime_export::{DomainReason, ExpressionSnapshot};
    let refused = |values: [f32; 4]| match ExpressionSnapshot::new(values[0], values[1], values[2], values[3])
        .expect_err("outside the definition")
        .reason()
    {
        DomainReason::ExpressionOutOfRange { name, min, max, .. } => (name, min, max),
        other => panic!("unexpected refusal {other:?}"),
    };
    assert_eq!(
        refused([AROUSAL_CONTROL.max + 0.5, 0.0, 0.0, 0.0]),
        ("arousal", AROUSAL_CONTROL.min, AROUSAL_CONTROL.max)
    );
    assert_eq!(
        refused([0.0, 0.0, VIBRATO_INTENSITY_CONTROL.max + 0.5, 0.0]),
        ("motion_vibrato_intensity", VIBRATO_INTENSITY_CONTROL.min, VIBRATO_INTENSITY_CONTROL.max)
    );
    assert_eq!(
        refused([0.0, 0.0, 0.0, TREMOLO_INTENSITY_CONTROL.min - 0.5]),
        ("tremolo_intensity", TREMOLO_INTENSITY_CONTROL.min, TREMOLO_INTENSITY_CONTROL.max)
    );
}
