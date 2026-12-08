// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_api::{ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto, SoundingPitchDto};
use melo_realtime_session::continuous::OutputBudget;
use melo_realtime_session::continuous_midi1::ContinuousMidi1Output;
use melo_realtime_session::{
    CapabilityDomain, CapabilityPredicate, ControlCurve, ControlDestination, ControlScope,
    ExpressionSemantic, LegacyControlMap, MpeEnable, MpePolicy, NoteIdentity, NumericRange,
    RealtimeProjectorPolicy, RealtimeProjectorRoute, SmoothingPolicy,
};

fn mpe(member_count: u8) -> RealtimeProjectorPolicy {
    RealtimeProjectorPolicy {
        route: RealtimeProjectorRoute::Mpe(
            MpePolicy::new(member_count, 2400, true, MpeEnable::AlreadyOn, false).unwrap(),
        ),
        identity: NoteIdentity::ChannelAndKey,
    }
}

fn expression(arousal: f32, blue_axis: f32, vibrato: f32, tremolo: f32) -> ExpressionSnapshotDto {
    ExpressionSnapshotDto {
        arousal,
        blue_axis,
        motion_vibrato_intensity: vibrato,
        tremolo_intensity: tremolo,
    }
}

fn note_start(
    sequence: u64,
    voice: u64,
    hz: f64,
    expression: ExpressionSnapshotDto,
) -> ExportEventDto {
    ExportEventDto {
        sequence,
        kind: ExportEventKindDto::NoteStart,
        voice_token: Some(voice),
        lattice: None,
        sounding_pitch: Some(SoundingPitchDto { frequency_hz: hz }),
        strength: Some(0.8),
        expression: Some(expression),
        snapshot_revision: 0,
    }
}

fn note_end(sequence: u64, voice: u64) -> ExportEventDto {
    ExportEventDto {
        sequence,
        kind: ExportEventKindDto::NoteEnd,
        voice_token: Some(voice),
        lattice: None,
        sounding_pitch: None,
        strength: None,
        expression: None,
        snapshot_revision: 0,
    }
}

fn map(semantic: ExpressionSemantic, scope: ControlScope, controller: u16) -> LegacyControlMap {
    LegacyControlMap {
        map_version: 1,
        source_semantic: semantic,
        scope,
        destination: ControlDestination::MidiControl { controller },
        source_range: NumericRange {
            minimum: -1.0,
            maximum: 1.0,
        },
        target_range: NumericRange {
            minimum: 0.0,
            maximum: 1.0,
        },
        invert: false,
        dead_zone: 0.0,
        curve: ControlCurve::Linear,
        smoothing: SmoothingPolicy { time_ms: 0.0 },
        preferred_rate: 100.0,
        maximum_rate: 100.0,
        unchanged_threshold: 0.0,
        neutral_value: 0.5,
        required_capability: CapabilityPredicate {
            domain: CapabilityDomain::Protocols,
            key: "midi1".into(),
            expected: true,
        },
    }
}

#[test]
fn held_voice_frequency_snapshots_change_each_resolved_pitch_and_arousal() {
    let mut output = ContinuousMidi1Output::new(mpe(2), &[]).unwrap();
    output
        .event(&note_start(1, 10, 440.0, expression(-1.0, 0.0, 0.0, 0.0)))
        .unwrap();
    output
        .event(&note_start(2, 11, 660.0, expression(-1.0, 0.0, 0.0, 0.0)))
        .unwrap();

    // Simultaneous physical motion changes both held pitches, while arousal
    // moves both channel-pressure values. The Kernel supplies resolved Hz.
    output
        .offer(
            1,
            2,
            expression(1.0, 0.0, 0.0, 0.0),
            &[
                (10, 440.0 * 2.0_f64.powf(50.0 / 1200.0)),
                (11, 660.0 * 2.0_f64.powf(-25.0 / 1200.0)),
            ],
        )
        .unwrap();
    let bytes = output
        .drain(0)
        .into_iter()
        .map(|packet| packet.bytes)
        .collect::<Vec<_>>();
    assert!(bytes.contains(&vec![0xE1, 43, 65])); // +50 cents
    assert!(bytes.contains(&vec![0xE2, 49, 63])); // -25 cents, including the starting frequency's +1.955-cent offset
    assert!(bytes.contains(&vec![0xD1, 127]));
    assert!(bytes.contains(&vec![0xD2, 127]));

    output.event(&note_end(3, 10)).unwrap();
    output
        .offer(
            2,
            3,
            expression(-1.0, 0.0, 0.0, 0.0),
            &[(10, 880.0), (11, 660.0)],
        )
        .unwrap();
    let bytes = output
        .drain(10_000_000)
        .into_iter()
        .map(|packet| packet.bytes)
        .collect::<Vec<_>>();
    assert!(!bytes.iter().any(|packet| packet[0] & 0x0f == 1));
}

