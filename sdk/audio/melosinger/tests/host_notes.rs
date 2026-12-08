// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! A host note (VST3 NoteOn) is sung at the pitch of its key and its tuning:
//! key `k` with a tuning of `t` cents sounds at 440·2^((k−69)/12 + t/1200)
//! hertz, anywhere from `LOWEST_HZ` to `HIGHEST_HZ`. A pitch outside that
//! range is refused and silent. The syllable comes from the note's identity
//! (`melo.note.nGen`), else from the fallback syllable.
//!
//! The pitch is measured without being told what to expect (`sung_hz`), so a
//! note sung at another key or in another octave fails; the first test holds
//! the measure itself to wrong tones.
use melosinger::{Singer, HIGHEST_HZ, LOWEST_HZ};

const RATE: f64 = 48000.0;
const MIN_NGEN: i32 = -17;
const SPAN: f64 = 34.0;

/// The pitch a host asks for, written out here and not taken from the core.
fn asked_hz(key: i32, tuning: f64) -> f64 {
    440.0 * 2f64.powf(f64::from(key - 69) / 12.0 + tuning / 1200.0)
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (a / b).log2()
}

fn render(s: &mut Singer, seconds: f64) -> Vec<f32> {
    (0..(seconds * RATE) as usize).map(|_| s.sample()).collect()
}

/// A note as MeloPresto Score sends it: NoteOn with its key and tuning, and
/// its identity in the same sample.
fn host_note(s: &mut Singer, id: i32, key: i32, tuning: f64, g: i32) {
    s.on(id, key, tuning, 0.7);
    s.identity(id, f64::from(g - MIN_NGEN) / SPAN);
}

/// How alike `x` is to itself `lag` samples later, over `len` samples from
/// `from`: 1 when it repeats exactly.
fn alike(x: &[f32], from: usize, len: usize, lag: usize) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for i in from..from + len {
        let (a, b) = (f64::from(x[i]), f64::from(x[i + lag]));
        ab += a * b;
        aa += a * a;
        bb += b * b;
    }
    if aa == 0.0 || bb == 0.0 {
        0.0
    } else {
        ab / (aa * bb).sqrt()
    }
}

/// The lag of the peak of `alike` nearest `lag`, between samples, by the
/// parabola through it and its two neighbours.
fn peak(x: &[f32], from: usize, len: usize, lag: usize) -> f64 {
    let (a, b, c) = (
        alike(x, from, len, lag - 1),
        alike(x, from, len, lag),
        alike(x, from, len, lag + 1),
    );
    let bend = a - 2.0 * b + c;
    if bend == 0.0 {
        lag as f64
    } else {
        lag as f64 + 0.5 * (a - c) / bend
    }
}

/// The pitch of `x` in hertz from sample `from` on, with no pitch expected:
/// the shortest time after which the sound repeats, between 25 Hz and 4000
/// Hz. A longer time at which it repeats as well is a whole number of
/// periods; a shorter one does not exist. The period is then measured over
/// 2, 4, 8 and more periods, up to 100 ms, each step finding the peak within
/// a quarter period of where the last one puts it.
fn sung_hz(x: &[f32], from: usize) -> Result<f64, String> {
    const LEN: usize = 9600;
    const SHORTEST: usize = 12;
    const LONGEST: usize = 1920;
    let table: Vec<f64> = (SHORTEST - 1..=LONGEST + 1)
        .map(|lag| alike(x, from, LEN, lag))
        .collect();
    let best = table[1..table.len() - 1]
        .iter()
        .fold(f64::MIN, |m, v| m.max(*v));
    if best < 0.8 {
        return Err(format!("nothing repeats (best likeness {best:.3})"));
    }
    let first = (1..table.len() - 1)
        .find(|&i| table[i] >= best - 0.05 && table[i] >= table[i - 1] && table[i] >= table[i + 1])
        .ok_or("no period found")?;
    let mut period = peak(x, from, LEN, first + SHORTEST - 1);
    let mut cycles = 1usize;
    while period * (cycles * 2) as f64 <= 4800.0 {
        cycles *= 2;
        let centre = (period * cycles as f64).round() as usize;
        let reach = ((period / 4.0) as usize).max(1);
        let lag = (centre - reach..=centre + reach)
            .max_by(|a, b| alike(x, from, LEN, *a).total_cmp(&alike(x, from, LEN, *b)))
            .unwrap();
        period = peak(x, from, LEN, lag) / cycles as f64;
    }
    Ok(RATE / period)
}

