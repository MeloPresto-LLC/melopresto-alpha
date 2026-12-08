// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! What an instance asks of the instrument it holds. The library offers two
//! plug-ins from one service, MeloPresto Synth and MeloPresto Singer; an
//! instance of either is the same [`crate::plugin::Instance`] code (the
//! bounds, the guards, the handles and the release rules) around one engine.

use melo_synth_bridge::melo_synth::{MeloSynth, OpTranslator, SynthControl, SynthView, TimedOp, Translation};

/// AAP packets form an ordered stream, including when several packets
/// share a sample offset. A quick note's end must not pass its start.
struct AapOrder;

impl OpTranslator for AapOrder {
    type Record = TimedOp;

    fn offset(record: &TimedOp) -> u32 { record.sample_offset }
    fn rank(_: &TimedOp) -> u8 { 0 }
    fn translate(&mut self, record: &TimedOp, _: &dyn SynthView) -> Translation {
        Translation::Apply(record.op)
    }
}

/// The instrument of one instance: what `process` plays. Only the holder of
/// the instance's exclusion touches it.
pub trait Engine: Send + 'static {
    /// The engine's side for calls made off the audio thread while
    /// `process` may run on another.
    type Control: Control;

    /// Prepare for blocks of at most `max_frames` frames at `sample_rate`
    /// (allocates; ends every note).
    fn prepare(&mut self, sample_rate: f64, max_frames: u32) -> Result<(), String>;

    fn is_prepared(&self) -> bool;

    /// Drop every note at once.
    fn reset(&mut self);

    /// Take a whole stated tuning state, with no note sounding (off the
    /// audio thread, holding the exclusion).
    fn prepare_stated(&mut self, snapshot: melo_api::DtSnapshotDto) -> Result<(), String>;

    /// Apply `ops` within `[0, frames)`, each at its sample offset, and
    /// render `frames` frames into `left` and `right`. Operations sharing
    /// an offset keep their incoming packet order. Allocation-free.
    /// False when nothing could be rendered (the caller then writes silence).
    fn render(&mut self, ops: &[TimedOp], left: &mut [f32], right: &mut [f32], frames: usize) -> bool;
}

/// An engine's off-thread side: presets and state. It never touches what
/// `process` uses.
pub trait Control: Send + Sync + 'static {
    /// Ask for preset `index`, adopted at the next block.
    fn request_preset(&self, index: u32) -> Result<(), String>;

    /// The state now, as bytes.
    fn state_bytes(&self) -> Vec<u8>;

    /// Validate and stage a state; a refused state changes nothing. The
    /// refusal is in the engine's own words.
    fn state_apply(&self, bytes: &[u8]) -> Result<(), String>;
}

impl Engine for MeloSynth {
    type Control = SynthControl;

    fn prepare(&mut self, sample_rate: f64, max_frames: u32) -> Result<(), String> {
        MeloSynth::prepare(self, sample_rate, max_frames)
    }

    fn is_prepared(&self) -> bool {
        MeloSynth::is_prepared(self)
    }

    fn reset(&mut self) {
        MeloSynth::reset(self)
    }

    fn prepare_stated(&mut self, snapshot: melo_api::DtSnapshotDto) -> Result<(), String> {
        self.prepare_snapshot(snapshot).map(|_| ())
    }

    fn render(&mut self, ops: &[TimedOp], left: &mut [f32], right: &mut [f32], frames: usize) -> bool {
        self.process_with(&mut AapOrder, ops, left, right, frames).is_ok()
    }
}

impl Control for SynthControl {
    fn request_preset(&self, index: u32) -> Result<(), String> {
        self.request_instrument(index)
    }

    fn state_bytes(&self) -> Vec<u8> {
        SynthControl::state_bytes(self)
    }

    fn state_apply(&self, bytes: &[u8]) -> Result<(), String> {
        SynthControl::state_apply(self, bytes).map_err(|error| format!("{error:?}"))
    }
}
