// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Emit a MeloPresto Synth component-state blob (the plug-in's versioned state
//! envelope) for a chosen instrument and parameter set, as base64 on stdout.
//!
//! The MuseScore end-to-end oracle (`hosts/vst3/e2e/melo_synth_e2e.py`) embeds
//! the output in a score's `audiosettings.json` (`unitConfiguration.
//! componentState`) so an offline export selects a known instrument — the
//! state format stays Rust-owned; no host-side re-encoding exists.
//!
//! Usage:
//!   cargo run -q -p melo-synth-bridge --example melo_synth_state -- \
//!       --instrument "Capiano" [--volume 0.5] [--arousal 0.0] [--blue-axis 0.0] \
//!       [--generator-cents 700] [--period-cents 1200] \
//!       [--tone-diamond-x 100] [--tone-diamond-y 0] [--list]
//!
//! Parameters default to the plug-in registry defaults for the instrument.

use melo_synth_bridge::melo_synth::adapter::MeloSynth;
use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melo_synth_bridge::melo_synth::state::{encode, StateSnapshot};

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn main() {
    // The library is read from `Sounds/library/` at run time (`KERN-014`).
    let library_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    let library = library_text_from_dir(&library_dir).expect("Sounds/library reads");
    let synth = MeloSynth::new(&library, false).expect("MeloPresto Synth library");
    let specs = synth.specs();
    let mut plain = [0.0f64; 8];
    for (i, s) in specs.iter().enumerate() {
        plain[i] = s.default;
    }
    let mut instrument: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = |name: &str| -> f64 {
            args.next()
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or_else(|| panic!("{name} needs a numeric value"))
        };
        match a.as_str() {
            "--list" => {
                for n in synth.instrument_names() {
                    println!("{n}");
                }
                return;
            }
            "--instrument" => instrument = args.next(),
            "--volume" => plain[0] = value("--volume"),
            "--arousal" => plain[1] = value("--arousal"),
            "--blue-axis" => plain[2] = value("--blue-axis"),
            "--generator-cents" => plain[3] = value("--generator-cents"),
            "--period-cents" => plain[4] = value("--period-cents"),
            "--tone-diamond-x" => plain[5] = value("--tone-diamond-x"),
            "--tone-diamond-y" => plain[6] = value("--tone-diamond-y"),
            other => panic!("unknown argument {other}"),
        }
    }
    let names = synth.instrument_names();
    let instrument_name = match instrument {
        Some(n) => {
            assert!(names.iter().any(|c| *c == n), "unknown instrument {n:?}");
            n
        }
        None => names[specs[7].default as usize].clone(),
    };
    plain[7] = names
        .iter()
        .position(|n| *n == instrument_name)
        .expect("instrument index") as f64;
    let bytes = encode(&StateSnapshot {
        instrument_name,
        plain,
        source_version: melo_synth_bridge::melo_synth::state::ENVELOPE_VERSION,
    });
    println!("{}", base64(&bytes));
}
