// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The MeloPresto Synth parameter registry — the ONE source for the frozen host
//! parameters (identifiers, names, units, legal ranges, normalized mapping,
//! defaults, automation flags, state-introduction versions; GEN-001). The
//! C ABI, the VST3 controller and the state envelope all read it; nothing
//! else declares a parameter.
//!
//! Every range, and every default the Kernel states, is read at run time from
//! the Kernel's live-parameter table (`melo_api::live_param_schema_json`, one
//! row per parameter key) and is not written here. The table gives no default
//! for a parameter whose value the loaded MeloPresto Sound owns (volume, the
//! generator, the period, the two Tone Diamond coordinates); for those the
//! plug-in states its own starting value below, except the generator, whose
//! start is the universal default for a new staff's generator
//! (`melo_api::universal_defaults_json`, `KERN-009`). The instrument list has
//! no row in the table: its range is 0..N−1 over the library the host hands in.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Frozen host parameter identifiers (owner decision 2026-08-19). This list
/// is their one Rust authority (`KERN-013`); the C header repeats it and
/// `tests/melo_synth_abi_contract.rs` holds the two together.
pub const PARAM_OUTPUT_VOLUME: u32 = 0x4A53_0001;
pub const PARAM_AROUSAL: u32 = 0x4A53_0010;
pub const PARAM_BLUE_AXIS: u32 = 0x4A53_0011;
pub const PARAM_GENERATOR_CENTS: u32 = 0x4A53_0020;
pub const PARAM_PERIOD_CENTS: u32 = 0x4A53_0021;
pub const PARAM_TONE_DIAMOND_X: u32 = 0x4A53_0022;
pub const PARAM_TONE_DIAMOND_Y: u32 = 0x4A53_0023;
pub const PARAM_INSTRUMENT: u32 = 0x4A53_0030;

/// One numeric entry of the Kernel's universal-defaults table (`KERN-009`).
/// The table is parsed once, on first use (engine creation, off the audio thread).
fn universal_default(name: &str) -> f64 {
    static TABLE: OnceLock<serde_json::Value> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        serde_json::from_str(&melo_api::universal_defaults_json())
            .expect("the universal defaults are a JSON object")
    });
    table[name].as_f64().expect("the universal default named here is a number")
}

/// One row of the Kernel's live-parameter table: the legal range and, when the
/// Kernel states one, the value a new engine starts with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveParamRow {
    pub min: f64,
    pub max: f64,
    pub default: Option<f64>,
}

/// The row of the Kernel's live-parameter table for `key`. `melo-api` returns
/// the table as JSON (`live_param_schema_json`); the plug-in parses it once, on
/// first use (engine creation, off the audio thread).
pub fn live_param_row(key: &str) -> LiveParamRow {
    static TABLE: OnceLock<HashMap<String, LiveParamRow>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let json = melo_api::live_param_schema_json()
            .expect("melo-api writes its live-parameter table as JSON");
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(&json).expect("the live-parameter table is a JSON list");
        rows.iter()
            .map(|row| {
                let id = row["id"].as_str().expect("every row has an id");
                let number = |field: &str| {
                    row[field]
                        .as_f64()
                        .unwrap_or_else(|| panic!("row {id}: {field} is a number"))
                };
                (
                    id.to_string(),
                    LiveParamRow {
                        min: number("min"),
                        max: number("max"),
                        default: row.get("default").and_then(serde_json::Value::as_f64),
                    },
                )
            })
            .collect()
    });
    *table
        .get(key)
        .unwrap_or_else(|| panic!("the Kernel's live-parameter table has no row {key}"))
}

/// The Kernel's stated default for `key`; panics if the table leaves the
/// value to the sound (then the plug-in states its own default instead).
fn live_param_default(key: &str) -> f64 {
    live_param_row(key)
        .default
        .unwrap_or_else(|| panic!("the Kernel's live-parameter table states no default for {key}"))
}

