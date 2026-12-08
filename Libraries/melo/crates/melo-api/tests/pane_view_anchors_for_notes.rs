// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! `melo_api::whobawi_pane_view_anchors_for_notes_json` (owner decision
//! 2026-11-26 under `KERN-016`): the view anchors that put every note of a
//! set on a pane are exactly the anchors at which
//! `melo_api::whobawi_pane_layout_json` gives every one of those notes a
//! note-button.

use melo_api::{
    whobawi_pane_layout_json as layout_json, whobawi_pane_view_anchors_for_notes_json as anchors_json,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// A lattice note as `(nPer, nGen)`.
type Note = (i32, i32);

/// A pane: width, height, pixels per millimetre, fingertip width in
/// millimetres, mirrored.
type Pane = (f64, f64, f64, f64, bool);

const PX_PER_MM: f64 = 96.0 / 25.4;
/// The pane the lessons use for a phone held sideways.
const SIDEWAYS: (f64, f64) = (548.5714285714286, 246.8571428571429);

/// The Kernel's default fingertip width (`KERN-009`).
fn fingertip() -> f64 {
    let table: Value = serde_json::from_str(&melo_api::universal_defaults_json()).unwrap();
    table["fingertip_width_mm"].as_f64().unwrap()
}

fn sideways() -> Pane {
    (SIDEWAYS.0, SIDEWAYS.1, PX_PER_MM, fingertip(), false)
}

fn upright() -> Pane {
    (SIDEWAYS.1, SIDEWAYS.0, PX_PER_MM, fingertip(), false)
}

fn notes_json(notes: &[Note]) -> String {
    Value::from(notes.iter().map(|(n_per, n_gen)| json!({"nPer": n_per, "nGen": n_gen})).collect::<Vec<_>>())
        .to_string()
}

/// The reply's anchors as `(n_gen, octave, n_per, label)`, in reply order.
fn anchors(pane: Pane, notes: &[Note]) -> Vec<(i32, i32, i32, String)> {
    let (width, height, px_per_mm, finger, mirrored) = pane;
    let reply: Value =
        serde_json::from_str(&anchors_json(width, height, px_per_mm, finger, mirrored, &notes_json(notes)).unwrap())
            .unwrap();
    assert_eq!(reply.as_object().unwrap().len(), 1, "the reply holds `anchors` and nothing else");
    reply["anchors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|anchor| {
            assert_eq!(anchor.as_object().unwrap().len(), 4);
            (
                anchor["n_gen"].as_i64().unwrap() as i32,
                anchor["octave"].as_i64().unwrap() as i32,
                anchor["n_per"].as_i64().unwrap() as i32,
                anchor["label"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn labels(pane: Pane, notes: &[Note]) -> Vec<String> {
    anchors(pane, notes).into_iter().map(|anchor| anchor.3).collect()
}

/// Every view anchor the layout accepts, in order of note class and then
/// octave, each with the notes the layout at that anchor has a note-button
/// for. Found by asking the layout at every note class and octave of a range
/// wider than the layout accepts.
fn layouts_by_anchor(pane: Pane) -> Vec<((i32, i32, i32, String), BTreeSet<Note>)> {
    #[derive(serde::Deserialize)]
    struct Point {
        #[serde(rename = "nPer")]
        n_per: i32,
        #[serde(rename = "nGen")]
        n_gen: i32,
    }
    #[derive(serde::Deserialize)]
    struct Cell {
        lattice_point: Point,
    }
    #[derive(serde::Deserialize)]
    struct Anchor {
        n_per: i32,
        label: String,
    }
    #[derive(serde::Deserialize)]
    struct Layout {
        cells: Vec<Cell>,
        anchor: Anchor,
    }
    let (width, height, px_per_mm, finger, mirrored) = pane;
    let at_note_class = |n_gen: i32| {
        let mut found = Vec::new();
        for octave in -24..=24 {
            let Ok(text) = layout_json(width, height, px_per_mm, finger, mirrored, n_gen, octave) else {
                continue;
            };
            // The range asked is wider than the layout accepts.
            assert!(n_gen.abs() < 24 && octave.abs() < 24);
            let layout: Layout = serde_json::from_str(&text).unwrap();
            let notes = layout.cells.iter().map(|cell| (cell.lattice_point.n_per, cell.lattice_point.n_gen)).collect();
            found.push(((n_gen, octave, layout.anchor.n_per, layout.anchor.label), notes));
        }
        found
    };
    // One thread for each note class, joined in order of note class.
    std::thread::scope(|scope| {
        let threads: Vec<_> = (-24..=24).map(|n_gen| scope.spawn(move || at_note_class(n_gen))).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    })
}

/// The oracle: the anchors of `layouts` whose layout shows every note.
fn fitting(
    layouts: &[((i32, i32, i32, String), BTreeSet<Note>)],
    notes: &[Note],
) -> Vec<(i32, i32, i32, String)> {
    layouts
        .iter()
        .filter(|(_, shown)| notes.iter().all(|note| shown.contains(note)))
        .map(|(anchor, _)| anchor.clone())
        .collect()
}

/// The note each name of the pack `melo-canonical-solfa` names, for the
/// octaves the named facts use.
fn notes_by_name() -> BTreeMap<String, Note> {
    let mut by_name = BTreeMap::new();
    for (n_gen, _) in melo_api::canonical_note_class_catalog() {
        for octave in -3..=3 {
            let note: Value = serde_json::from_str(&melo_api::note_for_class_octave_json(n_gen, octave).unwrap()).unwrap();
            let point = (note["nPer"].as_i64().unwrap() as i32, note["nGen"].as_i64().unwrap() as i32);
            let name = melo_api::note_name_display_label(point.0, point.1, "melo-canonical-solfa").unwrap();
            assert!(by_name.insert(name, point).is_none());
        }
    }
    by_name
}

fn named(names: &[&str]) -> Vec<Note> {
    let by_name = notes_by_name();
    names.iter().map(|name| *by_name.get(*name).unwrap_or_else(|| panic!("no note is named {name}"))).collect()
}

const MELODY: [&str; 11] = ["So₋₁", "La₋₁", "Do₀", "Ti₋₁", "Re₀", "So₀", "Mi₀", "Fa₀", "Li₋₁", "Ri₋₁", "Do₋₁"];
const CHORDS: [&str; 15] = [
    "Do₋₂", "So₋₂", "Li₋₂", "Mi₋₁", "Re₋₁", "My₋₁", "Ti₋₁", "Re₋₂", "La₋₂", "Do₋₁", "Fa₋₁", "Fa₋₂", "Ri₋₁", "La₋₁",
    "So₋₁",
];

/// Note sets the oracle is asked about on every pane: none, one, the two
/// named sets, both together, a pair a row apart, a pair too far apart for
/// any pane here, the two ends of the note-class range, and a note far from
/// every anchor.
fn note_sets() -> Vec<Vec<Note>> {
    let melody = named(&MELODY);
    let chords = named(&CHORDS);
    let both: Vec<Note> = melody.iter().chain(&chords).copied().collect();
    vec![
        vec![],
        vec![(0, 0)],
        melody,
        chords,
        both,
        vec![(0, 0), (0, 1), (1, -1)],
        vec![(0, 0), (3, 0)],
        vec![(-4, 17), (-3, 16)],
        vec![(3, -17), (3, -16)],
        vec![(0, 0), (0, 0), (0, 1)],
        vec![(1000, 0)],
        vec![(i32::MAX, 17), (i32::MIN, -17)],
    ]
}

fn the_reply_is_the_oracle_s_for_every_note_set(pane: Pane) {
    let layouts = layouts_by_anchor(pane);
    assert!(!layouts.is_empty());
    for notes in note_sets() {
        assert_eq!(anchors(pane, &notes), fitting(&layouts, &notes), "{pane:?} {notes:?}");
    }
    // No notes: every view anchor the layout accepts, by note class and then octave.
    let every = anchors(pane, &[]);
    assert_eq!(every.len(), layouts.len());
    let order: Vec<(i32, i32)> = every.iter().map(|anchor| (anchor.0, anchor.1)).collect();
    let mut sorted = order.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(order, sorted);
}

#[test]
fn sideways_phone_anchors_are_those_whose_layout_shows_every_note() {
    the_reply_is_the_oracle_s_for_every_note_set(sideways());
}

#[test]
fn upright_phone_anchors_are_those_whose_layout_shows_every_note() {
    the_reply_is_the_oracle_s_for_every_note_set(upright());
}

#[test]
fn mirrored_pane_anchors_are_those_whose_layout_shows_every_note() {
    let (width, height, px_per_mm, finger, _) = sideways();
    the_reply_is_the_oracle_s_for_every_note_set((width, height, px_per_mm, finger, true));
}

#[test]
fn small_pane_of_a_narrow_fingertip_anchors_are_those_whose_layout_shows_every_note() {
    the_reply_is_the_oracle_s_for_every_note_set((150.0, 130.0, 3.0, 11.5, true));
}

/// The melody of the named facts on the sideways phone: Re₀ at the centre
/// leaves Ri₋₁ off the pane, and La₋₁ at the centre shows every note.
#[test]
fn the_melody_fits_the_sideways_phone_with_la_minus_one_at_the_centre_and_not_with_re_zero() {
    let melody = named(&MELODY);
    let fitting = labels(sideways(), &melody);
    assert!(!fitting.contains(&"Re₀".to_string()), "{fitting:?}");
    assert!(fitting.contains(&"La₋₁".to_string()), "{fitting:?}");
    // Why Re₀ does not: the layout with Re₀ at the centre has no note-button for Ri₋₁.
    let (width, height, px_per_mm, finger, mirrored) = sideways();
    let layout: Value =
        serde_json::from_str(&layout_json(width, height, px_per_mm, finger, mirrored, 0, 0).unwrap()).unwrap();
    assert_eq!(layout["anchor"]["label"], "Re₀");
    let shown: BTreeSet<Note> = layout["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|cell| {
            (cell["lattice_point"]["nPer"].as_i64().unwrap() as i32, cell["lattice_point"]["nGen"].as_i64().unwrap() as i32)
        })
        .collect();
    let missing: Vec<&str> =
        MELODY.iter().zip(&melody).filter(|(_, note)| !shown.contains(note)).map(|(name, _)| *name).collect();
    assert_eq!(missing, ["Ri₋₁"]);
    // The whole answer, so that a change to it is seen.
    assert_eq!(fitting, ["La₋₁", "Ti₋₁", "Di₀"]);
}

/// The melody and the chords of the named facts together fit no view anchor
/// of the sideways phone.
#[test]
fn the_melody_and_its_chords_together_fit_no_anchor_of_the_sideways_phone() {
    let both: Vec<Note> = named(&MELODY).into_iter().chain(named(&CHORDS)).collect();
    assert_eq!(labels(sideways(), &both), Vec::<String>::new());
    assert!(!labels(sideways(), &named(&CHORDS)).is_empty());
}

fn refusal(result: Result<String, melo_api::ApiError>) -> (String, Value, String) {
    let error = result.unwrap_err();
    (error.code_text().to_string(), serde_json::from_str(&error.fields_json()).unwrap(), error.message().to_string())
}

/// A pane the layout refuses is refused with the layout's own code, fields
/// and message.
#[test]
fn a_pane_the_layout_refuses_is_refused_the_same_way() {
    let finger = fingertip();
    let panes: [(Pane, &str); 9] = [
        ((f64::NAN, 700.0, 4.0, finger, false), "layout.pane.not_finite"),
        ((1000.0, f64::INFINITY, 4.0, finger, false), "layout.pane.not_finite"),
        ((0.5, 700.0, 4.0, finger, false), "layout.pane.out_of_range"),
        ((1000.0, 20000.0, 4.0, finger, false), "layout.pane.out_of_range"),
        ((1000.0, 700.0, 0.1, finger, false), "layout.pane.out_of_range"),
        ((1000.0, 700.0, 4.0, f64::NAN, false), "layout.pane.not_finite"),
        ((1000.0, 700.0, 4.0, melo_defaults::FINGERTIP_WIDTH_MAX_MM + 1.0, true), "layout.pane.out_of_range"),
        ((1000.0, 700.0, 4.0, melo_defaults::FINGERTIP_WIDTH_MIN_MM - 1.0, false), "layout.pane.out_of_range"),
        ((16384.0, 16384.0, 0.5, 8.0, false), "layout.pane.too_many_buttons"),
    ];
    for ((width, height, px_per_mm, finger, mirrored), code) in panes {
        let by_layout = refusal(layout_json(width, height, px_per_mm, finger, mirrored, 0, 0));
        assert_eq!(by_layout.0, code);
        for notes in ["[]", r#"[{"nPer":0,"nGen":0}]"#] {
            assert_eq!(refusal(anchors_json(width, height, px_per_mm, finger, mirrored, notes)), by_layout);
        }
    }
}

/// A note whose note class the Kernel does not have is refused, as
/// `melo_api::note_for_lattice_json` refuses it, wherever it is in the list.
#[test]
fn a_note_the_kernel_does_not_have_is_refused() {
    let (width, height, px_per_mm, finger, mirrored) = sideways();
    for n_gen in [melo_note_class::MAX_NGEN + 1, melo_note_class::MIN_NGEN - 1, i32::MAX, i32::MIN] {
        let by_note = refusal(melo_api::note_for_lattice_json(0, n_gen));
        assert_eq!(by_note.0, "theory.note_class.out_of_scope");
        for notes in [vec![(0, n_gen)], vec![(0, 0), (0, 1), (0, n_gen)]] {
            assert_eq!(refusal(anchors_json(width, height, px_per_mm, finger, mirrored, &notes_json(&notes))), by_note);
        }
    }
    // The last note class the Kernel has is not refused.
    assert!(anchors_json(width, height, px_per_mm, finger, mirrored, &notes_json(&[(0, melo_note_class::MAX_NGEN)])).is_ok());
}

#[test]
fn a_note_list_that_is_not_readable_is_refused() {
    let (width, height, px_per_mm, finger, mirrored) = sideways();
    for notes in ["", "{", "{}", r#"[{"nPer":0}]"#, r#"[{"nPer":0,"nGen":0.5}]"#, r#"[[0,0],"Re"]"#, "null"] {
        let (code, fields, message) = refusal(anchors_json(width, height, px_per_mm, finger, mirrored, notes));
        assert_eq!(code, "layout.pane_notes.unreadable", "{notes}");
        assert_eq!(
            fields.as_object().unwrap().keys().map(String::as_str).collect::<BTreeSet<_>>(),
            BTreeSet::from(["line", "column", "detail"]),
            "{notes}"
        );
        assert_eq!(message, "Invalid note list", "{notes}");
    }
    // A bad pane is named before the note list is read, as the layout names it.
    assert_eq!(refusal(anchors_json(f64::NAN, height, px_per_mm, finger, mirrored, "{")).0, "layout.pane.not_finite");
}
