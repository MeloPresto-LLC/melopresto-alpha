// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The neutral typed operations of MeloPresto Synth. A plug-in shell (the
//! desktop VST3 instrument through [`super::vst3`], the AAP plug-in in
//! MeloPresto Jammer's package through its own crate) translates its wire format into these; the
//! adapter ([`super::adapter::MeloSynth`]) applies them and knows no wire
//! format. Every value is stated in MeloPresto's own terms: a voice is a
//! 32-bit identifier the sender chooses, a pitch is a frequency in hertz or
//! a lattice position, a parameter value is the plain value of the registry
//! parameter.

/// One operation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SynthOp {
    /// Start `voice` at the exact frequency `frequency_hz`, with no lattice
    /// position (a sender that states only pitch).
    NoteStart {
        voice: u32,
        frequency_hz: f64,
        strength: f32,
    },
    /// Start `voice` at the lattice position `(n_per, n_gen)`. The plug-in
    /// sounds the note at its pitch under the plug-in's own tuning state (the
    /// state prepared with [`super::MeloSynth::prepare_snapshot`] and moved
    /// by [`SynthOp::Tuning`]), with the Blue Axis bend, and a held note
    /// follows every later change of the tuning state and of the Blue Axis,
    /// exactly as the in-app synthesizer of MeloPresto Jammer does: both
    /// start the note through the same 2032 note of the Kernel's
    /// sound-production component (`ModalEngine`).
    LatticeNoteStart {
        voice: u32,
        n_per: i32,
        n_gen: i32,
        strength: f32,
    },
    /// End (release) `voice`; its tail keeps sounding.
    NoteEnd { voice: u32 },
    /// Set the held `voice`'s pitch offset, in cents from its start pitch.
    NotePitchOffset { voice: u32, cents: f32 },
    /// Attach the lattice position `(n_per, n_gen)` to the held `voice`.
    NoteLattice { voice: u32, n_per: i32, n_gen: i32 },
    /// Set the registry parameter `id` to its plain value `plain`.
    Param { id: u32, plain: f64 },
    /// Move the tuning state within the prepared temperament: period,
    /// generator, Reference Pitch and Tone Diamond, together. Held lattice
    /// notes retune in place.
    Tuning(melo_api::DtTuningDto),
    /// The motion vibrato intensity, 0 to 1.
    MotionVibrato(f32),
    /// The tremolo intensity, 0 to 1.
    Tremolo(f32),
    /// Release every voice (tails keep sounding).
    AllNotesOff,
    /// Drop every voice and every tail at once.
    Reset,
}

impl SynthOp {
    /// Same-offset application rank: ends and resets, then settings, then
    /// starts, then identity, then pitch offsets. A sender's same-offset
    /// operations therefore apply in one documented order whatever order
    /// they arrive in.
    pub const fn rank(&self) -> u8 {
        match self {
            SynthOp::NoteEnd { .. } | SynthOp::AllNotesOff | SynthOp::Reset => 0,
            SynthOp::Param { .. }
            | SynthOp::Tuning(_)
            | SynthOp::MotionVibrato(_)
            | SynthOp::Tremolo(_) => 1,
            SynthOp::NoteStart { .. } | SynthOp::LatticeNoteStart { .. } => 2,
            SynthOp::NoteLattice { .. } => 3,
            SynthOp::NotePitchOffset { .. } => 4,
        }
    }
}

/// An operation at a sample offset within the block it is handed in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimedOp {
    pub sample_offset: u32,
    pub op: SynthOp,
}

/// What a wire-format translator made of one input record.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Translation {
    /// Apply this operation.
    Apply(SynthOp),
    /// The record was accepted and kept (for example one half of a pair);
    /// nothing is applied yet.
    Held,
    /// The record was refused; it counts in `ProcessInfo::rejected_events`.
    Rejected,
}

/// What a translator may ask of the adapter while it translates, at the
/// moment the record is applied.
pub trait SynthView {
    /// True when `voice` is held or still sounding its tail.
    fn has_voice(&self, voice: u32) -> bool;
    /// The registry parameter `id`'s plain value for the normalized value
    /// `normalized` (None for an unknown parameter).
    fn param_normalized_to_plain(&self, id: u32, normalized: f64) -> Option<f64>;
}

/// A wire format's translation into [`SynthOp`]. The adapter sorts a block's
/// records by `(offset, rank, arrival)` and translates each one just before
/// it applies it, so a translator sees the voices as they are at that moment.
/// `translate` must not allocate.
pub trait OpTranslator {
    type Record: Copy;
    fn offset(record: &Self::Record) -> u32;
    fn rank(record: &Self::Record) -> u8;
    fn translate(&mut self, record: &Self::Record, view: &dyn SynthView) -> Translation;
}

/// The translator for records that already are operations.
#[derive(Debug, Default, Clone, Copy)]
pub struct Neutral;

impl OpTranslator for Neutral {
    type Record = TimedOp;
    fn offset(record: &TimedOp) -> u32 {
        record.sample_offset
    }
    fn rank(record: &TimedOp) -> u8 {
        record.op.rank()
    }
    fn translate(&mut self, record: &TimedOp, _view: &dyn SynthView) -> Translation {
        Translation::Apply(record.op)
    }
}
