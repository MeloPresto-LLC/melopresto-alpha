// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Held notes follow the stated state: a key change moves every held note
//! to its new pitch, and the Blue Axis bends the held Blue Notes and no
//! other note. What is sung is held to the Kernel two ways: sample for
//! sample against MeloSinger itself told the Kernel's pitches (computed here
//! with the Kernel's other functions), and by measuring the rendered audio.
mod common;
use common::*;
use melo_api::{DtTuningDto, ExpressionSnapshotDto};
use melosinger::Singer;
use melosinger_support::{StatedSinger, DEFAULT_LEVEL};

const BLOCK: usize = 192;

fn axis(blue_axis: f32) -> ExpressionSnapshotDto {
    ExpressionSnapshotDto {
        arousal: 0.0,
        blue_axis,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    }
}

/// The pitch of `(n_per, n_gen)` under `tuning` with the Blue Axis at
/// `blue_axis`: the Kernel's pitch of the note, bent by the Kernel's bend
/// of its note-class. Not the function the singer asks.
fn kernel_hz(n_per: i32, n_gen: i32, tuning: DtTuningDto, blue_axis: f32) -> f64 {
    let pitch = melo_api::note_frequency(n_per, n_gen, &state(tuning), &syntonic())
        .unwrap()
        .frequency_hz;
    pitch * 2f64.powf(melo_api::blue_axis_bend_cents(n_gen, blue_axis).unwrap() / 1200.0)
}

/// The note-classes the Blue Axis bends: the Blue Notes, as the Kernel says.
fn blue_notes() -> Vec<i32> {
    (-17..=17)
        .filter(|g| melo_api::blue_axis_bend_cents(*g, 1.0).unwrap() != 0.0)
        .collect()
}

/// Where the Blue Axis stands at block `block`: at its middle for 0.6 s,
/// moving to `to` over 0.4 s, then at rest there.
fn glide(block: usize, to: f32) -> f32 {
    let t = (block * BLOCK) as f64 / RATE;
    to * ((t - 0.6) / 0.4).clamp(0.0, 1.0) as f32
}

#[test]
fn the_blue_notes_are_three_note_classes_and_do_is_none() {
    // What the tests below rest on, asked of the Kernel.
    let blue = blue_notes();
    eprintln!(
        "BLUE NOTES {blue:?}: {:?}",
        blue.iter()
            .map(|g| (
                melo_api::canonical_note_class_name(*g).unwrap(),
                melo_api::blue_axis_bend_cents(*g, 1.0).unwrap(),
                melo_api::blue_axis_bend_cents(*g, -1.0).unwrap()
            ))
            .collect::<Vec<_>>()
    );
    assert_eq!(blue.len(), 3);
    assert!(!blue.contains(&-2) && !blue.contains(&0));
}

