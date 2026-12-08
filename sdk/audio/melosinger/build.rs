// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
fn main() {
    // API-002: canonical identities come through the existing Kernel API at
    // build time. The real-time sample player never constructs theory facts.
    let catalogue = melo_api::canonical_note_class_catalog();
    let recorded = std::fs::read_to_string("assets/catalogue.tsv").unwrap();
    let classes: Vec<_> = recorded
        .lines()
        .filter(|l| l.starts_with("class\t"))
        .collect();
    assert_eq!(classes.len(), catalogue.len());
    for (line, (g, name)) in classes.iter().zip(&catalogue) {
        assert_eq!(*line, format!("class\t{g}\t{name}"));
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(
        out.join("catalogue.rs"),
        format!(
            "const MIN_NGEN:i32={}; const MAX_NGEN:i32={};\n",
            catalogue.first().unwrap().0,
            catalogue.last().unwrap().0
        ),
    )
    .unwrap();
    println!("cargo:rerun-if-changed=assets/catalogue.tsv");
}
