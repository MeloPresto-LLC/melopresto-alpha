// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Renders what MeloSinger sings outside the recorded range, for listening:
//! `cargo run --release --offline --example range_audition -- /absolute/new-directory LABEL`.
//! Five files named `LABEL_...wav`: a rising line of the naturals Do₋₃ to
//! Ti₋₁, a rising line Do₂ to Mi₃, and one tune two octaves below the
//! recorded range, one octave below it, and with its highest note at Mi₃;
//! and under `singles/` each note of the two lines alone. 48 kHz, 16 bits,
//! one channel, every file at the same gain. The pitches are MeloPresto
//! Jammer's default: Reference Pitch 293.660004 Hz at Re₀, 12-edo (equal
//! division of the octave into 12 steps). To hear a switch the other way
//! (`CONSONANTS_AT_RECORDED_LENGTH`, `LOW_PASS_ABOVE_THE_RECORDED_RANGE`),
//! change its constant in `src/lib.rs` and render again under another label;
//! `LABEL_render.tsv` records the two switches beside each file's peak.
use melosinger::{Singer, CONSONANTS_AT_RECORDED_LENGTH, LOW_PASS_ABOVE_THE_RECORDED_RANGE};
use std::io::Write;

const RATE: f64 = 48000.0;
/// One output gain for every render, so loudness compares fairly.
const GAIN: f32 = 1.8;
const RE0: f64 = 293.660004;
/// The naturals, rising within an octave: (name, nGen, cents above Do).
const NATURALS: [(&str, i32, f64); 7] = [
    ("Do", -2, 0.0),
    ("Re", 0, 200.0),
    ("Mi", 2, 400.0),
    ("Fa", -3, 500.0),
    ("So", -1, 700.0),
    ("La", 1, 900.0),
    ("Ti", 3, 1100.0),
];

fn do0() -> f64 {
    RE0 * 2f64.powf(-200.0 / 1200.0)
}
fn subscript(n: i32) -> String {
    let digits = ['₀', '₁', '₂', '₃'];
    let mut s = String::new();
    if n < 0 {
        s.push('₋');
    }
    s.push(digits[n.unsigned_abs() as usize]);
    s
}
fn note(name: &str, g: i32, c: f64, octave: i32) -> (String, i32, f64) {
    (
        format!("{name}{}", subscript(octave)),
        g,
        do0() * 2f64.powf((c + 1200.0 * f64::from(octave)) / 1200.0),
    )
}
/// Do₋₃ to Ti₋₁, rising.
fn low_line() -> Vec<(String, i32, f64)> {
    (-3..=-1)
        .flat_map(|octave| {
            NATURALS
                .iter()
                .map(move |(name, g, c)| note(name, *g, *c, octave))
        })
        .collect()
}
/// Do₂ to Mi₃, rising.
fn high_line() -> Vec<(String, i32, f64)> {
    NATURALS
        .iter()
        .map(|(name, g, c)| note(name, *g, *c, 2))
        .chain(
            NATURALS
                .iter()
                .take(3)
                .map(|(name, g, c)| note(name, *g, *c, 3)),
        )
        .collect()
}

struct Score {
    /// (onset seconds, length seconds, nGen, hertz)
    notes: Vec<(f64, f64, i32, f64)>,
    seconds: f64,
}

fn render(score: &Score, refused: &mut Vec<String>) -> Vec<f32> {
    let mut s = Singer::new(RATE);
    let frames = (score.seconds * RATE) as usize;
    let mut events: Vec<(usize, bool, usize)> = Vec::new();
    for (i, n) in score.notes.iter().enumerate() {
        events.push(((n.0 * RATE).round() as usize, true, i));
        events.push((((n.0 + n.1) * RATE).round() as usize, false, i));
    }
    events.sort_by_key(|e| (e.0, e.1));
    let mut next = 0;
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        while next < events.len() && events[next].0 <= f {
            let (_, on, i) = events[next];
            let (_, _, g, hz) = score.notes[i];
            if on {
                if let Err(r) = s.on_pitch(i as i32, hz, g, 0.7) {
                    refused.push(format!("{hz:.2} Hz {r:?}"));
                }
            } else {
                s.off(i as i32, 0);
            }
            next += 1;
        }
        out.push(s.sample() * GAIN);
    }
    out
}

