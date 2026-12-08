// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Render the demo phrase to a WAV file so it can be played by **double-clicking** —
//! no command line, no audio device, no toolchain on the listener's side.
//!
//! This is the *same* test oscillator the cpal desktop host in
//! `melo-synth-bridge` runs (`KERN-015`); it simply writes the samples to
//! a file instead of streaming them to a speaker. It also doubles
//! as the "render a fixed musical example to a reference WAV" golden-output artifact
//! described in `Libraries.md` §5.4.

use melo_test_oscillator::{Synth, Waveform};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

const SR: u32 = 48_000;

/// Advance the synth for `secs` seconds, appending mono samples to `out`.
fn render(synth: &mut Synth, secs: f32, out: &mut Vec<f32>) {
    let n = (secs * SR as f32) as usize;
    for _ in 0..n {
        out.push(synth.tick(SR as f32));
    }
}

fn main() {
    let mut synth = Synth::new();
    synth.set_waveform(Waveform::Triangle);

    // NOTE: placeholder Hz at the audio boundary; real pitch comes from dt-tuning later.
    let arp = [261.63_f32, 329.63, 392.00, 523.25]; // Do  Mi  So  Do'
    let mut samples: Vec<f32> = Vec::new();

    // Do–Mi–So–Do' arpeggio.
    for &f in &arp {
        synth.note_on(f, 0.9);
        render(&mut synth, 0.32, &mut samples);
        synth.note_off_freq(f);
        render(&mut synth, 0.06, &mut samples);
    }
    // Do-major triad, then let it ring out.
    for &f in &arp[..3] {
        synth.note_on(f, 0.7);
    }
    render(&mut synth, 1.2, &mut samples);
    synth.all_notes_off();
    render(&mut synth, 0.8, &mut samples);

    let path = Path::new("dt_synth_demo.wav");
    write_wav_mono16(path, SR, &samples).expect("failed to write WAV");
    println!(
        "wrote {} — {} samples, {:.2}s",
        path.display(),
        samples.len(),
        samples.len() as f32 / SR as f32
    );
}

/// Minimal 16-bit PCM mono WAV writer (no dependencies).
fn write_wav_mono16(path: &Path, sr: u32, samples: &[f32]) -> std::io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    let data_bytes = (samples.len() as u32) * 2; // 2 bytes per mono sample
    let byte_rate = sr * 2;

    // RIFF / WAVE header
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data_bytes).to_le_bytes())?;
    w.write_all(b"WAVE")?;
    // fmt  chunk
    w.write_all(b"fmt ")?;
    w.write_all(&16u32.to_le_bytes())?; // PCM fmt chunk size
    w.write_all(&1u16.to_le_bytes())?; // audio format = PCM
    w.write_all(&1u16.to_le_bytes())?; // channels = 1 (mono)
    w.write_all(&sr.to_le_bytes())?;
    w.write_all(&byte_rate.to_le_bytes())?;
    w.write_all(&2u16.to_le_bytes())?; // block align
    w.write_all(&16u16.to_le_bytes())?; // bits per sample
                                        // data chunk
    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    for &s in samples {
        let clamped = if s > 1.0 {
            1.0
        } else if s < -1.0 {
            -1.0
        } else {
            s
        };
        let v = (clamped * 32767.0) as i16;
        w.write_all(&v.to_le_bytes())?;
    }
    w.flush()
}
