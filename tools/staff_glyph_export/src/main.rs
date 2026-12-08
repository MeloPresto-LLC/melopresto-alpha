// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Writes the checked MeloPresto Staff glyph assets (`GEN-003`): one SVG file
//! for each glyph, a specimen sheet that shows all of them with their names,
//! and a README.
//!
//! The Kernel owns each glyph's shape. This tool reads the shapes through
//! `melo_api::melo_staff_glyph_rendering_v1_json`, has the SDK crate
//! `melo-staff-glyph-markup` write each glyph's SVG markup from them, and
//! restates none of them (`API-002`, `KERN-015`). The names, the construction
//! sentences and the provenance statement printed in the assets are this
//! tool's own text.
//!
//! Run from `Libraries/melo/`:
//! `cargo run -p staff-glyph-export` writes the files;
//! `cargo run -p staff-glyph-export -- --check` fails if a file on disk differs.

use serde_json::Value;
use std::fs;
use std::path::PathBuf;

/// Rights and authorship statement carried into the exported assets.
const PROVENANCE: &str = "Constructed programmatically for the JiMS Foundation, 2026-08-13, \
     from the documented geometric rules in melo-staff/src/glyphs.rs (tool: this Rust source; \
     author of record: Jim Plamondon, JiMS Foundation; construction executed by Claude under \
     owner direction). No third-party outline was traced or copied.";

/// Exact regeneration command for the checked glyph assets (`GEN-003`).
const REGENERATE_WITH: &str =
    "cargo run -p staff-glyph-export (writes crates/melo-staff/assets/glyphs/)";

/// The name and the one-sentence construction rule printed for each glyph,
/// keyed by the Kernel's glyph identifier.
const GLYPH_TEXT: [(&str, &str, &str); 6] = [
    (
        "crescent-clef",
        "Crescent clef (horns point to Do)",
        "An octave-tall outer oval (1200 cents tall, 1600 cents wide, outline at \
         the Do-line pen width, top and bottom overlying the Do-lines) and an inner \
         circle of diameter 1200 cents; right halves deleted; the left semi-ellipse \
         and left semicircle close into a crescent, filled white, stroked black, \
         whose tips lie on and point to the Do-lines.",
    ),
    (
        "tonic-indicator",
        "Tonic indicator (marks the current tonic)",
        "Hollow vertex-up square: black outline (10-cent pen), transparent fill, \
         130 cents tall at staff scale against 100-cent scale dots, so the \
         underlying dot shows through; over a triangle dot the ring alone shifts \
         one twelfth of the dot height toward the triangle's centroid.",
    ),
    (
        "notehead-sharp",
        "Sharp notehead",
        "The notehead triangle: equilateral, side 460, bounding box centered; \
         vertex-up orientation: one step sharp-wise from natural.",
    ),
    (
        "notehead-flat",
        "Flat notehead",
        "The same notehead triangle rotated 180 degrees (edge-up orientation): \
         one step flat-wise from natural. Not a separate glyph.",
    ),
    (
        "notehead-double-sharp",
        "Double-sharp notehead",
        "The same notehead square rotated 45 degrees (vertex-up orientation): \
         two steps sharp-wise from natural. Not a separate glyph.",
    ),
    (
        "notehead-double-flat",
        "Double-flat notehead",
        "The notehead square (half-side 200), edge-up orientation: two steps \
         flat-wise from natural.",
    ),
];

/// One glyph as the Kernel states it, with this tool's text for it.
struct Glyph {
    slug: String,
    markup: String,
    anchor_y: f64,
    design_height: f64,
    staff_height_cents: f64,
    label: &'static str,
    rule: &'static str,
}

