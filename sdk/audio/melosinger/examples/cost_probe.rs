// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Measures what a sounding voice costs per rendered sample on this machine:
//! `cargo run --release --offline --example cost_probe`. Each case holds 32
//! voices at 48 kHz and renders 192-frame blocks, as an audio callback does;
//! it prints the mean cost in nanoseconds per voice per sample, the slowest
//! block, and the share of real time 32 voices take.
use melosinger::Singer;
use std::time::Instant;

const RATE: f64 = 48000.0;
const BLOCK: usize = 192;

fn hz_of(cents: f64) -> f64 {
    440.0 * 2f64.powf((cents - 6900.0) / 1200.0)
}

/// 32 voices started by `start`, retuned before every block by `retune`
/// (given the voice and the time), rendered for `seconds`.
fn case(
    name: &str,
    seconds: f64,
    start: impl Fn(i32) -> (f64, i32),
    retune: impl Fn(i32, f64) -> Option<f64>,
) {
    let mut s = Singer::new(RATE);
    for i in 0..32 {
        let (cents, g) = start(i);
        s.on_pitch(i, hz_of(cents), g, 0.7).unwrap();
    }
    let blocks = (seconds * RATE) as usize / BLOCK;
    let (mut slowest, mut sum) = (0u128, 0.0f32);
    let begun = Instant::now();
    for b in 0..blocks {
        let block = Instant::now();
        for i in 0..32 {
            if let Some(cents) = retune(i, (b * BLOCK) as f64 / RATE) {
                s.set_pitch(i, hz_of(cents)).unwrap();
            }
        }
        for _ in 0..BLOCK {
            sum += s.sample();
        }
        slowest = slowest.max(block.elapsed().as_nanos());
    }
    let total = begun.elapsed().as_nanos() as f64;
    let per = total / (blocks * BLOCK * 32) as f64;
    println!(
        "{name}\t{per:.1}\t{:.1}\t{:.2}\t{:.2}",
        slowest as f64 / (BLOCK * 32) as f64,
        100.0 * per * 32.0 * RATE / 1e9,
        100.0 * slowest as f64 / (BLOCK as f64 / RATE * 1e9),
    );
    assert!(sum.is_finite());
}

fn main() {
    println!("case\tmean_ns_per_voice_sample\tslowest_block_ns_per_voice_sample\tmean_percent_of_real_time_32_voices\tslowest_block_percent_of_its_4_ms");
    let classes = [-2, 0, 2, -3, -1, 1, 3, 9, 16];
    let class = |i: i32| classes[i as usize % classes.len()];
    case(
        "inside the recorded range, held",
        4.0,
        |i| (6000.0 + f64::from(i % 20) * 100.0, class(i)),
        |_, _| None,
    );
    case(
        "inside, every voice gliding across keys",
        4.0,
        |i| (6000.0 + f64::from(i % 19) * 100.0, class(i)),
        |i, t| {
            Some(
                6000.0
                    + f64::from(i % 19) * 100.0
                    + 100.0 * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * 3.0 * t).cos()),
            )
        },
    );
    case(
        "below the range, Do-3 to Do-1, held",
        4.0,
        |i| (3600.1 + f64::from(i % 24) * 100.0, class(i)),
        |_, _| None,
    );
    case(
        "above the range at Mi3, held",
        4.0,
        |i| (9999.9, class(i)),
        |_, _| None,
    );
    case(
        "above the range at Mi3, 'y' and 'w' syllables",
        4.0,
        |i| (9999.9, [9, 16][i as usize % 2]),
        |_, _| None,
    );
    case(
        "above the range, So1 to Mi3 spread, held",
        4.0,
        |i| (7950.0 + f64::from(i) * 66.0, class(i)),
        |_, _| None,
    );
    case(
        "above the range, every voice jumping an octave",
        4.0,
        |i| (9999.9, [9, 16][i as usize % 2]),
        |_, t| {
            Some(if (t / 0.05) as usize % 2 == 0 {
                9999.9
            } else {
                8799.9
            })
        },
    );
    // The worst jump: every voice from key 60 to Mi3 and back, 20 times a
    // second, so that a key change (key 60 read ten times faster, fading out
    // under key 79) is in progress about a third of the time.
    case(
        "every voice jumping between key 60 and Mi3",
        4.0,
        |i| (6000.0, [9, 16][i as usize % 2]),
        |_, t| {
            Some(if (t / 0.05) as usize % 2 == 0 {
                9999.9
            } else {
                6000.0
            })
        },
    );
    case(
        "consonants only, above the range (restarted notes)",
        0.03,
        |i| (9999.9, class(i)),
        |_, _| None,
    );
    case(
        "consonants only, below the range",
        0.03,
        |i| (3600.1, class(i)),
        |_, _| None,
    );
}