/// The registry order (also the index order reported through the C ABI).
pub const PARAM_IDS: [u32; 8] = [
    PARAM_OUTPUT_VOLUME,
    PARAM_AROUSAL,
    PARAM_BLUE_AXIS,
    PARAM_GENERATOR_CENTS,
    PARAM_PERIOD_CENTS,
    PARAM_TONE_DIAMOND_X,
    PARAM_TONE_DIAMOND_Y,
    PARAM_INSTRUMENT,
];

/// Retired identifiers are reserved here so they are never reissued.
pub const RETIRED_PARAM_IDS: [u32; 0] = [];

pub const FLAG_AUTOMATABLE: u32 = 1;
pub const FLAG_LIST: u32 = 2;

/// The state-envelope version that introduced every current parameter.
pub const STATE_VERSION_1: u32 = 1;
pub const STATE_VERSION_2: u32 = 2;

/// One registry entry. `step_count` is 0 for continuous parameters; the
/// instrument list's step count is the catalog size minus one and is filled
/// in by [`ParamSpec::instrument`] at engine creation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamSpec {
    pub id: u32,
    pub key: &'static str,
    pub title: &'static str,
    pub short_title: &'static str,
    pub units: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub step_count: i32,
    pub flags: u32,
    pub state_version: u32,
}

impl ParamSpec {
    /// The table leaves the volume to the loaded sound; 0.5 is the plug-in's own
    /// starting value until the engine's live value is read back.
    pub fn output_volume() -> Self {
        let row = live_param_row("global.volume");
        Self {
            id: PARAM_OUTPUT_VOLUME,
            key: "global.volume",
            title: "Output Volume",
            short_title: "Volume",
            units: "",
            min: row.min,
            max: row.max,
            default: 0.5,
            step_count: 0,
            flags: FLAG_AUTOMATABLE,
            state_version: STATE_VERSION_1,
        }
    }

    pub fn arousal() -> Self {
        let row = live_param_row("expression_axis.arousal");
        Self {
            id: PARAM_AROUSAL,
            key: "expression_axis.arousal",
            title: "Arousal",
            short_title: "Arousal",
            units: "",
            min: row.min,
            max: row.max,
            default: live_param_default("expression_axis.arousal"),
            step_count: 0,
            flags: FLAG_AUTOMATABLE,
            state_version: STATE_VERSION_1,
        }
    }

    pub fn blue_axis() -> Self {
        let row = live_param_row("blue.axis");
        Self {
            id: PARAM_BLUE_AXIS,
            key: "blue.axis",
            title: "Blue Axis",
            short_title: "Blue",
            units: "",
            min: row.min,
            max: row.max,
            default: live_param_default("blue.axis"),
            step_count: 0,
            flags: FLAG_AUTOMATABLE,
            state_version: STATE_VERSION_1,
        }
    }

    /// The live-parameter table leaves the generator to the loaded sound; the
    /// starting value is the universal default for a new staff's generator,
    /// read from the Kernel's universal-defaults table (`KERN-009`).
    pub fn generator_cents() -> Self {
        let row = live_param_row("tuning.generator_cents");
        Self {
            id: PARAM_GENERATOR_CENTS,
            key: "tuning.generator_cents",
            title: "Generator",
            short_title: "Gen",
            units: "cents",
            min: row.min,
            max: row.max,
            default: universal_default("new_staff_generator_cents"),
            step_count: 0,
            flags: FLAG_AUTOMATABLE,
            state_version: STATE_VERSION_1,
        }
    }

    /// The table leaves the period to the loaded sound; 1200.0 is the plug-in's
    /// own starting value until the engine's live value is read back.
    pub fn period_cents() -> Self {
        let row = live_param_row("tuning.period_cents");
        Self {
            id: PARAM_PERIOD_CENTS,
            key: "tuning.period_cents",
            title: "Period",
            short_title: "Period",
            units: "cents",
            min: row.min,
            max: row.max,
            default: 1200.0,
            step_count: 0,
            flags: FLAG_AUTOMATABLE,
            state_version: STATE_VERSION_1,
        }
    }

