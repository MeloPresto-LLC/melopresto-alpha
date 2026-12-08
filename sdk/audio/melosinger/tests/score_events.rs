// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Every event the VST3 plug-in can receive from MeloPresto Score on the
//! keys of the recorded range renders to the same samples as the accepted
//! 0.3.1 core: 12-edo (equal division of the octave into 12 steps) keys 60 to
//! 79 with tuning 0, note identities, legato timing, sustain pedal and
//! velocity. The accepted core sings nothing else; `host_notes.rs` measures
//! the pitch of the notes beyond it (other keys, other tunings).
//!
//! Two proofs. On every platform, `tests/reference/accepted_core.rs`, the
//! accepted core's source frozen from commit b999f77c, renders every fixture
//! beside the new core and the two must agree sample for sample, bit for
//! bit. The frozen file differs from b999f77c's `src/lib.rs` only by marked
//! edits needed to compile it beside the new core (`mod bank` and the two
//! `include_bytes!` paths point at the same files from `tests/reference/`,
//! and its twelve `#[no_mangle]` are removed so its C symbols do not clash);
//! a test undoes the marked edits and checks the SHA-256 of the result
//! against b999f77c's file, and checks `src/bank.rs` against b999f77c's.
//!
//! On macOS on Apple silicon, the only platform MeloSinger is accepted on,
//! the renders must also match the digests below, which tie them to the
//! render the owner heard. The digests hold only there: the core's output
//! limiter calls the platform's `tanhf`, whose last bits differ between
//! maths libraries (macOS's and musl's differ on 5.9 percent of inputs, by
//! up to 2 units in the last place), so the same core gives other digests on
//! Linux. The reference comparison is what holds everywhere.
//!
//! How the expected digests were made, so the claim can be reproduced: the
//! tree of commit b999f77c (`main` before the any-pitch change) was exported
//! with `git archive b999f77c | tar -x -C <export>`, this file (with
//! `tests/reference/`) was copied into
//! `<export>/sdk/audio/melosinger/tests/`, and from that directory
//! `MELOSINGER_RECORD=<directory> cargo test --offline --test score_events`
//! was run. That run ignores `EXPECTED` and writes each fixture's raw render
//! and `digests.txt`, whose lines are `EXPECTED` below. Run this test with
//! `MELOSINGER_COMPARE=<directory>` to compare every sample with those renders.
use melosinger::Singer;

/// The accepted core, frozen. See the header.
#[rustfmt::skip]
#[allow(dead_code, clippy::all)]
#[path = "reference/accepted_core.rs"]
mod accepted;

/// What the fixtures drive: the new core and the frozen accepted one.
trait Core {
    fn on(&mut self, id: i32, key: i32, tuning: f64, velocity: f32);
    fn off(&mut self, id: i32, key: i32);
    fn identity(&mut self, id: i32, normalized: f64);
    fn sustain(&mut self, on: bool);
    fn fallback(&mut self, g: i32);
    fn sample(&mut self) -> f32;
}
macro_rules! core {
    ($t:ty) => {
        impl Core for $t {
            fn on(&mut self, id: i32, key: i32, tuning: f64, velocity: f32) {
                <$t>::on(self, id, key, tuning, velocity)
            }
            fn off(&mut self, id: i32, key: i32) {
                <$t>::off(self, id, key)
            }
            fn identity(&mut self, id: i32, normalized: f64) {
                <$t>::identity(self, id, normalized)
            }
            fn sustain(&mut self, on: bool) {
                <$t>::sustain(self, on)
            }
            fn fallback(&mut self, g: i32) {
                self.fallback = g
            }
            fn sample(&mut self) -> f32 {
                <$t>::sample(self)
            }
        }
    };
}
core!(Singer);
core!(accepted::Singer);

