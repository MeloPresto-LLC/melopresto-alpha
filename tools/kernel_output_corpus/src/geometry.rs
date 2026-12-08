// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The `geometry` section: button-field and instrument-pane geometry.

use crate::bridge::States;
use crate::report::Report;
use serde_json::{json, Value};

fn describe<T: std::fmt::Display>(result: Result<T, melo_api::ApiError>) -> String {
    match result {
        Ok(text) => format!("ok {text}"),
        Err(error) => format!("refused {}", crate::report::refusal(&error)),
    }
}

pub fn run(r: &mut Report, states: &States) {
    r.value("geometry", "universal_defaults_json", &melo_api::universal_defaults_json());

    // Pane layouts: a phone, a larger virtual screen, mirrored and not,
    // three fingertip widths, several view anchors, and refusals.
    type PaneArguments = (&'static str, f64, f64, f64, f64, bool, i32, i32);
    let phone_ppmm = 96.0 / 25.4;
    let layouts: [PaneArguments; 14] = [
        (
            "phone_680x400_ppmm5_fw18",
            680.0,
            400.0,
            5.0,
            18.0,
            false,
            0,
            4,
        ),
        (
            "phone_680x400_ppmm5_fw18_mirrored",
            680.0,
            400.0,
            5.0,
            18.0,
            true,
            0,
            4,
        ),
        (
            "phone_680x400_ppmm8_fw8",
            680.0,
            400.0,
            8.0,
            8.0,
            false,
            0,
            4,
        ),
        (
            "phone_680x400_ppmm4_fw30",
            680.0,
            400.0,
            4.0,
            30.0,
            false,
            0,
            4,
        ),
        (
            "phone_1080x2400_ppmm14_fw18",
            1080.0,
            2400.0,
            14.0,
            18.0,
            false,
            0,
            4,
        ),
        (
            "phone_1080x2400_ppmm14_fw18_mirrored",
            1080.0,
            2400.0,
            14.0,
            18.0,
            true,
            -2,
            4,
        ),
        (
            "phone_1080x2400_ppmm17_fw30",
            1080.0,
            2400.0,
            17.0,
            30.0,
            false,
            0,
            3,
        ),
        (
            "phone_1080x2400_ppmm_96dpi_fw8",
            1080.0,
            2400.0,
            phone_ppmm,
            8.0,
            false,
            0,
            4,
        ),
        (
            "virtual_screen_1800x1200_ppmm4_fw18",
            1800.0,
            1200.0,
            4.0,
            18.0,
            false,
            0,
            4,
        ),
        (
            "virtual_screen_1000x700_ppmm4_fw18",
            1000.0,
            700.0,
            4.0,
            18.0,
            false,
            0,
            0,
        ),
        ("anchor_so_octave3", 680.0, 400.0, 5.0, 18.0, false, -1, 3),
        ("anchor_high_note", 680.0, 400.0, 5.0, 18.0, false, 12, 4),
        ("anchor_low_note", 680.0, 400.0, 5.0, 18.0, false, -12, 5),
        (
            "anchor_octave3_mirrored_fw30",
            680.0,
            400.0,
            5.0,
            30.0,
            true,
            3,
            3,
        ),
    ];
    let mut layout_texts: Vec<(&str, String)> = Vec::new();
    for (id, width, height, ppmm, finger, mirrored, n_gen, octave) in layouts {
        let result = melo_api::whobawi_pane_layout_json(
            width, height, ppmm, finger, mirrored, n_gen, octave,
        );
        match &result {
            Ok(text) => layout_texts.push((id, text.clone())),
            Err(_) => {}
        }
        r.value("geometry", &format!("pane_layout/{id}"), &describe(result));
    }
    let refused: [PaneArguments; 12] = [
        (
            "anchor_names_no_note",
            680.0,
            400.0,
            5.0,
            18.0,
            false,
            0,
            99,
        ),
        (
            "anchor_ngen_out_of_range",
            680.0,
            400.0,
            5.0,
            18.0,
            false,
            40,
            4,
        ),
        ("zero_width", 0.0, 400.0, 5.0, 18.0, false, 0, 4),
        ("negative_height", 680.0, -400.0, 5.0, 18.0, false, 0, 4),
        ("width_too_large", 20000.0, 400.0, 5.0, 18.0, false, 0, 4),
        ("ppmm_too_small", 680.0, 400.0, 0.1, 18.0, false, 0, 4),
        ("ppmm_too_large", 680.0, 400.0, 100.0, 18.0, false, 0, 4),
        ("finger_too_narrow", 680.0, 400.0, 5.0, 7.9, false, 0, 4),
        ("finger_too_wide", 680.0, 400.0, 5.0, 30.1, false, 0, 4),
        ("too_many_cells", 16000.0, 16000.0, 40.0, 8.0, false, 0, 4),
        ("nan_width", f64::NAN, 400.0, 5.0, 18.0, false, 0, 4),
        (
            "infinite_finger",
            680.0,
            400.0,
            5.0,
            f64::INFINITY,
            false,
            0,
            4,
        ),
    ];
    for (id, width, height, ppmm, finger, mirrored, n_gen, octave) in refused {
        r.value(
            "geometry",
            &format!("pane_layout/{id}"),
            &describe(melo_api::whobawi_pane_layout_json(
                width, height, ppmm, finger, mirrored, n_gen, octave,
            )),
        );
    }

    // Touch hits: a grid of contact points for two layouts, plus the centre
    // of every cell of a small layout.
    let find = |id: &str| {
        layout_texts
            .iter()
            .find(|(name, _)| *name == id)
            .map(|(_, text)| text.clone())
            .expect("layout was produced")
    };
    for (id, step) in [
        ("phone_680x400_ppmm5_fw18", 37.0_f64),
        ("phone_1080x2400_ppmm14_fw18_mirrored", 91.0),
    ] {
        let layout = find(id);
        let parsed: Value = serde_json::from_str(&layout).expect("layout JSON");
        let width = parsed["pane_size"]["x"].as_f64().expect("pane width");
        let height = parsed["pane_size"]["y"].as_f64().expect("pane height");
        r.header("geometry", &format!("touch_hits_grid/{id}"));
        let mut y = 0.0;
        while y <= height {
            let mut x = 0.0;
            while x <= width {
                r.line(
                    &format!("hits({x},{y})"),
                    &describe(melo_api::whobawi_touch_hits_json(&layout, x, y)),
                );
                x += step;
            }
            y += step;
        }
    }
    let small = melo_api::whobawi_pane_layout_json(300.0, 200.0, 3.0, 18.0, false, 0, 4)
        .expect("small layout");
    let small_parsed: Value = serde_json::from_str(&small).expect("small layout JSON");
    r.value("geometry", "pane_layout/small_300x200_ppmm3_fw18", &small);
    r.header(
        "geometry",
        "touch_hits_cell_centres/small_300x200_ppmm3_fw18",
    );
    for cell in small_parsed["cells"].as_array().expect("cells") {
        let center = &cell["center"];
        let (x, y) = (
            center["x"].as_f64().expect("x"),
            center["y"].as_f64().expect("y"),
        );
        r.line(
            &format!("hits({x},{y})"),
            &describe(melo_api::whobawi_touch_hits_json(&small, x, y)),
        );
    }
    r.header("geometry", "touch_hits_refused/small_300x200_ppmm3_fw18");
    r.line(
        "hits(NaN,1)",
        &describe(melo_api::whobawi_touch_hits_json(&small, f64::NAN, 1.0)),
    );
    r.line(
        "hits(1,inf)",
        &describe(melo_api::whobawi_touch_hits_json(
            &small,
            1.0,
            f64::INFINITY,
        )),
    );
    r.line(
        "hits(layout=not json)",
        &describe(melo_api::whobawi_touch_hits_json("{}", 1.0, 1.0)),
    );
    r.line(
        "hits(layout=empty text)",
        &describe(melo_api::whobawi_touch_hits_json("", 1.0, 1.0)),
    );

    // View anchors for notes: three panes, five note lists, and refusals.
    let note_lists = [
        ("no_notes", "[]"),
        ("re0", r#"[{"nPer":0,"nGen":0}]"#),
        (
            "re0_la0_fa0",
            r#"[{"nPer":0,"nGen":0},{"nPer":0,"nGen":1},{"nPer":2,"nGen":-3}]"#,
        ),
        (
            "ends_of_the_note_class_range",
            r#"[{"nPer":-9,"nGen":17},{"nPer":10,"nGen":-17}]"#,
        ),
        (
            "three_octaves_apart",
            r#"[{"nPer":0,"nGen":0},{"nPer":3,"nGen":0}]"#,
        ),
    ];
    for (pane_id, width, height, ppmm, finger, mirrored) in [
        ("phone_680x400_ppmm5_fw18", 680.0, 400.0, 5.0, 18.0, false),
        ("phone_400x680_ppmm5_fw18_mirrored", 400.0, 680.0, 5.0, 18.0, true),
        ("phone_680x400_ppmm4_fw30", 680.0, 400.0, 4.0, 30.0, false),
    ] {
        for (notes_id, notes) in note_lists {
            r.value(
                "geometry",
                &format!("pane_view_anchors_for_notes/{pane_id}/{notes_id}"),
                &describe(melo_api::whobawi_pane_view_anchors_for_notes_json(
                    width, height, ppmm, finger, mirrored, notes,
                )),
            );
        }
    }
    r.header("geometry", "pane_view_anchors_for_notes_refused");
    for (id, width, height, ppmm, finger, notes) in [
        ("nan_width", f64::NAN, 400.0, 5.0, 18.0, "[]"),
        ("ppmm_too_large", 680.0, 400.0, 100.0, 18.0, "[]"),
        ("finger_too_wide", 680.0, 400.0, 5.0, 30.1, "[]"),
        ("too_many_cells", 16000.0, 16000.0, 40.0, 8.0, "[]"),
        (
            "note_class_out_of_range",
            680.0,
            400.0,
            5.0,
            18.0,
            r#"[{"nPer":0,"nGen":0},{"nPer":0,"nGen":18}]"#,
        ),
        ("notes=not json", 680.0, 400.0, 5.0, 18.0, "[{"),
        ("notes=not a list", 680.0, 400.0, 5.0, 18.0, "{}"),
        ("notes=empty text", 680.0, 400.0, 5.0, 18.0, ""),
    ] {
        r.line(
            id,
            &describe(melo_api::whobawi_pane_view_anchors_for_notes_json(
                width, height, ppmm, finger, false, notes,
            )),
        );
    }

    // Staff guide: two staff states, two cents ranges, refusals.
    for (state_id, state) in [
        ("plain700", &states.plain),
        ("mode696", &states.mode),
        ("keyed702", &states.keyed),
    ] {
        for (lower, upper) in [(0.0, 1200.0), (-300.0, 1500.0)] {
            r.value(
                "geometry",
                &format!("staff_guide/{state_id}/{lower}..{upper}"),
                &describe(melo_api::whobawi_staff_guide_json(
                    &state.to_string(),
                    lower,
                    upper,
                )),
            );
        }
    }
    let plain = states.plain.to_string();
    for (id, lower, upper) in [
        ("inverted", 1200.0, 0.0),
        ("empty", 100.0, 100.0),
        ("too_tall", 0.0, 30000.0),
        ("nan", f64::NAN, 100.0),
    ] {
        r.value(
            "geometry",
            &format!("staff_guide_refused/{id}"),
            &describe(melo_api::whobawi_staff_guide_json(&plain, lower, upper)),
        );
    }
    r.value(
        "geometry",
        "staff_guide_refused/not_a_state",
        &describe(melo_api::whobawi_staff_guide_json("{}", 0.0, 1200.0)),
    );

    // Hexagonal button fields.
    let hex = |shape: &str, projection: Value, range: [i32; 4]| {
        json!({"field": {"center_spacing": {"x": 100.0, "y": 86.60254037844386}, "row_offset": 50.0,
                         "button_shape": {"kind": shape, "size": {"x": 100.0, "y": 86.60254037844386}}},
               "projection": projection,
               "range": {"min_row": range[0], "max_row": range[1], "min_column": range[2], "max_column": range[3]}})
    };
    let specs = [
        (
            "hexagon_layout_1_4_0_10",
            hex("Hexagon", json!({"kind": "layout"}), [1, 4, 0, 10]),
        ),
        (
            "hexagon_layout_negative_range",
            hex("Hexagon", json!({"kind": "layout"}), [-3, 2, -4, 5]),
        ),
        (
            "hexagon_pitch_700",
            hex(
                "Hexagon",
                json!({"kind": "regular_pitch", "period_cents": 1200.0, "generator_cents": 700.0}),
                [0, 3, 0, 6],
            ),
        ),
        (
            "hexagon_pitch_696_578",
            hex(
                "Hexagon",
                json!({"kind": "regular_pitch", "period_cents": 1200.0, "generator_cents": 696.578}),
                [0, 3, 0, 6],
            ),
        ),
        (
            "hexagon_pitch_702",
            hex(
                "Hexagon",
                json!({"kind": "regular_pitch", "period_cents": 1200.0, "generator_cents": 702.0}),
                [-2, 2, -2, 8],
            ),
        ),
        (
            "circle_layout",
            hex("Circle", json!({"kind": "layout"}), [0, 2, 0, 4]),
        ),
        (
            "whobawi_layout",
            hex("Whobawi", json!({"kind": "layout"}), [0, 2, 0, 4]),
        ),
        (
            "inverted_range",
            hex("Hexagon", json!({"kind": "layout"}), [4, 1, 10, 0]),
        ),
        (
            "huge_range",
            hex("Hexagon", json!({"kind": "layout"}), [0, 100000, 0, 100000]),
        ),
        (
            "zero_spacing",
            json!({"field": {"center_spacing": {"x": 0.0, "y": 0.0}, "row_offset": 0.0, "button_shape": {"kind": "Hexagon", "size": {"x": 100.0, "y": 86.6}}}, "projection": {"kind": "layout"}, "range": {"min_row": 0, "max_row": 1, "min_column": 0, "max_column": 1}}),
        ),
    ];
    for (id, spec) in &specs {
        let text = spec.to_string();
        r.value(
            "geometry",
            &format!("hex_field_cells/{id}"),
            &describe(melo_api::hex_field_cells_json(&text)),
        );
    }
    r.value(
        "geometry",
        "hex_field_cells/not_json",
        &describe(melo_api::hex_field_cells_json("nonsense")),
    );
    for (id, spec) in specs.iter().take(5) {
        let text = spec.to_string();
        r.header("geometry", &format!("hex_field_hit_test/{id}"));
        let mut y = -60.0;
        while y <= 460.0 {
            let mut x = -60.0;
            while x <= 1160.0 {
                r.line(
                    &format!("hit({x},{y})"),
                    &describe(melo_api::hex_field_hit_test_json(&text, x, y)),
                );
                x += 55.0;
            }
            y += 55.0;
        }
        // Each cell centre and the points a little off it.
        let cells: Value =
            serde_json::from_str(&melo_api::hex_field_cells_json(&text).expect("cells"))
                .expect("cells JSON");
        for cell in cells.as_array().expect("cells array") {
            let (x, y) = (
                cell["center"]["x"].as_f64().expect("x"),
                cell["center"]["y"].as_f64().expect("y"),
            );
            for (dx, dy) in [
                (0.0, 0.0),
                (30.0, 0.0),
                (0.0, 30.0),
                (49.9, 0.0),
                (-50.1, 0.0),
                (0.0, 43.4),
                (0.0, -43.2),
            ] {
                r.line(
                    &format!("hit({},{})", x + dx, y + dy),
                    &describe(melo_api::hex_field_hit_test_json(&text, x + dx, y + dy)),
                );
            }
        }
    }
    r.value(
        "geometry",
        "hex_field_hit_test/refused_spec",
        &describe(melo_api::hex_field_hit_test_json(
            &specs[7].1.to_string(),
            0.0,
            0.0,
        )),
    );

    // The Wicki-Hayden layout.
    r.header("geometry", "wicki_layout_lattice_point/grid");
    for row in -8..=8 {
        for column in -8..=8 {
            let point = melo_api::wicki_layout_lattice_point(row, column);
            r.line(
                &format!("point({row},{column})"),
                &describe(point.map(|p| format!("nPer={} nGen={}", p.nPer, p.nGen))),
            );
        }
    }
    r.header("geometry", "wicki_layout_lattice_point/edges");
    for (row, column) in [
        (65_536, 0),
        (-65_536, 0),
        (0, 65_536),
        (0, -65_536),
        (65_537, 0),
        (0, -65_537),
        (i32::MAX, 0),
        (0, i32::MIN),
    ] {
        let point = melo_api::wicki_layout_lattice_point(row, column);
        r.line(
            &format!("point({row},{column})"),
            &describe(point.map(|p| format!("nPer={} nGen={}", p.nPer, p.nGen))),
        );
    }
}
