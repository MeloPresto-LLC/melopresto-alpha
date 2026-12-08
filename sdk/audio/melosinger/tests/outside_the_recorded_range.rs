// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Singing outside the recorded range (below key 60, Do₀, or above key 79,
//! So₁): a consonant keeps its recorded length and is sung at the note's
//! pitch (`CONSONANTS_AT_RECORDED_LENGTH`), and above the range the
//! recording is low-passed before it is read faster
//! (`LOW_PASS_ABOVE_THE_RECORDED_RANGE`). Both are measured on the rendered
//! audio.
use melosinger::{Singer, CONSONANTS_AT_RECORDED_LENGTH, LOW_PASS_ABOVE_THE_RECORDED_RANGE};

const RATE: f64 = 48000.0;

fn hz_of(cents: f64) -> f64 {
    440.0 * 2f64.powf((cents - 6900.0) / 1200.0)
}

fn at(seconds: f64) -> usize {
    (seconds * RATE).round() as usize
}

fn held(hz: f64, g: i32, seconds: f64) -> Vec<f32> {
    let mut s = Singer::new(RATE);
    s.on_pitch(1, hz, g, 0.7).unwrap();
    (0..at(seconds)).map(|_| s.sample()).collect()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

/// The time at which the level over 10 ms first reaches half the level of
/// the sustained vowel: where the vowel has come in.
fn vowel_onset(x: &[f32]) -> f64 {
    let sustained = rms(&x[at(0.45)..at(0.75)]);
    let window = at(0.010);
    (0..x.len() - window)
        .step_by(24)
        .find(|&i| rms(&x[i..i + window]) >= 0.5 * sustained)
        .map(|i| (i + window / 2) as f64 / RATE)
        .expect("the vowel never comes in")
}

/// The amplitude of `x` at `hz`, over a Hann window.
fn amplitude_at(x: &[f32], hz: f64) -> f64 {
    let (mut re, mut im, mut weight) = (0.0, 0.0, 0.0);
    for (n, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * n as f64 / x.len() as f64).cos();
        let p = 2.0 * std::f64::consts::PI * hz * n as f64 / RATE;
        re += w * f64::from(*v) * p.cos();
        im += w * f64::from(*v) * p.sin();
        weight += w;
    }
    2.0 * re.hypot(im) / weight
}

/// The level of `x` above about 5 kHz: its second difference, which removes
/// the voice and keeps the hiss of "f" and "s".
fn hiss(x: &[f32]) -> f64 {
    let d: Vec<f32> = x.windows(3).map(|w| w[0] - 2.0 * w[1] + w[2]).collect();
    rms(&d)
}

// The naturals' note-classes (nGen) and the keys at the edges of the recording.
const DO: i32 = -2;
const SO: i32 = -1;
const FA: i32 = -3;
const TI: i32 = 3;
const MI: i32 = 2;
const LA: i32 = 1;
const RE: i32 = 0;
const LOW_EDGE: f64 = 6000.0;
const HIGH_EDGE: f64 = 7900.0;

#[test]
fn outside_the_recorded_range_a_consonant_keeps_its_recorded_length() {
    assert!(CONSONANTS_AT_RECORDED_LENGTH, "the switch is off");
    // The vowel comes in when it does at the edge of the recorded range,
    // not earlier (above it) or later (below it) by the stretch of the read.
    // "d" and "t" are much quieter than the vowel; the noise of "f" and "s"
    // has its own test below.
    for (g, name) in [(DO, "Do"), (TI, "Ti")] {
        for (edge, octaves) in [
            (LOW_EDGE, -1.0),
            (LOW_EDGE, -2.0),
            (LOW_EDGE, -2.9),
            (HIGH_EDGE, 1.0),
            (HIGH_EDGE, 1.7),
        ] {
            let inside = vowel_onset(&held(hz_of(edge), g, 0.8));
            let outside = vowel_onset(&held(hz_of(edge + 1200.0 * octaves), g, 0.8));
            eprintln!(
                "ONSET {name} {octaves:+} octaves from key {}: {:.1} ms, at the edge {:.1} ms",
                edge / 100.0,
                outside * 1e3,
                inside * 1e3
            );
            assert!(
                (outside - inside).abs() <= 0.012,
                "{name} {octaves:+} octaves from key {}: the vowel comes in at {:.1} ms, at the edge at {:.1} ms",
                edge / 100.0,
                outside * 1e3,
                inside * 1e3
            );
        }
    }
}

