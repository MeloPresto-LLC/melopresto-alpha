// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Exports, as JSON on standard output, every Kernel fact the lesson page
//! `Lessons/FaTi_Traversal.html` draws. The program reaches the Kernel only
//! through `melo-api` (`API-002`) and computes nothing musical of its own:
//!
//! * button-field cells: `melo_api::whobawi_pane_layout_json` at the Kernel's
//!   default fingertip width (`melo_api::universal_defaults_json`);
//! * interval vectors: `melo_api::interval_for_label_json`; the name of the
//!   interval between two notes: `melo_api::interval_for_vector_json`;
//! * the diatonic scale's cycle of steps: `melo_api::scale_diatonic_json`;
//! * the White Notes: `melo_api::is_diatonic`;
//! * the seven tonics: a stack of six M5s from the traversal's starting note,
//!   one `melo_api::note_transpose_json` call for each M5;
//! * every note an arrow reaches: one `melo_api::note_transpose_json` call for
//!   each arrow, applied to the note the arrow before it reached;
//! * note names and octave text: `melo_api::canonical_note_class_catalog`,
//!   `melo_api::note_name_display_label`, `melo_api::octave_number_display_text`.
//!
//! The program checks what it exports and exits non-zero when a check fails.
//! Run from `Libraries/melo/`: `cargo run -q -p lesson-geometry-export`.
#![allow(non_snake_case)]

use melo_api::{
    is_diatonic, note_name_display_label, octave_number, octave_number_display_text,
    universal_defaults_json, whobawi_pane_layout_json,
};
use serde_json::{json, Value};

/// The pane the exporter asks the Kernel to fill, in CSS pixels.
const PANE_W: f64 = 680.0;
const PANE_H: f64 = 400.0;
/// CSS reference pixel density (96 px per inch).
const PX_PER_MM: f64 = 96.0 / 25.4;
/// The intervals the lessons draw.
const INTERVAL_LABELS: [&str; 13] =
    ["M2", "m2", "M3", "m3", "M4", "m4", "M5", "m5", "M6", "m6", "M7", "m7", "P8"];
/// The note at the pane's centre. With La₀ there, the pane holds the stack of
/// six M5s from Fa₋₂ up to Ti₁ and the P8 above each of the seven tonics.
const PANE_ANCHOR: (&str, i32) = ("La", 0);
/// The note on which the traversal starts. Six M5s above it lies the last tonic.
const TRAVERSAL_START: (&str, i32) = ("Fa", -2);
/// The interval from each tonic to the next tonic.
const TRAVERSAL_INTERVAL: &str = "M5";

/// A pair of counts on the Kernel's lattice: periods and generators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

fn note_json(note: LatticeVec) -> Value {
    let octave = octave_number(note.nPer, note.nGen).expect("octave number in range");
    json!({
        "nPer": note.nPer,
        "nGen": note.nGen,
        "name": class_name(note.nGen),
        "octave": octave,
        "octave_text": octave_number_display_text(octave),
        "label": note_name_display_label(note.nPer, note.nGen, "melo-canonical-solfa").expect("note name label"),
    })
}