/// Twelve harmonics of `hz`, falling off as a voice's do.
fn tone(hz: f64, seconds: f64) -> Vec<f32> {
    (0..(seconds * RATE) as usize)
        .map(|n| {
            (1..=12)
                .filter(|h| f64::from(*h) * hz < RATE / 2.0)
                .map(|h| {
                    let w = 2.0 * std::f64::consts::PI * f64::from(h) * hz * n as f64 / RATE;
                    (w + f64::from(h)).sin() / f64::from(h)
                })
                .sum::<f64>() as f32
                * 0.2
        })
        .collect()
}

#[test]
fn the_pitch_measure_tells_a_wrong_pitch() {
    for hz in [32.7, 98.0, 343.407, 798.156, 1567.98, 2637.0] {
        let sung = sung_hz(&tone(hz, 1.0), 9600).unwrap();
        assert!(cents(sung, hz).abs() < 0.05, "{hz} Hz measured {sung}");
        // An octave either way, a neighbouring key and 3 cents off are told.
        for wrong in [0.5, 2.0, 2f64.powf(1.0 / 12.0), 2f64.powf(3.0 / 1200.0)] {
            if hz * wrong > 4000.0 || hz * wrong < 25.0 {
                continue;
            }
            let sung = sung_hz(&tone(hz * wrong, 1.0), 9600).unwrap();
            assert!(
                (cents(sung, hz) - 1200.0 * wrong.log2()).abs() < 0.05,
                "{hz} Hz times {wrong} measured {sung}"
            );
        }
    }
    assert!(sung_hz(&vec![0.0; 48000], 9600).is_err());
}

/// The notes the tests sing: key, tuning in cents, note-class.
const NOTES: [(i32, f64, i32); 7] = [
    // Below the recorded range: key 43 (98.0 Hz), sung "So".
    (43, 0.0, -1),
    // Above it: key 91 (1568 Hz), sung "So".
    (91, 0.0, -1),
    // A tuning offset inside the recorded range, as MeloPresto Score sends
    // for a staff in 31-edo (equal division of the octave into 31 steps):
    // key 65 lowered 29.1 cents (343.4 Hz), sung "Fa".
    (65, -29.1, -3),
    // The lowest and highest keys that 12-edo at A = 440 Hz puts in reach.
    (24, 0.0, -2),
    (99, 0.0, 4),
    // Offsets that take a key of the recorded range past its edge.
    (79, 31.0, -1),
    (60, -50.0, -2),
];

#[test]
fn a_host_note_sounds_at_the_pitch_of_its_key_and_tuning() {
    for (key, tuning, g) in NOTES {
        let asked = asked_hz(key, tuning);
        let mut s = Singer::new(RATE);
        host_note(&mut s, 1, key, tuning, g);
        let x = render(&mut s, 1.2);
        assert_eq!(s.rejected, 0, "key {key} tuning {tuning} was refused");
        let sung = sung_hz(&x, 19200).unwrap_or_else(|e| panic!("key {key} tuning {tuning}: {e}"));
        let error = cents(sung, asked);
        eprintln!(
            "HOST NOTE key {key} tuning {tuning:+.1}: asked {asked:.3} Hz, sung {sung:.3} Hz, {error:+.3} cent"
        );
        assert!(
            error.abs() < 1.0,
            "key {key} tuning {tuning}: asked {asked} Hz, sung {sung} Hz"
        );
        // NoteOff ends it.
        s.off(1, key);
        let tail = render(&mut s, 0.3);
        assert!(tail[tail.len() - 100..].iter().all(|v| *v == 0.0));
    }
}

#[test]
fn a_host_note_is_the_any_pitch_reading_of_the_same_pitch() {
    // The same note asked in hertz with its note-class; only the rounding of
    // hertz to cents may differ.
    for (key, tuning, g) in NOTES {
        let mut a = Singer::new(RATE);
        host_note(&mut a, 1, key, tuning, g);
        let mut b = Singer::new(RATE);
        b.on_pitch(1, asked_hz(key, tuning), g, 0.7).unwrap();
        let (x, y) = (render(&mut a, 0.6), render(&mut b, 0.6));
        let worst = x
            .iter()
            .zip(&y)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f32::max);
        assert!(x.iter().any(|v| v.abs() > 0.01), "key {key} is silent");
        assert!(worst < 1e-4, "key {key} tuning {tuning}: worst {worst}");
    }
}