#[test]
fn outside_the_recorded_range_the_noise_of_f_and_s_keeps_its_spectrum() {
    assert!(CONSONANTS_AT_RECORDED_LENGTH, "the switch is off");
    // The hiss is as loud as at the edge of the range while the consonant
    // lasts (it is the same recording read at the same speed), and is over
    // when the consonant is.
    for (g, name, length) in [(SO, "So", 0.065), (FA, "Fa", 0.060)] {
        let inside = held(hz_of(LOW_EDGE), g, 0.5);
        let reference = hiss(&inside[at(0.005)..at(length)]);
        for octaves in [-1.0, -2.0, -2.9] {
            let x = held(hz_of(LOW_EDGE + 1200.0 * octaves), g, 0.5);
            let during = hiss(&x[at(0.005)..at(length)]);
            let after = hiss(&x[at(length + 0.030)..at(length + 0.230)]);
            eprintln!(
                "HISS {name} {octaves:+}: during {:.5} (edge {:.5}), after {:.5}",
                during, reference, after
            );
            assert!(
                during > 0.7 * reference && during < 1.4 * reference,
                "{name} {octaves:+} octaves: hiss {during} against {reference} at the edge"
            );
            assert!(
                after < 0.1 * reference,
                "{name} {octaves:+} octaves: hiss {after} after the consonant"
            );
        }
    }
}

/// How alike `x` is to itself one period of `hz` later (1 when it repeats
/// exactly), reading between samples by linear interpolation.
fn repeats_at(x: &[f32], hz: f64) -> f64 {
    let lag = RATE / hz;
    let (whole, part) = (lag.floor() as usize, lag.fract());
    let later =
        |n: usize| f64::from(x[n + whole]) * (1.0 - part) + f64::from(x[n + whole + 1]) * part;
    let n = x.len() - whole - 1;
    let (mut both, mut now, mut then) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (f64::from(x[i]), later(i));
        both += p * q;
        now += p * p;
        then += q * q;
    }
    both / (now * then).sqrt()
}

#[test]
fn outside_the_recorded_range_a_voiced_consonant_is_sung_at_the_notes_pitch() {
    assert!(CONSONANTS_AT_RECORDED_LENGTH, "the switch is off");
    // "m" (36 ms), "l" (32 ms) and "r" (30 ms) are voiced. While they last,
    // the sound repeats with the note's period as well as the edge key's own
    // consonant repeats with the key's, and not with the key's period. Key
    // 79's consonants repeat every two periods better than every one, so
    // above the range two periods are compared.
    for (g, name, length) in [(MI, "Mi", 0.036), (LA, "La", 0.032), (RE, "Re", 0.030)] {
        for (edge, periods, octaves) in [
            (LOW_EDGE, 1.0, -0.7),
            (LOW_EDGE, 1.0, -1.3),
            (HIGH_EDGE, 2.0, 0.7),
            (HIGH_EDGE, 2.0, 1.7),
        ] {
            let asked = hz_of(edge + 1200.0 * octaves);
            let x = held(asked, g, 0.2);
            let consonant = &x[at(0.003)..at(length)];
            let (note, key) = (
                repeats_at(consonant, asked / periods),
                repeats_at(consonant, hz_of(edge) / periods),
            );
            let inside = held(hz_of(edge), g, 0.2);
            let own = repeats_at(&inside[at(0.003)..at(length)], hz_of(edge) / periods);
            eprintln!("PITCH {name} {octaves:+} octaves from key {}: repeats {note:.3} at the note's period, {key:.3} at the key's; the edge key's consonant repeats {own:.3} at its own", edge / 100.0);
            assert!(note > own - 0.15 && note > key + 0.3, "{name} {octaves:+} octaves from key {}: repeats {note:.3} at the note's period, {key:.3} at the key's, the edge key's own {own:.3}", edge / 100.0);
        }
    }
}

