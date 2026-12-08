// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! What the tests share: MeloPresto Jammer's default stated state, the
//! note-buttons of its default button-field, and a measure of sung pitch.
#![allow(dead_code)]
use melo_api::{DtSnapshotDto, DtTuningDto, TemperamentData};
use melosinger_support::StatedSinger;

pub const RATE: f64 = 48000.0;

fn library(file: &str) -> String {
    let path = format!(
        "{}/../../../../Sounds/library/{file}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The syntonic temperament's data, from the MeloPresto Sound library.
pub fn syntonic() -> TemperamentData {
    TemperamentData::from_json(&library("temperaments/syntonic.temperament.json"))
        .expect("temperament data")
}

/// The tuning MeloPresto Jammer starts in: that of the MeloPresto Sound it
/// starts on (Pipes), as its file states it: syntonic temperament, generator
/// 700.0 cents, Reference Pitch 293.660004 Hz at Re₀.
pub fn default_tuning() -> DtTuningDto {
    let tuning = melo_api::read_melo_sound_json_str(&library("sounds/pipes.melosound"))
        .expect("Pipes")
        .tuning;
    assert_eq!(
        (
            tuning.generator_cents,
            tuning.period_cents,
            tuning.reference_tone,
            tuning.prime_limit
        ),
        (700.0, 1200.0, 293.660004, 0)
    );
    DtTuningDto {
        period_cents: f64::from(tuning.period_cents),
        generator_cents: f64::from(tuning.generator_cents),
        reference_tone_hz: f64::from(tuning.reference_tone),
        tone_diamond_x: tuning.tone_diamond.x,
        tone_diamond_y: tuning.tone_diamond.y,
    }
}

/// The stated state of `tuning`: the Kernel's syntonic definition at prime
/// limit 5, as MeloPresto Jammer states it in free play
/// (`melo_realtime_session::melo_support_unprepared_state`).
pub fn state(tuning: DtTuningDto) -> DtSnapshotDto {
    melo_api::syntonic_realtime_snapshot(tuning, 1, 5).expect("state")
}

pub fn default_state() -> DtSnapshotDto {
    state(default_tuning())
}

pub fn singer() -> StatedSinger {
    StatedSinger::new(RATE, default_state(), syntonic()).expect("singer")
}

/// The note-buttons of MeloPresto Jammer's default button-field whose
/// note-classes are the naturals: Do₋₃ to Mi₃, 45 of them, each with its
/// name and its place on the lattice, which the Kernel is asked for.
pub fn note_buttons() -> Vec<(String, i32, i32)> {
    const NATURALS: [(&str, i32); 7] = [
        ("Do", -2),
        ("Re", 0),
        ("Mi", 2),
        ("Fa", -3),
        ("So", -1),
        ("La", 1),
        ("Ti", 3),
    ];
    let subscript = |octave: i32| {
        let digits = ['₀', '₁', '₂', '₃'];
        format!(
            "{}{}",
            if octave < 0 { "₋" } else { "" },
            digits[octave.unsigned_abs() as usize]
        )
    };
    let mut buttons = Vec::new();
    for octave in -3..=3 {
        for (name, n_gen) in NATURALS.iter().take(if octave == 3 { 3 } else { 7 }) {
            let label = format!("{name}{}", subscript(octave));
            let n_per = (-16..=16)
                .find(|n_per| {
                    melo_api::note_name_display_label(*n_per, *n_gen, "melo-canonical-solfa")
                        .is_ok_and(|kernel| kernel == label)
                })
                .unwrap_or_else(|| panic!("the Kernel names no place {label}"));
            buttons.push((label, n_per, *n_gen));
        }
    }
    assert_eq!(buttons.len(), 45);
    buttons
}

pub fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

/// A held note is measured from here on, in seconds: its consonant is over.
pub const MEASURED_FROM: f64 = 0.35;
/// The least level (root mean square, from `MEASURED_FROM`) a sung note may
/// have: a quarter of the quietest of the 45 note-buttons at strength 0.7
/// (0.0248, Re₃). A render below it is silence, not a note.
pub const LEVEL_FLOOR: f64 = 0.006;
/// The lowest peak of the spectrum counts as the fundamental when it is at
/// least this share of the strongest peak within 2.5 times the pitch asked
/// either way. The weakest fundamental among the 45 note-buttons is 0.53 of
/// the strongest peak there (La₀, whose second harmonic is stronger).
pub const FUNDAMENTAL_SHARE: f64 = 0.1;

/// The amplitude and phase of `x` at `hz`, under a raised-cosine taper, with
/// the phase counted from the time of sample `at`.
fn component(x: &[f32], at: usize, hz: f64) -> (f64, f64) {
    let turn = 2.0 * std::f64::consts::PI;
    let (step_re, step_im) = ((turn * hz / RATE).cos(), -(turn * hz / RATE).sin());
    let start = turn * hz * at as f64 / RATE;
    let (mut w_re, mut w_im) = (start.cos(), -start.sin());
    let (mut re, mut im, mut weight) = (0.0, 0.0, 0.0);
    for (n, v) in x.iter().enumerate() {
        let taper = 0.5 - 0.5 * (turn * (n as f64 + 0.5) / x.len() as f64).cos();
        re += taper * f64::from(*v) * w_re;
        im += taper * f64::from(*v) * w_im;
        weight += taper;
        (w_re, w_im) = (
            w_re * step_re - w_im * step_im,
            w_re * step_im + w_im * step_re,
        );
    }
    (2.0 * re.hypot(im) / weight, im.atan2(re))
}

/// A coarse measure of the pitch of `x`, in hertz, that does not depend on
/// the pitch asked: the lowest peak of its spectrum between `near / 2.5` and
/// `near * 2.5` that is at least `FUNDAMENTAL_SHARE` of the strongest peak
/// there, read on a grid of 10 cents over 16 periods of `near` (at least
/// 0.2 s). A note an octave low shows its own fundamental an octave below;
/// a note an octave high shows no peak at `near` at all.
pub fn coarse_pitch(x: &[f32], near: f64, from: usize) -> Result<f64, String> {
    let len = ((16.0 * RATE / near) as usize).max((0.2 * RATE) as usize);
    if x.len() < from + len {
        return Err(format!("the note is too short to measure at {near:.3} Hz"));
    }
    let span = (1200.0 * 2.5f64.log2() / 10.0).ceil() as i32;
    let grid: Vec<(f64, f64)> = (-span..=span)
        .map(|i| near * 2f64.powf(f64::from(i) * 10.0 / 1200.0))
        .map(|hz| (hz, component(&x[from..from + len], from, hz).0))
        .collect();
    let strongest = grid.iter().map(|(_, a)| *a).fold(0.0, f64::max);
    grid.windows(3)
        .find(|w| w[1].1 >= w[0].1 && w[1].1 > w[2].1 && w[1].1 >= FUNDAMENTAL_SHARE * strongest)
        .map(|w| w[1].0)
        .ok_or_else(|| format!("no peak in the spectrum near {near:.3} Hz"))
}

/// The share of the strongest peak near `hz` that the peak at `hz` has: how
/// strong the fundamental is among its neighbours (see `FUNDAMENTAL_SHARE`).
pub fn fundamental_share(x: &[f32], hz: f64) -> f64 {
    let from = (MEASURED_FROM * RATE) as usize;
    let len = ((16.0 * RATE / hz) as usize).max((0.2 * RATE) as usize);
    let at = |f: f64| component(&x[from..from + len], from, f).0;
    at(hz)
        / [0.5, 1.0, 1.5, 2.0, 2.5]
            .map(|n| at(n * hz))
            .into_iter()
            .fold(0.0, f64::max)
}

/// What each window of `mean_frequency` shows of a note: the least
/// amplitude of the fundamental in any window, and the most the sound has
/// at a half and at a third of the fundamental's frequency, as a share of
/// the fundamental, in any window.
pub struct Windows {
    pub least_amplitude: f64,
    pub most_below: f64,
}

/// The least amplitude the fundamental may have in any window of a sung
/// note: a quarter of the least seen in any window of the 131 note-buttons
/// sung under the three states of `note_buttons.rs` (0.0128, a La).
pub const AMPLITUDE_FLOOR: f64 = 0.003;
/// The most the sound may have at a half or a third of the fundamental's
/// frequency, as a share of the fundamental, in any window. The most seen
/// in those 131 notes is 0.025 (a Mi read from key 79); a note an octave
/// low shows at least 0.53 (its own fundamental against its second
/// harmonic, see `FUNDAMENTAL_SHARE`).
pub const BELOW_SHARE: f64 = 0.25;

/// The mean frequency of the fundamental of `x`, in hertz, between samples
/// `from` and `to`, starting from `near` (right within 100 cents). The phase
/// of the fundamental is followed from window to window, each of 12 periods
/// and two periods after the last, so that between two windows it can turn
/// by no more than a small part of a circle and no whole turn can be
/// missed, however long the note; the turns are added up and divided by the
/// time. The note must sound in every window: a window in which the
/// fundamental's amplitude is below `AMPLITUDE_FLOOR` (the note has stopped
/// or gone elsewhere), or in which the sound a half or a third of the
/// fundamental's frequency is more than `BELOW_SHARE` of it (the note has
/// dropped an octave or more, leaving a harmonic on the pitch asked), fails
/// the measure, with the time of that window.
pub fn mean_frequency(
    x: &[f32],
    near: f64,
    from: usize,
    to: usize,
) -> Result<(f64, Windows), String> {
    let x = &x[..to];
    let turn = 2.0 * std::f64::consts::PI;
    let len = (12.0 * RATE / near) as usize;
    let hop = ((2.0 * RATE / near) as usize).max(1);
    if from + len + hop > x.len() {
        return Err(format!("too short to measure at {near:.3} Hz"));
    }
    let mut seen = Windows {
        least_amplitude: f64::INFINITY,
        most_below: 0.0,
    };
    let mut window = |at: usize| -> Result<f64, String> {
        let (amplitude, phase) = component(&x[at..at + len], at, near);
        let seconds = at as f64 / RATE;
        if amplitude < AMPLITUDE_FLOOR {
            return Err(format!("falls silent at {near:.3} Hz {seconds:.3} s after its start: amplitude {amplitude:.5}, floor {AMPLITUDE_FLOOR}"));
        }
        let below = [2.0, 3.0]
            .map(|n| component(&x[at..at + len], at, near / n).0 / amplitude)
            .into_iter()
            .fold(0.0, f64::max);
        if below > BELOW_SHARE {
            return Err(format!("drops below {near:.3} Hz {seconds:.3} s after its start: {below:.2} of the fundamental sounds a half or a third of its frequency"));
        }
        seen.least_amplitude = seen.least_amplitude.min(amplitude);
        seen.most_below = seen.most_below.max(below);
        Ok(phase)
    };
    let mut at = from;
    let mut last = window(at)?;
    let mut turned = 0.0;
    while at + hop + len <= x.len() {
        at += hop;
        let phase = window(at)?;
        let step = phase - last;
        turned += step - (step / turn).round() * turn;
        last = phase;
    }
    Ok((near + turned / (turn * (at - from) as f64 / RATE), seen))
}

/// The check every test of a held note's pitch makes: `x`, a note held from
/// its first sample, sounds from `MEASURED_FROM` to its end (its level is at
/// least `LEVEL_FLOOR`, and its fundamental stays above `AMPLITUDE_FLOOR`
/// in every window of the measure, with nothing sounding an octave or more
/// below it); its pitch, measured without regard to the pitch asked
/// (`coarse_pitch`), lies within 100 cents of `kernel_hz`; and its mean
/// frequency (`mean_frequency`) lies within `limit` cents of `kernel_hz`.
/// Returns that error in cents, or why the check fails.
pub fn sung_error_cents(x: &[f32], kernel_hz: f64, limit: f64) -> Result<f64, String> {
    sung_error_between(x, kernel_hz, MEASURED_FROM, x.len() as f64 / RATE, limit)
}

/// The same check on `x` between `from` and `to` seconds.
pub fn sung_error_between(
    x: &[f32],
    kernel_hz: f64,
    from: f64,
    to: f64,
    limit: f64,
) -> Result<f64, String> {
    let (from, to) = ((from * RATE) as usize, ((to * RATE) as usize).min(x.len()));
    if to <= from || level(&x[from..to]) < LEVEL_FLOOR {
        return Err(format!(
            "silent: level {:.5}, floor {LEVEL_FLOOR}",
            level(&x[from.min(to)..to])
        ));
    }
    let coarse = coarse_pitch(&x[..to], kernel_hz, from)?;
    if cents(coarse, kernel_hz).abs() > 100.0 {
        return Err(format!(
            "sung near {coarse:.3} Hz, {:+.0} cents from {kernel_hz:.3} Hz",
            cents(coarse, kernel_hz)
        ));
    }
    let error = cents(mean_frequency(x, coarse, from, to)?.0, kernel_hz);
    if error.abs() > limit {
        return Err(format!("sung {error:+.3} cents from {kernel_hz:.3} Hz"));
    }
    Ok(error)
}

pub fn render(singer: &mut StatedSinger, seconds: f64) -> Vec<f32> {
    let mut out = vec![0.0; (seconds * RATE) as usize];
    for block in out.chunks_mut(192) {
        singer.render(block);
    }
    out
}

pub fn level(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