    /// The table leaves the Tone Diamond to the loaded sound; 0.0 is the
    /// plug-in's own starting value.
    pub fn tone_diamond_x() -> Self {
        let row = live_param_row("tuning.tone_diamond.x");
        Self {
            id: PARAM_TONE_DIAMOND_X,
            key: "tuning.tone_diamond.x",
            title: "Tone Diamond X",
            short_title: "Diamond X",
            units: "percent",
            min: row.min,
            max: row.max,
            default: 0.0,
            step_count: 0,
            flags: FLAG_AUTOMATABLE,
            state_version: STATE_VERSION_2,
        }
    }

    /// The table leaves the Tone Diamond to the loaded sound; 0.0 is the
    /// plug-in's own starting value.
    pub fn tone_diamond_y() -> Self {
        let row = live_param_row("tuning.tone_diamond.y");
        Self {
            id: PARAM_TONE_DIAMOND_Y,
            key: "tuning.tone_diamond.y",
            title: "Tone Diamond Y",
            short_title: "Diamond Y",
            units: "percent",
            min: row.min,
            max: row.max,
            default: 0.0,
            step_count: 0,
            flags: FLAG_AUTOMATABLE,
            state_version: STATE_VERSION_2,
        }
    }

    /// The instrument list over a catalog of `count` entries; `default_index`
    /// is the engine's initial selection.
    pub fn instrument(count: usize, default_index: usize) -> Self {
        let count = count.max(1);
        Self {
            id: PARAM_INSTRUMENT,
            key: "instrument",
            title: "Instrument",
            short_title: "Instr",
            units: "",
            min: 0.0,
            max: (count - 1) as f64,
            default: default_index.min(count - 1) as f64,
            step_count: (count - 1) as i32,
            flags: FLAG_AUTOMATABLE | FLAG_LIST,
            state_version: STATE_VERSION_1,
        }
    }

    /// Normalized `[0, 1]` → declared plain unit (clamped; discrete lists
    /// round to the nearest step).
    pub fn normalized_to_plain(&self, normalized: f64) -> f64 {
        let n = if normalized.is_finite() {
            normalized.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if self.step_count > 0 {
            self.min + (n * f64::from(self.step_count)).round()
        } else {
            self.min + n * (self.max - self.min)
        }
    }

    /// Declared plain unit → normalized `[0, 1]` (clamped).
    pub fn plain_to_normalized(&self, plain: f64) -> f64 {
        let p = if plain.is_finite() {
            plain.clamp(self.min, self.max)
        } else {
            self.default
        };
        if self.step_count > 0 {
            (p - self.min).round() / f64::from(self.step_count)
        } else if self.max > self.min {
            (p - self.min) / (self.max - self.min)
        } else {
            0.0
        }
    }

    pub fn default_normalized(&self) -> f64 {
        self.plain_to_normalized(self.default)
    }

    /// Index in [`PARAM_IDS`] for a parameter id.
    pub fn index_of(id: u32) -> Option<usize> {
        PARAM_IDS.iter().position(|p| *p == id)
    }
}

/// The full registry for a catalog of `instrument_count` instruments with
/// `default_instrument` initially selected, in [`PARAM_IDS`] order.
pub fn registry(instrument_count: usize, default_instrument: usize) -> [ParamSpec; 8] {
    [
        ParamSpec::output_volume(),
        ParamSpec::arousal(),
        ParamSpec::blue_axis(),
        ParamSpec::generator_cents(),
        ParamSpec::period_cents(),
        ParamSpec::tone_diamond_x(),
        ParamSpec::tone_diamond_y(),
        ParamSpec::instrument(instrument_count, default_instrument),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_the_frozen_identifiers_and_unique() {
        assert_eq!(PARAM_OUTPUT_VOLUME, 0x4A530001);
        assert_eq!(PARAM_AROUSAL, 0x4A530010);
        assert_eq!(PARAM_BLUE_AXIS, 0x4A530011);
        assert_eq!(PARAM_GENERATOR_CENTS, 0x4A530020);
        assert_eq!(PARAM_PERIOD_CENTS, 0x4A530021);
        assert_eq!(PARAM_TONE_DIAMOND_X, 0x4A530022);
        assert_eq!(PARAM_TONE_DIAMOND_Y, 0x4A530023);
        assert_eq!(PARAM_INSTRUMENT, 0x4A530030);
        let mut ids = PARAM_IDS.to_vec();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 8);
        for retired in RETIRED_PARAM_IDS {
            assert!(!PARAM_IDS.contains(&retired));
        }
    }

    #[test]
    fn mapping_round_trips_and_clamps() {
        for spec in registry(30, 0) {
            for n in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let plain = spec.normalized_to_plain(n);
                assert!(plain >= spec.min && plain <= spec.max);
                let back = spec.plain_to_normalized(plain);
                if spec.step_count == 0 {
                    assert!(
                        (back - n).abs() < 1e-12,
                        "{}: {n} -> {plain} -> {back}",
                        spec.key
                    );
                }
            }
            assert_eq!(spec.normalized_to_plain(-1.0), spec.min);
            assert_eq!(spec.normalized_to_plain(2.0), spec.max);
            assert_eq!(spec.normalized_to_plain(f64::NAN), spec.min);
            assert!(
                (spec.default_normalized() - spec.plain_to_normalized(spec.default)).abs() < 1e-12
            );
        }
        let instr = ParamSpec::instrument(30, 4);
        assert_eq!(instr.step_count, 29);
        assert_eq!(instr.normalized_to_plain(1.0), 29.0);
        assert_eq!(instr.normalized_to_plain(0.5), 15.0);
        assert_eq!(instr.plain_to_normalized(4.0), 4.0 / 29.0);
        assert_eq!(instr.default, 4.0);
    }

