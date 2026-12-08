// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! A note that comes with a pitch and no place on the lattice (from a host
//! that sends plain MIDI or MPE (MIDI Polyphonic Expression), not MeloPresto
//! Support) has no note-class, so no syllable of its own. It is sung as the
//! VST3 instrument sings a note with no note-class: on the fallback
//! syllable, Do, at the pitch given.
mod common;
use common::*;
use melo_api::{DtTuningDto, ExpressionSnapshotDto};
use melosinger::Singer;
use melosinger_support::{Refused, DEFAULT_LEVEL};

#[test]
fn a_note_by_pitch_is_sung_on_do_at_that_pitch() {
    for hz in [100.0, 261.62, 440.0, 452.3, 1318.5] {
        let mut singer = singer();
        assert_eq!(singer.note_start_at_pitch(3, hz, 0.7), Ok(hz));
        let x = render(&mut singer, 2.2);
        // The same samples as the core singing note-class Do (the VST3
        // instrument's fallback syllable) at that pitch.
        assert_eq!(melosinger::singer_default_class(), -2);
        assert_eq!(melo_api::canonical_note_class_name(-2).unwrap(), "Do");
        let mut core = Singer::new(RATE);
        core.on_pitch(0, hz, -2, 0.7).unwrap();
        for (i, v) in x.iter().enumerate() {
            assert_eq!(
                v.to_bits(),
                (core.sample() * DEFAULT_LEVEL).to_bits(),
                "{hz} Hz: sample {i}"
            );
        }
        sung_error_cents(&x, hz, 1.0).unwrap_or_else(|why| panic!("{hz} Hz: {why}"));
        singer.note_end(3).unwrap();
        assert_eq!(singer.held_notes(), 0);
    }
}

#[test]
fn a_note_by_pitch_keeps_its_pitch_when_the_state_changes_and_follows_its_own_bend() {
    let mut moved = singer();
    let mut still = singer();
    for s in [&mut moved, &mut still] {
        s.note_start_at_pitch(1, 330.0, 0.7).unwrap();
        render(s, 0.2);
    }
    // A key change and a Blue Axis move tell it nothing: it has no place.
    let fifth = DtTuningDto {
        reference_tone_hz: 440.0,
        ..default_tuning()
    };
    assert_eq!(moved.restate(fifth, 2), Ok(0));
    assert_eq!(
        moved.express(ExpressionSnapshotDto {
            arousal: 0.0,
            blue_axis: 1.0,
            motion_vibrato_intensity: 0.0,
            tremolo_intensity: 0.0
        }),
        Ok(0)
    );
    let (a, b) = (render(&mut moved, 0.3), render(&mut still, 0.3));
    assert!(
        a.iter().zip(&b).all(|(p, q)| p.to_bits() == q.to_bits()),
        "the note moved"
    );
    // Its own bend: a new pitch for the held note.
    let bent = 330.0 * 2f64.powf(150.0 / 1200.0);
    assert_eq!(moved.note_pitch(1, bent), Ok(()));
    let mut x = vec![0.0; (MEASURED_FROM * RATE) as usize];
    x.extend(render(&mut moved, 1.6));
    sung_error_cents(&x, bent, 1.0).unwrap();
    // A note on the lattice takes its pitch from the Kernel only.
    moved.note_start(2, 1, -2, 0.7).unwrap();
    assert_eq!(moved.note_pitch(2, 300.0), Err(Refused::OnTheLattice));
    assert_eq!(moved.note_pitch(9, 300.0), Err(Refused::UnknownNote));
}

#[test]
fn a_note_by_pitch_that_cannot_be_sung_is_refused_and_a_bend_out_of_range_ends_it() {
    let mut singer = singer();
    for hz in [20.0, 3000.0, 0.0, -5.0, f64::NAN, f64::INFINITY] {
        assert!(
            matches!(
                singer.note_start_at_pitch(1, hz, 0.7),
                Err(Refused::PitchOutOfRange { .. })
            ),
            "{hz}"
        );
    }
    assert_eq!(
        singer.note_start_at_pitch(1, 440.0, 0.0),
        Err(Refused::Strength)
    );
    assert_eq!((singer.held_notes(), singer.refused()), (0, 7));
    assert!(render(&mut singer, 0.1).iter().all(|v| *v == 0.0));
    singer.note_start_at_pitch(1, 440.0, 0.7).unwrap();
    assert!(matches!(
        singer.note_pitch(1, 5000.0),
        Err(Refused::PitchOutOfRange { .. })
    ));
    assert_eq!(singer.held_notes(), 0);
    render(&mut singer, 0.1);
    assert!(
        render(&mut singer, 0.1).iter().all(|v| *v == 0.0),
        "the note is stuck"
    );
    // The 33rd note is refused whichever way the notes came.
    for id in 0..16u16 {
        singer
            .note_start_at_pitch(id, 300.0 + f64::from(id), 0.5)
            .unwrap();
        singer.note_start(100 + id, 1, -2, 0.5).unwrap();
    }
    assert_eq!(
        singer.note_start_at_pitch(50, 500.0, 0.5),
        Err(Refused::NoVoice)
    );
}
