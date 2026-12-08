// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! 32 notes at once and what becomes of the 33rd; and every refusal: told
//! with its reason, and changing nothing that sounds.
mod common;
use common::*;
use melo_api::{DtTuningDto, ExpressionSnapshotDto, TemperamentData};
use melosinger::Singer;
use melosinger_support::{Refused, StatedSinger, DEFAULT_LEVEL, VOICES};

fn axis(blue_axis: f32) -> ExpressionSnapshotDto {
    ExpressionSnapshotDto {
        arousal: 0.0,
        blue_axis,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    }
}

/// 32 places inside MeloSinger's range: every note-class from -15 to +16,
/// each in the period that puts it nearest above Re₀.
fn chord() -> Vec<(i32, i32)> {
    (-15..=16)
        .map(|n_gen| {
            let n_per = (-12..12)
                .find(|p| {
                    melo_api::note_frequency(*p, n_gen, &default_state(), &syntonic())
                        .is_ok_and(|f| f.frequency_hz >= 293.0)
                })
                .unwrap();
            (n_per, n_gen)
        })
        .collect()
}

/// Two singers that have sung the same: `event` is then tried on the first,
/// and both must go on rendering the same samples.
fn changes_nothing(event: impl FnOnce(&mut StatedSinger)) {
    let (mut tried, mut left) = (singer(), singer());
    for s in [&mut tried, &mut left] {
        s.note_start(1, 1, -2, 0.7).unwrap();
        s.note_start(2, 0, -5, 0.6).unwrap();
        s.express(axis(0.25)).unwrap();
        render(s, 0.2);
    }
    let (state, expression, held) = (
        tried.state().clone(),
        tried.expression(),
        tried.held_notes(),
    );
    event(&mut tried);
    assert_eq!(
        (tried.state(), tried.expression(), tried.held_notes()),
        (&state, expression, held)
    );
    assert_eq!(
        tried.refused(),
        left.refused() + 1,
        "the refusal was not counted"
    );
    let (a, b) = (render(&mut tried, 0.3), render(&mut left, 0.3));
    assert!(
        a.iter().zip(&b).all(|(p, q)| p.to_bits() == q.to_bits()),
        "what sounds changed"
    );
    // And both still follow the same later change.
    for s in [&mut tried, &mut left] {
        s.express(axis(-0.5)).unwrap();
    }
    let (a, b) = (render(&mut tried, 0.2), render(&mut left, 0.2));
    assert!(
        a.iter().zip(&b).all(|(p, q)| p.to_bits() == q.to_bits()),
        "what follows changed"
    );
}

#[test]
fn thirty_two_held_notes_sing_and_the_thirty_third_is_not_sung() {
    assert_eq!(VOICES, 32);
    let places = chord();
    let mut singer = singer();
    let mut core = Singer::new(RATE);
    for (id, (n_per, n_gen)) in places.iter().enumerate() {
        let hz = singer.note_start(id as u16, *n_per, *n_gen, 0.5).unwrap();
        // The VST3 instrument's own voices: the same core, the same 32.
        core.on_pitch(id as i32, hz, *n_gen, 0.5).unwrap();
    }
    assert_eq!(singer.held_notes(), 32);
    let x = render(&mut singer, 0.4);
    assert!(level(&x) > 0.05);
    // The 33rd is refused, as the VST3 instrument refuses it (it steals no
    // voice and sings no other note), and the 32 sing on unchanged.
    assert_eq!(singer.note_start(100, 1, -2, 0.5), Err(Refused::NoVoice));
    assert_eq!(
        core.on_pitch(100, 261.6, -2, 0.5),
        Err(melosinger::Refusal::NoVoice)
    );
    assert_eq!((singer.held_notes(), singer.refused()), (32, 1));
    for _ in 0..(0.4 * RATE) as usize {
        core.sample();
    }
    let x = render(&mut singer, 0.3);
    for (i, v) in x.iter().enumerate() {
        assert_eq!(
            v.to_bits(),
            (core.sample() * DEFAULT_LEVEL).to_bits(),
            "sample {i}"
        );
    }
    // Every one of the 32 sounds: ending one changes the level, each time.
    let mut last = level(&render(&mut singer, 0.2));
    for id in 0..32u16 {
        singer.note_end(id).unwrap();
        render(&mut singer, 0.1);
        let now = level(&render(&mut singer, 0.2));
        assert!(
            (now - last).abs() > 1e-5,
            "ending note {id} changed nothing"
        );
        last = now;
    }
    assert_eq!(last, 0.0);
    // With a voice free again the next note is sung.
    assert!(singer.note_start(100, 1, -2, 0.5).is_ok());
}

