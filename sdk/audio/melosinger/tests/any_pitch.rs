// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Any-pitch singing: a note's pitch in hertz and its note-class, a new pitch
//! for a sounding note, and refusal of what the bank cannot reach.
use melosinger::{
    Refusal, Singer, CONSONANTS_AT_RECORDED_LENGTH, HIGHEST_HZ, LOWEST_HZ, MAX_SHIFT_CENTS,
};

fn hz_of(cents: f64) -> f64 {
    440.0 * 2f64.powf((cents - 6900.0) / 1200.0)
}

fn render(s: &mut Singer, seconds: f64) -> Vec<f32> {
    (0..(seconds * 48000.0) as usize)
        .map(|_| s.sample())
        .collect()
}

#[test]
fn reachable_range_is_jammers_default_button_field() {
    // Do₋₃ to Mi₃ at MeloPresto Jammer's default Reference Pitch (293.660004
    // Hz at Re0, generator 700 cents), as the owner set it for now.
    assert_eq!((LOWEST_HZ, HIGHEST_HZ), (32.7, 2637.0));
    let do0 = 293.660004 * 2f64.powf(-200.0 / 1200.0);
    let (do_m3, mi3) = (do0 / 8.0, do0 * 2f64.powf(400.0 / 1200.0) * 8.0);
    let mut s = Singer::new(48000.0);
    assert_eq!(s.on_pitch(1, do_m3, -2, 0.7), Ok(()));
    assert_eq!(s.on_pitch(2, mi3, 2, 0.7), Ok(()));
    assert_eq!(s.on_pitch(3, 32.69, -2, 0.7), Err(Refusal::OutOfRange));
    assert_eq!(s.on_pitch(4, 2637.01, 2, 0.7), Err(Refusal::OutOfRange));
    assert_eq!(MAX_SHIFT_CENTS, 55.0);
}

#[test]
fn outside_the_bank_the_edge_keys_sing_the_asked_pitch() {
    // Below C4 key 60 is read slower, above G5 key 79 faster: against the
    // edge key's own render at the same places in the recording (windows
    // scaled by the rate), the sung pitch is the asked ratio.
    for (asked, edge) in [
        (65.406, 6000.0),
        (130.81, 6000.0),
        (1046.5, 7900.0),
        (2093.0, 7900.0),
        (2637.0, 7900.0),
    ] {
        let r = asked / hz_of(edge);
        let mut s = Singer::new(48000.0);
        s.on_pitch(1, asked, -2, 0.7).unwrap();
        let x = render(&mut s, 1.0);
        let mut k = Singer::new(48000.0);
        k.on_pitch(1, hz_of(edge), -2, 0.7).unwrap();
        let y = render(&mut k, r + 0.2);
        let at = |t: f64| (t * 48000.0) as usize;
        // Where the edge key's own render stands at the place in the
        // recording the note has reached at time `t`. With the consonant at
        // its recorded length ("d", 28 ms), only the vowel after it runs at
        // the rate `r`; without, the whole syllable does.
        let place = |t: f64| {
            if CONSONANTS_AT_RECORDED_LENGTH {
                0.028 + (t - 0.028) * r
            } else {
                t * r
            }
        };
        let sung = fundamental_between(&x, asked, at(0.3), at(0.9), at(0.1));
        let key = fundamental_between(&y, hz_of(edge), at(place(0.3)), at(place(0.9)), at(0.1 * r));
        let against = 1200.0 * (sung / key).log2();
        let want = 1200.0 * (asked / hz_of(edge)).log2();
        assert!(
            (against - want).abs() < 0.1,
            "{asked} Hz: {against} against {want}"
        );
        eprintln!(
            "EDGE {asked} Hz: {:+.4} cents from the asked ratio",
            against - want
        );
    }
}

/// The fundamental frequency of `x` near `guess` hertz, from the phase
/// advance of the fundamental between two 100 ms windows 0.6 s apart. Valid
/// within about 5 cents of `guess`.
fn fundamental(x: &[f32], guess: f64) -> f64 {
    fundamental_between(x, guess, 14400, 14400 + 28800, 4800)
}

/// The same, from windows of `len` samples at `a` and `b`.
fn fundamental_between(x: &[f32], guess: f64, a: usize, b: usize, len: usize) -> f64 {
    let phasor = |a: usize| {
        let (mut re, mut im) = (0.0, 0.0);
        for (n, v) in x[a..a + len].iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * guess * (a + n) as f64 / 48000.0;
            re += f64::from(*v) * w.cos();
            im -= f64::from(*v) * w.sin();
        }
        im.atan2(re)
    };
    let mut d = phasor(b) - phasor(a);
    d -= (d / (2.0 * std::f64::consts::PI)).round() * 2.0 * std::f64::consts::PI;
    guess + d / (2.0 * std::f64::consts::PI * (b - a) as f64 / 48000.0)
}