#[test]
fn a_host_note_without_an_identity_sings_the_fallback_syllable() {
    for (key, tuning, _) in NOTES {
        let mut a = Singer::new(RATE);
        a.fallback = 3;
        a.on(1, key, tuning, 0.7);
        let mut b = Singer::new(RATE);
        b.on_pitch(1, asked_hz(key, tuning), 3, 0.7).unwrap();
        let (x, y) = (render(&mut a, 0.4), render(&mut b, 0.4));
        let worst = x
            .iter()
            .zip(&y)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f32::max);
        assert!(x.iter().any(|v| v.abs() > 0.01), "key {key} is silent");
        assert!(worst < 1e-4, "key {key} tuning {tuning}: worst {worst}");
    }
}

#[test]
fn a_host_note_outside_the_reachable_range_is_refused_and_silent() {
    // 12-edo at A = 440 Hz puts key 24 (32.703 Hz) just inside `LOWEST_HZ`
    // and key 100 (2637.020 Hz) just outside `HIGHEST_HZ`.
    assert!(asked_hz(24, 0.0) > LOWEST_HZ && asked_hz(23, 0.0) < LOWEST_HZ);
    assert!(asked_hz(99, 0.0) < HIGHEST_HZ && asked_hz(100, 0.0) > HIGHEST_HZ);
    let mut s = Singer::new(RATE);
    let refused = [
        (23, 0.0),
        (24, -0.2),
        (12, 0.0),
        (0, 0.0),
        (100, 0.0),
        (99, 100.0),
        (112, 0.0),
        (127, 0.0),
        (64, f64::NAN),
        (64, f64::INFINITY),
        (64, -1.0e9),
    ];
    for (i, (key, tuning)) in refused.iter().enumerate() {
        host_note(&mut s, i as i32 + 1, *key, *tuning, -2);
    }
    assert_eq!(s.rejected, refused.len() as u64);
    assert!(render(&mut s, 0.3).iter().all(|v| *v == 0.0));
    // A refused note is not sung at another pitch or in another octave: the
    // same ids sing when asked a pitch in reach, each at its own pitch.
    for (id, key, tuning) in [(1, 24, 0.0), (5, 100, -0.05)] {
        let mut s = Singer::new(RATE);
        host_note(&mut s, id, key, tuning, -2);
        assert_eq!(s.rejected, 0);
        let x = render(&mut s, 1.2);
        let sung = sung_hz(&x, 19200).unwrap();
        assert!(
            cents(sung, asked_hz(key, tuning)).abs() < 1.0,
            "{key}: {sung}"
        );
    }
}

#[test]
fn a_host_note_without_an_id_ends_at_the_note_off_of_its_key() {
    // A host that numbers no notes sends id -1; NoteOff then names the key.
    let mut s = Singer::new(RATE);
    s.on(-1, 43, 0.0, 0.7);
    s.on(-1, 65, -29.1, 0.7);
    s.on(-1, 91, 0.0, 0.7);
    assert_eq!(s.rejected, 0);
    assert!(render(&mut s, 0.4).iter().any(|v| v.abs() > 0.01));
    s.off(-1, 43);
    s.off(-1, 65);
    render(&mut s, 0.3);
    // Key 91 still sounds, alone, at its own pitch.
    let x = render(&mut s, 0.6);
    let sung = sung_hz(&x, 4800).unwrap();
    assert!(cents(sung, asked_hz(91, 0.0)).abs() < 1.0, "{sung}");
    s.off(-1, 91);
    let tail = render(&mut s, 0.3);
    assert!(tail[tail.len() - 100..].iter().all(|v| *v == 0.0));
}

#[test]
fn a_note_on_of_velocity_zero_ends_a_host_note_at_any_pitch() {
    for (key, tuning, g) in NOTES {
        let mut s = Singer::new(RATE);
        host_note(&mut s, 1, key, tuning, g);
        assert!(render(&mut s, 0.3).iter().any(|v| v.abs() > 0.01));
        s.on(1, key, tuning, 0.0);
        let tail = render(&mut s, 0.3);
        assert_eq!(s.rejected, 0);
        assert!(tail[tail.len() - 100..].iter().all(|v| *v == 0.0), "{key}");
    }
}
