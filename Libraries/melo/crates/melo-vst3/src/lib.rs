// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Pure VST3 codec for MeloPresto: how a note's lattice identity and a
//! complete Dynamic Tonality tuning profile travel through conforming VST3
//! note expressions and parameters (`API-008`).
//!
//! Like `melo-midi` and `melo-osc`, this crate is a wire codec and not part of
//! the Kernel (`KERN-013`): the VST3 identifiers, step counts and ranges live
//! here, and no core crate holds a VST3 number. The crate depends on no Kernel
//! crate: its transport ranges are part of the version 1 wire contract, and a
//! `melo-api` test holds them to the Kernel's note-class range.

#![allow(non_snake_case)]

use serde::{Deserialize, Serialize};

pub mod hosted;
pub mod profile;

/// Transport bound for the period coordinate `nPer` of a note's lattice
/// identity when it travels as the VST3 custom note expression
/// `melo.note.nPer`, discrete-step encoded as `(nPer - MIN_NPER_TRANSPORT) /
/// (MAX_NPER_TRANSPORT - MIN_NPER_TRANSPORT)`. `[-64, +63]` (stepCount 127)
/// covers every audible MeloPresto Staff note for every note class
/// (`MIN_NGEN_TRANSPORT..=MAX_NGEN_TRANSPORT` = `[-17, +17]`): with the period at 1200 cents and
/// any generator below one period, `|nGen·generator| < 20 400` cents, so the
/// period count that brings a note back into the audible range never exceeds
/// 22 in magnitude. This is a transport bound, not a musical limit.
pub const MIN_NPER_TRANSPORT: i32 = -64;
pub const MAX_NPER_TRANSPORT: i32 = 63;

/// Transport bound for the generator coordinate `nGen` when it travels as the
/// VST3 custom note expression `melo.note.nGen` (stepCount 34). Version 1 of
/// the wire contract carries exactly the Kernel's 35 note classes, `[-17, +17]`.
pub const MIN_NGEN_TRANSPORT: i32 = -17;
pub const MAX_NGEN_TRANSPORT: i32 = 17;

// ---------------------------------------------------------------------------
// Lattice note-expression transport (MeloPresto Synth VST3, Binding Requirement 8).
//
// The coordinate bounds and the VST3 discrete-step encoding
// `normalized = (coord - min) / stepCount`, `coord = min + round(normalized ·
// stepCount)`, with `stepCount = max - min`. Both the plug-in (Rust decode)
// and any host (encode) derive their numbers from these bounds — the plug-in
// advertises them in its declared note-expression types, so a VST3 host needs
// no copy of the constants. One authority, one fixture
// (`sdk/conformance/melo_lattice_note_expression_v1.json`).
// ---------------------------------------------------------------------------

/// The bounds of the two lattice coordinates when transported as VST3
/// discrete-step note expressions (`melo.note.nPer` / `melo.note.nGen`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LatticeNoteExpressionBoundsDto {
    pub nPer_min: i32,
    pub nPer_max: i32,
    pub nGen_min: i32,
    pub nGen_max: i32,
}

impl LatticeNoteExpressionBoundsDto {
    /// `stepCount` for the period coordinate (`max - min`).
    pub fn nPer_step_count(&self) -> i32 {
        self.nPer_max - self.nPer_min
    }

    /// `stepCount` for the generator coordinate (`max - min`).
    pub fn nGen_step_count(&self) -> i32 {
        self.nGen_max - self.nGen_min
    }
}

/// The lattice transport bounds: `nPer` over this crate's
/// `MIN_NPER_TRANSPORT..=MAX_NPER_TRANSPORT` = `[-64, +63]` (stepCount 127) and
/// `nGen` over `MIN_NGEN_TRANSPORT..=MAX_NGEN_TRANSPORT` = `[-17, +17]`
/// (stepCount 34).
pub fn lattice_note_expression_bounds() -> LatticeNoteExpressionBoundsDto {
    LatticeNoteExpressionBoundsDto {
        nPer_min: MIN_NPER_TRANSPORT,
        nPer_max: MAX_NPER_TRANSPORT,
        nGen_min: MIN_NGEN_TRANSPORT,
        nGen_max: MAX_NGEN_TRANSPORT,
    }
}

