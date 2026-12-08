// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloPresto Synth — the Rust side of the MeloPresto audio plug-in (first host: the
//! MeloPresto Synth VST3 instrument in `Libraries/melo/hosts/vst3/`).
//!
//! Layers: [`registry`] (the frozen parameters — one source),
//! [`state`] (versioned transactional envelope), [`ops`] (the neutral typed
//! operations every plug-in shell translates into), [`adapter`] (the engine
//! adapter with the operation timeline, volume ramp and off-thread
//! instrument preparation), [`events`] and [`vst3`] (the C ABI's VST3 event
//! record and its translation, with the lattice pairing) and [`ffi`] (the `extern "C"` surface declared once in
//! `include/melo_synth_abi.h`). Everything reaches the Kernel through
//! `melo-api` (DEP-006, API-001); no musical fact is computed here.

pub mod adapter;
pub mod events;
pub mod ffi;
pub mod library;
pub mod ops;
pub mod reference_script;
pub mod registry;
pub mod state;
pub mod vst3;

pub use adapter::{
    MeloSynth, ProcessError, ProcessInfo, SynthControl, MAX_VOICES, TAIL_SECONDS, VOLUME_RAMP_SECONDS,
};
pub use events::Event;
pub use ops::{OpTranslator, SynthOp, SynthView, TimedOp, Translation};
pub use registry::ParamSpec;
pub use vst3::{Vst3Events, Vst3Synth};