#[test]
fn full_voice_set_coalesces_updates_and_released_slots_do_not_leak_to_reused_voice() {
    let mut output = ContinuousMidi1Output::with_budget(
        mpe(15),
        &[],
        OutputBudget {
            bytes_per_second: 2_000,
            burst_bytes: 24,
        },
        0,
    )
    .unwrap();
    let neutral = expression(0.0, 0.0, 0.0, 0.0);
    for voice in 1..=15 {
        output
            .event(&note_start(voice, voice as u64, 440.0, neutral))
            .unwrap();
    }
    for revision in 1..=200 {
        let cents = (revision % 100) as f64;
        let pitches = (1..=15)
            .map(|voice| (voice as u64, 440.0 * 2.0_f64.powf(cents / 1200.0)))
            .collect::<Vec<_>>();
        output
            .offer(
                revision,
                15,
                expression(if revision == 200 { 1.0 } else { -1.0 }, 0.0, 0.0, 0.0),
                &pitches,
            )
            .unwrap();
    }
    let first = output.drain(0);
    assert!(!first.is_empty());
    assert!(
        first.iter().map(|packet| packet.bytes.len()).sum::<usize>() <= 24,
        "24-byte burst limits the first drain"
    );
    for tick in 1..=200 {
        let _ = output.drain(tick * 20_000_000);
    }
    assert!(
        !output.has_pending(),
        "draining converged latest values without an idle timer"
    );

    output.event(&note_end(16, 1)).unwrap();
    output.offer(201, 16, neutral, &[(1, 880.0)]).unwrap();
    let after_release = output.drain(5_000_000_000);
    assert!(
        !after_release
            .iter()
            .any(|packet| packet.bytes[0] & 0x0f == 1)
    );
    output.event(&note_start(17, 16, 440.0, neutral)).unwrap();
    output
        .offer(
            202,
            17,
            neutral,
            &[(16, 440.0 * 2.0_f64.powf(20.0 / 1200.0))],
        )
        .unwrap();
    let reused = output.drain(5_010_000_000);
    assert!(reused.iter().any(|packet| packet.bytes[0] == 0xE1));
}

#[test]
fn same_initial_pitch_and_expression_snapshot_emits_no_duplicate_bend_or_controller() {
    let mut output = ContinuousMidi1Output::new(mpe(1), &[]).unwrap();
    let state = expression(0.0, 0.0, 0.0, 0.0);
    output.event(&note_start(1, 1, 440.0, state)).unwrap();
    output.offer(1, 1, state, &[(1, 440.0)]).unwrap();
    assert!(output.drain(0).is_empty());
    assert!(!output.has_pending());
}

#[test]
fn profile_smoothing_advances_only_when_the_caller_pulls_drain() {
    let mut smoothed = map(
        ExpressionSemantic::MotionVibratoIntensity,
        ControlScope::Global,
        9,
    );
    smoothed.smoothing.time_ms = 100.0;
    let policy = RealtimeProjectorPolicy {
        route: RealtimeProjectorRoute::KeyNumberOnly,
        identity: NoteIdentity::Unknown,
    };
    let mut output = ContinuousMidi1Output::new(policy, &[smoothed]).unwrap();
    output
        .event(&note_start(1, 1, 440.0, expression(0.0, 0.0, 0.0, 0.0)))
        .unwrap();
    output
        .offer(1, 1, expression(0.0, 0.0, 1.0, 0.0), &[])
        .unwrap();
    assert!(
        output.drain(0).is_empty(),
        "the ramp begins at the current value"
    );
    assert!(
        output.has_pending(),
        "the active ramp keeps the host pull loop awake"
    );
    let halfway = output.drain(50_000_000);
    assert_eq!(
        halfway
            .iter()
            .map(|packet| packet.bytes.clone())
            .collect::<Vec<_>>(),
        [[0xB0, 9, 96]]
    );
    let final_value = output.drain(100_000_000);
    assert_eq!(
        final_value
            .iter()
            .map(|packet| packet.bytes.clone())
            .collect::<Vec<_>>(),
        [[0xB0, 9, 127]]
    );
    assert!(!output.has_pending());
}