/// One host event: seconds from the start, then the event.
#[derive(Clone, Copy)]
enum Event {
    On {
        id: i32,
        key: i32,
        velocity: f32,
    },
    Off {
        id: i32,
        key: i32,
    },
    /// Score's `melo.note.nGen` note expression, normalized 0 to 1.
    Class {
        id: i32,
        g: i32,
    },
    Sustain(bool),
    Fallback(i32),
}
use Event::*;

const MIN_NGEN: i32 = -17;
const SPAN: f64 = 34.0;

fn class_value(g: i32) -> f64 {
    f64::from(g - MIN_NGEN) / SPAN
}

struct Fixture {
    name: &'static str,
    rate: f64,
    seconds: f64,
    events: Vec<(f64, Event)>,
}

/// A note as Score sends it: NoteOn, its identity in the same sample, NoteOff.
fn note(
    events: &mut Vec<(f64, Event)>,
    id: i32,
    key: i32,
    g: i32,
    velocity: f32,
    on: f64,
    off: f64,
) {
    events.push((on, On { id, key, velocity }));
    events.push((on, Class { id, g }));
    events.push((off, Off { id, key }));
}

fn fixtures() -> Vec<Fixture> {
    let mut all = Vec::new();
    // Every one of the 35 syllables, every key 60 to 79, velocities 0.3 to 1.0.
    for rate in [48000.0, 44100.0, 96000.0] {
        let mut e = Vec::new();
        for (i, g) in (-17..=17).enumerate() {
            let at = i as f64 * 0.45;
            let velocity = 0.3 + 0.1 * (i % 8) as f32;
            note(
                &mut e,
                i as i32 + 1,
                60 + (i as i32 * 7) % 20,
                g,
                velocity,
                at,
                at + 0.38,
            );
        }
        all.push(Fixture {
            name: if rate == 48000.0 {
                "classes_48k"
            } else if rate == 44100.0 {
                "classes_44k1"
            } else {
                "classes_96k"
            },
            rate,
            seconds: 35.0 * 0.45 + 0.2,
            events: e,
        });
    }
    // Score's 99-percent slurs: legato joins across every vowel family,
    // including the Ti glide and the outgoing glide before a consonant.
    for (name, rate, beat) in [
        ("slurs_48k", 48000.0, 0.6),
        ("slurs_fast_44k1", 44100.0, 0.15),
        ("slurs_slow_96k", 96000.0, 2.4),
    ] {
        let mut e = Vec::new();
        let line = [
            (-2, 60),
            (0, 62),
            (2, 64),
            (-3, 65),
            (-1, 67),
            (1, 69),
            (3, 71),
            (-2, 72),
            (4, 74),
            (-5, 75),
            (6, 76),
            (-4, 70),
            (5, 73),
            (-12, 78),
            (12, 79),
            (-16, 77),
            (16, 68),
            (-2, 66),
            (3, 63),
            (-2, 61),
        ];
        for (i, (g, key)) in line.iter().enumerate() {
            let at = i as f64 * beat;
            note(&mut e, 100 + i as i32, *key, *g, 0.6, at, at + beat * 0.99);
        }
        all.push(Fixture {
            name,
            rate,
            seconds: line.len() as f64 * beat + 0.2,
            events: e,
        });
    }
    // Ordinary 95-percent notes, close overlaps, and a slur out of Ti.
    {
        let mut e = Vec::new();
        let mut at = 0.0;
        for (i, (g, key)) in [
            (-2, 60),
            (0, 62),
            (2, 64),
            (3, 71),
            (-2, 72),
            (3, 71),
            (-1, 67),
        ]
        .iter()
        .enumerate()
        {
            note(&mut e, 200 + i as i32, *key, *g, 0.7, at, at + 0.1425);
            at += 0.15;
        }
        // Close overlap: the next NoteOn 6 ms before the NoteOff.
        note(&mut e, 300, 64, 2, 0.6, 1.2, 1.806);
        note(&mut e, 301, 65, -3, 0.6, 1.8, 2.4);
        note(&mut e, 302, 71, 3, 0.6, 2.4, 2.994);
        note(&mut e, 303, 72, -2, 0.6, 3.0, 3.594);
        all.push(Fixture {
            name: "ordinary_and_overlap_48k",
            rate: 48000.0,
            seconds: 4.0,
            events: e,
        });
    }
    // Chords: three voices with independent releases, then a following note.
    {
        let mut e = Vec::new();
        note(&mut e, 400, 60, -2, 0.6, 0.0, 0.594);
        note(&mut e, 401, 64, 2, 0.6, 0.0, 0.594);
        note(&mut e, 402, 67, -1, 0.6, 0.0, 1.2);
        note(&mut e, 403, 62, 0, 0.6, 0.6, 1.5);
        note(&mut e, 404, 65, -3, 0.8, 1.6, 2.4);
        note(&mut e, 405, 69, 1, 0.5, 1.6, 2.2);
        note(&mut e, 406, 72, -2, 0.9, 1.6, 2.6);
        note(&mut e, 407, 76, 2, 0.4, 1.7, 2.3);
        all.push(Fixture {
            name: "chords_48k",
            rate: 48000.0,
            seconds: 3.0,
            events: e,
        });
    }
    // Sustain pedal: notes released under the pedal, then the pedal lifted.
    {
        let mut e = Vec::new();
        e.push((0.0, Sustain(true)));
        note(&mut e, 500, 60, -2, 0.7, 0.05, 0.3);
        note(&mut e, 501, 64, 2, 0.7, 0.35, 0.6);
        note(&mut e, 502, 67, -1, 0.7, 0.65, 0.9);
        e.push((1.4, Sustain(false)));
        note(&mut e, 503, 72, -2, 0.7, 1.6, 2.0);
        e.push((1.8, Sustain(true)));
        e.push((2.3, Sustain(false)));
        all.push(Fixture {
            name: "sustain_48k",
            rate: 48000.0,
            seconds: 2.8,
            events: e,
        });
    }
    // Velocity from 0.05 to 1.0, a zero-velocity NoteOn as NoteOff,
    // notes without identities (fallback syllable), and notes without ids.
    {
        let mut e = Vec::new();
        for (i, v) in [0.05f32, 0.2, 0.4, 0.6, 0.8, 1.0].iter().enumerate() {
            note(
                &mut e,
                600 + i as i32,
                69,
                1,
                *v,
                i as f64 * 0.4,
                i as f64 * 0.4 + 0.3,
            );
        }
        e.push((
            2.5,
            On {
                id: 610,
                key: 67,
                velocity: 0.7,
            },
        ));
        e.push((2.5, Class { id: 610, g: -1 }));
        e.push((
            2.9,
            On {
                id: 610,
                key: 67,
                velocity: 0.0,
            },
        ));
        e.push((3.0, Fallback(3)));
        e.push((
            3.0,
            On {
                id: 611,
                key: 71,
                velocity: 0.7,
            },
        ));
        e.push((3.3, Off { id: 611, key: 71 }));
        e.push((3.4, Fallback(-2)));
        e.push((
            3.4,
            On {
                id: -1,
                key: 60,
                velocity: 0.7,
            },
        ));
        e.push((
            3.4,
            On {
                id: -1,
                key: 64,
                velocity: 0.7,
            },
        ));
        e.push((3.7, Off { id: -1, key: 60 }));
        e.push((3.9, Off { id: -1, key: 64 }));
        all.push(Fixture {
            name: "velocity_fallback_48k",
            rate: 48000.0,
            seconds: 4.4,
            events: e,
        });
    }
    all
}