/// The Kernel's glyphs, in the Kernel's order, and its Do-line pen width in cents.
fn kernel_glyphs() -> (Vec<Glyph>, f64) {
    let rendering: Value = serde_json::from_str(
        &melo_api::melo_staff_glyph_rendering_v1_json().expect("Kernel glyph rendering"),
    )
    .expect("glyph rendering is JSON");
    let number = |value: &Value, name: &str| {
        value[name]
            .as_f64()
            .unwrap_or_else(|| panic!("glyph rendering has no number {name}"))
    };
    let glyphs = rendering["glyphs"]
        .as_array()
        .expect("glyph list")
        .iter()
        .map(|glyph| {
            let slug = glyph["slug"].as_str().expect("glyph slug").to_string();
            let (_, label, rule) = GLYPH_TEXT
                .iter()
                .find(|(known, _, _)| *known == slug)
                .unwrap_or_else(|| panic!("this tool has no name or rule for glyph {slug}"));
            Glyph {
                markup: melo_staff_glyph_markup::glyph_markup(glyph).expect("glyph markup"),
                anchor_y: number(glyph, "anchor_y"),
                design_height: number(glyph, "design_height"),
                staff_height_cents: number(glyph, "staff_height_cents"),
                label,
                rule,
                slug,
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        glyphs.len(),
        GLYPH_TEXT.len(),
        "this tool names a glyph the Kernel does not have"
    );
    (glyphs, number(&rendering, "do_pen_cents"))
}

/// Standalone SVG document for one glyph (monochrome, high contrast).
fn svg_document(glyph: &Glyph) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!-- {slug}: canonical MeloPresto Staff glyph source (generated file).\n     \
         Rule: {rule}\n     \
         Provenance: {PROVENANCE}\n     \
         Regenerate: {REGENERATE_WITH} -->\n\
         <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1000 1000\" width=\"1000\" height=\"1000\">\n\
         <rect width=\"1000\" height=\"1000\" fill=\"white\"/>\n\
         {markup}\n\
         </svg>\n",
        slug = glyph.slug,
        rule = glyph.rule,
        markup = glyph.markup,
    )
}

/// The labeled all-glyph specimen sheet as an SVG document: every glyph at
/// engraving scale, monochrome, high contrast, with its name beneath it.
fn specimen_svg(glyphs: &[Glyph], do_pen_cents: f64) -> String {
    let mut cells = String::new();
    for (index, glyph) in glyphs.iter().enumerate() {
        let col = index % 4;
        let row = index / 4;
        let tx = 60 + col * 480;
        let ty = 80 + row * 520;
        if glyph.slug == "crescent-clef" {
            // Staff context for the clef: MeloPresto Staff lines fall every 200
            // cents in 12-TET (lines and spaces alternate as locations);
            // Do-lines at the octave boundaries, where the tips land. The
            // clef's own height in design units and in cents gives the scale.
            let units_per_cent = glyph.design_height / glyph.staff_height_cents;
            let center_y = glyph.anchor_y + glyph.design_height / 2.0;
            let half_height_cents = glyph.staff_height_cents / 2.0;
            let pen = do_pen_cents * units_per_cent;
            for line in 0..7 {
                let cents = f64::from(line) * 200.0;
                let y_units = center_y - (half_height_cents - cents) * units_per_cent;
                let y = ty as f64 + y_units * 0.4;
                let stroke = if line == 0 || line == 6 {
                    "black"
                } else {
                    "#bbbbbb"
                };
                cells.push_str(&format!(
                    "<line x1=\"{x1}\" y1=\"{y:.1}\" x2=\"{x2}\" y2=\"{y:.1}\" stroke=\"{stroke}\" stroke-width=\"{w:.1}\"/>\n",
                    x1 = tx - 30,
                    x2 = tx + 430,
                    w = pen * 0.4,
                ));
            }
        }
        cells.push_str(&format!(
            "<g transform=\"translate({tx},{ty}) scale(0.4)\">{markup}</g>\n\
             <text x=\"{label_x}\" y=\"{label_y}\" font-family=\"sans-serif\" font-size=\"30\" \
             text-anchor=\"middle\" fill=\"black\">{label}</text>\n",
            markup = glyph.markup.replace("clef-body", "clef-body-specimen"),
            label_x = tx + 200,
            label_y = ty + 460,
            label = glyph.label,
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!-- Canonical MeloPresto Staff glyph specimen (generated file).\n     \
         Provenance: {PROVENANCE}\n     \
         Regenerate: {REGENERATE_WITH} -->\n\
         <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 2000 1160\" width=\"2000\" height=\"1160\">\n\
         <rect width=\"2000\" height=\"1160\" fill=\"white\"/>\n\
         <text x=\"1000\" y=\"46\" font-family=\"sans-serif\" font-size=\"36\" text-anchor=\"middle\" \
         fill=\"black\">MeloPresto Staff canonical glyph set — specimen (melostaff-v1)</text>\n\
         {cells}\
         <text x=\"1000\" y=\"1130\" font-family=\"sans-serif\" font-size=\"18\" text-anchor=\"middle\" \
         fill=\"black\">Rights-clean geometric constructions; no third-party outline traced or copied. \
         See assets README for rules and provenance.</text>\n\
         </svg>\n"
    )
}

fn readme(glyphs: &[Glyph]) -> String {
    let mut readme = String::from(
        "# MeloPresto Staff canonical glyph assets\n\nGenerated files — do not hand-edit \
         (`GEN-001`).\n\nRegenerate with: `",
    );
    readme.push_str(REGENERATE_WITH);
    readme.push_str("`\n\n## Provenance\n\n");
    readme.push_str(PROVENANCE);
    readme.push_str("\n\n## Construction rules\n\n");
    for glyph in glyphs {
        readme.push_str(&format!(
            "- **{}** (`{}.svg`): {}\n",
            glyph.label, glyph.slug, glyph.rule
        ));
    }
    readme
}

/// Every asset this tool owns: file name and contents.
fn assets() -> Vec<(String, String)> {
    let (glyphs, do_pen_cents) = kernel_glyphs();
    let mut files: Vec<(String, String)> = glyphs
        .iter()
        .map(|glyph| (format!("{}.svg", glyph.slug), svg_document(glyph)))
        .collect();
    files.push(("specimen.svg".into(), specimen_svg(&glyphs, do_pen_cents)));
    files.push(("README.md".into(), readme(&glyphs)));
    files
}

fn assets_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../Libraries/melo/crates/melo-staff/assets/glyphs")
}

/// The names of the assets whose file on disk is missing or differs, and of
/// files on disk that this tool does not write.
fn stale_assets() -> Vec<String> {
    let dir = assets_dir();
    let files = assets();
    let mut stale: Vec<String> = files
        .iter()
        .filter(|(name, contents)| {
            fs::read_to_string(dir.join(name)).ok().as_deref() != Some(contents.as_str())
        })
        .map(|(name, _)| name.clone())
        .collect();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !files.iter().any(|(known, _)| *known == name) {
                stale.push(format!("{name} (not written by this tool)"));
            }
        }
    }
    stale.sort();
    stale
}

