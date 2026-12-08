// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Under MeloPresto Jammer's default state every note from Do₀ to So₁, of
//! every note-class, is sung exactly as MeloSinger sang it before the two
//! switches for singing far outside the recorded range existed. The default
//! Reference Pitch (293.660004 Hz) puts each of these notes 0.028 cent below
//! a prepared key, so Do₀ lies just below key 60: these are the most-played
//! notes of the instrument, and none of them may take the new consonant
//! reading or the low-pass.
//!
//! The digests were recorded from commit dfbc867b (`main` before the
//! switches): that commit's `sdk/audio/melosinger/src/lib.rs` was put in
//! place of this one's, and from `sdk/audio/melosinger`
//! `MELOSINGER_RECORD=<directory> cargo test --offline -p melosinger-support --test default_state_recorded_range`
//! was run. That run ignores `EXPECTED` and writes `digests.txt`, whose
//! lines are `EXPECTED` below. They hold on macOS on Apple silicon only, as
//! those of the core's `tests/recorded_range.rs` do, because the output
//! limiter calls the platform's `tanhf`. On every platform each note is
//! held to the core singing that note-class at the Kernel's pitch.
mod common;
use common::*;
use melosinger::Singer;
use melosinger_support::DEFAULT_LEVEL;

/// Every place the Kernel's note table holds whose pitch under the default
/// state lies from Do₀ to So₁: its name, place and pitch, by pitch.
fn notes() -> Vec<(String, i32, i32, f64)> {
    let stated = default_state();
    let hz = |n_per: i32, n_gen: i32| {
        melo_api::note_frequency(n_per, n_gen, &stated, &syntonic())
            .unwrap()
            .frequency_hz
    };
    let place = |name: &str| {
        note_buttons()
            .into_iter()
            .find(|(label, _, _)| label == name)
            .map(|(_, p, g)| hz(p, g))
            .unwrap()
    };
    let (lowest, highest) = (place("Do₀"), place("So₁"));
    let expression = melo_api::ExpressionSnapshotDto {
        arousal: 0.0,
        blue_axis: 0.0,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    };
    let mut notes = Vec::new();
    for n_gen in -17..=17 {
        for n_per in -12..=12 {
            if melo_api::note_start_event(
                n_per,
                n_gen,
                0.7,
                &expression,
                &stated,
                &syntonic(),
                0,
                1,
            )
            .is_err()
            {
                continue;
            }
            let pitch = hz(n_per, n_gen);
            // A note-class that shares Do₀'s or So₁'s pitch is in, whatever
            // the last bit of its pitch.
            if (lowest * (1.0 - 1e-9)..=highest * (1.0 + 1e-9)).contains(&pitch) {
                let name = melo_api::note_name_display_label(n_per, n_gen, "melo-canonical-solfa")
                    .unwrap();
                notes.push((name, n_per, n_gen, pitch));
            }
        }
    }
    notes.sort_by(|a, b| a.3.total_cmp(&b.3).then(a.2.cmp(&b.2)));
    notes
}

/// The core singing note-class `n_gen` at `hz` for 0.45 s and through its release.
fn core_render(hz: f64, n_gen: i32) -> Vec<f32> {
    let mut core = Singer::new(RATE);
    core.on_pitch(0, hz, n_gen, 0.7).unwrap();
    let mut x: Vec<f32> = (0..(0.45 * RATE) as usize).map(|_| core.sample()).collect();
    core.off(0, 0);
    x.extend((0..(0.1 * RATE) as usize).map(|_| core.sample()));
    x
}