fn render(f: &Fixture) -> Vec<f32> {
    render_with(f, &mut Singer::new(f.rate))
}

fn render_with(f: &Fixture, s: &mut dyn Core) -> Vec<f32> {
    let mut events: Vec<(usize, Event)> = f
        .events
        .iter()
        .map(|(t, e)| ((t * f.rate).round() as usize, *e))
        .collect();
    // The host sorts by time; a NoteOn precedes its identity in the same sample.
    events.sort_by_key(|(at, _)| *at);
    let frames = (f.seconds * f.rate).round() as usize;
    let mut out = Vec::with_capacity(frames);
    let mut next = 0;
    for i in 0..frames {
        while next < events.len() && events[next].0 <= i {
            match events[next].1 {
                On { id, key, velocity } => s.on(id, key, 0.0, velocity),
                Off { id, key } => s.off(id, key),
                Class { id, g } => s.identity(id, class_value(g)),
                Sustain(on) => s.sustain(on),
                Fallback(g) => s.fallback(g),
            }
            next += 1;
        }
        out.push(s.sample());
    }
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

/// (fixture, samples, FNV-1a digest) recorded from `main` before the change.
const EXPECTED: &[(&str, usize, u64)] = &[
    ("classes_48k", 765600, 0xc958fc3fa44786d8),
    ("classes_44k1", 703395, 0x95b5ea7a790f4236),
    ("classes_96k", 1531200, 0x97bfb56143a832e8),
    ("slurs_48k", 585600, 0x197731525eeb492b),
    ("slurs_fast_44k1", 141120, 0x0769e031da5c0124),
    ("slurs_slow_96k", 4627200, 0x6724aa8cec277cf1),
    ("ordinary_and_overlap_48k", 192000, 0x8d7231aac405e822),
    ("chords_48k", 144000, 0xcaeb08b2a928e287),
    ("sustain_48k", 134400, 0x37b2eb4b99188af3),
    ("velocity_fallback_48k", 211200, 0xf64da3106cdc8d23),
];

#[test]
fn score_events_render_as_accepted() {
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
                "{} differs from the accepted render",
                f.name
            );
        }
    }
    if let Some(dir) = &record {
        std::fs::write(dir.join("digests.txt"), lines.join("\n") + "\n").unwrap();
    }
}

