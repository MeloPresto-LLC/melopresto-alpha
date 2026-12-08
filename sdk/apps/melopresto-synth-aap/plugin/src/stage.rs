// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The plug-in's output stage: a limiter that cannot pass its ceiling, run
//! on what the instance's engine rendered, before the copy into the host's
//! buffers. It is the same stage for MeloPresto Synth and MeloPresto Singer.
//!
//! The wanted gain of a sample is `min(1, ceiling / the larger channel's
//! magnitude)`. The applied gain falls to the wanted gain at once and rises
//! toward it with a one-pole release, so a level held above the ceiling is
//! held at the ceiling by a lowered gain, and both channels and every held
//! note are lowered together. Below the ceiling, with the gain at 1, a
//! sample leaves as the engine rendered it.
//!
//! MeloPresto Synth's engine clips at ±1 inside its own render, at its
//! master gain. So that this clip never acts, the engine runs at
//! [`synth_engine_gain`] and the stage multiplies by [`SYNTH_STAGE_GAIN`]
//! before it limits: the gain before the limiter is the plug-in's master
//! gain as before. 8 is a power of two, so the product is exact.
//!
//! One switch, [`OUTPUT_STAGE`], turns the stage off: the engine then runs
//! at the whole master gain and the instance's output is the engine's
//! render, sample for sample, as it was before the stage existed.

/// The switch. `false` restores the output as it was before the stage:
/// MeloPresto Synth's engine at the whole master gain, no limiter.
pub const OUTPUT_STAGE: bool = true;
/// No sample leaves the stage beyond this magnitude.
pub const STAGE_CEILING: f32 = 0.95;
/// The time constant of the gain's one-pole rise back toward 1.
pub const STAGE_RELEASE_SECONDS: f64 = 0.200;
/// The share of MeloPresto Synth's master gain the stage applies; the
/// engine runs at the master gain divided by it. A power of two.
pub const SYNTH_STAGE_GAIN: f32 = 8.0;

/// The master gain MeloPresto Synth's engine runs at, with the stage on or off.
pub fn synth_engine_gain(master: f32, stage: bool) -> f32 {
    if stage {
        master / SYNTH_STAGE_GAIN
    } else {
        master
    }
}

/// The stage of one instance. Its state is one number, the applied gain.
pub struct OutputStage {
    /// The gain applied before the limiter (MeloPresto Synth: [`SYNTH_STAGE_GAIN`]).
    makeup: f32,
    /// The applied gain, 0 to 1.
    gain: f64,
    /// The share of the way to the wanted gain covered per sample while rising.
    release: f64,
}

impl OutputStage {
    pub fn new(makeup: f32) -> Self {
        let mut stage = Self { makeup, gain: 1.0, release: 0.0 };
        stage.prepare(48_000.0);
        stage
    }

    /// For blocks at `sample_rate`: the release is computed here, once, and
    /// the gain starts at 1. Not for the thread that serves `process`.
    pub fn prepare(&mut self, sample_rate: f64) {
        self.release = 1.0 - (-1.0 / (STAGE_RELEASE_SECONDS * sample_rate)).exp();
        self.gain = 1.0;
    }

    /// The gain back at 1, as after a preparation.
    pub fn reset(&mut self) {
        self.gain = 1.0;
    }

    /// The applied gain now.
    pub fn gain(&self) -> f64 {
        self.gain
    }

    /// Limit `left` and `right` in place. Plain arithmetic: no allocation,
    /// no lock, no call into a mathematics library.
    pub fn run(&mut self, left: &mut [f32], right: &mut [f32]) {
        let (mut gain, release, makeup) = (self.gain, self.release, self.makeup);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let (a, b) = (*l * makeup, *r * makeup);
            let top = a.abs().max(b.abs());
            if !(a.abs() < f32::INFINITY && b.abs() < f32::INFINITY) {
                // A sample that is not a number, or without bound: silence, and the gain as it was.
                *l = 0.0;
                *r = 0.0;
                continue;
            }
            let wanted = if top > STAGE_CEILING { f64::from(STAGE_CEILING / top) } else { 1.0 };
            if wanted < gain {
                gain = wanted;
            } else {
                gain += (wanted - gain) * release;
            }
            let applied = gain as f32;
            // The gain is never above the wanted one; the clamp holds the ceiling against the last
            // bit of the two roundings.
            *l = (a * applied).clamp(-STAGE_CEILING, STAGE_CEILING);
            *r = (b * applied).clamp(-STAGE_CEILING, STAGE_CEILING);
        }
        self.gain = gain;
    }
}
