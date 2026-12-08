// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use melo_api::{ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto, SoundingPitchDto};
use melo_realtime_session::continuous_midi2::ContinuousMidi2Output;
fn expression(a: f32) -> ExpressionSnapshotDto {
    ExpressionSnapshotDto {
        arousal: a,
        blue_axis: 0.0,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    }
}
fn event(kind: ExportEventKindDto, sequence: u64, voice: u64, hz: f64) -> ExportEventDto {
    ExportEventDto {
        sequence,
        kind,
        voice_token: Some(voice),
        lattice: None,
        sounding_pitch: Some(SoundingPitchDto { frequency_hz: hz }),
        strength: Some(0.6),
        expression: Some(expression(0.0)),
        snapshot_revision: 0,
    }
}
fn words(p: &melo_realtime_session::MidiPortPacket) -> [u32; 2] {
    assert_eq!(p.bytes.len(), 8);
    [
        u32::from_be_bytes(p.bytes[..4].try_into().unwrap()),
        u32::from_be_bytes(p.bytes[4..].try_into().unwrap()),
    ]
}
#[test]
fn lattice_metadata_follows_each_start_without_changing_sound_messages_or_reuse() {
    let mut plain=ContinuousMidi2Output::new(&[]).unwrap();
    let mut enriched=ContinuousMidi2Output::new(&[]).unwrap();
    for (seq,voice,n_per,n_gen) in [(1,1,-4,7),(2,2,3,-5),(4,3,17,-17)] {
        if seq==4 {
            let off=event(ExportEventKindDto::NoteEnd,3,1,311.121936);
            assert_eq!(plain.event(&off).unwrap(),enriched.event(&off).unwrap());
        }
        let bare=event(ExportEventKindDto::NoteStart,seq,voice,311.121936);
        let mut rich=bare.clone();rich.lattice=Some(melo_api::LatticePointDto{nPer:n_per,nGen:n_gen});
        let baseline=plain.event(&bare).unwrap();let emitted=enriched.event(&rich).unwrap();
        assert_eq!(emitted.iter().filter(|p|words(p)[0]>>28==4).cloned().collect::<Vec<_>>(),baseline);
        let on=baseline.iter().map(words).find(|w|(w[0]>>20)&15==9).unwrap();
        let mut assembler=melo_midi::SysEx7Assembler::<64>::default();let mut identities=Vec::new();
        for p in emitted.iter().filter(|p|words(p)[0]>>28==3) {
            let w=words(p);
            if let Some(bytes)=assembler.ingest(melo_midi::UmpPacket::new64(w[0],w[1])).unwrap(){identities.push(melo_midi::LatticeMetadata::decode(&bytes).unwrap());}
        }
        assert_eq!(identities,vec![melo_midi::LatticeMetadata{group:0,channel:((on[0]>>16)&15)as u8,key:((on[0]>>8)&127)as u8,voice,sequence:seq,n_per,n_gen}]);
        assert!(emitted[baseline.len()..].iter().all(|p|words(p)[0]>>28==3));
    }
    plain.offer(1,4,expression(0.4),&[(2,314.2),(3,306.8)]).unwrap();
    enriched.offer(1,4,expression(0.4),&[(2,314.2),(3,306.8)]).unwrap();
    assert_eq!(plain.drain(1_000_000_000),enriched.drain(1_000_000_000));
    assert_eq!(plain.reset(),enriched.reset());
}
#[test]
fn native_pair_holds_retunes_and_releases_without_extra_note_ons() {
    let mut out = ContinuousMidi2Output::new(&[]).unwrap();
    let a = out
        .event(&event(ExportEventKindDto::NoteStart, 1, 1, 311.121936))
        .unwrap();
    let b = out
        .event(&event(ExportEventKindDto::NoteStart, 2, 2, 311.121936))
        .unwrap();
    let on = |ps: Vec<melo_realtime_session::MidiPortPacket>| {
        ps.iter().map(words).find(|w| w[0] >> 20 & 15 == 9).unwrap()
    };
    let aa = on(a);
    let bb = on(b);
    assert_ne!(aa[0] >> 16 & 15, bb[0] >> 16 & 15);
    assert_eq!(aa[0] >> 8 & 127, bb[0] >> 8 & 127);
    out.offer(1, 2, expression(0.7), &[(1, 306.846785), (2, 314.212035)])
        .unwrap();
    let messages = out.drain(1_000_000_000);
    let pitch: Vec<_> = messages
        .iter()
        .map(words)
        .filter(|w| w[0] >> 20 & 15 == 0 && w[0] & 255 == 3)
        .collect();
    assert_eq!(pitch.len(), 2);
    assert_ne!(pitch[0][1], pitch[1][1]);
    assert!(messages
        .iter()
        .map(words)
        .all(|w| w[0] >> 28 == 4 && w[0] >> 20 & 15 != 9));
    out.event(&event(ExportEventKindDto::NoteEnd, 3, 1, 1.0))
        .unwrap();
    out.event(&event(ExportEventKindDto::NoteEnd, 4, 2, 1.0))
        .unwrap();
    assert!(out.drain(2_000_000_000).is_empty());
}