#[test]
fn score_events_render_as_the_frozen_accepted_core_on_this_platform() {
    // Every platform: the new core against the accepted core's frozen source,
    // compiled here by the same compiler and maths library.
    for f in fixtures() {
        let new = render(&f);
        let old = render_with(&f, &mut accepted::Singer::new(f.rate));
        assert_eq!(new.len(), old.len(), "{}", f.name);
        if let Some(i) = (0..new.len()).find(|&i| new[i].to_bits() != old[i].to_bits()) {
            panic!(
                "{}: sample {i} is {} here and {} in the accepted core",
                f.name, new[i], old[i]
            );
        }
    }
}

/// SHA-256 of `data`, in lower-case hexadecimal.
fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut m = data.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in m.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(block[4 * i..4 * i + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[test]
fn the_frozen_accepted_core_is_b999f77c_with_only_the_marked_edits() {
    let frozen = include_str!("reference/accepted_core.rs");
    let original = frozen
        .replace(
            "#[path = \"../../src/bank.rs\"] mod bank; // TEST BUILD: path",
            "mod bank;",
        )
        .replace(
            "include_bytes!(\"../../assets/",
            "include_bytes!(\"../assets/",
        )
        .replace("// TEST BUILD: #[no_mangle] removed", "#[no_mangle]");
    assert_eq!(
        frozen.matches("TEST BUILD").count(),
        13,
        "an edit is unmarked or missing"
    );
    // `git show b999f77c:sdk/audio/melosinger/src/lib.rs | shasum -a 256`
    assert_eq!(
        sha256(original.as_bytes()),
        "5e6d11ba160ce2c36c1c2a2eb71e0d57691b4eb8cc6ac2ae04dc8c917346c00b"
    );
    // `git show b999f77c:sdk/audio/melosinger/src/bank.rs | shasum -a 256`
    assert_eq!(
        sha256(include_bytes!("../src/bank.rs")),
        "e4d751f3b1d3e61408b7f645e58e442081f645187649c8b8603143ef1ae6d3bf"
    );
    assert_eq!(
        sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
