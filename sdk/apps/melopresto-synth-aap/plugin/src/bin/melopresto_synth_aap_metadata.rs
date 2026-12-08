// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Writes the plug-in's `res/xml/aap_metadata.xml` (MeloPresto Jammer's
//! module `synth-plugin`) from MeloPresto Synth's parameter registry and the
//! catalog of the MeloPresto Sound library MeloPresto Jammer ships.
//!
//! Usage: `melopresto_synth_aap_metadata <Sounds/library> <version name> <out.xml>`

use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melopresto_synth_aap::metadata::aap_metadata_xml;
use melopresto_synth_aap::plugin::configured_synth;

fn main() {
    const USAGE: &str =
        "usage: melopresto_synth_aap_metadata <Sounds/library> <version name> <out.xml>";
    let dir = std::env::args().nth(1).expect(USAGE);
    let version = std::env::args().nth(2).expect(USAGE);
    let out = std::env::args().nth(3).expect(USAGE);
    let library = library_text_from_dir(std::path::Path::new(&dir))
        .expect("read the MeloPresto Sound library");
    let synth = configured_synth(&library, false).expect("MeloPresto Synth");
    let xml = aap_metadata_xml(&synth, &version);
    if let Some(parent) = std::path::Path::new(&out).parent() {
        std::fs::create_dir_all(parent).expect("create the output folder");
    }
    std::fs::write(&out, xml).expect("write aap_metadata.xml");
    println!("{out}: {} sounds", synth.instrument_count());
}
