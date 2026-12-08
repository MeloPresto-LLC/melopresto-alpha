// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The test oscillator renders the same samples it rendered as `dt_synth::Synth`
//! inside the Kernel: one event script per waveform, hashed bit for bit
//! (FNV-1a over each sample's little-endian bits). The hashes were taken from
//! `dt_synth::Synth` before the move.

use melo_test_oscillator::{Synth, Waveform};

#[test]
fn every_waveform_renders_the_samples_it_rendered_in_the_kernel() {
    let expected = [
        (Waveform::Sine, 0xf1e7_3afb_5ba9_97cd_u64),
        (Waveform::Triangle, 0xa378_751e_2a97_535d),
        (Waveform::Saw, 0x1251_ac8b_e9ea_221b),
        (Waveform::Square, 0x4e84_59a8_f54c_f90d),
    ];
    for (shape, want) in expected {
        let mut synth = Synth::new();
        synth.set_waveform(shape);
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut heard = false;
        for frame in 0..4_800 {
            match frame {
                0 => {
                    synth.note_on(261.63, 0.9);
                }
                600 => {
                    synth.note_on(392.0, 0.7);
                }
                1_800 => synth.note_off_freq(261.63),
                3_000 => synth.all_notes_off(),
                _ => {}
            }
            let sample = synth.tick(48_000.0);
            heard |= sample != 0.0;
            for byte in sample.to_bits().to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }
        assert!(heard, "{shape:?} rendered only silence");
        assert_eq!(hash, want, "{shape:?}");
    }
}
