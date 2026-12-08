// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Inside the recorded range (keys 60 to 79, Do₀ to So₁), and within 50
//! cents outside it, the any-pitch interface renders what it rendered before
//! the two switches for singing further out existed
//! (`CONSONANTS_AT_RECORDED_LENGTH` and `LOW_PASS_ABOVE_THE_RECORDED_RANGE`):
//! notes started and retuned by `on_pitch` and `set_pitch` whose pitch stays
//! between 5950 and 7950 cents give the same samples, bit for bit, at 48,
//! 44.1 and 96 kHz. MeloPresto Jammer's default Reference Pitch puts every
//! note 0.028 cent below its key, so its Do₀ lies just below key 60; the
//! fixtures hold that pitch and others up to half a cent from 5950 and 7950.
//!
//! The digests were recorded from commit dfbc867b (`main` before the
//! switches): this file was copied into that commit's
//! `sdk/audio/melosinger/tests/`, and from that directory
//! `MELOSINGER_RECORD=<directory> cargo test --offline --test recorded_range`
//! was run. That run ignores `EXPECTED` and writes each fixture's raw render
//! and `digests.txt`, whose lines are `EXPECTED` below. Run this test with
//! `MELOSINGER_COMPARE=<directory>` to compare every sample with those
//! renders. The digests hold on macOS on Apple silicon only, as those of
//! `score_events.rs` do, because the output limiter calls the platform's
//! `tanhf`. `score_events.rs` covers the VST3 plug-in's events on the keys
//! of the recorded range at tuning 0, on every platform.
use melosinger::Singer;

fn hz_of(cents: f64) -> f64 {
    440.0 * 2f64.powf((cents - 6900.0) / 1200.0)
}

/// One event: seconds from the start, then what happens.
#[derive(Clone, Copy)]
enum Event {
    /// A note by pitch, in cents above MIDI key 0, and note-class.
    On {
        id: i32,
        cents: f64,
        g: i32,
        velocity: f32,
    },
    Off {
        id: i32,
    },
    Sustain(bool),
}
use Event::*;

struct Fixture {
    name: &'static str,
    rate: f64,
    seconds: f64,
    events: Vec<(f64, Event)>,
    /// The pitch of note `id` at time `t`, in cents, when it is retuned every sample.
    glide: Option<(i32, fn(f64) -> f64)>,
}