#[test]
fn pitch_and_class_start_a_note() {
    // MeloPresto Jammer's default tuning: 12-edo lying 0.0281 cent below
    // A = 440 Hz. Sung against the prepared key it reads (key 62), the note
    // measures 0.0281 cent low, and within 1 cent of the asked pitch.
    let asked = 293.660004;
    let mut s = Singer::new(48000.0);
    assert_eq!(s.on_pitch(1, asked, 0, 0.7), Ok(()));
    let x = render(&mut s, 1.0);
    let mut k = Singer::new(48000.0);
    assert_eq!(k.on_pitch(1, hz_of(6200.0), 0, 0.7), Ok(()));
    let y = render(&mut k, 1.0);
    let sung = fundamental(&x, asked);
    let key = fundamental(&y, hz_of(6200.0));
    let against_key = 1200.0 * (sung / key).log2();
    assert!(
        (against_key - 1200.0 * (asked / hz_of(6200.0)).log2()).abs() < 0.002,
        "{against_key}"
    );
    assert!((1200.0 * (sung / asked).log2()).abs() < 1.0);
    assert_eq!(s.rejected, 0);
}

#[test]
fn every_refusal_is_told_and_silent() {
    let mut s = Singer::new(48000.0);
    let below = LOWEST_HZ * 0.9999;
    let above = HIGHEST_HZ * 1.0001;
    assert_eq!(s.on_pitch(1, below, -2, 0.7), Err(Refusal::OutOfRange));
    assert_eq!(s.on_pitch(2, above, -2, 0.7), Err(Refusal::OutOfRange));
    assert_eq!(s.on_pitch(3, 20.0, -2, 0.7), Err(Refusal::OutOfRange));
    assert_eq!(s.on_pitch(4, f64::NAN, -2, 0.7), Err(Refusal::Invalid));
    assert_eq!(s.on_pitch(5, 0.0, -2, 0.7), Err(Refusal::Invalid));
    assert_eq!(s.on_pitch(6, 440.0, 18, 0.7), Err(Refusal::Invalid));
    assert_eq!(s.on_pitch(7, 440.0, -2, 0.0), Err(Refusal::Invalid));
    assert_eq!(s.on_pitch(-1, 440.0, -2, 0.7), Err(Refusal::Invalid));
    assert_eq!(s.set_pitch(9, 440.0), Err(Refusal::UnknownNote));
    assert_eq!(s.rejected, 9);
    assert!(render(&mut s, 0.2).iter().all(|v| *v == 0.0));
    // Inside the edges the note sounds.
    assert_eq!(s.on_pitch(10, LOWEST_HZ * 1.0001, -2, 0.7), Ok(()));
    assert_eq!(s.on_pitch(11, HIGHEST_HZ * 0.9999, -2, 0.7), Ok(()));
    // Thirty more fill the 32 voices; the next note finds none.
    for id in 100..130 {
        assert_eq!(s.on_pitch(id, 440.0, -2, 0.7), Ok(()));
    }
    assert_eq!(s.on_pitch(500, 440.0, -2, 0.7), Err(Refusal::NoVoice));
}

#[test]
fn a_held_note_told_an_unreachable_pitch_stops_rather_than_sings_wrong() {
    let mut s = Singer::new(48000.0);
    s.on_pitch(1, hz_of(7800.0), 3, 0.7).unwrap();
    render(&mut s, 0.3);
    assert_eq!(s.set_pitch(1, 5000.0), Err(Refusal::OutOfRange));
    // The usual 20 ms release, then silence; the note is gone.
    let tail = render(&mut s, 0.03);
    assert!(tail[tail.len() - 100..].iter().all(|v| *v == 0.0));
    assert_eq!(s.set_pitch(1, hz_of(7800.0)), Err(Refusal::UnknownNote));
}

#[test]
fn score_keys_sung_by_pitch_match_the_accepted_render() {
    // The same note asked by hertz reads the same prepared key at the same
    // place; only the rounding of hertz to cents may differ.
    for key in 60..=79 {
        for g in [-2, 3, 9, -16] {
            let mut a = Singer::new(48000.0);
            a.fallback = g;
            a.on(1, key, 0.0, 0.7);
            let mut b = Singer::new(48000.0);
            b.on_pitch(1, hz_of(100.0 * key as f64), g, 0.7).unwrap();
            let x = render(&mut a, 0.5);
            let y = render(&mut b, 0.5);
            let worst = x
                .iter()
                .zip(&y)
                .map(|(p, q)| (p - q).abs())
                .fold(0.0, f32::max);
            assert!(worst < 1e-4, "key={key} g={g} worst={worst}");
        }
    }
}