#[test]
fn a_note_that_cannot_be_sung_is_refused_whole_and_told() {
    // Not a note-class.
    changes_nothing(|s| {
        assert_eq!(
            s.note_start(9, 0, 18, 0.7),
            Err(Refused::NotANoteClass { n_gen: 18 })
        )
    });
    changes_nothing(|s| {
        assert_eq!(
            s.note_start(9, 0, -18, 0.7),
            Err(Refused::NotANoteClass { n_gen: -18 })
        )
    });
    changes_nothing(|s| {
        assert_eq!(
            s.note_start(9, 0, i32::MIN, 0.7),
            Err(Refused::NotANoteClass { n_gen: i32::MIN })
        )
    });
    // A place the Kernel's note table does not hold, far and farther.
    let unheld = (-31..32)
        .find(|p| {
            melo_api::note_start_event(*p, 0, 0.7, &axis(0.0), &default_state(), &syntonic(), 0, 1)
                .is_err()
        })
        .expect("the table holds every period of Re");
    changes_nothing(|s| {
        assert_eq!(
            s.note_start(9, unheld, 0, 0.7),
            Err(Refused::PlaceNotHeld {
                n_per: unheld,
                n_gen: 0
            })
        )
    });
    changes_nothing(|s| {
        assert_eq!(
            s.note_start(9, 1000, 0, 0.7),
            Err(Refused::PlaceNotHeld {
                n_per: 1000,
                n_gen: 0
            })
        )
    });
    changes_nothing(|s| {
        assert_eq!(
            s.note_start(9, i32::MAX, 17, 0.7),
            Err(Refused::PlaceNotHeld {
                n_per: i32::MAX,
                n_gen: 17
            })
        )
    });
    // A place the table holds whose pitch MeloSinger does not sing: Re₄
    // (4,698 Hz) and Re₋₄ (18 Hz), if the table holds them.
    for n_per in [4, -4] {
        if let Ok(pitch) = melo_api::note_frequency(n_per, 0, &default_state(), &syntonic()) {
            if melo_api::note_start_event(
                n_per,
                0,
                0.7,
                &axis(0.0),
                &default_state(),
                &syntonic(),
                0,
                1,
            )
            .is_ok()
            {
                changes_nothing(|s| {
                    assert_eq!(
                        s.note_start(9, n_per, 0, 0.7),
                        Err(Refused::PitchOutOfRange {
                            hz: pitch.frequency_hz
                        })
                    )
                });
            }
        }
    }
    // A strength that is not above 0 and at most 1.
    for strength in [0.0, -0.1, 1.01, f32::NAN, f32::INFINITY] {
        changes_nothing(|s| assert_eq!(s.note_start(9, 1, -2, strength), Err(Refused::Strength)));
    }
    // The end of a note that is not held.
    changes_nothing(|s| assert_eq!(s.note_end(9), Err(Refused::UnknownNote)));
}

#[test]
fn every_place_the_kernel_refuses_is_refused_and_every_place_it_accepts_is_asked() {
    // The places asked when the state is prepared are the Kernel's answers:
    // over every note-class and its neighbours and 64 periods, the singer
    // refuses a place exactly when the Kernel's record of the note refuses
    // it, or gives it a pitch outside what MeloSinger sings.
    let mut singer = singer();
    let (mut sung, mut out_of_range, mut unheld) = (0, 0, 0);
    for n_gen in -19..=19 {
        for n_per in -34..=33 {
            let kernel = melo_api::note_start_event(
                n_per,
                n_gen,
                0.7,
                &axis(0.0),
                &default_state(),
                &syntonic(),
                0,
                1,
            );
            let got = singer.note_start(1, n_per, n_gen, 0.7);
            match (kernel, got) {
                (Err(_), Err(Refused::NotANoteClass { .. })) => {
                    assert!(!(-17..=17).contains(&n_gen))
                }
                (Err(_), Err(Refused::PlaceNotHeld { .. })) => unheld += 1,
                (Ok(record), Ok(hz)) => {
                    assert_eq!(record.sounding_pitch.unwrap().frequency_hz, hz);
                    sung += 1;
                }
                (Ok(record), Err(Refused::PitchOutOfRange { hz })) => {
                    assert_eq!(record.sounding_pitch.unwrap().frequency_hz, hz);
                    assert!(!(melosinger::LOWEST_HZ..=melosinger::HIGHEST_HZ).contains(&hz));
                    out_of_range += 1;
                }
                (kernel, got) => panic!(
                    "({n_per}, {n_gen}): the Kernel {:?}, the singer {got:?}",
                    kernel.map(|r| r.sounding_pitch)
                ),
            }
            singer.all_notes_off();
        }
    }
    eprintln!("PLACES sung {sung}, pitch outside MeloSinger's range {out_of_range}, not in the Kernel's note table {unheld}");
    assert!(sung > 200 && unheld > 0);
}

