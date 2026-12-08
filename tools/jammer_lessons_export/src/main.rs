// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Exports, as JSON on standard output, every Kernel fact the lesson pages
//! of `Lessons/jammer_first_lessons/` draw or sound.
//! The program reaches the Kernel only through `melo-api` (`API-002`) and
//! computes nothing musical of its own:
//!
//! * the phone's button-field, upright (portrait) and sideways (landscape):
//!   `melo_api::whobawi_pane_layout_json` at the Kernel's default fingertip
//!   width (`melo_api::universal_defaults_json`), as MeloPresto Jammer's Free
//!   Play asks for it, with `Re0` at the centre of the screen;
//! * note names and octave text: `melo_api::note_name_display_label`,
//!   `melo_api::octave_number`, `melo_api::octave_number_display_text`,
//!   `melo_api::canonical_note_class_catalog`; the White Notes:
//!   `melo_api::is_diatonic`;
//! * interval vectors: `melo_api::interval_for_label_json`; the diatonic
//!   scale's cycle of steps: `melo_api::scale_diatonic_json`; every note a
//!   walk reaches: `melo_api::note_transpose_json`;
//! * the seven modes: for each tonic, the rotation of the cycle that stays on the White Notes, and
//!   the name of the interval from the tonic to each other note of the mode
//!   (`melo_api::interval_for_vector_json`);
//! * the name of the pitch each note sounds, before and after a key change:
//!   `melo_api::melo_staff_default_reference_timeline_v1_json` (the pitch
//!   name of `Re0` on a new staff) and
//!   `melo_api::spelled_pitch_at_displacement_json`, as MeloPresto Jammer's
//!   engine asks for them (`reference_identity.rs`);
//! * the frequency each note sounds: `melo_api::ModalEngine::note_frequency`
//!   on the MeloPresto Sound the app starts on, and
//!   `melo_api::ModalEngine::transpose_reference_by_lattice_interval` for the
//!   key change.
//!
//! With `--cross` the program adds what `Lessons/staff_cross_field/` draws and sounds: a
//! button-field of four row-pairs of 21 note-buttons with its tonnetz edges, the staff's glyphs
//! (`melo_staff_glyph_markup`), and, for each of nine tunings, the height of every note of that field
//! (`melo_api::melo_staff_state_v1_note_cents_above_extent_lower`) and its frequency.
//!
//! With `--pane-for-notes` the program prints only the phone's button-field, held sideways, at the view anchor
//! nearest `Re0` at which every note read from standard input has a note-button
//! (`melo_api::whobawi_pane_view_anchors_for_notes_json`), for `Lessons/crescent_clef_satb/`.
//!
//! With `--held-notes <file.wav>` the program writes sound and no facts: notes held on the Kernel's sound
//! component while the width of the M5 moves along a path, for `Lessons/crescent_clef_satb/One_Fingering.html`.
//! Optional control paths (vibrato and tremolo intensity, arousal, and the Blue Axis) let the same
//! mode sound the motion demonstrations of `Lessons/instruments/`.
//!
//! With `--field <classes> <first row> <last row>` the program prints only the wider button-field cut to those
//! note-classes and rows, for `Lessons/diatonic_set_theory/`.
//!
//! The program checks what it exports and exits non-zero when a check fails.
//! Run from `Libraries/melo/`: `cargo run -q -p jammer-lessons-export` (add `-- --cross` for the above).
#![allow(non_snake_case)]

use melo_api::{
    is_diatonic, note_name_display_label, octave_number, octave_number_display_text, universal_defaults_json,
    whobawi_pane_layout_json, ModalEngine,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The screen of the phone the page draws: the Android emulator MeloPresto
/// Jammer is checked on (1080 by 2400 pixels at 420 pixels per inch).
const SCREEN_PX: (f64, f64) = (1080.0, 2400.0);
const SCREEN_PX_PER_INCH: f64 = 420.0;
/// CSS reference pixel density (96 px per inch): the page's drawing unit.
const PX_PER_MM: f64 = 96.0 / 25.4;
/// The button-field the staff is laid across: 21 note-buttons in each row-pair, and the rows of four row-pairs
/// (counted down the screen from Re0's row).
const CROSS_CLASSES: i32 = 10;
const CROSS_ROWS: (i32, i32) = (-3, 4);
/// The MeloPresto Sound MeloPresto Jammer starts on (`stated_tuning.rs`,
/// `DEFAULT_SOUND_NAME`); the exporter reads the tuning the app states from it.
const APP_SOUND: &str = "Pipes";
/// The intervals the lessons draw or name.
const INTERVAL_LABELS: [&str; 13] =
    ["M2", "m2", "M3", "m3", "M4", "m4", "M5", "m5", "M6", "m6", "M7", "m7", "P8"];
/// The key changes the page shows or is checked against, each named by the
/// interval from `Do0` to the note-button tapped after `Do0`.
const KEY_CHANGES: [&str; 2] = ["M5", "M7"];

/// The button-field of the tonnetz lesson: wider and taller than the phone's screen, with `Re0`
/// still at its centre. It holds the note-classes from `-TONNETZ_CLASSES` to `TONNETZ_CLASSES`
/// (seven fifths each way from Re) in the rows from `-TONNETZ_ROWS` to `TONNETZ_ROWS`.
const TONNETZ_CLASSES: i32 = 7;
const TONNETZ_ROWS: i32 = 4;
/// The three diatonic collections of `Nomenclature.md` ("Diatonic collections"): the lowest of each
/// collection's seven consecutive fifths, and the chord record's `mode` and `borrowed_from_mode`
/// with which the Kernel is asked for the names of the collection's triads. The Parallel Minor
/// Notes are La-mode started on Do; the Parallel Major Notes are Do-mode started on La.
const COLLECTIONS: [(&str, i32, &str, Option<&str>); 3] = [
    ("White Notes", -3, "Do-mode", None),
    ("Parallel Minor Notes", -6, "Do-mode", Some("La-mode")),
    ("Parallel Major Notes", 0, "La-mode", Some("Do-mode")),
];

/// A pair of counts on the Kernel's lattice: periods and generators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct LatticeVec {
    nPer: i32,
    nGen: i32,
}

fn pair(value: &Value) -> LatticeVec {
    LatticeVec {
        nPer: value["nPer"].as_i64().expect("nPer") as i32,
        nGen: value["nGen"].as_i64().expect("nGen") as i32,
    }
}

/// The Kernel's vector for a named interval.
fn interval(label: &str) -> LatticeVec {
    pair(
        &serde_json::from_str(
            &melo_api::interval_for_label_json(label).unwrap_or_else(|error| panic!("interval {label}: {error}")),
        )
        .expect("interval JSON"),
    )
}

/// The Kernel's name for the interval from `from` up to `to`.
fn interval_name(from: LatticeVec, to: LatticeVec) -> Option<String> {
    let named: Value =
        serde_json::from_str(&melo_api::interval_for_vector_json(to.nPer - from.nPer, to.nGen - from.nGen))
            .expect("interval JSON");
    named["name"].as_str().map(str::to_string)
}

/// The note the Kernel reaches from `at` by the interval `by`.
fn transpose(at: LatticeVec, by: LatticeVec) -> LatticeVec {
    pair(
        &serde_json::from_str(
            &melo_api::note_transpose_json(at.nPer, at.nGen, by.nPer, by.nGen).expect("note in scope"),
        )
        .expect("note JSON"),
    )
}

fn class_name(n_gen: i32) -> String {
    melo_api::canonical_note_class_catalog()
        .into_iter()
        .find(|(position, _)| *position == n_gen)
        .expect("a note-class name")
        .1
}

fn n_gen_of(name: &str) -> i32 {
    melo_api::canonical_note_class_catalog()
        .into_iter()
        .find(|(_, found)| found == name)
        .unwrap_or_else(|| panic!("unknown note-class name {name}"))
        .0
}

