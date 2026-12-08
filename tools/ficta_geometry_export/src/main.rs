// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Export the geometry and the derived note sets for the "ficta collection"
//! animatic (`animatics/ficta-collection.html` at the repository root).
//!
//! Every number the animatic draws comes from this program, which asks the
//! Kernel through `melo-api` and restates nothing (`API-002`, `KERN-015`):
//!
//! * button-field cells: `melo_api::whobawi_pane_layout_json` at the Kernel's
//!   default fingertip width, anchored on Re0. Button spacing and the tonnetz
//!   positions are read from the same reply;
//! * interval vectors and names: `melo_api::interval_for_label_json` and
//!   `melo_api::interval_for_vector_json`;
//! * note-class names and chain positions:
//!   `melo_api::canonical_note_class_catalog`;
//! * arrow-stacks: one `melo_api::note_transpose_json` call for each arrow,
//!   so every arrow is one interval applied to one note;
//! * the tonnetz: the even-P8 sub-lattice of the same button-field
//!   (`Theory.md` section 2.1).
//!
//! The program asserts the arithmetic the animatic relies on and exits non-zero
//! when any assertion fails, so the HTML build fails with it.
//!
//! Run from `Libraries/melo/`:
//! `cargo run -q -p ficta-geometry-export > ../../animatics/ficta-geometry.json`

use std::collections::BTreeSet;

use melo_api::{
    is_diatonic, note_name_display_label, octave_number, octave_number_display_text,
    universal_defaults_json, whobawi_pane_layout_json,
};
use serde_json::{json, Value};

/// Chain positions shown in the animatic: Fe (-10) through Ty (+10).
const CHAIN_MIN: i32 = -10;
const CHAIN_MAX: i32 = 10;
/// Edges of the White collection (checked against `is_diatonic` in `main`).
const WHITE_MIN: i32 = -3;
const WHITE_MAX: i32 = 3;
/// The pane the exporter asks the kernel to fill, in CSS pixels.
const PANE_W: f64 = 680.0;
const PANE_H: f64 = 400.0;
/// CSS reference pixel density (96 px per inch).
const PX_PER_MM: f64 = 96.0 / 25.4;

/// One button of the Kernel's pane layout.
struct PaneCell {
    n_per: i32,
    n_gen: i32,
    row: i32,
    column: i32,
    cx: f64,
    cy: f64,
    outline: Vec<[f64; 2]>,
}

/// A pair of counts on the Kernel's lattice: periods and generators. The
/// Kernel supplies every pair this program holds; the program only adds them.
#[allow(non_snake_case)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LatticeVec {
    nPer: i32,
    nGen: i32,
}

impl LatticeVec {
    #[allow(non_snake_case)]
    const fn new(nPer: i32, nGen: i32) -> Self {
        Self { nPer, nGen }
    }
}

/// A note's position on the lattice, the same pair of counts.
type LatticePoint = LatticeVec;

/// The Kernel's vector for a named interval (`melo_api::interval_for_label_json`).
fn interval(label: &str) -> LatticeVec {
    let found: Value = serde_json::from_str(
        &melo_api::interval_for_label_json(label)
            .unwrap_or_else(|error| panic!("interval {label}: {error}")),
    )
    .expect("interval JSON");
    LatticeVec::new(
        found["nPer"].as_i64().expect("interval nPer") as i32,
        found["nGen"].as_i64().expect("interval nGen") as i32,
    )
}

/// The Kernel's 35 note-class names with their chain positions
/// (`melo_api::canonical_note_class_catalog`).
fn note_classes() -> &'static [(i32, &'static str)] {
    static CATALOG: std::sync::OnceLock<Vec<(i32, &'static str)>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        melo_api::canonical_note_class_catalog()
            .into_iter()
            .map(|(n_gen, name)| (n_gen, &*Box::leak(name.into_boxed_str())))
            .collect()
    })
}

fn name(n_gen: i32) -> &'static str {
    note_classes()
        .iter()
        .find(|(position, _)| *position == n_gen)
        .expect("chain position inside the 35 note-class names")
        .1
}