#[test]
fn a_tuning_the_kernel_accepts_that_no_note_can_be_sung_under_is_taken_and_ends_the_notes() {
    // The Kernel's stated-state functions accept a generator of 5,000 cents
    // and a Reference Pitch of a thousand million hertz. They are then the
    // stated state; the held notes, whose pitches leave what MeloSinger
    // sings, end and are told, and nothing is sung at a wrong pitch.
    for tuning in [
        DtTuningDto {
            generator_cents: 5000.0,
            ..default_tuning()
        },
        DtTuningDto {
            reference_tone_hz: 1e9,
            ..default_tuning()
        },
    ] {
        let mut singer = singer();
        singer.note_start(1, 1, -2, 0.7).unwrap();
        singer.note_start(2, 0, -5, 0.6).unwrap();
        render(&mut singer, 0.2);
        assert_eq!(singer.restate(tuning, 2), Ok(2), "{tuning:?}");
        assert_eq!((singer.state().tuning, singer.held_notes()), (tuning, 0));
        render(&mut singer, 0.1);
        assert!(
            render(&mut singer, 0.1).iter().all(|v| *v == 0.0),
            "a note sounds under {tuning:?}"
        );
    }
}

#[test]
fn a_tuning_the_kernel_refuses_is_refused_whole() {
    for tuning in [
        DtTuningDto {
            generator_cents: f64::NAN,
            ..default_tuning()
        },
        DtTuningDto {
            period_cents: -1.0,
            ..default_tuning()
        },
        DtTuningDto {
            reference_tone_hz: 0.0,
            ..default_tuning()
        },
        DtTuningDto {
            reference_tone_hz: f64::INFINITY,
            ..default_tuning()
        },
    ] {
        changes_nothing(|s| {
            let refused = s.restate(tuning, 2);
            eprintln!("TUNING {tuning:?}: {refused:?}");
            assert!(
                matches!(refused, Err(Refused::Kernel(_))),
                "{tuning:?}: {refused:?}"
            );
        });
    }
}

#[test]
fn a_tuning_stated_at_a_revision_that_is_not_newer_is_refused_whole() {
    // Every change of tuning raises the stated state's revision. A change
    // that arrives late, at a revision the state has passed or stands at, is
    // refused and told, and the state, its revision and every note stay.
    let fifth = DtTuningDto {
        reference_tone_hz: 440.0,
        ..default_tuning()
    };
    for stale in [0u64, 1, 2, 3] {
        // Two singers that have sung the same and stand at revision 3.
        let (mut tried, mut left) = (singer(), singer());
        for s in [&mut tried, &mut left] {
            s.note_start(1, 1, -2, 0.7).unwrap();
            s.note_start(2, 0, -5, 0.6).unwrap();
            render(s, 0.2);
            assert_eq!(s.restate(default_tuning(), 3), Ok(0));
        }
        assert_eq!(
            tried.restate(fifth, stale),
            Err(Refused::StaleRevision {
                stated: stale,
                current: 3
            })
        );
        assert_eq!(
            (tried.state().revision, tried.state().tuning),
            (3, default_tuning())
        );
        assert_eq!(
            tried.refused(),
            left.refused() + 1,
            "the refusal was not counted"
        );
        let (a, b) = (render(&mut tried, 0.3), render(&mut left, 0.3));
        assert!(
            a.iter().zip(&b).all(|(p, q)| p.to_bits() == q.to_bits()),
            "what sounds changed"
        );
    }
    // A newer revision is taken, and the revision goes forward only.
    let mut singer = singer();
    assert_eq!(singer.state().revision, 1);
    assert_eq!(singer.restate(fifth, 3), Ok(0));
    assert_eq!(
        singer.restate(default_tuning(), 2),
        Err(Refused::StaleRevision {
            stated: 2,
            current: 3
        })
    );
    assert_eq!((singer.state().revision, singer.state().tuning), (3, fifth));
    assert_eq!(singer.restate(default_tuning(), 4), Ok(0));
    assert_eq!(singer.state().revision, 4);
}