#[test]
fn global_controls_use_full_32_bit_values_and_no_implicit_pressure() {
    let mut out = ContinuousMidi2Output::new(&[]).unwrap();
    out.event(&event(ExportEventKindDto::NoteStart, 1, 1, 440.0))
        .unwrap();
    out.event(&event(ExportEventKindDto::NoteStart, 2, 2, 440.0))
        .unwrap();
    let e = ExpressionSnapshotDto {
        arousal: 0.123456,
        blue_axis: -0.234567,
        motion_vibrato_intensity: 0.345678,
        tremolo_intensity: 0.456789,
    };
    out.offer(1, 2, e, &[]).unwrap();
    let ps = out.drain(0);
    assert_eq!(ps.len(), 8);
    for ch in 0..2 {
        for cc in 16..20 {
            let w = ps
                .iter()
                .map(words)
                .find(|w| w[0] == 0x40b00000 | (ch << 16) | (cc << 8))
                .unwrap();
            assert!(w[1] > 0 && w[1] < u32::MAX);
        }
    }
    assert!(ps.iter().map(words).all(|w| w[0] >> 20 & 15 == 11));
    out.offer(2, 2, e, &[]).unwrap();
    assert!(out.drain(100_000_000).is_empty());
    let mut changed = e;
    changed.arousal += 0.00001;
    out.offer(3, 2, changed, &[]).unwrap();
    assert_eq!(
        out.drain(200_000_000).len(),
        2,
        "change smaller than a MIDI1 step survives MIDI2"
    );
}
#[test]
fn stale_invalid_and_released_voice_updates_cannot_leak() {
    let mut out = ContinuousMidi2Output::new(&[]).unwrap();
    out.event(&event(ExportEventKindDto::NoteStart, 10, 1, 440.0))
        .unwrap();
    out.offer(1, 9, expression(1.0), &[(1, 500.0)]).unwrap();
    assert!(out.drain(0).is_empty());
    assert!(out
        .offer(1, 10, expression(1.0), &[(1, 500.0), (1, 450.0)])
        .is_err());
    assert!(out.drain(0).is_empty());
    out.offer(1, 10, expression(1.0), &[(1, 500.0)]).unwrap();
    out.event(&event(ExportEventKindDto::NoteEnd, 11, 1, 1.0))
        .unwrap();
    assert!(out.drain(1_000_000_000).is_empty());
    out.event(&event(ExportEventKindDto::NoteStart, 12, 2, 440.0))
        .unwrap();
    out.offer(2, 11, expression(1.0), &[(2, 550.0)]).unwrap();
    assert!(out.drain(2_000_000_000).is_empty());
    out.offer(2, 12, expression(0.0), &[(2, 450.0)]).unwrap();
    assert_eq!(out.reset().len(), 1);
    assert!(out.drain(3_000_000_000).is_empty());
    assert!(out.offer(1, 12, expression(0.0), &[]).is_err());
    out.begin_performance();
    out.offer(1, 0, expression(0.0), &[]).unwrap();
}
#[test]
fn capacity_refusal_preserves_live_notes_and_releases_bypass_budget() {
    use melo_realtime_session::continuous::OutputBudget;
    let mut out = ContinuousMidi2Output::with_budget(
        &[],
        OutputBudget {
            bytes_per_second: 8,
            burst_bytes: 8,
        },
        0,
    )
    .unwrap();
    for v in 1..=16 {
        out.event(&event(ExportEventKindDto::NoteStart, v, v, 440.0))
            .unwrap();
    }
    assert!(out
        .event(&event(ExportEventKindDto::NoteStart, 17, 17, 440.0))
        .is_err());
    out.offer(
        1,
        16,
        expression(1.0),
        &(1..=16).map(|v| (v, 450.0)).collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(out.drain(0).len(), 1);
    assert!(out.drain(1).is_empty());
    assert_eq!(out.drain(1_000_000_000).len(), 1);
    assert_eq!(out.reset().len(), 16);
    assert!(out.drain(10_000_000_000).is_empty());
}
#[test]
fn profile_mapping_smooths_global_values_and_idle_controls_support_midi_learn() {
    use melo_realtime_session::{ControlDestination, SmoothingPolicy};
    let base = ContinuousMidi2Output::new(&[]).unwrap();
    let mut maps = base.control_maps();
    maps[0].destination = ControlDestination::MidiControl { controller: 20 };
    maps[0].invert = true;
    maps[0].smoothing = SmoothingPolicy { time_ms: 100.0 };
    let mut out = ContinuousMidi2Output::new(&maps).unwrap();
    out.offer(1, 0, expression(-1.0), &[]).unwrap();
    let a = out.drain(0);
    let value = |p: Vec<melo_realtime_session::MidiPortPacket>| {
        p.iter().map(words).find(|w| w[0] == 0x40b01400).unwrap()[1]
    };
    assert_eq!(value(a), 0x80000000);
    assert!(value(out.drain(50_000_000)) > 0x80000000);
    assert_eq!(value(out.drain(100_000_000)), u32::MAX);
    assert!(out.drain(200_000_000).is_empty());
}