#[test]
fn profile_maps_cover_all_expression_semantics_and_reject_double_blue_axis_pitch() {
    let maps = [
        map(ExpressionSemantic::Arousal, ControlScope::PerNote, 1),
        map(ExpressionSemantic::BlueAxis, ControlScope::PerNote, 2),
        map(
            ExpressionSemantic::MotionVibratoIntensity,
            ControlScope::PerNote,
            3,
        ),
        map(
            ExpressionSemantic::TremoloIntensity,
            ControlScope::PerNote,
            4,
        ),
    ];
    let mut output = ContinuousMidi1Output::new(mpe(1), &maps).unwrap();
    assert!(output.unsupported_controls().is_empty());
    let initial = output
        .event(&note_start(1, 1, 440.0, expression(0.0, 0.0, 0.0, 0.0)))
        .unwrap()
        .into_iter()
        .map(|packet| packet.bytes)
        .collect::<Vec<_>>();
    output
        .offer(1, 1, expression(-1.0, 1.0, 0.0, 1.0), &[(1, 440.0)])
        .unwrap();
    let bytes = output
        .drain(0)
        .into_iter()
        .map(|packet| packet.bytes)
        .collect::<Vec<_>>();
    assert!(bytes.contains(&vec![0xB1, 1, 0]));
    assert!(bytes.contains(&vec![0xB1, 2, 127]));
    assert!(initial.contains(&vec![0xB1, 3, 64]) || bytes.contains(&vec![0xB1, 3, 64]));
    assert!(bytes.contains(&vec![0xB1, 4, 127]));

    let bad = map(ExpressionSemantic::BlueAxis, ControlScope::PerNote, 74);
    assert!(ContinuousMidi1Output::new(mpe(1), &[bad]).is_err());
    let per_note_without_mpe = map(
        ExpressionSemantic::TremoloIntensity,
        ControlScope::PerNote,
        5,
    );
    let key_number = RealtimeProjectorPolicy {
        route: RealtimeProjectorRoute::KeyNumberOnly,
        identity: NoteIdentity::Unknown,
    };
    assert!(ContinuousMidi1Output::new(key_number, &[per_note_without_mpe]).is_err());
}

#[test]
fn key_number_route_reports_held_pitch_as_unsupported_and_ump_conversion_preserves_ordering() {
    let policy = RealtimeProjectorPolicy {
        route: RealtimeProjectorRoute::KeyNumberOnly,
        identity: NoteIdentity::Unknown,
    };
    let mut output = ContinuousMidi1Output::new(policy, &[]).unwrap();
    assert!(!output.supports(ExpressionSemantic::BlueAxis));
    assert_eq!(output.unsupported_controls().len(), 4);
    assert_eq!(
        output.unsupported_tuning_fields(),
        &[
            "period",
            "generator",
            "reference_pitch",
            "tone_diamond_x",
            "tone_diamond_y",
        ]
    );
    let start_ump = output
        .event_ump(&note_start(1, 1, 440.0, expression(0.0, 0.0, 0.0, 0.0)), 0)
        .unwrap();
    assert_eq!(start_ump.len(), 1);
    assert!(!start_ump[0].after_note_on);
    assert!(
        output
            .offer(1, 1, expression(0.0, 0.0, 0.0, 0.0), &[(1, 441.0)])
            .is_ok()
    );
    let ump = output.drain_ump(0, 0).unwrap();
    assert!(ump.is_empty());
    assert!(output.event_ump(&note_end(2, 1), 16).is_err());
}
