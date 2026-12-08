// SPDX-License-Identifier: MPL-2.0
//! The Tone Diamond point a score states beside its generator and period
//! (owner decision 2026-11-17), and the one frequency calculation a note
//! sounds at (owner ruling 2026-11-14: notation uses the calculation sound
//! production uses, `dt_tuning::lattice_frequency`).

use crate::MeloStaffError;
use dt_tuning::DtTuning;
use serde::{Deserialize, Serialize};

/// A Tone Diamond point `(x, y)`: `x` from 0 to 100, `y` from -100 to 100,
/// inside the diamond. Its ranges and the inside-the-diamond rule are
/// [`DtTuning`]'s; this type states the point and holds no second copy of
/// them. Only `y` changes a note's frequency: it pulls each note toward the
/// temperament's just-intonation pitch.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToneDiamondPointV1 {
    pub x: f32,
    pub y: f32,
}

/// The current tuning of a staff state as the sound side holds it. No stated
/// point is the neutral point `(0, 0)`, which pulls no note (`KERN-020`).
pub(crate) fn staff_tuning(
    period_cents: f64,
    generator_cents: f64,
    reference_frequency_hz: f64,
    point: Option<ToneDiamondPointV1>,
) -> Result<DtTuning, MeloStaffError> {
    let point = point.unwrap_or(ToneDiamondPointV1 { x: 0.0, y: 0.0 });
    DtTuning::new(period_cents, generator_cents, reference_frequency_hz, point.x, point.y)
        .map_err(MeloStaffError::Tuning)
}