#[test]
fn a_held_note_follows_a_key_change() {
    // So₀, La₀ and Do₁ are held; 0.6 s on, the Reference Pitch moves up a
    // major second (two generators up, one period down). Before the change
    // and after it, every sample is what MeloSinger sings told the Kernel's
    // pitches; and each note alone measures within 1 cent of the Kernel's
    // pitch before and after.
    let before = default_tuning();
    let reference_tone_hz =
        melo_api::transposed_reference_pitch(-1, 2, &default_state(), &syntonic()).unwrap();
    let after = DtTuningDto {
        reference_tone_hz,
        ..before
    };
    assert!((cents(reference_tone_hz, before.reference_tone_hz) - 200.0).abs() < 0.001);
    let notes = [(1u16, 0, -1), (2, 0, 1), (3, 2, -2)];
    let change = (0.6 * RATE) as usize / BLOCK;
    let mut singer = singer();
    let mut core = Singer::new(RATE);
    for (id, n_per, n_gen) in notes {
        assert_eq!(
            singer.note_start(id, n_per, n_gen, 0.7),
            Ok(kernel_hz(n_per, n_gen, before, 0.0))
        );
        core.on_pitch(
            i32::from(id),
            kernel_hz(n_per, n_gen, before, 0.0),
            n_gen,
            0.7,
        )
        .unwrap();
    }
    for block in 0..(1.4 * RATE) as usize / BLOCK {
        if block == change {
            assert_eq!(singer.restate(after, 2), Ok(0));
            assert_eq!(singer.state().tuning, after);
            assert_eq!(singer.state().revision, 2);
            for (id, n_per, n_gen) in notes {
                core.set_pitch(i32::from(id), kernel_hz(n_per, n_gen, after, 0.0))
                    .unwrap();
            }
        }
        let mut out = [0.0f32; BLOCK];
        singer.render(&mut out);
        for (i, v) in out.iter().enumerate() {
            assert_eq!(
                v.to_bits(),
                (core.sample() * DEFAULT_LEVEL).to_bits(),
                "block {block} sample {i}"
            );
        }
    }
    for (id, n_per, n_gen) in notes {
        let mut singer = common::singer();
        singer.note_start(id, n_per, n_gen, 0.7).unwrap();
        let mut x = render(&mut singer, 1.2);
        singer.restate(after, 2).unwrap();
        x.extend(render(&mut singer, 1.4));
        let (was, is) = (
            kernel_hz(n_per, n_gen, before, 0.0),
            kernel_hz(n_per, n_gen, after, 0.0),
        );
        assert!((cents(is, was) - 200.0).abs() < 0.001);
        // Before the change; from 150 ms after it (the singer's own change
        // of key is over); and in the 100 ms from its 10th millisecond.
        let sung_before = sung_error_between(&x, was, MEASURED_FROM, 1.2, 1.0).unwrap();
        let sung_after = sung_error_between(&x, is, 1.35, 2.6, 1.0).unwrap();
        let at = (1.21 * RATE) as usize;
        let during = cents(mean_frequency(&x, is, at, at + 4800).unwrap().0, is);
        eprintln!("KEY CHANGE note {id} ({was:.3} to {is:.3} Hz): {sung_before:+.3} cents before, {during:+.3} in the first 100 ms after, {sung_after:+.3} after");
        assert!(
            sung_before.abs() <= 1.0 && sung_after.abs() <= 1.0 && during.abs() <= 3.0,
            "note {id}: {sung_before:+.3} before, {during:+.3} during, {sung_after:+.3} after"
        );
    }
}

#[test]
fn a_held_blue_note_follows_the_blue_axis_and_no_other_note_moves() {
    for to in [1.0f32, -1.0] {
        for n_gen in blue_notes() {
            // The Blue Note of this note-class nearest above Re₀, held; the
            // Blue Axis moves from its middle to an end over 0.4 s, told
            // once for each block of 192 frames (4 ms).
            let n_per = (-8..8)
                .find(|p| kernel_hz(*p, n_gen, default_tuning(), 0.0) >= 293.0)
                .unwrap();
            let mut singer = singer();
            let mut core = Singer::new(RATE);
            let rest = kernel_hz(n_per, n_gen, default_tuning(), 0.0);
            assert_eq!(singer.note_start(1, n_per, n_gen, 0.7), Ok(rest));
            core.on_pitch(1, rest, n_gen, 0.7).unwrap();
            let mut x = Vec::new();
            let mut largest_step = 0.0f64;
            let mut last = rest;
            for block in 0..(2.4 * RATE) as usize / BLOCK {
                let position = glide(block, to);
                if position != singer.expression().blue_axis {
                    assert_eq!(singer.express(axis(position)), Ok(0));
                    let hz = kernel_hz(n_per, n_gen, default_tuning(), position);
                    core.set_pitch(1, hz).unwrap();
                    largest_step = largest_step.max(cents(hz, last).abs());
                    last = hz;
                }
                let mut out = [0.0f32; BLOCK];
                singer.render(&mut out);
                // Every sample is MeloSinger told the Kernel's pitch for the
                // Blue Axis position of this block.
                for (i, v) in out.iter().enumerate() {
                    assert_eq!(
                        v.to_bits(),
                        (core.sample() * DEFAULT_LEVEL).to_bits(),
                        "block {block} sample {i}"
                    );
                }
                x.extend_from_slice(&out);
            }
            let end = kernel_hz(n_per, n_gen, default_tuning(), to);
            let bend = cents(end, rest);
            assert!((bend - melo_api::blue_axis_bend_cents(n_gen, to).unwrap()).abs() < 1e-9);
            assert!(
                bend.abs() > 10.0,
                "class {n_gen}: the Blue Axis bends it {bend} cents"
            );
            // During the move the pitch asked is never more than 3 cents
            // from the pitch of the position reached: one block's step.
            assert!(
                largest_step <= 3.0,
                "class {n_gen}: a step of {largest_step} cents"
            );
            // After it, measured from 150 ms after the move ends; before it,
            // over the 0.3 s before the move starts.
            let after = sung_error_between(&x, end, 1.15, 2.4, 1.0).unwrap();
            let before = sung_error_between(&x, rest, 0.3, 0.6, 3.0).unwrap();
            eprintln!("BLUE AXIS to {to:+}: note-class {n_gen} bends {bend:+.3} cents ({rest:.3} to {end:.3} Hz), largest step {largest_step:.3} cents; sung {before:+.3} cents before, {after:+.3} after");
            assert!(
                before.abs() <= 1.0 && after.abs() <= 1.0,
                "class {n_gen}: {before:+.3} before, {after:+.3} after"
            );
        }
        // A held note that is not a Blue Note: the same samples as if the
        // Blue Axis had never moved.
        for (n_per, n_gen) in [(1, -2), (0, 0), (0, 2), (1, -3), (0, 3)] {
            assert_eq!(melo_api::blue_axis_bend_cents(n_gen, to).unwrap(), 0.0);
            let mut moved = singer();
            let mut still = singer();
            moved.note_start(1, n_per, n_gen, 0.7).unwrap();
            still.note_start(1, n_per, n_gen, 0.7).unwrap();
            for block in 0..(1.4 * RATE) as usize / BLOCK {
                assert_eq!(moved.express(axis(glide(block, to))), Ok(0));
                let (mut a, mut b) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
                moved.render(&mut a);
                still.render(&mut b);
                assert!(
                    a.iter().zip(&b).all(|(p, q)| p.to_bits() == q.to_bits()),
                    "class {n_gen} moved in block {block}"
                );
            }
        }
    }
}

