// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Renders the any-pitch probes that `verify_pitch.py` measures:
//! `cargo run --release --offline --example pitch_probe -- /absolute/new-directory`.
//! Held notes at offsets from prepared keys, and held notes glided 108 cents
//! up and back across a crossover. Writes 48 kHz mono WAV and `manifest.tsv`.
use melosinger::Singer;
use std::io::Write;

const RATE: f64 = 48000.0;

/// One syllable per vowel family and per consonant, at an inner key.
const SYLLABLES: [(&str, i32, i32); 10] = [
    ("Do", -2, 61),
    ("Re", 0, 63),
    ("Mi", 2, 66),
    ("Fa", -3, 68),
    ("So", -1, 70),
    ("La", 1, 72),
    ("Ti", 3, 74),
    ("Du", -16, 76),
    ("My", 9, 77),
    ("Mw", 16, 65),
];
const OFFSETS: [f64; 8] = [0.0, -100.0, -50.0, -0.0281, 0.0281, 31.0, 50.0, 100.0];

fn hz_of(cents: f64) -> f64 {
    440.0 * 2f64.powf((cents - 6900.0) / 1200.0)
}

fn write_wav(path: &std::path::Path, x: &[f32]) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let data = (x.len() * 4) as u32;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    // IEEE float, mono, 48 kHz, 4 bytes per frame, 32 bits.
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&3u16.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&48000u32.to_le_bytes()).unwrap();
    f.write_all(&192000u32.to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&32u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for v in x {
        f.write_all(&v.to_le_bytes()).unwrap();
    }
}

/// The asked glide, in cents from the starting key, at sample `i`.
fn glide(i: usize) -> f64 {
    let t = i as f64 / RATE;
    let up = ((t - 0.3) / 0.4).clamp(0.0, 1.0);
    let down = ((t - 1.2) / 0.4).clamp(0.0, 1.0);
    108.0 * (up - down)
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("output directory"));
    std::fs::create_dir_all(&out).unwrap();
    let mut manifest = String::from("file\tkind\tsyllable\tkey\toffset_cents\tasked_hz\n");
    let mut probes: Vec<(&str, i32, i32, f64)> = Vec::new();
    for (name, g, key) in SYLLABLES {
        for offset in OFFSETS {
            probes.push((name, g, key, offset));
        }
    }
    // The edges: key 60 read 50 cents low, key 79 read 50 cents high.
    for (name, g, _) in SYLLABLES.iter().take(3) {
        probes.push((name, *g, 60, -50.0));
        probes.push((name, *g, 79, 50.0));
    }
    for (name, g, key, offset) in probes {
        let hz = hz_of(f64::from(key) * 100.0 + offset);
        let mut s = Singer::new(RATE);
        s.on_pitch(1, hz, g, 0.7).unwrap();
        let x: Vec<f32> = (0..(1.2 * RATE) as usize).map(|_| s.sample()).collect();
        let file = format!("held_{name}_{key}_{offset:+}.wav");
        write_wav(&out.join(&file), &x);
        manifest += &format!("{file}\theld\t{name}\t{key}\t{offset}\t{hz}\n");
    }
    for (name, g, _) in SYLLABLES {
        let key = 64;
        let mut s = Singer::new(RATE);
        s.on_pitch(1, hz_of(6400.0), g, 0.7).unwrap();
        let x: Vec<f32> = (0..(2.0 * RATE) as usize)
            .map(|i| {
                s.set_pitch(1, hz_of(6400.0 + glide(i))).unwrap();
                s.sample()
            })
            .collect();
        let file = format!("glide_{name}_{key}.wav");
        write_wav(&out.join(&file), &x);
        manifest += &format!("{file}\tglide\t{name}\t{key}\t108\t{}\n", hz_of(6400.0));
    }
    std::fs::write(out.join("manifest.tsv"), manifest).unwrap();
}