fn n_gen_of(label: &str) -> i32 {
    note_classes()
        .iter()
        .find(|(_, name)| *name == label)
        .unwrap_or_else(|| panic!("unknown note-class name {label}"))
        .0
}

/// Octave number of a note, from the kernel (`melo_api::octave_number`).
fn octave(n_per: i32, n_gen: i32) -> i32 {
    octave_number(n_per, n_gen).expect("octave number in range")
}

/// Octave number as full-size text with a true minus sign, for a renderer
/// that sets its own subscript (`melo_api::octave_number_display_text`).
fn octave_text(n_per: i32, n_gen: i32) -> String {
    octave_number_display_text(octave(n_per, n_gen))
}

/// Note name with its octave number as a Unicode subscript
/// (`melo_api::note_name_display_label`).
fn label(n_per: i32, n_gen: i32) -> String {
    note_name_display_label(n_per, n_gen, "melo-canonical-solfa").expect("note name label")
}

fn vec_json(v: LatticeVec) -> Value {
    let named: Value =
        serde_json::from_str(&melo_api::interval_for_vector_json(v.nPer, v.nGen)).expect("interval JSON");
    json!({ "nPer": v.nPer, "nGen": v.nGen, "label": named.get("name").cloned().unwrap_or(Value::Null) })
}

/// The White Notes, from the kernel's own natural/accidental classification.
fn white() -> BTreeSet<i32> {
    (CHAIN_MIN..=CHAIN_MAX)
        .filter(|&n| is_diatonic(n))
        .collect()
}

/// The White collection moved `k` fifths along the fifth axis.
fn shifted(k: i32) -> BTreeSet<i32> {
    white().iter().map(|n| n + k).collect()
}

/// The So7 arrow-stack (M3, m3, m3) standing on `root`, as chain positions.
fn so7_stack(root: i32) -> Vec<i32> {
    let mut at = LatticePoint::new(0, root);
    let mut stack = vec![root];
    for label in ["M3", "m3", "m3"] {
        let by = interval(label);
        let landed: Value = serde_json::from_str(
            &melo_api::note_transpose_json(at.nPer, at.nGen, by.nPer, by.nGen)
                .expect("stack in scope"),
        )
        .expect("note JSON");
        at = LatticePoint::new(
            landed["nPer"].as_i64().expect("note nPer") as i32,
            landed["nGen"].as_i64().expect("note nGen") as i32,
        );
        stack.push(at.nGen);
    }
    stack
}

fn cents_qcm(fifths: i32) -> f64 {
    // Quarter-comma meantone: the fifth is a quarter of (two octaves + M3 at 5/4)
    // above, i.e. 5^(1/4); reduced into one octave.
    let fifth = 1200.0 * 5f64.log2() / 4.0;
    (fifths as f64 * fifth).rem_euclid(1200.0)
}

fn ratio_cents(num: f64, den: f64) -> f64 {
    1200.0 * (num / den).log2()
}

