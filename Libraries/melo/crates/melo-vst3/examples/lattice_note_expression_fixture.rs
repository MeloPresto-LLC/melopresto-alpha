// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Regenerate the shared host/plug-in conformance fixture for the MeloPresto Synth
//! lattice note-expression transport from the Kernel constants (GEN-001):
//!
//! ```sh
//! cargo run -p melo-vst3 --example lattice_note_expression_fixture \
//!   > ../../sdk/conformance/melo_lattice_note_expression_v1.json
//! ```
//!
//! `melo-api/tests/host_voice_and_lattice_transport_contract.rs` fails when the tracked
//! file is stale.

fn main() {
    let json = melo_vst3::lattice_note_expression_fixture_json().expect("fixture serializes");
    println!("{json}");
}
