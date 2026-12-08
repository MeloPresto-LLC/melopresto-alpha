use melo_realtime_session::continuous::{
    ContinuousScheduler, ControlDescriptor, ControlScope, OutputBudget, StateEntry, StateSnapshot,
};

fn descriptor(
    id: u32,
    scope: ControlScope,
    min_interval_ns: u64,
    wire_cost: u32,
) -> ControlDescriptor {
    ControlDescriptor {
        control_id: id,
        scope,
        min: 0.0,
        max: 1.0,
        quantum: 0.1,
        min_interval_ns,
        wire_cost,
    }
}

fn snapshot(revision: u64, entries: &[(u32, ControlScope, f64)]) -> StateSnapshot {
    StateSnapshot {
        revision,
        entries: entries
            .iter()
            .map(|(control_id, scope, value)| StateEntry {
                control_id: *control_id,
                scope: *scope,
                value: *value,
            })
            .collect(),
    }
}

#[test]
fn coalesces_updates_and_delivers_the_final_quantized_target() {
    let mut scheduler = ContinuousScheduler::new(
        vec![descriptor(7, ControlScope::Global, 10, 1)],
        OutputBudget {
            bytes_per_second: 1_000_000_000,
            burst_bytes: 1,
        },
        0,
    )
    .unwrap();

    scheduler
        .offer(&snapshot(1, &[(7, ControlScope::Global, 0.21)]))
        .unwrap();
    assert_eq!(scheduler.drain(0)[0].value, 0.2);
    scheduler
        .offer(&snapshot(2, &[(7, ControlScope::Global, 0.81)]))
        .unwrap();
    assert!(scheduler.drain(0).is_empty());
    let emitted = scheduler.drain(10);
    assert_eq!(emitted.len(), 1);
    assert_eq!(emitted[0].value, 0.8);
    assert_eq!(emitted[0].revision, 2);
    assert!(scheduler.drain(20).is_empty());
}

#[test]
fn token_bucket_enforces_global_budget_and_round_robin_shares_it() {
    let descriptors = (0..3)
        .map(|id| descriptor(id, ControlScope::Global, 0, 1))
        .collect();
    let mut scheduler = ContinuousScheduler::new(
        descriptors,
        OutputBudget {
            bytes_per_second: 1,
            burst_bytes: 1,
        },
        0,
    )
    .unwrap();
    scheduler
        .offer(&snapshot(
            1,
            &[
                (0, ControlScope::Global, 0.2),
                (1, ControlScope::Global, 0.4),
                (2, ControlScope::Global, 0.6),
            ],
        ))
        .unwrap();

    let first = scheduler.drain(0);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].control_id, 0);
    assert_eq!(scheduler.next_deadline_ns(0), Some(1_000_000_000));
    let second = scheduler.drain(1_000_000_000);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].control_id, 1);
    let third = scheduler.drain(2_000_000_000);
    assert_eq!(third.len(), 1);
    assert_eq!(third[0].control_id, 2);
}

#[test]
fn invalid_or_stale_snapshots_are_rejected_atomically() {
    let mut scheduler = ContinuousScheduler::new(
        vec![descriptor(1, ControlScope::Global, 0, 1)],
        OutputBudget {
            bytes_per_second: 1,
            burst_bytes: 1,
        },
        0,
    )
    .unwrap();
    scheduler
        .offer(&snapshot(3, &[(1, ControlScope::Global, 0.2)]))
        .unwrap();
    assert!(scheduler
        .offer(&snapshot(3, &[(1, ControlScope::Global, 0.9)]))
        .is_err());
    assert!(scheduler
        .offer(&snapshot(
            4,
            &[
                (1, ControlScope::Global, 0.8),
                (99, ControlScope::Global, 0.4),
            ]
        ))
        .is_err());
    assert!(scheduler
        .offer(&snapshot(4, &[(1, ControlScope::Global, 1.1)]))
        .is_err());
    assert_eq!(scheduler.drain(0)[0].value, 0.2);
}

#[test]
fn rejects_non_finite_values_and_duplicate_entries() {
    let mut scheduler = ContinuousScheduler::new(
        vec![descriptor(1, ControlScope::Global, 0, 1)],
        OutputBudget {
            bytes_per_second: 10,
            burst_bytes: 1,
        },
        0,
    )
    .unwrap();
    assert!(scheduler
        .offer(&snapshot(1, &[(1, ControlScope::Global, f64::NAN)]))
        .is_err());
    assert!(scheduler
        .offer(&snapshot(
            1,
            &[
                (1, ControlScope::Global, 0.1),
                (1, ControlScope::Global, 0.3),
            ]
        ))
        .is_err());
    assert!(!scheduler.has_pending());
}

#[test]
fn same_quantized_wire_value_is_suppressed() {
    let mut scheduler = ContinuousScheduler::new(
        vec![descriptor(1, ControlScope::Global, 0, 1)],
        OutputBudget {
            bytes_per_second: 10,
            burst_bytes: 1,
        },
        0,
    )
    .unwrap();
    scheduler
        .offer(&snapshot(1, &[(1, ControlScope::Global, 0.21)]))
        .unwrap();
    assert_eq!(scheduler.drain(0).len(), 1);
    scheduler
        .offer(&snapshot(2, &[(1, ControlScope::Global, 0.24)]))
        .unwrap();
    assert!(!scheduler.has_pending());
    assert!(scheduler.drain(1_000_000_000).is_empty());
}

#[test]
fn purged_voice_cannot_emit_pending_state_or_be_reused_without_rebinding() {
    let voice = ControlScope::Voice(44);
    let mut scheduler = ContinuousScheduler::new(
        vec![descriptor(8, voice, 0, 1)],
        OutputBudget {
            bytes_per_second: 1,
            burst_bytes: 1,
        },
        0,
    )
    .unwrap();
    scheduler.offer(&snapshot(1, &[(8, voice, 0.7)])).unwrap();
    scheduler.purge_voice(44);
    assert!(scheduler.drain(0).is_empty());
    assert!(!scheduler.has_pending());
    assert!(scheduler.offer(&snapshot(2, &[(8, voice, 0.3)])).is_err());

    scheduler.rebind_voice(44, 45).unwrap();
    scheduler
        .offer(&snapshot(3, &[(8, ControlScope::Voice(45), 0.5)]))
        .unwrap();
    let emitted = scheduler.drain(0);
    assert_eq!(emitted.len(), 1);
    assert_eq!(emitted[0].scope, ControlScope::Voice(45));
    assert_eq!(emitted[0].value, 0.5);
}

#[test]
fn accepts_configured_sets_larger_than_fixed_control_counts() {
    let descriptors = (0..9)
        .flat_map(|control| {
            (0..5).map(move |voice| descriptor(control, ControlScope::Voice(100 + voice), 0, 1))
        })
        .collect();
    let mut scheduler = ContinuousScheduler::new(
        descriptors,
        OutputBudget {
            bytes_per_second: 1000,
            burst_bytes: 45,
        },
        0,
    )
    .unwrap();
    let entries: Vec<_> = (0..9)
        .flat_map(|control| {
            (0..5).map(move |voice| (control, ControlScope::Voice(100 + voice), 0.5))
        })
        .collect();
    scheduler.offer(&snapshot(1, &entries)).unwrap();
    assert_eq!(scheduler.drain(0).len(), 45);
}
