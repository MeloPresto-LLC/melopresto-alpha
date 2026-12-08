// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The test oscillator's own behaviour: silence until a note, sound after
//! one, the right pitch, and release of every voice at a frequency.

use melo_test_oscillator::{OscillatorVoice, Synth, Voice};

const SR: f32 = 48_000.0;

fn rms(buf: &[f32]) -> f32 {
    let sumsq: f32 = buf.iter().map(|s| s * s).sum();
    (sumsq / buf.len() as f32).sqrt()
}

#[test]
fn silent_by_default() {
    let mut synth = Synth::new();
    let mut buf = [0.0f32; 512];
    synth.process(&mut buf, SR);
    assert_eq!(rms(&buf), 0.0);
    assert_eq!(synth.active_voices(), 0);
}

#[test]
fn note_on_produces_sound() {
    let mut synth = Synth::new();
    synth.note_on(440.0, 1.0);
    let mut buf = [0.0f32; 2048];
    synth.process(&mut buf, SR);
    assert!(rms(&buf) > 0.01);
    assert_eq!(synth.active_voices(), 1);
}

#[test]
fn frequency_matches_zero_crossings() {
    let mut v = OscillatorVoice::new();
    v.note_on(480.0, 1.0);
    let n = (SR * 0.5) as usize;
    let mut prev = 0.0f32;
    let mut crossings = 0usize;
    for i in 0..n {
        let s = v.tick(SR);
        if i > 0 && ((prev < 0.0 && s >= 0.0) || (prev >= 0.0 && s < 0.0)) {
            crossings += 1;
        }
        prev = s;
    }
    assert!((crossings as i32 - 480).abs() <= 3);
}

#[test]
fn note_off_freq_releases_all_matching_voices() {
    let mut synth = Synth::new();
    synth.note_on(440.0, 1.0);
    synth.note_on(440.0, 1.0); // duplicate frequency, both active+gated
    assert_eq!(synth.active_voices(), 2);
    synth.note_off_freq(440.0);
    let mut buf = [0.0f32; 9600]; // 200 ms @ 48 kHz, past the default release
    synth.process(&mut buf, 48_000.0);
    assert_eq!(
        synth.active_voices(),
        0,
        "note_off_freq must release every matching voice, not just the first"
    );
}