fn fixtures() -> Vec<Fixture> {
    let mut all = Vec::new();
    // Every syllable, at pitches spread over the whole range, edges included,
    // and at every offset from a prepared key up to the crossover.
    for (name, rate) in [
        ("held_48k", 48000.0),
        ("held_44k1", 44100.0),
        ("held_96k", 96000.0),
    ] {
        let mut events = Vec::new();
        for (i, g) in (-17..=17).enumerate() {
            let at = i as f64 * 0.4;
            let cents = match i {
                0 => 6000.0,
                1 => 7900.0,
                _ => 6000.0 + (i as f64 * 613.7) % 1900.0,
            };
            let velocity = 0.3 + 0.1 * (i % 8) as f32;
            events.push((
                at,
                On {
                    id: i as i32,
                    cents,
                    g,
                    velocity,
                },
            ));
            events.push((at + 0.34, Off { id: i as i32 }));
        }
        all.push(Fixture {
            name,
            rate,
            seconds: 35.0 * 0.4 + 0.2,
            events,
            glide: None,
        });
    }
    // Within 50 cents outside the range: every syllable, from half a cent
    // inside 5950 and 7950 cents to MeloPresto Jammer's default Do₀ and So₁
    // (0.028 cent below keys 60 and 79).
    for (name, rate) in [
        ("near_the_edges_48k", 48000.0),
        ("near_the_edges_44k1", 44100.0),
    ] {
        let mut events = Vec::new();
        let near = [
            5950.5, 5975.0, 5999.9719, 7900.5, 7925.0, 7949.5, 7899.9719, 5990.0,
        ];
        for (i, g) in (-17..=17).enumerate() {
            let at = i as f64 * 0.4;
            let cents = near[i % near.len()];
            events.push((
                at,
                On {
                    id: i as i32,
                    cents,
                    g,
                    velocity: 0.3 + 0.1 * (i % 8) as f32,
                },
            ));
            events.push((at + 0.34, Off { id: i as i32 }));
        }
        all.push(Fixture {
            name,
            rate,
            seconds: 35.0 * 0.4 + 0.2,
            events,
            glide: None,
        });
    }
    // A slurred line, a chord and the pedal, all by pitch.
    {
        let mut events = Vec::new();
        let line = [
            (-2, 6000.0),
            (0, 6203.9),
            (2, 6386.3),
            (-3, 6498.0),
            (-1, 6702.0),
            (1, 6905.9),
            (3, 7088.3),
            (-2, 7200.0),
            (9, 7850.0),
            (-16, 7900.0),
        ];
        for (i, (g, cents)) in line.iter().enumerate() {
            let at = i as f64 * 0.5;
            events.push((
                at,
                On {
                    id: 100 + i as i32,
                    cents: *cents,
                    g: *g,
                    velocity: 0.6,
                },
            ));
            events.push((at + 0.495, Off { id: 100 + i as i32 }));
        }
        for (i, (g, cents)) in [(-2, 6000.0), (2, 6386.3), (-1, 6702.0)].iter().enumerate() {
            events.push((
                5.2,
                On {
                    id: 200 + i as i32,
                    cents: *cents,
                    g: *g,
                    velocity: 0.7,
                },
            ));
            events.push((5.8 + 0.1 * i as f64, Off { id: 200 + i as i32 }));
        }
        events.push((6.2, Sustain(true)));
        events.push((
            6.25,
            On {
                id: 300,
                cents: 7550.0,
                g: 16,
                velocity: 0.8,
            },
        ));
        events.push((6.5, Off { id: 300 }));
        events.push((7.0, Sustain(false)));
        all.push(Fixture {
            name: "line_chord_pedal_48k",
            rate: 48000.0,
            seconds: 7.4,
            events,
            glide: None,
        });
    }
    // Held notes retuned every sample: a glide across the whole range and
    // back, a vibrato across a crossover, and jumps of many keys.
    fn across(t: f64) -> f64 {
        6000.0 + 1900.0 * (0.5 - 0.5 * (std::f64::consts::PI * t / 1.5).cos())
    }
    fn across_wide(t: f64) -> f64 {
        5950.5 + 1999.0 * (0.5 - 0.5 * (std::f64::consts::PI * t / 1.5).cos())
    }
    fn vibrato(t: f64) -> f64 {
        6650.0 + 60.0 * (2.0 * std::f64::consts::PI * 5.5 * t).sin()
    }
    fn jumps(t: f64) -> f64 {
        [6000.0, 7900.0, 6431.0, 7244.5, 6000.0, 7900.0][((t / 0.5) as usize).min(5)]
    }
    for (name, rate, g, glide) in [
        ("glide_across_48k", 48000.0, -2, across as fn(f64) -> f64),
        ("glide_across_44k1", 44100.0, 3, across),
        ("glide_across_wide_48k", 48000.0, -1, across_wide),
        ("glide_across_wide_44k1", 44100.0, -3, across_wide),
        ("vibrato_48k", 48000.0, -1, vibrato),
        ("jumps_48k", 48000.0, 2, jumps),
        ("jumps_noise_96k", 96000.0, -3, jumps),
    ] {
        all.push(Fixture {
            name,
            rate,
            seconds: 3.1,
            events: vec![
                (
                    0.0,
                    On {
                        id: 1,
                        cents: glide(0.0),
                        g,
                        velocity: 0.7,
                    },
                ),
                (3.0, Off { id: 1 }),
            ],
            glide: Some((1, glide)),
        });
    }
    all
}