fn note_at(name: &str, octave: i32) -> LatticeVec {
    pair(
        &serde_json::from_str(&melo_api::note_for_class_octave_json(n_gen_of(name), octave).expect("a note"))
            .expect("note JSON"),
    )
}

fn label_of(note: LatticeVec) -> String {
    note_name_display_label(note.nPer, note.nGen, "melo-canonical-solfa").expect("note name label")
}

/// The pitch name as MeloPresto Jammer writes it on a note-button
/// (`reference_identity.rs`, `pitch_label`): the wording is the app's.
fn pitch_label(spelled_json: &str) -> Option<String> {
    let spelled: Value = serde_json::from_str(spelled_json).ok()?;
    let step = spelled.get("step")?.as_str()?;
    let accidental = match spelled.get("alter")?.as_i64()? {
        0 => "",
        1 => "♯",
        2 => "𝄪",
        -1 => "♭",
        -2 => "𝄫",
        _ => return None,
    };
    let octave = spelled.get("octave")?.as_i64()?;
    Some(format!("{step}{accidental}{octave}"))
}

/// One pane the Kernel lays out with `Re0` at its centre: each note-button's
/// lattice note, with its centre and outline measured from the pane's centre.
struct Pane {
    width: f64,
    height: f64,
    active_diameter_px: f64,
    cells: BTreeMap<LatticeVec, (f64, f64, Value)>,
}

fn pane(width: f64, height: f64, finger_width_mm: f64) -> Pane {
    pane_at(width, height, finger_width_mm, 0, 0)
}

/// The button-field of a pane whose view anchor (the note at the pane's centre) is the note class `anchor_n_gen`
/// in the octave `anchor_octave`.
fn pane_at(width: f64, height: f64, finger_width_mm: f64, anchor_n_gen: i32, anchor_octave: i32) -> Pane {
    let layout: Value = serde_json::from_str(
        &whobawi_pane_layout_json(width, height, PX_PER_MM, finger_width_mm, false, anchor_n_gen, anchor_octave).expect("pane layout"),
    )
    .expect("pane layout is JSON");
    let num = |value: &Value| value.as_f64().expect("layout number");
    let (cx0, cy0) = (width / 2.0, height / 2.0);
    let cells = layout["cells"]
        .as_array()
        .expect("layout cells")
        .iter()
        .map(|cell| {
            let outline: Vec<Value> = cell["button_vertices"]
                .as_array()
                .expect("button outline")
                .iter()
                // Hundredths of a pixel are below anything the page can draw.
                .map(|v| json!([((num(&v["x"]) - cx0) * 100.0).round() / 100.0, ((num(&v["y"]) - cy0) * 100.0).round() / 100.0]))
                .collect();
            (pair(&cell["lattice_point"]), (num(&cell["center"]["x"]) - cx0, num(&cell["center"]["y"]) - cy0, json!(outline)))
        })
        .collect();
    Pane { width, height, active_diameter_px: num(&layout["active_diameter_px"]), cells }
}

/// The sound-library text of the app's starting sound, read from the files
/// of `Sounds/library` unchanged.
fn library_text() -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Sounds/library");
    let texts = |directory: &str, suffix: &str| -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = std::fs::read_dir(root.join(directory))
            .unwrap_or_else(|error| panic!("{directory}: {error}"))
            .map(|entry| entry.expect("directory entry").path())
            .filter(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.ends_with(suffix)))
            .map(|path| {
                (path.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read_to_string(&path).expect("library file"))
            })
            .collect();
        found.sort();
        found
    };
    let only_text = |files: Vec<(String, String)>| files.into_iter().map(|(_, text)| text).collect::<Vec<_>>();
    let sounds: Vec<Value> = texts("sounds", ".melosound")
        .into_iter()
        .map(|(file_name, text)| json!({ "file_name": file_name, "text": text }))
        .collect();
    json!({
        "temperaments": only_text(texts("temperaments", ".temperament.json")),
        "bodies": only_text(texts("bodies", ".body.json")),
        "sounds": sounds,
    })
    .to_string()
}

/// `--pane-for-notes`: reads a list of notes (`[{"nPer":…,"nGen":…}, …]`) on standard input and prints the phone's
/// button-field, held sideways, with a view anchor at which every one of those notes has a note-button. The Kernel
/// says which view anchors do that (`melo_api::whobawi_pane_view_anchors_for_notes_json`); of those, this tool takes
/// the one nearest `Re0`: the fewest note classes away, then the fewest octaves. Exits non-zero when none does.
fn pane_for_notes() {
    let mut notes_text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut notes_text).expect("notes on standard input");
    let asked: Vec<LatticeVec> = serde_json::from_str::<Value>(&notes_text).expect("notes are JSON").as_array().expect("a list of notes").iter().map(pair).collect();
    let defaults: Value = serde_json::from_str(&universal_defaults_json()).expect("defaults JSON");
    let finger_width_mm = defaults["fingertip_width_mm"].as_f64().expect("fingertip width");
    let (long, short) = (SCREEN_PX.1 / SCREEN_PX_PER_INCH * 96.0, SCREEN_PX.0 / SCREEN_PX_PER_INCH * 96.0);
    let reply: Value = serde_json::from_str(
        &melo_api::whobawi_pane_view_anchors_for_notes_json(long, short, PX_PER_MM, finger_width_mm, false, &notes_text).expect("view anchors"),
    )
    .expect("view anchors are JSON");
    let anchors = reply["anchors"].as_array().expect("anchors");
    let whole = |value: &Value| value.as_i64().expect("a whole number");
    let Some(anchor) = anchors.iter().min_by_key(|a| (whole(&a["n_gen"]).abs(), whole(&a["octave"]).abs(), whole(&a["n_gen"]), whole(&a["octave"]))) else {
        eprintln!("jammer-lessons-export: no view of the phone held sideways has a note-button for every one of the {} notes", asked.len());
        std::process::exit(1);
    };
    let field = pane_at(long, short, finger_width_mm, whole(&anchor["n_gen"]) as i32, whole(&anchor["octave"]) as i32);
    for note in &asked {
        if !field.cells.contains_key(note) {
            eprintln!("jammer-lessons-export: {} has no note-button at the view anchor {}", label_of(*note), anchor["label"]);
            std::process::exit(1);
        }
    }
    let out = json!({
        "anchors": anchors.iter().map(|a| a["label"].clone()).collect::<Vec<_>>(),
        "anchor": anchor,
        "pane": {
            "width": field.width, "height": field.height, "active_diameter_px": field.active_diameter_px,
            "cells": field.cells.iter().map(|(note, (x, y, outline))| json!({
                "nPer": note.nPer, "nGen": note.nGen, "name": class_name(note.nGen), "label": label_of(*note), "white": is_diatonic(note.nGen),
                "cx": (x * 1000.0).round() / 1000.0, "cy": (y * 1000.0).round() / 1000.0, "vertices": outline,
            })).collect::<Vec<_>>(),
        },
    });
    println!("{}", serde_json::to_string(&out).expect("JSON"));
}