#[test]
fn a_note_started_again_under_its_id_sings_even_with_every_voice_busy() {
    // 32 notes are held, so every voice is busy. The jammist presses one of
    // them again, at another place: the note held under that id gives way
    // (with no voice free its release cannot run on, and it is cut) and the
    // new note sings. The other 31 are untouched.
    let places = chord();
    let mut singer = singer();
    let mut core = Singer::new(RATE);
    let mut pitches = Vec::new();
    for (id, (n_per, n_gen)) in places.iter().enumerate() {
        let hz = singer.note_start(id as u16, *n_per, *n_gen, 0.5).unwrap();
        core.on_pitch(id as i32, hz, *n_gen, 0.5).unwrap();
        pitches.push(hz);
    }
    render(&mut singer, 0.3);
    for _ in 0..(0.3 * RATE) as usize {
        core.sample();
    }
    // Voice 7 again, now Do₁ (the chord holds no Do in that octave... it
    // holds another place of note-class Do; this one is a period higher).
    let (n_per, n_gen) = (places[13].0 + 1, places[13].1);
    let again = singer.note_start(7, n_per, n_gen, 0.5);
    let want = melo_api::note_frequency(n_per, n_gen, &default_state(), &syntonic())
        .unwrap()
        .frequency_hz;
    assert_eq!(again, Ok(want), "the re-press was not sung");
    assert_eq!((singer.held_notes(), singer.refused()), (32, 0));
    // The same samples as the core given the new note in the old one's voice.
    core.on_pitch(7, want, n_gen, 0.5).unwrap();
    for (i, v) in render(&mut singer, 0.4).iter().enumerate() {
        assert_eq!(
            v.to_bits(),
            (core.sample() * DEFAULT_LEVEL).to_bits(),
            "sample {i}"
        );
    }
    // One note end ends it; the id then names no note.
    singer.note_end(7).unwrap();
    assert_eq!(singer.note_end(7), Err(Refused::UnknownNote));
    assert_eq!(singer.held_notes(), 31);
    // A re-press that cannot be sung changes nothing: the held note stays.
    assert!(matches!(
        singer.note_start(8, 0, 18, 0.5),
        Err(Refused::NotANoteClass { .. })
    ));
    assert_eq!(singer.held_notes(), 31);
    singer.note_end(8).unwrap();
}

#[test]
fn a_blue_axis_position_the_kernel_refuses_is_refused_whole() {
    for position in [1.01f32, -1.5, f32::NAN, f32::INFINITY] {
        changes_nothing(|s| {
            let refused = s.express(axis(position));
            eprintln!("BLUE AXIS {position}: {refused:?}");
            assert!(
                matches!(refused, Err(Refused::Kernel(_))),
                "{position}: {refused:?}"
            );
        });
    }
}