fn render(f: &Fixture) -> Vec<f32> {
    let mut s = Singer::new(f.rate);
    let mut events: Vec<(usize, Event)> = f
        .events
        .iter()
        .map(|(t, e)| ((t * f.rate).round() as usize, *e))
        .collect();
    events.sort_by_key(|(at, _)| *at);
    let frames = (f.seconds * f.rate).round() as usize;
    let mut out = Vec::with_capacity(frames);
    let mut next = 0;
    let mut gliding = false;
    for i in 0..frames {
        while next < events.len() && events[next].0 <= i {
            match events[next].1 {
                On {
                    id,
                    cents,
                    g,
                    velocity,
                } => {
                    s.on_pitch(id, hz_of(cents), g, velocity).unwrap();
                    gliding = true;
                }
                Off { id } => {
                    s.off(id, 0);
                    gliding = false;
                }
                Sustain(on) => s.sustain(on),
            }
            next += 1;
        }
        if let (Some((id, glide)), true) = (f.glide, gliding) {
            s.set_pitch(id, hz_of(glide(i as f64 / f.rate))).unwrap();
        }
        out.push(s.sample());
    }
    assert_eq!(s.rejected, 0, "{}", f.name);
    out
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

/// (fixture, samples, FNV-1a digest) recorded from commit dfbc867b.
const EXPECTED: &[(&str, usize, u64)] = &[
    ("held_48k", 681600, 0x534446c0550acda3),
    ("held_44k1", 626220, 0xdfbfd2b0e90a956d),
    ("held_96k", 1363200, 0xa31c34183e2d8a27),
    ("near_the_edges_48k", 681600, 0x223989d813370643),
    ("near_the_edges_44k1", 626220, 0x8eb15c39264a2709),
    ("line_chord_pedal_48k", 355200, 0x3ebb410f1d5ca846),
    ("glide_across_48k", 148800, 0x52e8de6aa21ff763),
    ("glide_across_44k1", 136710, 0xa3edcfb44ea47015),
    ("glide_across_wide_48k", 148800, 0x76e08d1b51088dba),
    ("glide_across_wide_44k1", 136710, 0x21fa0cccd5dcb07e),
    ("vibrato_48k", 148800, 0x87608c80941f90c9),
    ("jumps_48k", 148800, 0x2de299598f1eec4f),
    ("jumps_noise_96k", 297600, 0x6f4d745ae0cfded6),
];

#[test]
fn the_recorded_range_renders_as_before_the_switches() {
    let record = std::env::var_os("MELOSINGER_RECORD").map(std::path::PathBuf::from);
    let compare = std::env::var_os("MELOSINGER_COMPARE").map(std::path::PathBuf::from);
    let mut lines = Vec::new();
    for f in fixtures() {
        let x = render(&f);
        let bytes: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
        if let Some(dir) = &record {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(format!("{}.f32", f.name)), &bytes).unwrap();
        }
        if let Some(dir) = &compare {
            let before = std::fs::read(dir.join(format!("{}.f32", f.name))).unwrap();
            assert!(
                before == bytes,
                "{} differs from the recorded render",
                f.name
            );
        }
        assert!(x.iter().any(|v| v.abs() > 0.01), "{} is silent", f.name);
        lines.push(format!(
            "    (\"{}\", {}, 0x{:016x}),",
            f.name,
            x.len(),
            digest(&x)
        ));
        if record.is_none() && cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            let (_, n, d) = EXPECTED
                .iter()
                .find(|e| e.0 == f.name)
                .unwrap_or_else(|| panic!("no recorded digest for {}", f.name));
            assert_eq!(
                (x.len(), digest(&x)),
                (*n, *d),
                "{} differs from the render before the switches",
                f.name
            );
        }
    }
    if let Some(dir) = &record {
        std::fs::write(dir.join("digests.txt"), lines.join("\n") + "\n").unwrap();
    }
}
