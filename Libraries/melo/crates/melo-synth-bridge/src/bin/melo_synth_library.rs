// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Writes the MeloPresto Sound library text that the MeloPresto Synth plug-in
//! bundle carries (`Contents/Resources/melo_sound_library.json`) from a library
//! folder laid out like `Sounds/library/`. The CMake build of the bundle and
//! `tools/test_melo_synth_vst3.sh` run it; the form is described in
//! `melo_synth_bridge::melo_synth::library`. Only syntonic sounds are included;
//! the temperament definitions remain available for stated tuning.
//!
//! Usage: `melo_synth_library <Sounds/library> <out.json>`

use melo_synth_bridge::melo_synth::library::syntonic_library_text_from_dir;
use std::path::Path;

fn main() {
    const USAGE: &str = "usage: melo_synth_library <Sounds/library> <out.json>";
    let library_dir = std::env::args().nth(1).expect(USAGE);
    let out_path = std::env::args().nth(2).expect(USAGE);
    let text =
        syntonic_library_text_from_dir(Path::new(&library_dir)).expect("read the library folder");
    let library = melo_api::read_sound_library_text(&text).expect("the written text reads back");
    std::fs::write(&out_path, &text).expect("write the library text");
    println!(
        "{out_path}: {} temperaments, {} bodies, {} sounds",
        library.temperaments.len(),
        library.bodies.len(),
        library.sounds.len()
    );
}