fn main() {
    let mut failures: Vec<String> = Vec::new();
    let mut check = |ok: bool, what: String| {
        if !ok {
            failures.push(what);
        }
    };

    // ---- Intervals -----------------------------------------------------------
    let vectors: Vec<(&str, LatticeVec)> = INTERVAL_LABELS.iter().map(|label| (*label, interval(label))).collect();
    let vector_of = |label: &str| vectors.iter().find(|(found, _)| *found == label).expect("exported interval").1;
    let intervals: serde_json::Map<String, Value> = vectors
        .iter()
        .map(|(label, v)| (label.to_string(), json!({ "nPer": v.nPer, "nGen": v.nGen })))
        .collect();
    let octave = vector_of("P8");

    // ---- The diatonic scale's cycle of steps ---------------------------------
    let scale: Value = serde_json::from_str(&melo_api::scale_diatonic_json()).expect("scale JSON");
    let cycle: Vec<String> = scale["cycle"]
        .as_array()
        .expect("scale cycle")
        .iter()
        .map(|step| step["name"].as_str().expect("a named step").to_string())
        .collect();
    check(cycle.len() == 7, format!("the diatonic cycle should have seven steps, got {cycle:?}"));
    let sum = cycle.iter().fold(LatticeVec { nPer: 0, nGen: 0 }, |total, label| {
        let step = interval(label);
        LatticeVec { nPer: total.nPer + step.nPer, nGen: total.nGen + step.nGen }
    });
    check(sum == octave, format!("the diatonic cycle should sum to P8, got {sum:?}"));

    // ---- The White Notes -----------------------------------------------------
    let white: Vec<i32> = (-17..=17).filter(|&n| is_diatonic(n)).collect();
    check(white == (-3..=3).collect::<Vec<_>>(), format!("White Notes should be -3..=3, got {white:?}"));

    // The rotation of the cycle that, walked from `tonic`, stays on White Notes.
    let walk = |tonic: LatticeVec, rotation: usize| -> Vec<LatticeVec> {
        let mut at = tonic;
        let mut notes = vec![at];
        for index in 0..cycle.len() {
            at = transpose(at, interval(&cycle[(rotation + index) % cycle.len()]));
            notes.push(at);
        }
        notes
    };
    let rotation_for = |tonic: LatticeVec| -> Option<usize> {
        let fits: Vec<usize> =
            (0..cycle.len()).filter(|&r| walk(tonic, r).iter().all(|note| is_diatonic(note.nGen))).collect();
        (fits.len() == 1).then(|| fits[0])
    };

    // ---- The seven tonics: one stack of M5s -----------------------------------
    let start = pair(
        &serde_json::from_str(
            &melo_api::note_for_class_octave_json(n_gen_of(TRAVERSAL_START.0), TRAVERSAL_START.1)
                .expect("traversal start"),
        )
        .expect("note JSON"),
    );
    let traversal_step = vector_of(TRAVERSAL_INTERVAL);
    let mut tonics = vec![start];
    while tonics.len() < white.len() {
        tonics.push(transpose(*tonics.last().expect("a tonic"), traversal_step));
    }
    check(
        tonics.iter().map(|tonic| tonic.nGen).collect::<Vec<_>>() == white,
        "the stack of M5s from the start should pass through the seven White Notes in M5-line order".to_string(),
    );
    for (below, above) in tonics.iter().zip(tonics.iter().skip(1)) {
        check(
            interval_name(*below, *above).as_deref() == Some(TRAVERSAL_INTERVAL),
            format!("{} to {} should be one {TRAVERSAL_INTERVAL}", class_name(below.nGen), class_name(above.nGen)),
        );
    }

    // ---- The Circle of Seconds, walked from the first tonic to one P8 above the last tonic
    let last_tonic = *tonics.last().expect("seven tonics");
    let top = LatticeVec { nPer: last_tonic.nPer + octave.nPer, nGen: last_tonic.nGen + octave.nGen };
    let start_rotation = rotation_for(start).expect("one rotation of the cycle from the first tonic");
    let mut chain_steps: Vec<String> = Vec::new();
    let mut chain_notes = vec![start];
    while *chain_notes.last().expect("a chain note") != top && chain_steps.len() < 64 {
        let label = cycle[(start_rotation + chain_steps.len()) % cycle.len()].clone();
        let next = transpose(*chain_notes.last().expect("a chain note"), interval(&label));
        chain_steps.push(label);
        chain_notes.push(next);
    }
    check(*chain_notes.last().expect("a chain note") == top, "the chain of seconds should reach one P8 above the last tonic".to_string());
    check(chain_notes.iter().all(|note| is_diatonic(note.nGen)), "every note of the chain of seconds should be a White Note".to_string());

    // ---- The seven modes, in the order of their tonics on the stack of M5s ------
    let mut modes: Vec<Value> = Vec::new();
    for &tonic in &tonics {
        let tonic_class = tonic.nGen;
        let Some(rotation) = rotation_for(tonic) else {
            check(false, format!("no single rotation of the cycle stays White from {}", class_name(tonic_class)));
            continue;
        };
        let notes = walk(tonic, rotation);
        let steps: Vec<String> = (0..cycle.len()).map(|i| cycle[(rotation + i) % cycle.len()].clone()).collect();
        // The mode's seven steps are seven consecutive arrows of the chain, from the tonic to one P8 above.
        let window_start = chain_notes.iter().position(|note| *note == tonic);
        match window_start {
            Some(at) if at + cycle.len() < chain_notes.len() => {
                check(chain_steps[at..at + cycle.len()] == steps[..], format!("the chain's steps from {} should be the mode's steps", class_name(tonic_class)));
                check(chain_notes[at..=at + cycle.len()] == notes[..], format!("the chain's notes from {} should be the mode's notes", class_name(tonic_class)));
            }
            _ => check(false, format!("the chain of seconds does not hold seven steps from {}", class_name(tonic_class))),
        }
        // The six other White Notes above the tonic, each named by its interval from the tonic.
        let mut fan: Vec<Value> = Vec::new();
        for (index, note) in notes[1..7].iter().enumerate() {
            match interval_name(tonic, *note) {
                Some(label) => {
                    check(INTERVAL_LABELS.contains(&label.as_str()), format!("{label} is not an exported interval"));
                    check(label.ends_with(&(index + 2).to_string()), format!("{label} should be a generic {}", index + 2));
                    check(transpose(tonic, interval(&label)) == *note, format!("{label} from the tonic should reach the note"));
                    fan.push(json!({ "interval": label, "to": note_json(*note) }));
                }
                None => check(false, format!("the Kernel has no name for a fan interval from {}", class_name(tonic_class))),
            }
        }
        modes.push(json!({
            "tonic": note_json(tonic),
            "mode": format!("{}-mode", class_name(tonic_class)),
            "steps": steps,
            "window_start": window_start,
            "fan": fan,
        }));
    }
    check(modes.len() == 7, format!("seven modes expected, got {}", modes.len()));

    // ---- Button-field cells from the Kernel's instrument layout --------------
    let defaults: Value = serde_json::from_str(&universal_defaults_json()).expect("universal defaults");
    let finger_width_mm = defaults["fingertip_width_mm"].as_f64().expect("fingertip width");
    let layout: Value = serde_json::from_str(
        &whobawi_pane_layout_json(PANE_W, PANE_H, PX_PER_MM, finger_width_mm, false, n_gen_of(PANE_ANCHOR.0), PANE_ANCHOR.1)
            .expect("pane layout"),
    )
    .expect("pane layout is JSON");
    let num = |value: &Value| value.as_f64().expect("layout number");
    let cells: Vec<Value> = layout["cells"]
        .as_array()
        .expect("layout cells")
        .iter()
        .filter(|cell| (-10..=10).contains(&pair(&cell["lattice_point"]).nGen))
        .map(|cell| {
            let mut out = note_json(pair(&cell["lattice_point"]));
            out["white"] = json!(is_diatonic(pair(&cell["lattice_point"]).nGen));
            out["row"] = cell["layout_position"]["row"].clone();
            out["column"] = cell["layout_position"]["column"].clone();
            out["cx"] = json!(num(&cell["center"]["x"]));
            out["cy"] = json!(num(&cell["center"]["y"]));
            // Hundredths of a pixel are below anything the page can draw.
            out["vertices"] = cell["button_vertices"]
                .as_array()
                .expect("button outline")
                .iter()
                .map(|v| json!([(num(&v["x"]) * 100.0).round() / 100.0, (num(&v["y"]) * 100.0).round() / 100.0]))
                .collect();
            out
        })
        .collect();
    // Every note the lessons touch has a button in the pane.
    let has_cell = |note: LatticeVec| cells.iter().any(|cell| pair(cell) == note);
    for note in &chain_notes {
        check(has_cell(*note), format!("no button for chain note {:?}", note));
    }
    for mode in &modes {
        for arrow in mode["fan"].as_array().expect("fan") {
            check(has_cell(pair(&arrow["to"])), format!("no button for fan note {}", arrow["to"]["label"]));
        }
    }

    if !failures.is_empty() {
        for failure in &failures {
            eprintln!("lesson-geometry-export: {failure}");
        }
        std::process::exit(1);
    }

    let out = json!({
        "generated_by": "tools/lesson_geometry_export",
        "rebuild": "python3 Lessons/build_lessons.py",
        "pane": {
            "width": PANE_W,
            "height": PANE_H,
            "finger_width_mm": finger_width_mm,
            "anchor": note_json(pair(
                &serde_json::from_str(
                    &melo_api::note_for_class_octave_json(n_gen_of(PANE_ANCHOR.0), PANE_ANCHOR.1).expect("pane anchor"),
                )
                .expect("note JSON"),
            ))["label"],
            "active_diameter_px": layout["active_diameter_px"],
        },
        "cells": cells,
        "intervals": intervals,
        "white": white,
        "scale": { "name": scale["name"], "cycle": cycle },
        "traversal": {
            "interval": TRAVERSAL_INTERVAL,
            "tonics": tonics.iter().map(|note| note_json(*note)).collect::<Vec<_>>(),
        },
        "chain": {
            "start": note_json(start),
            "steps": chain_steps,
            "notes": chain_notes.iter().map(|note| note_json(*note)).collect::<Vec<_>>(),
        },
        "modes": modes,
    });
    println!("{}", serde_json::to_string(&out).expect("JSON"));
}