/// `--field <classes> <first row> <last row>`: prints the button-field grown past the phone's edges, in the phone's
/// sideways layout with `Re0` at its centre, cut to the note-classes from `-classes` to `classes` and to the rows from
/// `first row` to `last row` (counted down the screen from Re0's row): every note-button's lattice note, note name,
/// centre and outline. Used by `Lessons/diatonic_set_theory/`. Exits non-zero unless every asked-for row and
/// note-class is there, each row-pair holds each note-class once, and every note-button on the phone's sideways
/// screen stands at the same place.
fn wide_field(classes: i32, first_row: i32, last_row: i32) {
    let defaults: Value = serde_json::from_str(&universal_defaults_json()).expect("defaults JSON");
    let finger_width_mm = defaults["fingertip_width_mm"].as_f64().expect("fingertip width");
    let (long, short) = (SCREEN_PX.1 / SCREEN_PX_PER_INCH * 96.0, SCREEN_PX.0 / SCREEN_PX_PER_INCH * 96.0);
    let landscape = pane(long, short, finger_width_mm);
    let big = pane(long * 1.8, short * 3.6, finger_width_mm);
    let row_height = big.cells.values().map(|(_, y, _)| *y).filter(|y| *y > 1e-6).fold(f64::INFINITY, f64::min);
    let row_of = |y: f64| (y / row_height).round() as i32;
    let field: BTreeMap<LatticeVec, (f64, f64, Value)> = big
        .cells
        .iter()
        .filter(|(note, (_, y, _))| note.nGen.abs() <= classes && (first_row..=last_row).contains(&row_of(*y)))
        .map(|(note, cell)| (*note, cell.clone()))
        .collect();
    let mut failures: Vec<String> = Vec::new();
    for (note, (x, y, _)) in &field {
        if let Some((lx, ly, _)) = landscape.cells.get(note) {
            if (x - lx).abs() > 1e-6 || (y - ly).abs() > 1e-6 {
                failures.push(format!("{} is at another place on the wider button-field", label_of(*note)));
            }
        }
    }
    for row in first_row..=last_row {
        let in_row: Vec<i32> = field.iter().filter(|(_, (_, y, _))| row_of(*y) == row).map(|(note, _)| note.nGen).collect();
        if in_row.is_empty() {
            failures.push(format!("row {row} has no note-button"));
        }
        if row < last_row {
            let mut pair: Vec<i32> = field.iter().filter(|(_, (_, y, _))| row_of(*y) == row || row_of(*y) == row + 1).map(|(note, _)| note.nGen).collect();
            pair.sort();
            if pair != (-classes..=classes).collect::<Vec<_>>() {
                failures.push(format!("rows {row} and {} should hold each note-class from {} to {classes} once", row + 1, -classes));
            }
        }
    }
    if !field.get(&LatticeVec { nPer: 0, nGen: 0 }).is_some_and(|(x, y, _)| x.abs() < 1e-6 && y.abs() < 1e-6) {
        failures.push("Re0 should be at the centre of the wider button-field".to_string());
    }
    if !failures.is_empty() {
        for failure in &failures {
            eprintln!("jammer-lessons-export: {failure}");
        }
        std::process::exit(1);
    }
    let cells: Vec<Value> = field
        .iter()
        .map(|(note, (x, y, outline))| {
            let octave = octave_number(note.nPer, note.nGen).expect("octave number in range");
            json!({
                "nPer": note.nPer, "nGen": note.nGen, "name": class_name(note.nGen), "octave": octave,
                "octave_text": octave_number_display_text(octave), "label": label_of(*note), "white": is_diatonic(note.nGen),
                "even": note.nPer.rem_euclid(2) == 0, "row": row_of(*y),
                "cx": (x * 1000.0).round() / 1000.0, "cy": (y * 1000.0).round() / 1000.0, "vertices": outline,
            })
        })
        .collect();
    println!("{}", serde_json::to_string(&json!({ "note_classes": [-classes, classes], "rows": [first_row, last_row], "cells": cells })).expect("JSON"));
}