#[test]
fn a_blue_note_started_with_the_blue_axis_away_from_its_middle_starts_bent() {
    let n_gen = blue_notes()[0];
    let mut singer = singer();
    singer.express(axis(0.5)).unwrap();
    let want = kernel_hz(0, n_gen, default_tuning(), 0.5);
    assert_ne!(want, kernel_hz(0, n_gen, default_tuning(), 0.0));
    assert_eq!(singer.note_start(1, 0, n_gen, 0.7), Ok(want));
}

#[test]
fn a_key_change_that_takes_a_held_note_out_of_range_is_taken_and_ends_that_note() {
    // Do₋₃ (32.70 Hz) and Do₀ are held; the Reference Pitch moves down a
    // major second. The Kernel accepts the state, so it is the state; Do₋₃,
    // now below MeloSinger's lowest pitch, ends as at its note end, and is
    // told; Do₀ follows.
    let (_, low_per, low_gen) = note_buttons().remove(0);
    let mut singer = singer();
    singer.note_start(1, low_per, low_gen, 0.7).unwrap();
    singer.note_start(2, 1, -2, 0.7).unwrap();
    render(&mut singer, 0.3);
    let reference_tone_hz =
        melo_api::transposed_reference_pitch(1, -2, &default_state(), &syntonic()).unwrap();
    let after = DtTuningDto {
        reference_tone_hz,
        ..default_tuning()
    };
    assert_eq!(singer.restate(after, 2), Ok(1));
    assert_eq!(singer.state().tuning, after);
    assert_eq!(singer.held_notes(), 1);
    assert_eq!(
        singer.note_end(1),
        Err(melosinger_support::Refused::UnknownNote)
    );
    // The low note's release is over within 100 ms; then only Do₀ sounds,
    // at its new pitch.
    render(&mut singer, 0.1);
    let x = render(&mut singer, 1.2);
    let want = kernel_hz(1, -2, after, 0.0);
    let mut alone = StatedSinger::new(RATE, state(after), syntonic()).unwrap();
    alone.note_start(2, 1, -2, 0.7).unwrap();
    let y = render(&mut alone, 1.6);
    assert!(
        (level(&x) / level(&y[(0.4 * RATE) as usize..]) - 1.0).abs() < 0.2,
        "more than one note sounds"
    );
    sung_error_cents(&x, want, 1.0).unwrap();
}