#[test]
fn a_whole_state_the_kernel_refuses_is_refused_and_a_new_one_ends_every_note() {
    let mut singer = singer();
    singer.note_start(1, 1, -2, 0.7).unwrap();
    render(&mut singer, 0.2);
    // Another temperament's data with the syntonic state.
    let path = format!(
        "{}/../../../../Sounds/library/temperaments/hanson.temperament.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let hanson = TemperamentData::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(singer.prepare(default_state(), hanson).is_err());
    let mut broken = default_state();
    broken.tuning.generator_cents = f64::NAN;
    assert!(singer.prepare(broken, syntonic()).is_err());
    assert!(StatedSinger::new(8000.0, default_state(), syntonic()).is_err());
    assert_eq!(singer.held_notes(), 1);
    assert!(
        level(&render(&mut singer, 0.2)) > 0.01,
        "the refused state stopped the note"
    );
    // A state the Kernel accepts: every note ends at once, and the next
    // note is sung under the new state.
    let other = state(DtTuningDto {
        generator_cents: 696.58,
        ..default_tuning()
    });
    singer.prepare(other.clone(), syntonic()).unwrap();
    assert_eq!(singer.held_notes(), 0);
    assert!(render(&mut singer, 0.1).iter().all(|v| *v == 0.0));
    let want = melo_api::note_frequency(0, 2, &other, &syntonic())
        .unwrap()
        .frequency_hz;
    assert_eq!(singer.note_start(1, 0, 2, 0.7), Ok(want));
}

#[test]
fn a_state_at_the_last_revision_there_is_is_refused() {
    // A change of tuning must carry a newer revision than the state's, so a
    // state prepared at the greatest revision a number can hold could never
    // be followed by one. Such a state is refused when it is prepared, and
    // changes nothing; the revision below it is taken and can be followed.
    let mut last = default_state();
    last.revision = u64::MAX;
    let refused = StatedSinger::new(RATE, last.clone(), syntonic())
        .err()
        .expect("the last revision was taken");
    assert!(refused.contains("revision"), "{refused}");
    let mut singer = singer();
    singer.note_start(1, 1, -2, 0.7).unwrap();
    assert!(singer.prepare(last.clone(), syntonic()).is_err());
    assert_eq!((singer.state().revision, singer.held_notes()), (1, 1));
    last.revision = u64::MAX - 1;
    let mut singer = StatedSinger::new(RATE, last, syntonic()).unwrap();
    let fifth = DtTuningDto {
        reference_tone_hz: 440.0,
        ..default_tuning()
    };
    assert_eq!(singer.restate(fifth, u64::MAX), Ok(0));
    assert_eq!(singer.state().revision, u64::MAX);
    // At the last revision no later change can come: each is told.
    assert_eq!(
        singer.restate(default_tuning(), u64::MAX),
        Err(Refused::StaleRevision {
            stated: u64::MAX,
            current: u64::MAX
        })
    );
}

#[test]
fn a_note_named_as_the_last_one_was_lets_the_last_one_release() {
    // A host names its notes by voice number and may name the next note as
    // it named the one just ended. The ended note's release runs on, as two
    // notes of the VST3 instrument do: the same samples as MeloSinger itself
    // given the two notes under two names.
    let mut singer = singer();
    let mut core = Singer::new(RATE);
    let first = singer.note_start(5, 1, -2, 0.7).unwrap();
    core.on_pitch(0, first, -2, 0.7).unwrap();
    render(&mut singer, 0.3);
    singer.note_end(5).unwrap();
    core_run(&mut core, 0.3);
    core.off(0, 0);
    let second = singer.note_start(5, 0, 2, 0.7).unwrap();
    core.on_pitch(1, second, 2, 0.7).unwrap();
    for (i, v) in render(&mut singer, 0.3).iter().enumerate() {
        assert_eq!(
            v.to_bits(),
            (core.sample() * DEFAULT_LEVEL).to_bits(),
            "sample {i}"
        );
    }
    // A note started again while still held: the held one ends as at its
    // note end, and one note end ends the new one.
    singer.note_start(5, 1, -2, 0.7).unwrap();
    assert_eq!(singer.held_notes(), 1);
    singer.note_end(5).unwrap();
    assert_eq!(singer.held_notes(), 0);
    render(&mut singer, 0.2);
    assert!(
        render(&mut singer, 0.1).iter().all(|v| *v == 0.0),
        "a note is stuck"
    );
}

fn core_run(core: &mut Singer, seconds: f64) {
    for _ in 0..(seconds * RATE) as usize {
        core.sample();
    }
}

#[test]
fn all_notes_off_silences_at_once() {
    let mut singer = singer();
    for (id, (n_per, n_gen)) in chord().iter().enumerate().take(8) {
        singer.note_start(id as u16, *n_per, *n_gen, 0.7).unwrap();
    }
    render(&mut singer, 0.2);
    singer.all_notes_off();
    assert_eq!(singer.held_notes(), 0);
    assert!(render(&mut singer, 0.1).iter().all(|v| *v == 0.0));
}