/// `--held-notes <file.wav>`: sounds a set of notes on the Kernel's sound component, holds them, and moves the width
/// of the M5 along a path while they sound, so that the change of tuning is heard as a bend of the held notes
/// (`melo_api::ModalEngine::set_tuning_generator_cents` retunes the notes that are sounding). Standard input:
/// `{"sound", "notes": [{"nPer","nGen"}], "path": [[seconds, generator_cents], …], "hold_seconds", "tail_seconds",
/// "velocity"}` and, when the player changes loudness while holding, `"level_db": [[seconds, decibels], …]`, which
/// the component's master gain follows. Writes a 48 kHz stereo WAV and prints each note's frequency at each point of the path whose
/// tuning is named (`"stops": {"name": generator_cents}`).
fn held_notes(out_path: &str) {
    const RATE: f32 = 48000.0;
    const BLOCK: usize = 32;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text).expect("the request on standard input");
    let ask: Value = serde_json::from_str(&text).expect("the request is JSON");
    let number = |value: &Value, what: &str| value.as_f64().unwrap_or_else(|| panic!("{what} should be a number"));
    let path: Vec<(f64, f64)> = ask["path"].as_array().expect("path").iter().map(|p| (number(&p[0], "a time"), number(&p[1], "a width of the M5"))).collect();
    assert!(path.len() >= 2 && path.windows(2).all(|w| w[1].0 > w[0].0), "the path's times should rise");
    let along = |path: &[(f64, f64)], seconds: f64| -> f64 {
        let next = path.partition_point(|p| p.0 <= seconds).clamp(1, path.len() - 1);
        let (a, b) = (path[next - 1], path[next]);
        a.1 + (b.1 - a.1) * ((seconds - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
    };
    let width_at = |seconds: f64| along(&path, seconds);
    // The player's loudness over time, in decibels from the sound's own level: the component's master gain follows it.
    let level: Vec<(f64, f64)> = ask["level_db"].as_array().into_iter().flatten().map(|p| (number(&p[0], "a time"), number(&p[1], "a level"))).collect();
    assert!(level.is_empty() || (level.len() >= 2 && level.windows(2).all(|w| w[1].0 > w[0].0)), "the level's times should rise");
    // The motions a jammist makes while holding, each optional: `"controls": {"vibrato_intensity", "tremolo_intensity",
    // "arousal", "blue_axis"}`, each `[[seconds, value], …]`, followed block by block, as the level is, by the
    // component's own setters (`set_motion_vibrato_intensity`, `set_tremolo_intensity`, `set_arousal`, `set_blue_axis`).
    // With `"blue_axis_stops": {"name": position}` the reply also gives, at each named Blue Axis position, each note's
    // frequency without the bend (`note_frequency`) and the Kernel's bend in cents (`blue_axis_delta_cents`), and the
    // Kernel's own landing positions (`blue_axis_alignment_positions`). Used by `Lessons/instruments/`.
    let control = |key: &str| -> Vec<(f64, f64)> {
        let path: Vec<(f64, f64)> = ask["controls"][key].as_array().into_iter().flatten().map(|p| (number(&p[0], "a time"), number(&p[1], key))).collect();
        assert!(path.is_empty() || (path.len() >= 2 && path.windows(2).all(|w| w[1].0 > w[0].0)), "the times of {key} should rise");
        path
    };
    let (vibrato, tremolo, arousal, blue_axis) = (control("vibrato_intensity"), control("tremolo_intensity"), control("arousal"), control("blue_axis"));
    let moved = !(vibrato.is_empty() && tremolo.is_empty() && arousal.is_empty() && blue_axis.is_empty());
    let mut engine = ModalEngine::from_library_text(&library_text()).expect("sound library");
    engine.set_sample_rate(RATE).expect("sample rate");
    engine.set_instrument(ask["sound"].as_str().expect("sound")).expect("the sound");
    engine.set_tuning_generator_cents(path[0].1 as f32).expect("the first width of the M5");
    let asked: Vec<LatticeVec> = ask["notes"].as_array().expect("notes").iter().map(pair).collect();
    let notes: Vec<u16> = asked
        .iter()
        .map(|n| melo_api::dtf0_note_for_period_generator(n.nPer as i16, n.nGen as i16).unwrap_or_else(|| panic!("the sound component has no note at {}", label_of(*n))))
        .collect();
    let mut hertz = serde_json::Map::new();
    for (name, width) in ask["stops"].as_object().into_iter().flatten() {
        let mut probe = ModalEngine::from_library_text(&library_text()).expect("sound library");
        probe.set_instrument(ask["sound"].as_str().expect("sound")).expect("the sound");
        probe.set_tuning_generator_cents(number(width, "a width of the M5") as f32).expect("a width of the M5");
        let at: serde_json::Map<String, Value> = asked.iter().map(|n| (label_of(*n), json!(probe.note_frequency(n.nPer, n.nGen).expect("a frequency")))).collect();
        hertz.insert(name.clone(), Value::Object(at));
    }
    let velocity = number(&ask["velocity"], "velocity") as f32;
    for note in &notes {
        engine.note_on_2032_auto(*note, velocity).expect("note on");
    }
    let (hold, tail) = (number(&ask["hold_seconds"], "hold_seconds"), number(&ask["tail_seconds"], "tail_seconds"));
    let total = ((hold + tail) * RATE as f64) as usize;
    let (mut left, mut right) = (vec![0f32; total], vec![0f32; total]);
    let mut released = false;
    let mut last_gain: Option<f32> = None;
    let mut start = 0;
    while start < total {
        let seconds = start as f64 / RATE as f64;
        if !level.is_empty() {
            let gain = 10f32.powf(along(&level, seconds) as f32 / 20.0);
            // When the player moves, the master gain is set only when the level changes: arousal keeps the master gain
            // and the resonator it started from, and a change of master gain makes it forget them, so the level may not
            // change while arousal is away from rest.
            if !moved || last_gain != Some(gain) {
                assert!(!moved || engine.arousal().expect("arousal").abs() < 0.001, "the level may not change while arousal is away from rest");
                engine.set_master(gain).expect("the level");
                last_gain = Some(gain);
            }
        }
        if seconds < hold {
            engine.set_tuning_generator_cents(width_at(seconds) as f32).expect("a width of the M5 on the path");
        }
        if moved {
            if !vibrato.is_empty() {
                engine.set_motion_vibrato_intensity(along(&vibrato, seconds) as f32).expect("vibrato intensity");
            }
            if !tremolo.is_empty() {
                engine.set_tremolo_intensity(along(&tremolo, seconds) as f32).expect("tremolo intensity");
            }
            if !arousal.is_empty() {
                engine.set_arousal(along(&arousal, seconds) as f32).expect("arousal");
            }
            if !blue_axis.is_empty() {
                engine.set_blue_axis(along(&blue_axis, seconds) as f32).expect("the Blue Axis");
            }
        }
        if seconds >= hold && !released {
            for note in &notes {
                engine.note_off_2032_auto(*note).expect("note off");
            }
            released = true;
        }
        let end = (start + BLOCK).min(total);
        engine.render_stereo(&mut left[start..end], &mut right[start..end]);
        start = end;
    }
    let mut file = std::io::BufWriter::new(std::fs::File::create(out_path).expect("the WAV file"));
    let data = (total * 8) as u32;
    let mut put = |bytes: &[u8]| std::io::Write::write_all(&mut file, bytes).expect("writing the WAV file");
    put(b"RIFF");
    put(&(36 + data).to_le_bytes());
    put(b"WAVEfmt ");
    // IEEE float, stereo, 48 kHz, 8 bytes per frame, 32 bits.
    put(&16u32.to_le_bytes());
    put(&3u16.to_le_bytes());
    put(&2u16.to_le_bytes());
    put(&48000u32.to_le_bytes());
    put(&384000u32.to_le_bytes());
    put(&8u16.to_le_bytes());
    put(&32u16.to_le_bytes());
    put(b"data");
    put(&data.to_le_bytes());
    for (l, r) in left.iter().zip(&right) {
        put(&l.to_le_bytes());
        put(&r.to_le_bytes());
    }
    let mut reply = json!({ "seconds": hold + tail, "hertz": hertz });
    if let Some(stops) = ask["blue_axis_stops"].as_object() {
        let mut at = serde_json::Map::new();
        for (name, position) in stops {
            let mut probe = ModalEngine::from_library_text(&library_text()).expect("sound library");
            probe.set_instrument(ask["sound"].as_str().expect("sound")).expect("the sound");
            probe.set_tuning_generator_cents(path[0].1 as f32).expect("the first width of the M5");
            probe.set_blue_axis(number(position, "a Blue Axis position") as f32).expect("a Blue Axis position");
            let notes: serde_json::Map<String, Value> = asked
                .iter()
                .map(|n| (label_of(*n), json!({ "unbent_hz": probe.note_frequency(n.nPer, n.nGen).expect("a frequency"), "bend_cents": probe.blue_axis_delta_cents(n.nGen as i8) })))
                .collect();
            at.insert(name.clone(), Value::Object(notes));
        }
        reply["blue_axis"] = json!({ "stops": at, "landings": melo_api::blue_axis_alignment_positions() });
    }
    println!("{}", reply);
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.iter().any(|argument| argument == "--pane-for-notes") {
        pane_for_notes();
        return;
    }
    if let Some(at) = arguments.iter().position(|argument| argument == "--field") {
        let number = |k: usize| -> i32 { arguments.get(at + k).and_then(|a| a.parse().ok()).expect("--field needs <classes> <first row> <last row>") };
        wide_field(number(1), number(2), number(3));
        return;
    }
    if let Some(at) = arguments.iter().position(|argument| argument == "--held-notes") {
        held_notes(arguments.get(at + 1).expect("--held-notes needs the WAV file to write"));
        return;
    }
    let mut failures: Vec<String> = Vec::new();
    let mut check = |ok: bool, what: String| {
        if !ok {
            failures.push(what);
        }
    };

    // ---- Intervals and the diatonic scale's cycle of steps -------------------
    let vectors: Vec<(&str, LatticeVec)> = INTERVAL_LABELS.iter().map(|label| (*label, interval(label))).collect();
    let intervals: serde_json::Map<String, Value> =
        vectors.iter().map(|(label, v)| (label.to_string(), json!({ "nPer": v.nPer, "nGen": v.nGen }))).collect();
    let octave = interval("P8");
    let scale: Value = serde_json::from_str(&melo_api::scale_diatonic_json()).expect("scale JSON");
    let cycle: Vec<String> = scale["cycle"]
        .as_array()
        .expect("scale cycle")
        .iter()
        .map(|step| step["name"].as_str().expect("a named step").to_string())
        .collect();
    check(cycle.len() == 7, format!("the diatonic cycle should have seven steps, got {cycle:?}"));
    let white: Vec<i32> = (-17..=17).filter(|&n| is_diatonic(n)).collect();
    check(white == (-3..=3).collect::<Vec<_>>(), format!("White Notes should be -3..=3, got {white:?}"));

    // The rotation of the cycle that, walked from Do, stays on White Notes:
    // the cycle of Diatonic Do-mode.
    let walk = |tonic: LatticeVec, rotation: usize| -> Vec<LatticeVec> {
        let mut at = tonic;
        let mut notes = vec![at];
        for index in 0..cycle.len() {
            at = transpose(at, interval(&cycle[(rotation + index) % cycle.len()]));
            notes.push(at);
        }
        notes
    };
    let do_low = note_at("Do", -1);
    let rotations: Vec<usize> =
        (0..cycle.len()).filter(|&r| walk(do_low, r).iter().all(|note| is_diatonic(note.nGen))).collect();
    check(rotations.len() == 1, format!("one rotation of the cycle should stay White from Do, got {rotations:?}"));
    let rotation = rotations.first().copied().unwrap_or(0);
    let do_mode_steps: Vec<String> = (0..cycle.len()).map(|i| cycle[(rotation + i) % cycle.len()].clone()).collect();
    let first_octave = walk(do_low, rotation);
    let second_octave = walk(*first_octave.last().expect("eight notes"), rotation);
    check(
        *first_octave.last().unwrap() == LatticeVec { nPer: do_low.nPer + octave.nPer, nGen: do_low.nGen + octave.nGen },
        "Do-mode walked from Do should close one P8 above its start".to_string(),
    );
    check(*first_octave.last().unwrap() == note_at("Do", 0), "the first walk should end on Do0".to_string());
    check(*second_octave.last().unwrap() == note_at("Do", 1), "the second walk should end on Do1".to_string());

    // ---- The seven modes ------------------------------------------------------
    // A mode is a starting position in the cycle. From each tonic, exactly one rotation of the
    // cycle stays on the White Notes.
    let mut mode_failures: Vec<String> = Vec::new();
    let mut mode_of = |tonic: LatticeVec| -> Value {
        let fits: Vec<usize> =
            (0..cycle.len()).filter(|&r| walk(tonic, r).iter().all(|note| is_diatonic(note.nGen))).collect();
        if fits.len() != 1 {
            mode_failures.push(format!("no single rotation of the cycle stays White from {}", label_of(tonic)));
            return Value::Null;
        }
        let notes = walk(tonic, fits[0]);
        let steps: Vec<String> = (0..cycle.len()).map(|i| cycle[(fits[0] + i) % cycle.len()].clone()).collect();
        let mut fan: Vec<Value> = Vec::new();
        for (index, note) in notes[1..7].iter().enumerate() {
            match interval_name(tonic, *note) {
                Some(name) if name.ends_with(&(index + 2).to_string()) && transpose(tonic, interval(&name)) == *note => {
                    fan.push(json!({ "interval": name, "to": { "nPer": note.nPer, "nGen": note.nGen, "label": label_of(*note) } }));
                }
                other => mode_failures.push(format!("the interval from {} to {} is named {other:?}", label_of(tonic), label_of(*note))),
            }
        }
        json!({
            "mode": format!("{}-mode", class_name(tonic.nGen)),
            "tonic": { "nPer": tonic.nPer, "nGen": tonic.nGen, "label": label_of(tonic) },
            "steps": steps,
            "notes": notes.iter().map(|note| json!({ "nPer": note.nPer, "nGen": note.nGen, "label": label_of(*note) })).collect::<Vec<_>>(),
            "fan": fan,
        })
    };
    // In scale order, each mode from its tonic in the octave of the first walk.
    let modes: Vec<Value> = first_octave[..7].iter().map(|tonic| mode_of(*tonic)).collect();
    // Along the Stack of Fifths: from Fa, each tonic one M5 above the tonic before.
    let mut traversal_tonics = vec![note_at("Fa", -2)];
    for _ in 0..6 {
        let next = transpose(*traversal_tonics.last().expect("a tonic"), interval("M5"));
        traversal_tonics.push(next);
    }
    let traversal: Vec<Value> = traversal_tonics.iter().map(|tonic| mode_of(*tonic)).collect();
    for failure in mode_failures {
        check(false, failure);
    }
    check(
        traversal_tonics.iter().map(|tonic| tonic.nGen).collect::<Vec<_>>() == white,
        "the tonics along the Stack of Fifths should be the White Notes from Fa to Ti".to_string(),
    );
    let majors = |mode: &Value| -> usize {
        mode["fan"].as_array().map_or(0, |fan| fan.iter().filter(|a| a["interval"].as_str().is_some_and(|n| n.starts_with('M'))).count())
    };
    check(
        traversal.iter().map(majors).collect::<Vec<_>>() == vec![6, 5, 4, 3, 2, 1, 0],
        "along the Stack of Fifths each mode should have one major interval fewer, from six to none".to_string(),
    );

    // ---- The phone's button-field, upright and sideways ----------------------
    let defaults: Value = serde_json::from_str(&universal_defaults_json()).expect("universal defaults");
    let finger_width_mm = defaults["fingertip_width_mm"].as_f64().expect("fingertip width");
    let short = SCREEN_PX.0 / SCREEN_PX_PER_INCH * 96.0;
    let long = SCREEN_PX.1 / SCREEN_PX_PER_INCH * 96.0;
    let portrait = pane(short, long, finger_width_mm);
    let landscape = pane(long, short, finger_width_mm);
    // The same lattice fills both screens with Re0 at the centre: a note-button
    // on both screens is at one place, measured from the centre.
    for (note, (x, y, _)) in &portrait.cells {
        if let Some((lx, ly, _)) = landscape.cells.get(note) {
            check((x - lx).abs() < 1e-6 && (y - ly).abs() < 1e-6, format!("{} is at two places on the two screens", label_of(*note)));
        }
    }
    // The wider button-field of the tonnetz lesson: the same layout asked for a larger rectangle with
    // the same centre, cut to the lesson's note-classes and rows.
    let wide_pane = pane(long, short * 2.2, finger_width_mm);
    let row_height = wide_pane.cells.values().map(|(_, y, _)| *y).filter(|y| *y > 1e-6).fold(f64::INFINITY, f64::min);
    let row_of = |y: f64| (y / row_height).round() as i32;
    let wide: BTreeMap<LatticeVec, (f64, f64, Value)> = wide_pane
        .cells
        .iter()
        .filter(|(note, (_, y, _))| note.nGen.abs() <= TONNETZ_CLASSES && row_of(*y).abs() <= TONNETZ_ROWS)
        .map(|(note, cell)| (*note, cell.clone()))
        .collect();
    for (note, (x, y, _)) in &wide {
        if let Some((lx, ly, _)) = landscape.cells.get(note).or_else(|| portrait.cells.get(note)) {
            check((x - lx).abs() < 1e-6 && (y - ly).abs() < 1e-6, format!("{} is at another place on the wider button-field", label_of(*note)));
        }
    }
    let rows_found: std::collections::BTreeSet<i32> = wide.values().map(|(_, y, _)| row_of(*y)).collect();
    check(
        rows_found == (-TONNETZ_ROWS..=TONNETZ_ROWS).collect() && wide.keys().map(|note| note.nGen).collect::<std::collections::BTreeSet<_>>() == (-TONNETZ_CLASSES..=TONNETZ_CLASSES).collect(),
        "the wider button-field should hold every row and every note-class of the tonnetz lesson".to_string(),
    );
    let re0 = LatticeVec { nPer: 0, nGen: 0 };
    check(wide.get(&re0).is_some_and(|(x, y, _)| x.abs() < 1e-6 && y.abs() < 1e-6), "Re0 should be at the centre of the wider button-field".to_string());
    for (name, screen) in [("upright", &portrait), ("sideways", &landscape)] {
        match screen.cells.get(&re0) {
            Some((x, y, _)) => check(x.abs() < 1e-6 && y.abs() < 1e-6, format!("Re0 should be at the centre of the {name} screen")),
            None => check(false, format!("the {name} screen has no Re0")),
        }
    }
    let classes = |screen: &Pane| -> Vec<i32> {
        let mut found: Vec<i32> = screen.cells.keys().map(|note| note.nGen).collect();
        found.sort();
        found.dedup();
        found
    };
    check(classes(&portrait) == white, format!("the upright screen should show the White Notes alone, got {:?}", classes(&portrait)));
    check(
        classes(&landscape).iter().any(|n| !is_diatonic(*n)),
        "the sideways screen should show notes outside the White Notes".to_string(),
    );

    // ---- Pitch names and frequencies, before and after each key change -------
    let timeline: Value = serde_json::from_str(
        &melo_api::melo_staff_default_reference_timeline_v1_json().expect("default reference timeline"),
    )
    .expect("timeline JSON");
    let reference_name = timeline["initial"].to_string();
    let mut engine = ModalEngine::from_library_text(&library_text()).expect("sound library");
    engine.set_instrument(APP_SOUND).expect("the app's starting sound");
    // The pitch-width of each interval in the tuning the app starts in: how far the note an
    // interval reaches from Re0 lies above Re0, in cents.
    let re0_hz = engine.note_frequency(0, 0).expect("the frequency of Re0");
    let cents: serde_json::Map<String, Value> = vectors
        .iter()
        .map(|(label, v)| {
            let hz = engine.note_frequency(v.nPer, v.nGen).expect("the frequency of the note an interval reaches");
            (label.to_string(), json!(((1200.0 * (hz / re0_hz).log2()) * 1000.0).round() / 1000.0))
        })
        .collect();
    let all_notes: Vec<LatticeVec> = {
        let mut notes: Vec<LatticeVec> = portrait.cells.keys().chain(landscape.cells.keys()).chain(wide.keys()).copied().collect();
        notes.sort();
        notes.dedup();
        notes
    };
    let mut keys: Vec<Value> = Vec::new();
    let mut moved = LatticeVec { nPer: 0, nGen: 0 };
    for change in std::iter::once(None).chain(KEY_CHANGES.iter().map(Some)) {
        if let Some(label) = change {
            // Each key change is stated from the starting key: back to the start, then the change.
            let by = interval(label);
            engine.transpose_reference_by_lattice_interval(by.nPer - moved.nPer, by.nGen - moved.nGen).expect("key change");
            moved = by;
        }
        let mut pitch_names = serde_json::Map::new();
        let mut hertz = serde_json::Map::new();
        for note in &all_notes {
            let spelled = melo_api::spelled_pitch_at_displacement_json(&reference_name, moved.nPer + note.nPer, moved.nGen + note.nGen)
                .ok()
                .and_then(|spelled| pitch_label(&spelled));
            pitch_names.insert(label_of(*note), json!(spelled));
            hertz.insert(label_of(*note), json!(engine.note_frequency(note.nPer, note.nGen).expect("note frequency")));
        }
        keys.push(json!({
            "change": change,
            "displacement": { "nPer": moved.nPer, "nGen": moved.nGen },
            "reference_pitch_hz": engine.tuning_reference_tone().expect("reference pitch"),
            "pitch_names": pitch_names,
            "hertz": hertz,
        }));
    }
    // ---- The Circles of Nths -----------------------------------------------------
    // From Re, step around the White Notes by seconds (every note) and by thirds (every other
    // note) until the cycle is back on Re. Each arc is one interval; its width is the interval's
    // pitch-width in the tuning the app starts in.
    let re_low = note_at("Re", -1);
    let re_rotations: Vec<usize> =
        (0..cycle.len()).filter(|&r| walk(re_low, r).iter().all(|note| is_diatonic(note.nGen))).collect();
    let mut circles = serde_json::Map::new();
    if re_rotations.len() == 1 {
        let mut ladder = walk(re_low, re_rotations[0]);
        let upper = walk(*ladder.last().expect("eight notes"), re_rotations[0]);
        ladder.extend_from_slice(&upper[1..]);
        for (id, stride, periods) in [("seconds", 1usize, 1i32), ("thirds", 2usize, 2i32)] {
            let ring: Vec<LatticeVec> = (0..=7).map(|i| ladder[i * stride]).collect();
            let mut steps: Vec<String> = Vec::new();
            let mut notes: Vec<Value> = Vec::new();
            let mut total = 0.0;
            for pair_of in ring.windows(2) {
                notes.push(json!({ "name": class_name(pair_of[0].nGen), "cents": total }));
                match interval_name(pair_of[0], pair_of[1]) {
                    Some(name) if cents.contains_key(&name) => {
                        total += cents[&name].as_f64().expect("cents");
                        steps.push(name);
                    }
                    other => check(false, format!("an arc of the Circle of {id} is named {other:?}")),
                }
            }
            check(
                *ring.last().expect("eight notes") == LatticeVec { nPer: re_low.nPer + periods * octave.nPer, nGen: re_low.nGen + periods * octave.nGen },
                format!("the Circle of {id} should close {periods} P8 above its start"),
            );
            check(
                ring[..7].iter().map(|note| note.nGen).collect::<std::collections::BTreeSet<_>>().len() == 7,
                format!("the Circle of {id} should pass through seven note-classes"),
            );
            circles.insert(id.to_string(), json!({ "steps": steps, "notes": notes, "total_cents": total, "periods": periods }));
        }
    } else {
        check(false, "one rotation of the cycle should stay White from Re".to_string());
    }

    let name_in = |key: usize, note: LatticeVec| keys[key]["pitch_names"][label_of(note)].as_str().map(str::to_string);
    check(name_in(0, re0).as_deref() == Some("D4"), format!("Re0 should sound D4 at the start, got {:?}", name_in(0, re0)));
    check(name_in(0, note_at("Do", 0)).as_deref() == Some("C4"), "Do0 should sound C4 at the start".to_string());
    check(name_in(1, note_at("Do", 0)).as_deref() == Some("G4"), "Do0 should sound G4 after the key change of an M5".to_string());
    // The key change of an M5 moves the pitch that was on So0 to Do0.
    let hz = |key: usize, note: LatticeVec| keys[key]["hertz"][label_of(note)].as_f64().expect("hertz");
    let (was_on_so, now_on_do) = (hz(0, note_at("So", 0)), hz(1, note_at("Do", 0)));
    check((was_on_so / now_on_do - 1.0).abs() < 1e-6, format!("after the key change Do0 should sound the pitch So0 sounded: {was_on_so} against {now_on_do}"));

    // ---- Cells ----------------------------------------------------------------
    let cells: Vec<Value> = all_notes
        .iter()
        .map(|note| {
            let (x, y, outline) = portrait.cells.get(note).or_else(|| landscape.cells.get(note)).or_else(|| wide.get(note)).expect("a cell");
            let octave_number = octave_number(note.nPer, note.nGen).expect("octave number in range");
            json!({
                "nPer": note.nPer,
                "nGen": note.nGen,
                "name": class_name(note.nGen),
                "octave": octave_number,
                "octave_text": octave_number_display_text(octave_number),
                "label": label_of(*note),
                "white": is_diatonic(note.nGen),
                "portrait": portrait.cells.contains_key(note),
                "landscape": landscape.cells.contains_key(note),
                // On the wider button-field of the tonnetz lesson; `even`: in Re[Even], the note-buttons whose
                // lattice position holds an even number of P8, which carry the tonnetz.
                "wide": wide.contains_key(note),
                "even": note.nPer.rem_euclid(2) == 0,
                "cx": (x * 1000.0).round() / 1000.0,
                "cy": (y * 1000.0).round() / 1000.0,
                "vertices": outline,
            })
        })
        .collect();
    for note in first_octave.iter().chain(second_octave.iter()) {
        check(portrait.cells.contains_key(note), format!("the upright screen has no note-button for {}", label_of(*note)));
    }
    for mode in modes.iter().chain(traversal.iter()) {
        for note in mode["notes"].as_array().into_iter().flatten() {
            check(portrait.cells.contains_key(&pair(note)), format!("the upright screen has no note-button for {}", note["label"]));
        }
    }

    // ---- The tonnetz -----------------------------------------------------------
    // Its edges join the Re[Even] note-buttons of the wider button-field that are one M5, one M3 or
    // one m3 apart; each of its triangles is a root, the note one third above it, and the note one
    // M5 above it. The Kernel names the major and the minor triads of each diatonic collection.
    let even = |note: &LatticeVec| note.nPer.rem_euclid(2) == 0;
    let reach = |from: LatticeVec, label: &str| -> Option<LatticeVec> {
        let v = interval(label);
        let to = LatticeVec { nPer: from.nPer + v.nPer, nGen: from.nGen + v.nGen };
        wide.contains_key(&to).then_some(to)
    };
    for label in ["M5", "M3", "m3"] {
        check(interval(label).nPer.rem_euclid(2) == 0, format!("the Kernel's {label} would leave Re[Even]"));
    }
    let mut edges: Vec<Value> = Vec::new();
    for from in wide.keys().filter(|note| even(note)) {
        for label in ["M5", "M3", "m3"] {
            if let Some(to) = reach(*from, label) {
                edges.push(json!({ "interval": label, "from": label_of(*from), "to": label_of(to) }));
            }
        }
    }
    let mut triangles: Vec<Value> = Vec::new();
    let mut collections: Vec<Value> = Vec::new();
    for (collection, lowest, mode, borrowed) in COLLECTIONS {
        let members = lowest..=lowest + 6;
        let mut names: Vec<String> = Vec::new();
        for root in members.clone() {
            for (quality, third_label) in [("major", "M3"), ("minor", "m3")] {
                let notes = [root, root + interval(third_label).nGen, root + interval("M5").nGen];
                if !notes.iter().all(|n| members.contains(n)) {
                    continue;
                }
                let mut record = json!({ "notes_nGen": notes, "bass_nGen": root, "analytical_root_nGen": root, "mode": mode });
                if let Some(borrowed) = borrowed {
                    record["borrowed_from_mode"] = json!(borrowed);
                }
                let reply: Value = match melo_api::chord_name_normalize_json(&record.to_string(), "melo-canonical-solfa") {
                    Ok(reply) => serde_json::from_str(&reply).expect("chord name JSON"),
                    Err(error) => {
                        check(false, format!("the Kernel refuses the chord record {record}: {error}"));
                        continue;
                    }
                };
                let Some(name) = reply["name"].as_str().filter(|_| reply["result"] == "Named") else {
                    check(false, format!("the Kernel does not name {record}: {reply}"));
                    continue;
                };
                // The name, read back by the Kernel, sounds the triad's three note-classes.
                let sounding: Value = serde_json::from_str(&melo_api::chord_name_notes_json(name, "melo-canonical-solfa").expect("the chord name's notes")).expect("notes JSON");
                let mut heard: Vec<i64> = sounding["sounding"].as_array().into_iter().flatten().map(|n| n["n_gen"].as_i64().expect("nGen")).collect();
                heard.sort();
                let mut wanted: Vec<i64> = notes.iter().map(|n| *n as i64).collect();
                wanted.sort();
                check(heard == wanted, format!("{name} sounds {heard:?}, the triad is {wanted:?}"));
                names.push(name.to_string());
                // Every place on the wider button-field where the triad's three notes are Re[Even] note-buttons.
                for at in wide.keys().filter(|note| even(note) && note.nGen == root) {
                    if let (Some(third), Some(fifth)) = (reach(*at, third_label), reach(*at, "M5")) {
                        triangles.push(json!({
                            "name": name, "collection": collection, "quality": quality, "third": third_label,
                            "nodes": [label_of(*at), label_of(third), label_of(fifth)],
                        }));
                    }
                }
            }
        }
        check(names.len() == 6, format!("{collection} should hold six major and minor triads, got {names:?}"));
        for name in &names {
            check(triangles.iter().any(|t| t["name"] == name.as_str()), format!("{name} has no triangle on the wider button-field"));
        }
        collections.push(json!({ "name": collection, "note_classes": [lowest, lowest + 6], "mode": mode, "borrowed_from_mode": borrowed, "triads": names }));
    }

    // ---- The button-field the staff is laid across (only when asked for with `--cross`) ----
    // The same layout asked for a larger rectangle with the same centre, cut to 21 note-buttons in
    // each row-pair (the note-classes -10 to +10) and four row-pairs. The rows are those around the
    // octave from Do-1 to Do0, so that each note of that octave has on the field the notes that
    // sound its pitch in 12-edo (Ty0 with Do0, and so on).
    let mut cross_export: Option<(Value, Value)> = None;
    if std::env::args().any(|argument| argument == "--cross") {
        let cross_pane = pane(long * 1.6, short * 3.0, finger_width_mm);
        let cross: BTreeMap<LatticeVec, (f64, f64, Value)> = cross_pane
            .cells
            .iter()
            .filter(|(note, (_, y, _))| note.nGen.abs() <= CROSS_CLASSES && (CROSS_ROWS.0..=CROSS_ROWS.1).contains(&row_of(*y)))
            .map(|(note, cell)| (*note, cell.clone()))
            .collect();
        for (note, (x, y, _)) in &cross {
            if let Some((lx, ly, _)) = landscape.cells.get(note).or_else(|| portrait.cells.get(note)) {
                check((x - lx).abs() < 1e-6 && (y - ly).abs() < 1e-6, format!("{} is at another place on the button-field the staff is laid across", label_of(*note)));
            }
        }
        let cross_rows: std::collections::BTreeSet<i32> = cross.values().map(|(_, y, _)| row_of(*y)).collect();
        check(
            cross.len() == 84 && cross_rows == (CROSS_ROWS.0..=CROSS_ROWS.1).collect() && cross.keys().map(|note| note.nGen).collect::<std::collections::BTreeSet<_>>() == (-CROSS_CLASSES..=CROSS_CLASSES).collect(),
            format!("the button-field the staff is laid across should hold four row-pairs of 21 note-buttons, got {} in rows {:?}", cross.len(), cross_rows),
        );
        // The tonnetz on that button-field, by the rule of the tonnetz lesson: its edges join the Re[Even]
        // note-buttons that are one M5, one M3 or one m3 apart.
        let mut cross_edges: Vec<Value> = Vec::new();
        for from in cross.keys().filter(|note| note.nPer.rem_euclid(2) == 0) {
            for label in ["M5", "M3", "m3"] {
                let v = interval(label);
                let to = LatticeVec { nPer: from.nPer + v.nPer, nGen: from.nGen + v.nGen };
                if cross.contains_key(&to) {
                    cross_edges.push(json!({ "interval": label, "from": label_of(*from), "to": label_of(to) }));
                }
            }
        }
        // The staff laid across it: the eight White Notes from Do-1 to Do0.
        let cross_staff: Vec<LatticeVec> = {
            let (low, high) = (note_at("Do", -1), note_at("Do", 0));
            let above = |m: &LatticeVec| (m.nPer - low.nPer) as f64 * 1200.0 + (m.nGen - low.nGen) as f64 * 700.0;
            let mut notes: Vec<LatticeVec> = cross.keys().copied().filter(|n| is_diatonic(n.nGen)).filter(|n| above(n) >= -1e-6 && above(n) <= above(&high) + 1e-6).collect();
            notes.sort_by(|a, b| (a.nPer * 1200 + a.nGen * 700).cmp(&(b.nPer * 1200 + b.nGen * 700)));
            notes
        };
        check(cross_staff.len() == 8 && cross_staff.first() == Some(&note_at("Do", -1)) && cross_staff.last() == Some(&note_at("Do", 0)), "the staff laid across the button-field should hold the eight White Notes from Do-1 to Do0".to_string());
        let parsed = |text: Result<String, melo_api::ApiError>, what: &str| -> Value {
            serde_json::from_str(&text.unwrap_or_else(|error| panic!("{what}: {error}"))).unwrap_or_else(|error| panic!("{what}: {error}"))
        };
        // The staff's state in Do-mode at one tuning. One number sets a tuning: the width of the M5.
        let default_configuration = parsed(melo_api::melo_staff_default_configuration_v3_json(), "the default staff configuration");
        let staff_state = |mode_rotation: i64, generator_cents: &Value| -> String {
            let mut configuration = default_configuration.clone();
            configuration["mode_rotation"] = json!(mode_rotation);
            configuration["generator_cents"] = generator_cents.clone();
            json!({
                "schema": "melostaff-request-v3", "configuration": configuration,
                "reference_timeline": { "schema": timeline["schema"], "initial": timeline["initial"], "events": [] },
                "at": { "numerator": 0, "denominator": 1 },
                "initial_generator_cents": generator_cents, "initial_period_cents": default_configuration["period_cents"],
                "tunings": [],
            })
            .to_string()
        };
        let model = |mode_rotation: i64| parsed(melo_api::melo_staff_state_v1_render_model_json(&staff_state(mode_rotation, &default_configuration["generator_cents"])), "render model");
        let do_rotation = (0..7i64).find(|rotation| model(*rotation)["tonic_cents_above_do"].as_f64() == Some(0.0)).expect("Do-mode's rotation");
        // The tunings the staff stops at or passes. An N-edo tuning's M5 is the whole number of steps
        // nearest the pure 3/2; the pure widths come from the Kernel's own ratio-lines (3/2 for the
        // Pythagorean tuning; 5/4 for quarter-comma meantone, whose four M5 less two P8 make a pure 5/4).
        let ratio_lines = model(do_rotation)["ji_lines"].clone();
        let pure = |ratio: &str| ratio_lines.as_array().into_iter().flatten().find(|line| line["ratio"] == ratio).and_then(|line| line["cents"].as_f64()).unwrap_or_else(|| panic!("no ratio-line of {ratio}"));
        let period_cents = default_configuration["period_cents"].as_f64().expect("period");
        let edo = |n: f64| ((pure("3/2") / period_cents * n).round() / n) * period_cents;
        let tuning_list: Vec<(&str, f64)> = vec![
            ("7-edo", edo(7.0)), ("19-edo", edo(19.0)), ("¼-comma meantone", (pure("5/4") + 2.0 * period_cents) / 4.0),
            ("31-edo", edo(31.0)), ("12-edo", edo(12.0)), ("Pythagorean", pure("3/2")),
            ("17-edo", edo(17.0)), ("22-edo", edo(22.0)), ("5-edo", edo(5.0)),
        ];
        let mut tunings: Vec<Value> = Vec::new();
        for (name, generator_cents) in &tuning_list {
            let state = staff_state(do_rotation, &json!(generator_cents));
            let mut tuned_engine = ModalEngine::from_library_text(&library_text()).expect("sound library");
            tuned_engine.set_instrument(APP_SOUND).expect("the app's starting sound");
            tuned_engine.set_tuning_generator_cents(*generator_cents as f32).expect("the tuning's M5");
            // The height of every note of the field in this tuning, and its frequency where the sound component holds the note.
            let cross_cents: serde_json::Map<String, Value> = cross.keys().map(|n| (label_of(*n), json!(melo_api::melo_staff_state_v1_note_cents_above_extent_lower(&state, n.nPer, n.nGen).expect("note height")))).collect();
            let cross_hertz: serde_json::Map<String, Value> = cross.keys().filter_map(|n| tuned_engine.note_frequency(n.nPer, n.nGen).ok().map(|hz| (label_of(*n), json!(hz)))).collect();
            tunings.push(json!({ "name": name, "generator_cents": generator_cents, "cross_cents": cross_cents, "cross_hertz": cross_hertz }));
        }
        let glyphs: Value = serde_json::from_str(&melo_staff_glyph_markup::glyph_rendering_with_markup_json().expect("staff glyphs")).expect("glyph JSON");
        // The standalone staff introduction uses the same Kernel geometry, with Do0..Do1 and
        // three tonic pitches. This is lesson policy; no musical rule is added to the Kernel.
        let introduction = if std::env::args().any(|argument| argument == "--staff-introduction") {
            let notes = &second_octave;
            let tonic = notes[0];
            let mut settings = Vec::new();
            for (pitch, target) in [("C4", note_at("Do", 0)), ("C5", note_at("Do", 1)), ("A3", note_at("La", -1))] {
                let mut voice = ModalEngine::from_library_text(&library_text()).expect("sound library");
                voice.set_instrument(APP_SOUND).expect("sound");
                voice.transpose_reference_by_lattice_interval(target.nPer - tonic.nPer, target.nGen - tonic.nGen).expect("transposition");
                let tonic_hz = voice.note_frequency(tonic.nPer, tonic.nGen).expect("tonic");
                for (name, generator) in &tuning_list {
                    voice.set_tuning_generator_cents(*generator as f32).expect("generator");
                    // Keep the displayed tonic pitch fixed while tuning. The sound engine derives
                    // both the tonic and all note frequencies; this is the application's anchoring policy.
                    let current = voice.note_frequency(tonic.nPer, tonic.nGen).expect("tonic");
                    let reference = voice.tuning_reference_tone().expect("reference") as f64;
                    voice.set_tuning_reference_tone((reference * tonic_hz / current) as f32).expect("reference");
                    let state = staff_state(do_rotation, &json!(generator));
                    let origin = melo_api::melo_staff_state_v1_note_cents_above_extent_lower(&state, tonic.nPer, tonic.nGen).expect("origin");
                    settings.push(json!({"pitch": pitch, "tuning": name, "generator_cents": generator,
                        "reference_hz": voice.tuning_reference_tone().expect("reference"),
                        "notes": notes.iter().map(|note| json!({"label": label_of(*note), "class_name": class_name(note.nGen), "nPer": note.nPer, "nGen": note.nGen,
                            "cents": melo_api::melo_staff_state_v1_note_cents_above_extent_lower(&state, note.nPer, note.nGen).expect("height") - origin,
                            "hz": voice.note_frequency(note.nPer, note.nGen).expect("frequency")})).collect::<Vec<_>>() }));
                }
            }
            json!({"settings": settings, "model": model(do_rotation)})
        } else { Value::Null };
        let mut staff = json!({ "glyphs": glyphs, "tunings": tunings });
        if !introduction.is_null() {
            staff["introduction"] = introduction;
        }
        cross_export = Some((
            json!({
                "note_classes": [-CROSS_CLASSES, CROSS_CLASSES],
                "rows": [CROSS_ROWS.0, CROSS_ROWS.1],
                "staff_notes": cross_staff.iter().map(|n| label_of(*n)).collect::<Vec<_>>(),
                "edges": cross_edges,
                "cells": cross.iter().map(|(note, (x, y, outline))| json!({
                    "nPer": note.nPer, "nGen": note.nGen, "name": class_name(note.nGen), "label": label_of(*note), "white": is_diatonic(note.nGen),
                    "even": note.nPer.rem_euclid(2) == 0,
                    "cx": (x * 1000.0).round() / 1000.0, "cy": (y * 1000.0).round() / 1000.0, "vertices": outline,
                })).collect::<Vec<_>>(),
            }),
            staff,
        ));
    }

    if !failures.is_empty() {
        for failure in &failures {
            eprintln!("jammer-lessons-export: {failure}");
        }
        std::process::exit(1);
    }

    let note_json = |note: &LatticeVec| json!({ "nPer": note.nPer, "nGen": note.nGen, "label": label_of(*note) });
    let mut out = json!({
        "generated_by": "tools/jammer_lessons_export",
        "rebuild": "python3 Lessons/jammer_first_lessons/build_jammer_lessons.py",
        "phone": {
            "screen_px": [SCREEN_PX.0, SCREEN_PX.1],
            "screen_px_per_inch": SCREEN_PX_PER_INCH,
            "finger_width_mm": finger_width_mm,
            "active_diameter_px": portrait.active_diameter_px,
            "portrait": { "width": portrait.width, "height": portrait.height, "buttons": portrait.cells.len() },
            "landscape": { "width": landscape.width, "height": landscape.height, "buttons": landscape.cells.len() },
        },
        "cells": cells,
        "intervals": intervals,
        "white": white,
        "scale": { "name": scale["name"], "cycle": cycle },
        "do_mode": {
            "steps": do_mode_steps,
            "first": first_octave.iter().map(note_json).collect::<Vec<_>>(),
            "second": second_octave.iter().map(note_json).collect::<Vec<_>>(),
        },
        "modes": modes,
        "traversal": traversal,
        "cents": cents,
        "circles": circles,
        "tonnetz": {
            "note_classes": [-TONNETZ_CLASSES, TONNETZ_CLASSES],
            "rows": [-TONNETZ_ROWS, TONNETZ_ROWS],
            "edges": edges,
            "triangles": triangles,
            "collections": collections,
        },
        "sound": APP_SOUND,
        "keys": keys,
    });
    if let Some((cross, staff)) = cross_export {
        out["cross"] = cross;
        out["staff"] = staff;
    }
    println!("{}", serde_json::to_string(&out).expect("JSON"));
}