    /// Every range, and every default the Kernel's live-parameter table states,
    /// is the table's number; the plug-in's own defaults stay where the table
    /// says the sound owns the number.
    #[test]
    fn ranges_and_stated_defaults_come_from_the_live_parameter_table() {
        let table: serde_json::Value =
            serde_json::from_str(&melo_api::live_param_schema_json().unwrap()).unwrap();
        let row = |key: &str| {
            table
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == key)
                .unwrap_or_else(|| panic!("the live-parameter table has a row {key}"))
                .clone()
        };
        for spec in &registry(30, 0)[..7] {
            let r = row(spec.key);
            assert_eq!(spec.min, r["min"].as_f64().unwrap(), "{} min", spec.key);
            assert_eq!(spec.max, r["max"].as_f64().unwrap(), "{} max", spec.key);
            if let Some(default) = r.get("default").and_then(|d| d.as_f64()) {
                assert_eq!(spec.default, default, "{} default", spec.key);
            }
            assert_eq!(live_param_row(spec.key).min, spec.min);
        }
    }

    #[test]
    fn defaults_follow_the_live_engine() {
        assert_eq!(ParamSpec::arousal().default, 0.0);
        assert_eq!(ParamSpec::blue_axis().default, 0.0);
        assert_eq!(ParamSpec::output_volume().default, 0.5);
        assert_eq!(ParamSpec::generator_cents().default, 700.0);
        assert_eq!(ParamSpec::period_cents().default, 1200.0);
        let specs = registry(30, 0);
        assert_eq!(specs[5].key, "tuning.tone_diamond.x");
        assert_eq!(specs[5].min, 0.0);
        assert_eq!(specs[5].max, 100.0);
        assert_eq!(specs[6].key, "tuning.tone_diamond.y");
        assert_eq!(specs[6].min, -100.0);
        assert_eq!(specs[6].max, 100.0);
        assert_eq!(specs[5].state_version, STATE_VERSION_2);
        assert_eq!(specs[6].state_version, STATE_VERSION_2);
    }
}