fn main() {
    let check = std::env::args().any(|argument| argument == "--check");
    if check {
        let stale = stale_assets();
        if !stale.is_empty() {
            eprintln!("glyph assets differ from the generator: {}", stale.join(", "));
            std::process::exit(1);
        }
        println!("glyph assets match the generator");
        return;
    }
    let dir = assets_dir();
    fs::create_dir_all(&dir).expect("assets directory");
    for (name, contents) in assets() {
        fs::write(dir.join(&name), contents).unwrap_or_else(|error| panic!("write {name}: {error}"));
    }
    println!("glyph assets written to {}", dir.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kernel_glyph_has_a_name_and_a_rule_and_the_assets_carry_the_provenance() {
        let (glyphs, _) = kernel_glyphs();
        assert_eq!(glyphs.len(), 6, "the canonical set has six glyphs");
        for glyph in &glyphs {
            assert!(!glyph.label.is_empty() && !glyph.rule.is_empty(), "{}", glyph.slug);
        }
        assert!(PROVENANCE.contains("No third-party outline"));
    }

    #[test]
    fn svg_sources_are_well_formed_vectors() {
        let (glyphs, _) = kernel_glyphs();
        for glyph in &glyphs {
            let svg = svg_document(glyph);
            assert!(svg.starts_with("<?xml"), "{}: XML prolog", glyph.slug);
            assert!(svg.contains("<svg"), "{}: svg root", glyph.slug);
            assert!(svg.contains("</svg>"), "{}: closed root", glyph.slug);
            assert!(
                svg.contains("viewBox=\"0 0 1000 1000\""),
                "{}: design-grid viewBox",
                glyph.slug
            );
            assert!(
                svg.contains("<path") || svg.contains("<circle") || svg.contains("<ellipse"),
                "{}: carries vector geometry",
                glyph.slug
            );
            assert!(
                !svg.contains("<image") && !svg.contains("xlink:href"),
                "{}: no embedded raster or external reference",
                glyph.slug
            );
            assert!(
                svg.contains("Regenerate:"),
                "{}: generated-asset label with rebuild command (GEN-003)",
                glyph.slug
            );
        }
    }

    #[test]
    fn generation_is_deterministic_and_the_checked_assets_match() {
        assert_eq!(assets(), assets(), "generation is deterministic");
        assert_eq!(
            stale_assets(),
            Vec::<String>::new(),
            "run `cargo run -p staff-glyph-export` from Libraries/melo"
        );
    }
}