fn write_wav(path: &std::path::Path, x: &[f32]) -> f32 {
    let peak = x.iter().fold(0.0f32, |p, v| p.max(v.abs()));
    assert!(
        peak < 0.7079,
        "peak {peak} at or above -3 dB in {}",
        path.display()
    );
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let data = (x.len() * 2) as u32;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&48000u32.to_le_bytes()).unwrap();
    f.write_all(&96000u32.to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for v in x {
        f.write_all(&((v * 32767.0).round() as i16).to_le_bytes())
            .unwrap();
    }
    peak
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(args.get(1).expect("output directory"));
    let label = args.get(2).expect("label").as_str();
    std::fs::create_dir_all(out.join("singles")).unwrap();
    let mut log = format!(
        "switches\tCONSONANTS_AT_RECORDED_LENGTH={CONSONANTS_AT_RECORDED_LENGTH}\tLOW_PASS_ABOVE_THE_RECORDED_RANGE={LOW_PASS_ABOVE_THE_RECORDED_RANGE}\n"
    );
    for (name, g, hz) in low_line().into_iter().chain(high_line()) {
        let score = Score {
            notes: vec![(0.0, 1.55, g, hz)],
            seconds: 1.7,
        };
        let mut refused = Vec::new();
        let x = render(&score, &mut refused);
        write_wav(&out.join(format!("singles/{label}_{name}.wav")), &x);
        log += &format!(
            "single\t{label}\t{name}\t{g}\t{hz:.6}\t{}\n",
            refused.join(";")
        );
    }
    let mut scores: Vec<(String, Score)> = Vec::new();
    for (name, line) in [
        ("i_line_Do-3_to_Ti-1", low_line()),
        ("ii_line_Do2_to_Mi3", high_line()),
    ] {
        let n = line.len();
        scores.push((
            name.into(),
            Score {
                notes: line
                    .iter()
                    .enumerate()
                    .map(|(i, (_, g, hz))| (i as f64 * 0.8, 0.75, *g, *hz))
                    .collect(),
                seconds: n as f64 * 0.8 + 0.6,
            },
        ));
    }
    // One tune of five naturals (the index into NATURALS, and beats).
    let tune: [(usize, f64); 30] = [
        (2, 1.0),
        (2, 1.0),
        (3, 1.0),
        (4, 1.0),
        (4, 1.0),
        (3, 1.0),
        (2, 1.0),
        (1, 1.0),
        (0, 1.0),
        (0, 1.0),
        (1, 1.0),
        (2, 1.0),
        (2, 1.5),
        (1, 0.5),
        (1, 2.0),
        (2, 1.0),
        (2, 1.0),
        (3, 1.0),
        (4, 1.0),
        (4, 1.0),
        (3, 1.0),
        (2, 1.0),
        (1, 1.0),
        (0, 1.0),
        (0, 1.0),
        (1, 1.0),
        (2, 1.0),
        (1, 1.5),
        (0, 0.5),
        (0, 2.0),
    ];
    for (register, shift) in [
        ("iii_tune_two_octaves_down", -2400.0),
        ("iv_tune_one_octave_down", -1200.0),
        ("v_tune_highest_to_Mi3", 3300.0),
    ] {
        let beat = 0.45;
        let mut at = 0.0;
        let mut notes = Vec::new();
        for (n, beats) in tune {
            let (_, g, c) = NATURALS[n];
            notes.push((
                at,
                beat * beats * 0.95,
                g,
                do0() * 2f64.powf((c + shift) / 1200.0),
            ));
            at += beat * beats;
        }
        scores.push((
            register.into(),
            Score {
                notes,
                seconds: at + 0.6,
            },
        ));
    }
    for (name, score) in scores {
        let mut refused = Vec::new();
        let x = render(&score, &mut refused);
        let peak = write_wav(&out.join(format!("{label}_{name}.wav")), &x);
        log += &format!(
            "audition\t{label}\t{name}\tpeak_dbfs={:.2}\trefused={}\t{}\n",
            20.0 * peak.log10(),
            refused.len(),
            refused.join(";")
        );
    }
    std::fs::write(out.join(format!("{label}_render.tsv")), log).unwrap();
}