#[test]
fn where_the_plain_reading_ends_the_two_readings_of_a_consonant_nearly_meet() {
    // The plain reading (the consonant stretched with the vowel) ends 50
    // cents outside the recorded range, where the stretch changes a
    // consonant's length by under 3 percent. A hundredth of a cent either
    // side of that edge the vowel comes in within 2 ms of the same time, the
    // sustained vowel is as loud within 1 dB and the consonant within 2 dB
    // (the noise of "f" and "s" is up to 1.3 dB louder at its recorded
    // speed, where no sample is read between two of the recording's).
    for (g, length) in [
        (DO, 0.028),
        (MI, 0.036),
        (SO, 0.065),
        (TI, 0.028),
        (LA, 0.032),
    ] {
        for edge in [LOW_EDGE - 50.0, HIGH_EDGE + 50.0] {
            let toward = if edge < LOW_EDGE { 0.01 } else { -0.01 };
            let plain = held(hz_of(edge + toward), g, 0.8);
            let outside = held(hz_of(edge - toward), g, 0.8);
            let db = |a: &[f32], b: &[f32]| 20.0 * (rms(a) / rms(b)).log10();
            let consonant = db(
                &outside[at(0.003)..at(length)],
                &plain[at(0.003)..at(length)],
            );
            let sustained = db(&outside[at(0.45)..at(0.75)], &plain[at(0.45)..at(0.75)]);
            let onset = (vowel_onset(&outside) - vowel_onset(&plain)) * 1e3;
            eprintln!("MEET class {g} at {edge} cents: consonant {consonant:+.2} dB, sustained vowel {sustained:+.2} dB, vowel {onset:+.2} ms");
            assert!(consonant.abs() < 2.0 && sustained.abs() < 1.0 && onset.abs() <= 2.0, "class {g} at {edge} cents: consonant {consonant:+.2} dB, vowel {sustained:+.2} dB, {onset:+.2} ms");
        }
    }
}

/// How far below the harmonics the folded-back sound lies, in decibels: the
/// partials of the recording that the faster read puts above half the sample
/// rate, measured where they fold back to, against the note's harmonics below it.
fn folded_db(x: &[f32], asked: f64) -> f64 {
    let steady = &x[at(0.3)..at(0.8)];
    let key = hz_of(HIGH_EDGE);
    let (mut harmonics, mut folded) = (0.0, 0.0);
    // The recording holds partials of the key up to 22,050 Hz.
    for n in 1..=(22050.0 / key) as usize {
        let f = n as f64 * asked;
        if f < RATE / 2.0 {
            harmonics += amplitude_at(steady, f).powi(2);
        } else {
            let image = (f - (f / RATE).round() * RATE).abs();
            // An image that lands on a harmonic cannot be told from it.
            let nearest = (image / asked).round() * asked;
            if (image - nearest).abs() > 40.0 {
                folded += amplitude_at(steady, image).powi(2);
            }
        }
    }
    10.0 * (folded / harmonics).log10()
}

#[test]
fn above_the_recorded_range_less_of_the_recording_folds_back() {
    assert!(LOW_PASS_ABOVE_THE_RECORDED_RANGE, "the switch is off");
    // Each bound lies between the level measured with the low-pass and the
    // level measured without it, which the comment beside it gives.
    let mut over = Vec::new();
    for (g, name, asked, bound) in [
        // Measured: -42.3 dB with the low-pass, -30.2 dB without.
        (MI, "Mi₃", 2636.978, -36.0),
        // -68.5 dB with, -54.8 dB without.
        (DO, "Do₃", 2092.971, -61.0),
        // -62.0 dB with, -52.0 dB without.
        (LA, "La₂", 1759.971, -57.0),
        // -61.7 dB with, -52.1 dB without.
        (SO, "So₂", 1567.956, -57.0),
    ] {
        let db = folded_db(&held(asked, g, 0.9), asked);
        eprintln!("FOLDED {name} {asked:.1} Hz: {db:.1} dB");
        if db >= bound {
            over.push(format!(
                "{name}: folded-back sound {db:.1} dB against the harmonics, bound {bound}"
            ));
        }
    }
    assert!(over.is_empty(), "{over:?}");
}
