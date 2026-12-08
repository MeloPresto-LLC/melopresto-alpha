// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The pitch check itself (`common::sung_error_cents`) is held to renders
//! that are deliberately wrong: it must fail on silence, on a note a whole
//! step from the pitch asked, an octave from it either way, and 30 cents
//! from it at the lowest note; and pass on the note itself.
mod common;
use common::*;
use melosinger::Singer;

fn sing(hz: f64, n_gen: i32, seconds: f64) -> Vec<f32> {
    let mut core = Singer::new(RATE);
    core.on_pitch(1, hz, n_gen, 0.7).unwrap();
    (0..(seconds * RATE) as usize)
        .map(|_| core.sample() * 0.8)
        .collect()
}

/// Pitches across the range, with the note-class sung at each.
const NOTES: [(f64, i32); 7] = [
    (32.703, -2),
    (97.997, -1),
    (261.62, -2),
    (439.99, 1),
    (879.99, 1),
    (1318.49, 2),
    (2636.98, 2),
];

#[test]
fn the_check_passes_on_the_note_itself() {
    for (hz, n_gen) in NOTES {
        let error = sung_error_cents(&sing(hz, n_gen, 2.2), hz, 1.0);
        assert!(error.is_ok(), "{hz} Hz: {error:?}");
    }
}

#[test]
fn the_check_fails_on_silence() {
    for (hz, _) in NOTES {
        let silent = vec![0.0f32; (2.2 * RATE) as usize];
        let got = sung_error_cents(&silent, hz, 1.0);
        eprintln!("SILENCE at {hz} Hz: {got:?}");
        assert!(got.is_err(), "{hz} Hz: silence passes as {got:?}");
    }
}

#[test]
fn the_check_fails_on_a_note_a_whole_step_off() {
    // 200 cents above and below the pitch asked, across the range.
    for (hz, n_gen) in NOTES {
        for off in [200.0, -200.0] {
            let wrong = hz * 2f64.powf(off / 1200.0);
            if !(melosinger::LOWEST_HZ..=melosinger::HIGHEST_HZ).contains(&wrong) {
                continue;
            }
            let got = sung_error_cents(&sing(wrong, n_gen, 2.2), hz, 1.0);
            eprintln!("WHOLE STEP {off:+} cents at {hz} Hz: {got:?}");
            assert!(
                got.is_err(),
                "{hz} Hz sung {off:+} cents off passes as {got:?}"
            );
        }
    }
}

#[test]
fn the_check_fails_on_a_note_an_octave_off() {
    for (hz, n_gen) in NOTES {
        for off in [1200.0, -1200.0] {
            let wrong = hz * 2f64.powf(off / 1200.0);
            if !(melosinger::LOWEST_HZ..=melosinger::HIGHEST_HZ).contains(&wrong) {
                continue;
            }
            let got = sung_error_cents(&sing(wrong, n_gen, 2.2), hz, 1.0);
            eprintln!("OCTAVE {off:+} cents at {hz} Hz: {got:?}");
            assert!(
                got.is_err(),
                "{hz} Hz sung {off:+} cents off passes as {got:?}"
            );
        }
    }
}

#[test]
fn the_check_fails_on_a_note_30_cents_off_and_reports_how_far() {
    // At Do₋₃, the lowest note, and across the range: 30 cents, 3 cents and
    // 1.5 cents off are each refused, and the error told is the error made.
    for (hz, n_gen) in NOTES {
        for off in [30.0, -30.0, 3.0, 1.5] {
            let wrong = hz * 2f64.powf(off / 1200.0);
            if !(melosinger::LOWEST_HZ..=melosinger::HIGHEST_HZ).contains(&wrong) {
                continue;
            }
            let x = sing(wrong, n_gen, 2.2);
            let got = sung_error_cents(&x, hz, 1.0);
            eprintln!("OFF {off:+} cents at {hz} Hz: {got:?}");
            assert!(
                got.is_err(),
                "{hz} Hz sung {off:+} cents off passes as {got:?}"
            );
            // Allowed that far, the error told is within 1 cent of it.
            let told = sung_error_cents(&x, hz, 50.0).unwrap();
            assert!(
                (told - off).abs() < 1.0,
                "{hz} Hz sung {off:+} cents off is told as {told:+.3}"
            );
        }
    }
}

/// A note at `hz`, to which `then` is done one second after its start.
fn sing_then(hz: f64, n_gen: i32, then: impl FnOnce(&mut Singer)) -> Vec<f32> {
    let mut core = Singer::new(RATE);
    core.on_pitch(1, hz, n_gen, 0.7).unwrap();
    let mut x: Vec<f32> = (0..RATE as usize).map(|_| core.sample() * 0.8).collect();
    then(&mut core);
    x.extend((0..(1.2 * RATE) as usize).map(|_| core.sample() * 0.8));
    x
}

#[test]
fn the_check_fails_on_a_note_that_stops_partway() {
    // A note that sounds from 0.35 s and stops at 1.0 s of a 2.2 s render
    // does not sound "from 0.35 s on": at the pitch itself, and 2 cents
    // sharp (where the silent second half would pull the measure back
    // toward the pitch asked), the check fails and names the time: of the
    // window where the fundamental falls below its floor, or of the one
    // across the stop itself, whose break sounds at every frequency.
    for (hz, n_gen) in NOTES {
        for off in [0.0, 2.0] {
            let sung = hz * 2f64.powf(off / 1200.0);
            if sung > melosinger::HIGHEST_HZ {
                continue;
            }
            let x = sing_then(sung, n_gen, |core| core.reset());
            let got = sung_error_cents(&x, hz, 1.0);
            eprintln!("STOPS {off:+} cents at {hz} Hz: {got:?}");
            let why = got.expect_err(&format!("{hz} Hz {off:+} cents, stopping at 1.0 s, passes"));
            let told = why.split(" s after its start").next().unwrap();
            let at: f64 = told
                .rsplit(' ')
                .next()
                .and_then(|seconds| seconds.parse().ok())
                .unwrap_or_else(|| panic!("{hz} Hz {off:+} cents: no time in \"{why}\""));
            // The first window that reaches the stop starts 12 periods before it.
            assert!(
                (1.0 - 12.5 / hz..=1.0).contains(&at),
                "{hz} Hz {off:+} cents: the time told is {at}"
            );
        }
    }
}

#[test]
fn the_check_fails_on_a_note_that_jumps_an_octave_partway() {
    // In tune until 1.0 s, then an octave higher or lower to the end. An
    // octave lower its second harmonic lies exactly on the pitch asked.
    for (hz, n_gen) in NOTES {
        for octave in [2.0, 0.5] {
            let to = hz * octave;
            if !(melosinger::LOWEST_HZ..=melosinger::HIGHEST_HZ).contains(&to) {
                continue;
            }
            let x = sing_then(hz, n_gen, |core| core.set_pitch(1, to).unwrap());
            let got = sung_error_cents(&x, hz, 1.0);
            eprintln!("JUMPS to {to:.2} Hz from {hz} Hz: {got:?}");
            assert!(
                got.is_err(),
                "{hz} Hz jumping to {to:.2} Hz at 1.0 s passes as {got:?}"
            );
        }
    }
}
