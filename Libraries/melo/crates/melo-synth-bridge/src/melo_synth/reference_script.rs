// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The canonical reference script shared by the Rust oracle
//! (`src/bin/melo_synth_oracle.rs`) and the C++ harness
//! (`hosts/vst3/harness/`): a deterministic sequence covering exact Note On
//! transport, lattice identity, per-note tuning, every parameter, Note Off,
//! all-notes-off and reset, positioned at sample offsets inside a fixed
//! render length. The C++ harness re-states it literally (a C array built by
//! [`reference_script_c_literal`] is checked against the harness source by a
//! test, GEN-002), so both sides run exactly the same events.

use super::events::{cents_to_vst3_tuning_normalized, Event};
use super::registry::{
    PARAM_AROUSAL, PARAM_BLUE_AXIS, PARAM_GENERATOR_CENTS, PARAM_OUTPUT_VOLUME, PARAM_PERIOD_CENTS,
};

pub const REFERENCE_SAMPLE_RATE: f64 = 48_000.0;
pub const REFERENCE_BLOCK: usize = 512;
pub const REFERENCE_FRAMES: usize = 48_000;

/// (nearest key, residual cents) transport of an exact frequency.
fn transport(hz: f64) -> (i32, f32) {
    let key_continuous = 69.0 + 12.0 * (hz / 440.0).log2();
    let key = key_continuous.round();
    (key as i32, ((key_continuous - key) * 100.0) as f32)
}

fn nper(coord: i32) -> f64 {
    let b = melo_vst3::lattice_note_expression_bounds();
    melo_vst3::lattice_coordinate_to_normalized(coord, b.nPer_min, b.nPer_max).expect("in range")
}

fn ngen(coord: i32) -> f64 {
    let b = melo_vst3::lattice_note_expression_bounds();
    melo_vst3::lattice_coordinate_to_normalized(coord, b.nGen_min, b.nGen_max).expect("in range")
}

/// The script, with absolute sample offsets within [`REFERENCE_FRAMES`].
pub fn reference_script() -> Vec<Event> {
    let (k1, r1) = transport(220.0);
    let (k2, r2) = transport(293.664_768); // D4, Re0
    let (k3, r3) = transport(330.0 * 1.002);
    vec![
        Event::note_on(0, 1, k1, r1, 0.9),
        Event::note_nper(0, 1, nper(-1)),
        Event::note_ngen(0, 1, ngen(-4)),
        Event::note_on(100, 2, k2, r2, 0.7),
        Event::note_nper(100, 2, nper(0)),
        Event::note_ngen(100, 2, ngen(0)),
        Event::note_on(4_000, 3, k3, r3, 0.8),
        Event::note_tuning(8_000, 1, cents_to_vst3_tuning_normalized(-35.0)),
        Event::param(9_000, PARAM_BLUE_AXIS, 0.85),
        Event::param(12_000, PARAM_AROUSAL, 0.7),
        Event::param(14_000, PARAM_GENERATOR_CENTS, 0.351),
        Event::param(16_000, PARAM_PERIOD_CENTS, 0.5),
        Event::note_tuning(18_000, 3, cents_to_vst3_tuning_normalized(50.0)),
        Event::param(20_000, PARAM_OUTPUT_VOLUME, 0.3),
        Event::note_off(24_000, 1, k1),
        Event::note_off(28_000, 2, k2),
        Event::note_on(30_000, 4, k1, r1, 0.8),
        Event::all_notes_off(36_000),
        Event::note_on(40_000, 5, k2, r2, 0.6),
        Event::reset(44_000),
    ]
}

/// The same script as a C initializer list for `MeloSynthEvent` (one entry
/// per line, field order of the ABI struct), so the C++ harness embeds it
/// verbatim.
pub fn reference_script_c_literal() -> String {
    let mut out = String::new();
    for e in reference_script() {
        out.push_str(&format!(
            "    {{{}u, {}u, {}, {}, {}, {}u, {:.9e}f, {:.9e}f, {:.17e}}},\n",
            e.kind,
            e.sample_offset,
            e.note_id,
            e.pitch,
            e.channel,
            e.param_id,
            e.velocity,
            e.tuning_cents,
            e.value
        ));
    }
    out
}
