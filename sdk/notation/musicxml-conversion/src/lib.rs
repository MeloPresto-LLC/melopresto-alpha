// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MusicXML conversion workflows over `melo-api`.
//!
//! Conversion workflows and file rewriters live outside the Kernel
//! (`KERN-015`); the musical derivations they rely on stay in the Kernel and
//! are reached only through `melo-api` (`DEP-006`). This crate holds four of
//! them, each a sequence of `melo-api` calls:
//!
//! - [`melo_stock_musicxml_analysis_v1_json`]: a stock MusicXML score's key and
//!   melody become one MeloPresto staff.
//! - [`melo_ready_diatonic_regions_v1_json`]: conventional key regions become
//!   one Reference Pitch timeline and one staff configuration per region.
//! - [`melo_ready_derivation_v1_json`]: a converted score's notes and staff
//!   settings become one saved tonic-ambit, each staff's fitted extents, each
//!   note's lattice identity and sounding pitch, and the v5 XML carriers.
//! - [`melo_musicxml_enrich_v5`]: a conventional single-part MusicXML score is
//!   rewritten with MeloPresto-MusicXML v5 elements.
//!
//! The Python converter `tools/musicxml_to_melo` runs the example programs
//! `stock_musicxml_v3`, `melo_ready` and `musicxml_v5` of this crate.

mod diatonic_regions;
mod enrich_v5;
mod melo_ready_derivation;
mod score_time;
mod stock_analysis;

pub use diatonic_regions::melo_ready_diatonic_regions_v1_json;
pub use enrich_v5::melo_musicxml_enrich_v5;
pub use melo_ready_derivation::melo_ready_derivation_v1_json;
pub use stock_analysis::melo_stock_musicxml_analysis_v1_json;

pub mod bass_phrase;
pub use bass_phrase::bass_phrase_v1_json;