/// Maximum distance of `normalized · stepCount` from an integer for a value to
/// decode as a lattice coordinate (Binding Requirement 8).
pub const LATTICE_NOTE_EXPRESSION_STEP_TOLERANCE: f64 = 1.0e-6;

/// Steinberg-reserved custom Note Expression ID range.
pub const VST3_CUSTOM_NOTE_EXPRESSION_ID_START: u32 = 100_000;
pub const VST3_CUSTOM_NOTE_EXPRESSION_ID_END: u32 = 200_000;

/// MeloPresto lattice Note Expression IDs, allocated within Steinberg's custom range.
pub const VST3_NOTE_EXPRESSION_NPER_TYPE_ID: u32 = VST3_CUSTOM_NOTE_EXPRESSION_ID_START;
pub const VST3_NOTE_EXPRESSION_NGEN_TYPE_ID: u32 = VST3_CUSTOM_NOTE_EXPRESSION_ID_START + 1;
pub const VST3_NOTE_EXPRESSION_TUNING_TYPE_ID: u32 = 2;
pub const VST3_TUNING_CENTS_PER_UNIT: f64 = 24000.0;

pub fn cents_to_vst3_tuning_normalized(cents: f64) -> f64 {
    0.5 + cents / VST3_TUNING_CENTS_PER_UNIT
}

pub fn vst3_tuning_normalized_to_cents(normalized: f64) -> f64 {
    (normalized - 0.5) * VST3_TUNING_CENTS_PER_UNIT
}

const _: () = assert!(
    VST3_NOTE_EXPRESSION_NPER_TYPE_ID >= VST3_CUSTOM_NOTE_EXPRESSION_ID_START
        && VST3_NOTE_EXPRESSION_NPER_TYPE_ID <= VST3_CUSTOM_NOTE_EXPRESSION_ID_END
);
const _: () = assert!(
    VST3_NOTE_EXPRESSION_NGEN_TYPE_ID >= VST3_CUSTOM_NOTE_EXPRESSION_ID_START
        && VST3_NOTE_EXPRESSION_NGEN_TYPE_ID <= VST3_CUSTOM_NOTE_EXPRESSION_ID_END
        && VST3_NOTE_EXPRESSION_NGEN_TYPE_ID != VST3_NOTE_EXPRESSION_NPER_TYPE_ID
);

/// Encode a lattice coordinate into VST3's discrete-step normalized value
/// over `[min, max]`; `None` when the coordinate is outside the bound.
pub fn lattice_coordinate_to_normalized(coord: i32, min: i32, max: i32) -> Option<f64> {
    if max <= min || coord < min || coord > max {
        return None;
    }
    Some(f64::from(coord - min) / f64::from(max - min))
}

/// Decode VST3's discrete-step normalized value over `[min, max]` back into a
/// lattice coordinate. Rejects (returns `None`) non-finite values, values
/// outside `[0, 1]`, and values whose `normalized · stepCount` is farther than
/// [`LATTICE_NOTE_EXPRESSION_STEP_TOLERANCE`] from an integer.
pub fn normalized_to_lattice_coordinate(normalized: f64, min: i32, max: i32) -> Option<i32> {
    if max <= min || !normalized.is_finite() || !(0.0..=1.0).contains(&normalized) {
        return None;
    }
    let steps = normalized * f64::from(max - min);
    let rounded = steps.round();
    if (steps - rounded).abs() > LATTICE_NOTE_EXPRESSION_STEP_TOLERANCE {
        return None;
    }
    Some(min + rounded as i32)
}

/// The normalized value that encodes coordinate `0` over `[min, max]` — the
/// `defaultValue` a plug-in declares for the expression type.
pub fn lattice_note_expression_default_normalized(min: i32, max: i32) -> Option<f64> {
    lattice_coordinate_to_normalized(0, min, max)
}

