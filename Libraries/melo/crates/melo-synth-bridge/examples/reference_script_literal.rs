// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Print the C initializer list for the MeloPresto Synth reference script (the
//! `kReferenceScript` array in `hosts/vst3/harness/melo_synth_abi_harness.cpp`).
//! A test checks the harness source embeds exactly this text (GEN-002).
fn main() {
    print!(
        "{}",
        melo_synth_bridge::melo_synth::reference_script::reference_script_c_literal()
    );
}
