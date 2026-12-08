// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Geometry for the logo of the MeloPresto Music System, as JSON on standard
//! output: the canonical button outline at a fingertip width of 1000 units
//! (centred on the origin) and the subscript text of the version number.
//! `tools/generate_melopresto_logo.py` draws the logo from this.
//!
//! Usage: `melopresto-logo-geometry <version>`, where the version is a whole
//! number from 0 up. The logo writes it as the subscript of "Mp", as a
//! button-field writes an octave number.
//!
//! This program belongs to artwork, so it lives with the logo generator and
//! not in the Kernel. It asks the Kernel's front door, `melo-api`, for the same
//! button-field layout an instrument uses and takes one button's outline from
//! it.

/// A fingertip of 25 mm on a screen of 40 pixels per millimetre is 1000 units
/// wide; both values are inside the range the layout accepts.
const FINGER_WIDTH_MM: f64 = 25.0;
const UNITS_PER_MM: f64 = 40.0;
const PANE_SIZE: f64 = 2000.0;

fn main() {
    let version: i32 = match std::env::args().nth(1).map(|text| text.parse::<i32>()) {
        Some(Ok(number)) if number >= 0 => number,
        _ => {
            eprintln!("usage: melopresto-logo-geometry <version>, a whole number from 0 up");
            std::process::exit(2);
        }
    };
    let layout: serde_json::Value = serde_json::from_str(
        &melo_api::whobawi_pane_layout_json(
            PANE_SIZE,
            PANE_SIZE,
            UNITS_PER_MM,
            FINGER_WIDTH_MM,
            false,
            0,
            0,
        )
        .expect("button-field layout"),
    )
    .expect("layout JSON");
    let finger_width = layout["finger_width_px"].as_f64().expect("fingertip width");
    // The layout puts the anchor button's centre at the centre of the pane.
    let centre = PANE_SIZE / 2.0;
    let button = layout["cells"]
        .as_array()
        .expect("cells")
        .iter()
        .find(|cell| cell["center"]["x"] == centre && cell["center"]["y"] == centre)
        .expect("the anchor button");
    let outline: Vec<[f64; 2]> = button["button_vertices"]
        .as_array()
        .expect("button outline")
        .iter()
        .map(|point| {
            [
                point["x"].as_f64().expect("x") - centre,
                point["y"].as_f64().expect("y") - centre,
            ]
        })
        .collect();
    println!(
        "{}",
        serde_json::json!({
            "finger_width": finger_width,
            "outline": outline,
            "version": version,
            "version_subscript": melo_api::octave_number_subscript_text(version),
        })
    );
}