#[allow(non_snake_case)]
fn main() {
    let MAJOR_FIFTH = interval("M5");
    let MINOR_FOURTH = interval("m4");
    let MAJOR_SECOND = interval("M2");
    let MINOR_SECOND = interval("m2");
    let MAJOR_THIRD = interval("M3");
    let MINOR_THIRD = interval("m3");
    let MINOR_FIFTH = interval("m5");
    let MAJOR_SIXTH = interval("M6");
    let AUGMENTED_UNISON = interval("A1");
    let AUGMENTED_SECOND = interval("A2");
    let P8 = interval("P8");
    let mut failures: Vec<String> = Vec::new();
    let mut check = |ok: bool, what: String| {
        if !ok {
            failures.push(what);
        }
    };

    // ---- Note classes and the White collection ------------------------------
    let white = white();
    check(
        white == (WHITE_MIN..=WHITE_MAX).collect::<BTreeSet<_>>(),
        format!("White Notes from is_diatonic should be -3..=3, got {white:?}"),
    );
    let expected_positions = [
        ("Ty", 10),
        ("My", 9),
        ("Li", 8),
        ("Ri", 7),
        ("Si", 6),
        ("Di", 5),
        ("Fi", 4),
        ("Ti", 3),
        ("Mi", 2),
        ("La", 1),
        ("Re", 0),
        ("So", -1),
        ("Do", -2),
        ("Fa", -3),
        ("Te", -4),
        ("Me", -5),
        ("Le", -6),
        ("Ra", -7),
        ("Se", -8),
        ("De", -9),
        ("Fe", -10),
    ];
    for (label, pos) in expected_positions {
        check(
            n_gen_of(label) == pos,
            format!(
                "{label} should sit at chain position {pos}, crate says {}",
                n_gen_of(label)
            ),
        );
    }
    let note_classes: Vec<Value> = (CHAIN_MIN..=CHAIN_MAX)
        .map(|n| json!({ "nGen": n, "name": name(n), "white": white.contains(&n) }))
        .collect();

    // ---- Button-field cells from the Kernel's instrument layout --------------
    let defaults: Value = serde_json::from_str(&universal_defaults_json()).expect("universal defaults");
    let finger_width_mm = defaults["fingertip_width_mm"].as_f64().expect("fingertip width");
    let layout: Value = serde_json::from_str(
        &whobawi_pane_layout_json(PANE_W, PANE_H, PX_PER_MM, finger_width_mm, false, 0, 0)
            .expect("pane layout"),
    )
    .expect("pane layout is JSON");
    let int = |value: &Value| value.as_i64().expect("layout integer") as i32;
    let num = |value: &Value| value.as_f64().expect("layout number");
    let pane_cells: Vec<PaneCell> = layout["cells"]
        .as_array()
        .expect("layout cells")
        .iter()
        .map(|c| PaneCell {
            n_per: int(&c["lattice_point"]["nPer"]),
            n_gen: int(&c["lattice_point"]["nGen"]),
            row: int(&c["layout_position"]["row"]),
            column: int(&c["layout_position"]["column"]),
            cx: num(&c["center"]["x"]),
            cy: num(&c["center"]["y"]),
            outline: c["button_vertices"]
                .as_array()
                .expect("button outline")
                .iter()
                // Hundredths of a pixel are below anything the page can draw.
                .map(|v| [
                    (num(&v["x"]) * 100.0).round() / 100.0,
                    (num(&v["y"]) * 100.0).round() / 100.0,
                ])
                .collect(),
        })
        .collect();
    let cells: Vec<Value> = pane_cells
        .iter()
        .filter(|c| (CHAIN_MIN..=CHAIN_MAX).contains(&c.n_gen))
        .map(|c| {
            json!({
                "nPer": c.n_per,
                "nGen": c.n_gen,
                "name": name(c.n_gen),
                "octave": octave(c.n_per, c.n_gen),
                "octave_text": octave_text(c.n_per, c.n_gen),
                "label": label(c.n_per, c.n_gen),
                "row": c.row,
                "column": c.column,
                "cx": c.cx,
                "cy": c.cy,
                "vertices": c.outline,
            })
        })
        .collect();
    let center_of = |p: LatticePoint| -> Option<(f64, f64)> {
        pane_cells
            .iter()
            .find(|c| c.n_per == p.nPer && c.n_gen == p.nGen)
            .map(|c| (c.cx, c.cy))
    };
    let re0 = center_of(LatticePoint::new(0, 0)).expect("Re0 present in pane");
    check(
        (re0.0 - PANE_W / 2.0).abs() < 1e-9 && (re0.1 - PANE_H / 2.0).abs() < 1e-9,
        format!("Re0 should sit at the pane center, got {re0:?}"),
    );
    let axis_px = |v: LatticeVec| -> Value {
        let p = center_of(LatticePoint::new(v.nPer, v.nGen)).expect("axis endpoint in pane");
        json!({ "dx": p.0 - re0.0, "dy": p.1 - re0.1 })
    };
    let axes = json!({
        "fifth": { "vector": vec_json(MAJOR_FIFTH), "px": axis_px(MAJOR_FIFTH) },
        "fourth": { "vector": vec_json(MINOR_FOURTH), "px": axis_px(MINOR_FOURTH) },
        "M2": { "vector": vec_json(MAJOR_SECOND), "px": axis_px(MAJOR_SECOND) },
        "octave": { "vector": vec_json(P8), "px": axis_px(P8) },
        "M3": { "vector": vec_json(MAJOR_THIRD), "px": axis_px(MAJOR_THIRD) },
        "m3": { "vector": vec_json(MINOR_THIRD), "px": axis_px(MINOR_THIRD) },
        "m2": { "vector": vec_json(MINOR_SECOND), "px": axis_px(MINOR_SECOND) },
    });
    // Orientation facts the README and the simulator help text state.
    let px = |v: LatticeVec| {
        let p = center_of(LatticePoint::new(v.nPer, v.nGen)).unwrap();
        (p.0 - re0.0, p.1 - re0.1)
    };
    let (m2x, m2y) = px(MAJOR_SECOND);
    let (m5x, m5y) = px(MAJOR_FIFTH);
    let (m4x, m4y) = px(MINOR_FOURTH);
    let (p8x, p8y) = px(P8);
    check(
        m2x > 0.0 && m2y.abs() < 1e-9,
        "M2 should step right along the row".into(),
    );
    check(m5x > 0.0 && m5y < 0.0, "M5 should step up-right".into());
    check(m4x < 0.0 && m4y < 0.0, "m4 should step up-left".into());
    check(
        p8x.abs() < 1e-9 && p8y < 0.0,
        "P8 should step straight up".into(),
    );
    // Button spacing, read from the layout: a major second is one column
    // along the row, and a fifth rises one row.
    let col_px = m2x;
    let row_px = -m5y;
    let active_diameter_px = num(&layout["active_diameter_px"]);
    check(
        (m5x - col_px / 2.0).abs() < 1e-9,
        "M5 step should be half a column right".into(),
    );
    check(
        (m4x + col_px / 2.0).abs() < 1e-9 && (m4y + row_px).abs() < 1e-9 && (p8y + 2.0 * row_px).abs() < 1e-9,
        "m4 should be half a column left and one row up, and P8 two rows up".into(),
    );

    // Fixture comparison: the melo-wicki test
    // `wicki_hayden_layout_preserves_melo_sim_home_anchors` pins these
    // (row, column) -> lattice anchors; the exported cells must agree.
    for ((row, column), (n_per, n_gen)) in [
        ((1, 4), (0, -1)),
        ((2, 5), (0, 0)),
        ((3, 5), (0, 1)),
        ((4, 6), (0, 2)),
    ] {
        let found = pane_cells
            .iter()
            .find(|c| c.row == row && c.column == column);
        check(
            found.map(|c| (c.n_per, c.n_gen)) == Some((n_per, n_gen)),
            format!("fixture anchor ({row}, {column}) should be ({n_per}, {n_gen})"),
        );
    }

    // ---- Tonnetz: the even-P8 sub-lattice, i fifths plus j major thirds -----
    // Theory.md 2.1: every even-P8 point is (-j) * ... ; here node(i, j) = i*M5 + j*M3.
    struct Center {
        x: f64,
        y: f64,
    }
    let field_center = |p: LatticePoint| {
        let (x, y) = center_of(p).expect("tonnetz node on the screen the layout was asked for");
        Center { x, y }
    };
    let origin = field_center(LatticePoint::new(0, 0));
    let mut tonnetz_nodes = Vec::new();
    for i in -2..=2 {
        for j in -4..=4 {
            let v = LatticeVec::new(
                MAJOR_FIFTH.nPer * i + MAJOR_THIRD.nPer * j,
                MAJOR_FIFTH.nGen * i + MAJOR_THIRD.nGen * j,
            );
            if !(CHAIN_MIN..=CHAIN_MAX).contains(&v.nGen) {
                continue;
            }
            check(
                v.nPer % 2 == 0,
                format!("tonnetz node {v:?} should have even P8"),
            );
            let c = field_center(LatticePoint::new(v.nPer, v.nGen));
            tonnetz_nodes.push(json!({
                "i": i, "j": j, "nPer": v.nPer, "nGen": v.nGen, "name": name(v.nGen),
                "octave": octave(v.nPer, v.nGen),
                "octave_text": octave_text(v.nPer, v.nGen),
                "label": label(v.nPer, v.nGen),
                "x": c.x - origin.x, "y": c.y - origin.y,
            }));
        }
    }

    // ---- Shifts and Parallel Notes ------------------------------------------
    let mut shifts = Vec::new();
    for k in -5..=5 {
        let coll = shifted(k);
        let entering: Vec<i32> = coll.difference(&white).copied().collect();
        // Definition check: entering notes are exactly the |k| positions past the White edge.
        let expected: Vec<i32> = if k > 0 {
            (4..=3 + k).collect()
        } else {
            (-3 + k..=-4).collect()
        };
        check(
            entering == expected,
            format!("shift {k} entering {entering:?} != {expected:?}"),
        );
        shifts.push(json!({
            "k": k,
            "collection": coll.iter().collect::<Vec<_>>(),
            "entering": entering,
            "entering_names": entering.iter().map(|&n| name(n)).collect::<Vec<_>>(),
        }));
    }
    let names_of = |v: &[i32]| v.iter().map(|&n| name(n)).collect::<Vec<_>>();
    check(
        names_of(&shifted(3).difference(&white).copied().collect::<Vec<_>>()) == ["Fi", "Di", "Si"],
        "shift +3 should add Fi, Di, Si".into(),
    );
    check(
        names_of(&shifted(-3).difference(&white).copied().collect::<Vec<_>>())
            == ["Le", "Me", "Te"],
        "shift -3 should add Le, Me, Te".into(),
    );

    // ---- The single minor fifth and position finding --------------------------
    // Pairs (lower, upper) of White Notes where lower up to upper is an m5.
    let m5_pairs: Vec<(i32, i32)> = white
        .iter()
        .flat_map(|&a| white.iter().map(move |&b| (a, b)))
        .filter(|&(a, b)| b - a == MINOR_FIFTH.nGen)
        .collect();
    check(
        m5_pairs == vec![(3, -3)],
        format!("the White collection's only m5 should be Ti up to Fa, got {m5_pairs:?}"),
    );
    // Shifts of the White collection that contain a given note set.
    // Collection names (owner ruling 2026-11-04). The names claim that the
    // held tonic's tonic triad turns minor (shift -3, Do held) or major
    // (shift +3, La held); check that against the M3 vector.
    let do_n = n_gen_of("Do");
    let la_n = n_gen_of("La");
    let has_major_triad = |coll: &BTreeSet<i32>, f: i32| coll.contains(&(f + MAJOR_THIRD.nGen));
    check(
        has_major_triad(&white, do_n),
        "Do should have a major tonic triad in White".into(),
    );
    check(
        !has_major_triad(&shifted(-3), do_n),
        "Do should have a minor tonic triad at shift -3".into(),
    );
    check(
        !has_major_triad(&white, la_n),
        "La should have a minor tonic triad in White".into(),
    );
    check(
        has_major_triad(&shifted(3), la_n),
        "La should have a major tonic triad at shift +3".into(),
    );
    let collection_names = json!({
        "-3": { "name": "Diatonic Parallel Minor Notes", "held": "Do", "notes": names_of(&shifted(-3).iter().copied().collect::<Vec<_>>()) },
        "3": { "name": "Diatonic Parallel Major Notes", "held": "La", "notes": names_of(&shifted(3).iter().copied().collect::<Vec<_>>()) },
    });
    let positions_containing = |notes: &[i32]| -> Vec<i32> {
        (-12..=12)
            .filter(|&k| notes.iter().all(|n| shifted(k).contains(n)))
            .collect()
    };
    let so = n_gen_of("So");
    let so7 = so7_stack(so);
    let so_triad = so7[..3].to_vec();
    let so_dyad = so7[..2].to_vec();
    check(
        positions_containing(&so7) == vec![0],
        "So7 should fix the collection uniquely".into(),
    );
    check(
        positions_containing(&so_triad).len() > 1,
        "So triad should not fix the collection".into(),
    );
    check(!so_triad.contains(&-3), "So triad should lack Fa".into());

    // ---- Arrow-stacks --------------------------------------------------------
    let mut stacks = Vec::new();
    for root in CHAIN_MIN..=CHAIN_MAX {
        let notes = so7_stack(root);
        let offsets: Vec<i32> = notes.iter().map(|n| n - root).collect();
        check(
            offsets == vec![0, 4, 1, -2],
            format!("So7 stack on {root} offsets {offsets:?}"),
        );
        stacks.push(json!({
            "root": root,
            "root_name": name(root),
            "notes": notes,
            "names": notes.iter().filter(|n| (CHAIN_MIN..=CHAIN_MAX).contains(n)).map(|&n| name(n)).collect::<Vec<_>>(),
            "non_white": notes.iter().filter(|n| !white.contains(n)).copied().collect::<Vec<_>>(),
        }));
    }
    check(
        names_of(&so7) == ["So", "Ti", "Re", "Fa"],
        "So7 should be So Ti Re Fa".into(),
    );
    let re_stack = so7_stack(0);
    check(
        names_of(
            &re_stack
                .iter()
                .filter(|n| !white.contains(n))
                .copied()
                .collect::<Vec<_>>(),
        ) == ["Fi"],
        "Re:So7 should need only Fi".into(),
    );

    // ---- Tonics: dominant stack on the fifth, and the parallel Do-mode -------
    let do_pos = n_gen_of("Do");
    let mut tonics = Vec::new();
    for label in ["Fa", "Do", "So", "Re", "La", "Mi"] {
        let p = n_gen_of(label);
        let fifth = p + MAJOR_FIFTH.nGen;
        let stack = so7_stack(fifth);
        let needed: Vec<i32> = stack
            .iter()
            .filter(|n| !white.contains(n))
            .copied()
            .collect();
        let do_mode_shift = p - do_pos;
        let do_mode_needs: Vec<i32> = shifted(do_mode_shift).difference(&white).copied().collect();
        tonics.push(json!({
            "tonic": p, "tonic_name": label,
            "stack_root": fifth, "stack_root_name": name(fifth),
            "stack": stack, "stack_needs": needed, "stack_needs_names": names_of(&needed),
            "do_mode_shift": do_mode_shift,
            "do_mode_needs": do_mode_needs, "do_mode_needs_names": names_of(&do_mode_needs),
        }));
        if p > do_pos {
            check(
                do_mode_shift == p + 2,
                format!("{label}: sharps needed should be p + 2"),
            );
        }
    }
    let need = |label: &str| -> Vec<&'static str> {
        let p = n_gen_of(label);
        names_of(
            &so7_stack(p + 1)
                .iter()
                .filter(|n| !white.contains(n))
                .copied()
                .collect::<Vec<_>>(),
        )
    };
    check(need("So") == ["Fi"], "So tonic needs Fi".into());
    check(need("Re") == ["Di"], "Re tonic needs Di".into());
    check(need("La") == ["Si"], "La tonic needs Si".into());
    check(
        need("Mi") == ["Ri", "Fi"],
        format!("Mi tonic needs Ri, Fi; got {:?}", need("Mi")),
    );
    check(
        names_of(
            &shifted(n_gen_of("Fa") - do_pos)
                .difference(&white)
                .copied()
                .collect::<Vec<_>>(),
        ) == ["Te"],
        "Do-mode on the Fa tonic should need Te".into(),
    );

    // ---- Augmented sixth, keyboards, closure, blue notes ---------------------
    let aug6 = |tonic_label: &str| {
        let f = n_gen_of(tonic_label);
        let (lo, hi) = (f - 4, f + 6);
        json!({ "tonic": f, "tonic_name": tonic_label, "low": lo, "low_name": name(lo),
            "high": hi, "high_name": name(hi), "span_fifths": hi - lo,
            "qcm_cents": cents_qcm(hi - lo), "ratio_7_4_cents": ratio_cents(7.0, 4.0),
            "qcm_minus_7_4": cents_qcm(hi - lo) - ratio_cents(7.0, 4.0) })
    };
    let aug_la = aug6("La");
    let aug_do = aug6("Do");
    check(
        aug_la["low_name"] == "Fa" && aug_la["high_name"] == "Ri",
        "La-mode aug6 Fa..Ri".into(),
    );
    check(
        aug_do["low_name"] == "Le" && aug_do["high_name"] == "Fi",
        "Do-mode aug6 Le..Fi".into(),
    );
    check(
        (aug_la["qcm_minus_7_4"].as_f64().unwrap()).abs() < 3.5,
        "aug6 within 3.5 cents of 7/4".into(),
    );

    // ---- Every interval name the page displays, checked by scale degrees ----
    // A lattice vector (nPer, nGen) crosses 7*nPer + 4*nGen diatonic steps;
    // its interval number is steps + 1. Each displayed name must agree.
    let a6 = LatticeVec::new(
        MAJOR_SIXTH.nPer + AUGMENTED_UNISON.nPer,
        MAJOR_SIXTH.nGen + AUGMENTED_UNISON.nGen,
    );
    let interval_names = [
        ("m5", "minor fifth", MINOR_FIFTH, 5),
        ("A6", "augmented sixth", a6, 6),
        ("A2", "augmented second", AUGMENTED_SECOND, 2),
        ("M3", "major third", MAJOR_THIRD, 3),
        ("m3", "minor third", MINOR_THIRD, 3),
    ];
    let mut intervals = serde_json::Map::new();
    for (label, words, v, number) in interval_names {
        let steps = 7 * v.nPer + 4 * v.nGen;
        check(
            steps + 1 == number,
            format!("{label} ({words}) crosses {steps} steps, so it is not a {number}"),
        );
        intervals.insert(
            label.into(),
            json!({ "words": words, "nPer": v.nPer, "nGen": v.nGen, "number": number }),
        );
    }
    // The displayed instances use those vectors.
    check(
        aug_la["high"].as_i64().unwrap() - aug_la["low"].as_i64().unwrap() == a6.nGen as i64
            && aug_do["high"].as_i64().unwrap() - aug_do["low"].as_i64().unwrap() == a6.nGen as i64,
        "both augmented-sixth brackets should span the A6 vector".into(),
    );
    check(
        n_gen_of("Si") - n_gen_of("Fa") == AUGMENTED_SECOND.nGen,
        "Fa up to Si should be the A2".into(),
    );

    // Historical inventories, named by their outermost notes in the brief;
    // positions and counts come from the crate.
    let span = |lo: &str, hi: &str| {
        let (l, h) = (n_gen_of(lo), n_gen_of(hi));
        json!({ "low": l, "high": h, "count": h - l + 1, "low_name": lo, "high_name": hi })
    };
    let hugo_sharps: Vec<i32> = (1..=2).map(|k| WHITE_MAX + k).collect();
    let hugo_flats: Vec<i32> = (1..=3).map(|k| WHITE_MIN - k).collect();
    let ranges = json!({
        "prosdocimus": span("Se", "Li"),
        "meantone_keyboard": span("Me", "Si"),
        "hugo": { "sharps": names_of(&hugo_sharps), "flats": names_of(&hugo_flats) },
    });
    check(
        ranges["prosdocimus"]["count"] == 17,
        "Prosdocimus inventory should hold 17 notes".into(),
    );
    check(
        ranges["meantone_keyboard"]["count"] == 12,
        "meantone keyboard should hold 12 notes".into(),
    );

    let mut merges = Vec::new();
    for n in CHAIN_MIN..=CHAIN_MAX {
        let m = n + 12;
        if m <= CHAIN_MAX {
            merges.push(
                json!({ "flat": n, "flat_name": name(n), "sharp": m, "sharp_name": name(m) }),
            );
        }
    }
    let ra = n_gen_of("Ra");
    let ra_stack = so7_stack(ra);
    let ra_stack_12: Vec<i32> = ra_stack
        .iter()
        .map(|n| (n + 120 + 2).rem_euclid(12) - 2)
        .collect();
    let german_on_ra = vec![ra, ra + 4, ra + 1, ra + 10]; // Ra, Fa, Le, and the A6 above Ra (Ti)
    let german_names = names_of(&german_on_ra);
    check(
        german_names == ["Ra", "Fa", "Le", "Ti"],
        format!("German sixth on Ra {german_names:?}"),
    );
    let g12: Vec<i32> = german_on_ra
        .iter()
        .map(|n| (n + 120 + 2).rem_euclid(12) - 2)
        .collect();
    check(
        g12 == ra_stack_12,
        "Ra:So7 should equal the German sixth on Ra only mod 12".into(),
    );
    check(
        ra_stack != german_on_ra,
        "Ra:So7 and German sixth differ before closure".into(),
    );

    let blue = ["Ri", "Fi", "Li"]
        .iter()
        .zip([(7.0, 6.0), (7.0, 5.0), (7.0, 4.0)])
        .map(|(label, (a, b))| {
            let f = n_gen_of(label) - do_pos;
            json!({ "name": label, "fifths_from_do": f, "qcm_cents": cents_qcm(f),
            "ratio": format!("{a}/{b}"), "ratio_cents": ratio_cents(a, b),
            "difference": cents_qcm(f) - ratio_cents(a, b) })
        })
        .collect::<Vec<_>>();

    if !failures.is_empty() {
        for f in &failures {
            eprintln!("ficta export assertion failed: {f}");
        }
        std::process::exit(1);
    }

    let out = json!({
        "generated_by": "Libraries/melo/crates/melo-api/examples/ficta_geometry_export.rs",
        "rebuild": "python3 animatics/build_ficta.py",
        "pane": { "width": PANE_W, "height": PANE_H, "px_per_mm": PX_PER_MM,
            "finger_width_mm": finger_width_mm,
            "col_spacing_mm": col_px / PX_PER_MM, "row_spacing_mm": row_px / PX_PER_MM,
            "active_diameter_mm": active_diameter_px / PX_PER_MM,
            "col_spacing_px": col_px, "row_spacing_px": row_px,
            "active_diameter_px": active_diameter_px,
            "re0": { "x": re0.0, "y": re0.1 } },
        "axes": axes,
        "note_classes": note_classes,
        "white": white.iter().collect::<Vec<_>>(),
        "cells": cells,
        "tonnetz": { "construction": "Theory.md 2.1: even-P8 sub-lattice, node = i*M5 + j*M3",
            "nodes": tonnetz_nodes },
        "shifts": shifts,
        "collection_names": collection_names,
        "m5_pairs": m5_pairs.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
        "intervals": intervals,
        "position_finding": {
            "so_dyad": so_dyad, "so_dyad_positions": positions_containing(&so_dyad),
            "so_triad": so_triad, "so_triad_positions": positions_containing(&so_triad),
            "so7": so7, "so7_positions": positions_containing(&so7) },
        "stacks": stacks,
        "tonics": tonics,
        "aug6": { "la": aug_la, "do": aug_do },
        "ranges": ranges,
        "merges": merges,
        "ra_so7": { "notes": ra_stack, "names": names_of(&ra_stack),
            "german_sixth": german_on_ra, "german_sixth_names": german_names },
        "blue_notes": blue,
    });
    println!("{}", serde_json::to_string_pretty(&out).expect("json"));
}
