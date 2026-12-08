// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The VST3 Dynamic Tonality tuning-profile transaction for one MeloPresto
//! Staff state. The Kernel supplies the state's three tuning numbers through
//! `melo-api`; the `melo-vst3` codec turns them into VST3 parameter points
//! (`KERN-013`). The host chooses only the transport slot, generation and
//! sample offset.

use melo_vst3::profile::KernelTuningProfileV1;
use melo_vst3::{MAX_NGEN_TRANSPORT, MAX_NPER_TRANSPORT, MIN_NGEN_TRANSPORT, MIN_NPER_TRANSPORT};

/// The complete VST3 Dynamic Tonality profile transaction for one MeloPresto
/// Staff state, as JSON text. The state is validated by `melo-api`; the
/// numbers round-trip exactly through the metrics text.
pub fn melo_staff_state_v1_vst3_profile_points_json(
    state_json: &str,
    slot: u32,
    generation: u32,
    sample_offset: u32,
) -> Result<String, String> {
    let metrics: serde_json::Value =
        serde_json::from_str(&melo_api::melo_staff_state_v1_staff_metrics_json(state_json)?)
            .map_err(|error| error.to_string())?;
    let number = |name: &str| {
        metrics[name]
            .as_f64()
            .ok_or_else(|| format!("staff metrics lack {name}"))
    };
    let profile = KernelTuningProfileV1::new(
        1,
        0,
        MIN_NPER_TRANSPORT,
        MAX_NPER_TRANSPORT,
        MIN_NGEN_TRANSPORT,
        MAX_NGEN_TRANSPORT,
        0,
        0,
        number("reference_frequency_hz")?,
        number("period_cents")? / 1200.0,
        number("generator_cents")? / 1200.0,
    )
    .map_err(|error| format!("invalid VST3 tuning profile: {error:?}"))?;
    let points = profile
        .parameter_points(slot, generation, sample_offset)
        .map_err(|error| format!("invalid VST3 profile transaction: {error:?}"))?;
    serde_json::to_string(&points).map_err(|error| error.to_string())
}