/// FNV-1a over the little-endian bytes of every sample.
fn digest(x: &[f32]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for v in x {
        for b in v.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// (note, FNV-1a digest of the core's render) recorded from commit dfbc867b.
const EXPECTED: &[(&str, u64)] = &[
    ("Ru₀", 0xe71b6b7c49d09e20),
    ("Do₀", 0x82d97e4a090e0733),
    ("Ty₀", 0xf44f0ecf358087ae),
    ("Ra₀", 0x1355259112411090),
    ("Di₀", 0x0fec53d175f54d17),
    ("Tw₀", 0x761142b1a4c1ba5b),
    ("Mu₀", 0x6a15d336ee641770),
    ("Re₀", 0xb9a966f0840e930f),
    ("Dy₀", 0x4ba8b577bbd272c0),
    ("Fu₀", 0x943127b233bbc3a3),
    ("Me₀", 0x0921749944fb5958),
    ("Ri₀", 0xee2acc3c98be7a94),
    ("Fe₀", 0xb12f032fd9485a94),
    ("Mi₀", 0x11268d210b8ab016),
    ("Ry₀", 0x15344900f6553e13),
    ("Su₀", 0x682b720d960f74c5),
    ("Fa₀", 0xee4af49d54f0aaf0),
    ("My₀", 0xcae3d89fb1a13a4b),
    ("Se₀", 0x0198846947b3cfc1),
    ("Fi₀", 0xbb6cd4a376afbac1),
    ("Mw₀", 0x3e9e01cab12bc876),
    ("Lu₀", 0x0c44ef82f4df3272),
    ("So₀", 0x3609f5327db86214),
    ("Fy₀", 0xba35c8e2c9e64ec1),
    ("Le₀", 0x7fb9634ffc40451e),
    ("Si₀", 0xe4fdc8676d110dad),
    ("Tu₀", 0x617e44bed796a28c),
    ("La₀", 0x84c464d48b24f30b),
    ("Sy₀", 0x074185b71941df09),
    ("Du₀", 0xef4ffb6c7c820514),
    ("Te₀", 0x32315bd691bf0b1f),
    ("Li₀", 0xd97986dec41102d5),
    ("De₀", 0xc063d2eb31806b7b),
    ("Ti₀", 0xdb0995685e6c4b75),
    ("Ly₀", 0x7014cda8f19767c9),
    ("Ru₁", 0x9a343e9b9a2895b6),
    ("Do₁", 0xeb9877783fd55901),
    ("Ty₁", 0x8c1adbe924b23c02),
    ("Ra₁", 0x1e4a009928a45a07),
    ("Di₁", 0x82829fdb6d11358b),
    ("Tw₁", 0xd41ad1644bfaa85d),
    ("Mu₁", 0xdd624820f055ab26),
    ("Re₁", 0x9743b8d9ea3ad991),
    ("Dy₁", 0xe09d62379d1dc754),
    ("Fu₁", 0x7c7eda18bee77d63),
    ("Me₁", 0x5a9a22d0aa0f6ed8),
    ("Ri₁", 0x524b9d12fff0a3e7),
    ("Fe₁", 0x954af4f041cc1708),
    ("Mi₁", 0xb6727d1dab176949),
    ("Ry₁", 0x68c2a31a608d23ad),
    ("Su₁", 0x9c343ef4047491a4),
    ("Fa₁", 0xe565bf7b3a67c4d0),
    ("My₁", 0xf901bb0e0216f9ba),
    ("Se₁", 0x48fc968b08e4ee81),
    ("Fi₁", 0x2e68d6b04d629db9),
    ("Mw₁", 0xb6862e821e02fd51),
    ("Lu₁", 0x25cfa5b650a4f23b),
    ("So₁", 0xe7f63f08a8feae41),
    ("Fy₁", 0x0e3104e99e6c6c32),
];

#[test]
fn from_do0_to_so1_every_note_is_sung_as_before_the_switches() {
    let record = std::env::var_os("MELOSINGER_RECORD").map(std::path::PathBuf::from);
    let notes = notes();
    // Do₀ and So₁ themselves, 0.028 cent below keys 60 and 79, and every
    // note-class between: 35 note-classes over 20 keys.
    assert!(notes.len() >= 50, "{} notes", notes.len());
    assert_eq!(
        notes
            .iter()
            .filter(|(name, ..)| name == "Do₀" || name == "So₁")
            .count(),
        2
    );
    let below_key = cents(notes[0].3, 261.625_565_300_598_6);
    assert!(
        (below_key + 0.0281).abs() < 0.001,
        "Do₀ lies {below_key} cents from key 60"
    );
    let mut lines = Vec::new();
    for (name, n_per, n_gen, hz) in &notes {
        let x = core_render(*hz, *n_gen);
        assert!(level(&x) > LEVEL_FLOOR, "{name} is silent");
        lines.push(format!("    (\"{name}\", 0x{:016x}),", digest(&x)));
        if record.is_some() {
            continue;
        }
        // Through the stated state, the same samples.
        let mut singer = singer();
        assert_eq!(singer.note_start(1, *n_per, *n_gen, 0.7), Ok(*hz), "{name}");
        let mut y = render(&mut singer, 0.45);
        singer.note_end(1).unwrap();
        y.extend(render(&mut singer, 0.1));
        for (i, (a, b)) in x.iter().zip(&y).enumerate() {
            assert_eq!(
                (a * DEFAULT_LEVEL).to_bits(),
                b.to_bits(),
                "{name}: sample {i}"
            );
        }
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            let (_, d) = EXPECTED
                .iter()
                .find(|e| e.0 == name)
                .unwrap_or_else(|| panic!("no recorded digest for {name}"));
            assert_eq!(
                digest(&x),
                *d,
                "{name} ({hz:.4} Hz) is not sung as before the switches"
            );
        }
    }
    if let Some(dir) = &record {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("digests.txt"), lines.join("\n") + "\n").unwrap();
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        assert_eq!(EXPECTED.len(), notes.len());
    }
}
