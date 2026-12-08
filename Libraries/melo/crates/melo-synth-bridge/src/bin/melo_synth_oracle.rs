// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The Rust oracle for the MeloPresto Synth C ABI conformance check: renders the
//! canonical reference script through the Rust adapter directly (no FFI) and
//! writes the interleaved stereo `f32` output plus an FNV-1a-64 digest. The
//! C++ harness (`hosts/vst3/harness/`) renders the same script through the C
//! ABI; `tools/test_melo_synth_vst3.sh` requires the two outputs to be
//! byte-identical.
//!
//! Usage: `melo_synth_oracle <melo_sound_library.json> <out.f32>` (reads the
//! library text the plug-in bundle carries, writes the output file, prints
//! `frames=<n> digest=<hex>` on stdout). The script is the shared
//! [`melo_synth_bridge::melo_synth::reference_script`].

use melo_synth_bridge::melo_synth::reference_script::{
    reference_script, REFERENCE_BLOCK, REFERENCE_FRAMES, REFERENCE_SAMPLE_RATE,
};
use melo_synth_bridge::melo_synth::{MeloSynth, Vst3Synth};
use std::io::Write;

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn main() {
    const USAGE: &str = "usage: melo_synth_oracle <melo_sound_library.json> <out.f32>";
    let library_path = std::env::args().nth(1).expect(USAGE);
    let out_path = std::env::args().nth(2).expect(USAGE);
    let library = std::fs::read_to_string(&library_path).expect("read the library file");
    let mut synth = Vst3Synth::new(MeloSynth::new(&library, false).expect("adapter"));
    synth
        .prepare(REFERENCE_SAMPLE_RATE, REFERENCE_BLOCK as u32)
        .expect("prepare");
    let script = reference_script();
    let mut bytes: Vec<u8> = Vec::with_capacity(REFERENCE_FRAMES * 8);
    let mut l = vec![0.0f32; REFERENCE_BLOCK];
    let mut r = vec![0.0f32; REFERENCE_BLOCK];
    let mut pos = 0usize;
    while pos < REFERENCE_FRAMES {
        let n = REFERENCE_BLOCK.min(REFERENCE_FRAMES - pos);
        let events: Vec<_> = script
            .iter()
            .filter(|e| (e.sample_offset as usize) >= pos && (e.sample_offset as usize) < pos + n)
            .map(|e| {
                let mut e = *e;
                e.sample_offset -= pos as u32;
                e
            })
            .collect();
        synth.process(&events, &mut l, &mut r, n).expect("process");
        for i in 0..n {
            bytes.extend_from_slice(&l[i].to_le_bytes());
            bytes.extend_from_slice(&r[i].to_le_bytes());
        }
        pos += n;
    }
    std::fs::File::create(&out_path)
        .and_then(|mut f| f.write_all(&bytes))
        .expect("write output");
    println!(
        "frames={} digest={:016x}",
        REFERENCE_FRAMES,
        fnv1a64(&bytes)
    );
}