/// The shared host/plug-in conformance fixture for the lattice note-expression
/// transport, as a JSON document: the bounds, step counts, declared defaults,
/// and a table of coordinate ↔ normalized pairs (every in-range coordinate of
/// both axes) plus the rejection rules. Generated from this crate's constants;
/// `sdk/conformance/melo_lattice_note_expression_v1.json` is this function's
/// tracked output (GEN-001) and a test keeps it current.
pub fn lattice_note_expression_fixture_json() -> Result<String, String> {
    let b = lattice_note_expression_bounds();
    let axis = |name: &str, min: i32, max: i32, type_id: u32| {
        let mut rows = Vec::new();
        for coord in min..=max {
            let normalized = lattice_coordinate_to_normalized(coord, min, max)
                .expect("in-range coordinate encodes");
            rows.push(serde_json::json!({
                "coord": coord,
                "normalized": normalized,
            }));
        }
        serde_json::json!({
            "name": name,
            "type_id": type_id,
            "type_id_hex": format!("0x{type_id:08X}"),
            "min": min,
            "max": max,
            "step_count": max - min,
            "default_normalized": lattice_note_expression_default_normalized(min, max),
            "rows": rows,
        })
    };
    let doc = serde_json::json!({
        "schema": "melo.lattice-note-expression.v1",
        "generated_by": "melo-vst3::lattice_note_expression_fixture_json (cargo run -p melo-vst3 --example lattice_note_expression_fixture)",
        "encoding": "VST3 discrete-step: normalized = (coord - min) / step_count; coord = min + round(normalized * step_count); valueDesc.minimum = 0.0, valueDesc.maximum = 1.0, valueDesc.stepCount = step_count, flags = kIsOneShot | kIsAbsolute, unitId = -1",
        "reject": {
            "non_finite": true,
            "outside_unit_interval": true,
            "step_tolerance": LATTICE_NOTE_EXPRESSION_STEP_TOLERANCE,
            "partial_pair": "a note receiving only one of the two types carries no lattice identity",
        },
        "nPer": axis("melo.note.nPer", b.nPer_min, b.nPer_max, VST3_NOTE_EXPRESSION_NPER_TYPE_ID),
        "nGen": axis("melo.note.nGen", b.nGen_min, b.nGen_max, VST3_NOTE_EXPRESSION_NGEN_TYPE_ID),
    });
    serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nper_transport_bound_covers_every_audible_melo_staff_note() {
        // MeloPresto Staff: period = 1200 cents, Re0 = D4 ≈ 293.66 Hz, generator in
        // (0, 1200). The audible band 16 Hz..20 kHz sits within
        // [-4.2, +6.1] octaves of Re0. For every in-scope nGen and every
        // generator in the open period interval, some nPer within the bound
        // lands in the audible band, and the most extreme needed nPer stays
        // well inside the bound.
        let octaves_low = (16.0f64 / 293.66).log2();
        let octaves_high = (20_000.0f64 / 293.66).log2();
        let mut extreme = 0i32;
        for n_gen in MIN_NGEN_TRANSPORT..=MAX_NGEN_TRANSPORT {
            for generator_cents in [1.0f64, 600.0, 685.71, 700.0, 720.0, 1199.0] {
                let gen_octaves = n_gen as f64 * generator_cents / 1200.0;
                // The smallest-magnitude nPer that puts the note in band.
                let lo = (octaves_low - gen_octaves).ceil() as i32;
                let hi = (octaves_high - gen_octaves).floor() as i32;
                assert!(lo <= hi, "some nPer is audible for nGen {n_gen}");
                let needed = if lo > 0 {
                    lo
                } else if hi < 0 {
                    hi
                } else {
                    0
                };
                extreme = extreme.max(needed.abs());
                assert!((MIN_NPER_TRANSPORT..=MAX_NPER_TRANSPORT).contains(&needed));
            }
        }
        assert!(extreme <= 22, "most extreme needed nPer {extreme}");
        assert_eq!(MAX_NPER_TRANSPORT - MIN_NPER_TRANSPORT, 127);
    }
}
