// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The `tuning` section: the 2032 note table, snapshots, stated-state note
//! frequencies and partials, the Tone Diamond, labels and intervals.

use crate::report::Report;
use melo_api::{
    DtSnapshotDto, DtTuningDto, NotePartialsStorage, PartialShapingDto, TemperamentData,
};
use std::path::Path;

/// The JSON text of a value that serializes (serde's trait is not
/// re-exported by `serde_json`, so this is a macro rather than a function).
macro_rules! json {
    ($value:expr) => {
        serde_json::to_string($value).expect("serializable")
    };
}

macro_rules! describe {
    ($result:expr) => {
        match $result {
            Ok(value) => format!("ok {}", json!(&value)),
            Err(error) => format!("refused {}", crate::report::refusal(&error)),
        }
    };
}

fn tuning(generator: f64, period: f64, reference: f64, x: f32, y: f32) -> DtTuningDto {
    DtTuningDto {
        period_cents: period,
        generator_cents: generator,
        reference_tone_hz: reference,
        tone_diamond_x: x,
        tone_diamond_y: y,
    }
}

const REFERENCE_HZ: f64 = 293.6647679174076;

pub fn run(r: &mut Report, root: &Path) {
    // The 2032 note table, then a grid of period and generator steps that
    // covers it and a margin beyond.
    let mut table = Vec::new();
    let mut note = 0_u16;
    while let Some(pair) = melo_api::dtf0_jk_pair(note) {
        table.push((note, pair.j, pair.k));
        note += 1;
    }
    r.header("tuning", "dtf0_jk_pair/table");
    for (note, j, k) in &table {
        r.line(&format!("note{note}"), &format!("j={j} k={k}"));
    }
    r.line(&format!("note{note}"), "none");
    r.line(
        "note65535",
        &format!("{:?}", melo_api::dtf0_jk_pair(u16::MAX)),
    );
    let (j_min, j_max) = (
        table.iter().map(|t| t.1).min().unwrap_or(0),
        table.iter().map(|t| t.1).max().unwrap_or(0),
    );
    let (k_min, k_max) = (
        table.iter().map(|t| t.2).min().unwrap_or(0),
        table.iter().map(|t| t.2).max().unwrap_or(0),
    );
    r.value(
        "tuning",
        "dtf0_table_extent",
        &format!(
            "notes={} j={j_min}..={j_max} k={k_min}..={k_max}",
            table.len()
        ),
    );
    r.header("tuning", "dtf0_note_for_period_generator/grid");
    for j in (j_min - 3)..=(j_max + 3) {
        let row: Vec<String> = ((k_min - 3)..=(k_max + 3))
            .map(|k| {
                melo_api::dtf0_note_for_period_generator(j, k)
                    .map_or("-".to_string(), |n| n.to_string())
            })
            .collect();
        r.line(&format!("j={j}"), &row.join(" "));
    }
    r.value(
        "tuning",
        "dtf0_note_for_period_generator/extremes",
        &format!(
            "{:?} {:?} {:?} {:?}",
            melo_api::dtf0_note_for_period_generator(i16::MAX, i16::MAX),
            melo_api::dtf0_note_for_period_generator(i16::MIN, i16::MIN),
            melo_api::dtf0_note_for_period_generator(i16::MAX, 0),
            melo_api::dtf0_note_for_period_generator(0, i16::MIN)
        ),
    );

    // Snapshots.
    let base = melo_api::syntonic_realtime_snapshot(
        tuning(700.0, 1200.0, REFERENCE_HZ, 100.0, 0.0),
        1,
        11,
    )
    .expect("base snapshot");
    for (id, tuned) in [
        ("700", tuning(700.0, 1200.0, REFERENCE_HZ, 100.0, 0.0)),
        ("696_578", tuning(696.578, 1200.0, REFERENCE_HZ, 50.0, 60.0)),
        ("702", tuning(702.0, 1200.0, 440.0, 60.0, -80.0)),
        ("720", tuning(720.0, 1200.0, 261.6255653005986, 0.0, 0.0)),
        ("685_8", tuning(685.8, 1195.5, REFERENCE_HZ, 25.5, 12.25)),
        (
            "fractional",
            tuning(700.1, 1200.1, REFERENCE_HZ, 0.123, -0.231),
        ),
        (
            "generator_zero",
            tuning(0.0, 1200.0, REFERENCE_HZ, 100.0, 0.0),
        ),
        (
            "period_negative",
            tuning(700.0, -1200.0, REFERENCE_HZ, 100.0, 0.0),
        ),
        ("reference_zero", tuning(700.0, 1200.0, 0.0, 100.0, 0.0)),
        (
            "diamond_y_outside",
            tuning(700.0, 1200.0, REFERENCE_HZ, 100.0, 80.0),
        ),
        (
            "generator_nan",
            tuning(f64::NAN, 1200.0, REFERENCE_HZ, 100.0, 0.0),
        ),
    ] {
        for limit in [5_u8, 7, 11, 13, 0] {
            r.value(
                "tuning",
                &format!("syntonic_realtime_snapshot/{id}/limit{limit}"),
                &describe!(melo_api::syntonic_realtime_snapshot(tuned, 3, limit)),
            );
        }
    }
    let rounded = |snapshot: &DtSnapshotDto| {
        let mut copy = snapshot.clone();
        copy.tuning.period_cents = f64::from(copy.tuning.period_cents as f32);
        copy.tuning.generator_cents = f64::from(copy.tuning.generator_cents as f32);
        copy.tuning.reference_tone_hz = f64::from(copy.tuning.reference_tone_hz as f32);
        copy
    };
    let fractional = melo_api::syntonic_realtime_snapshot(
        tuning(700.1, 1200.1, REFERENCE_HZ, 0.123, -0.231),
        17,
        11,
    )
    .expect("fractional snapshot");
    r.value(
        "tuning",
        "verify_prepared/equal",
        &describe!(melo_api::verify_prepared_realtime_snapshot(
            &fractional,
            &fractional
        )),
    );
    r.value(
        "tuning",
        "verify_prepared/equal_after_f32_rounding",
        &describe!(melo_api::verify_prepared_realtime_snapshot(
            &fractional,
            &rounded(&fractional)
        )),
    );
    r.value(
        "tuning",
        "verify_prepared/base_rounded",
        &describe!(melo_api::verify_prepared_realtime_snapshot(
            &base,
            &rounded(&base)
        )),
    );
    for field in 0..9 {
        let mut changed = rounded(&fractional);
        let name = match field {
            0 => {
                changed.tuning.period_cents += 1.0;
                "period_cents"
            }
            1 => {
                changed.tuning.generator_cents += 1.0;
                "generator_cents"
            }
            2 => {
                changed.tuning.reference_tone_hz += 1.0;
                "reference_tone_hz"
            }
            3 => {
                changed.tuning.tone_diamond_x += 0.01;
                "tone_diamond_x"
            }
            4 => {
                changed.tuning.tone_diamond_y += 0.01;
                "tone_diamond_y"
            }
            5 => {
                changed.revision += 1;
                "revision"
            }
            6 => {
                changed.effective_sequence += 1;
                "effective_sequence"
            }
            7 => {
                changed.definition.prime_limit = 7;
                "prime_limit"
            }
            _ => {
                changed.schema_version += 1;
                "schema_version"
            }
        };
        r.value(
            "tuning",
            &format!("verify_prepared/changed_{name}"),
            &describe!(melo_api::verify_prepared_realtime_snapshot(
                &fractional,
                &changed
            )),
        );
    }
    let mut other_limit = base.clone();
    other_limit.definition.prime_limit = 5;
    r.value(
        "tuning",
        "verify_prepared/unequal_prime_limit_without_fingerprint_change",
        &describe!(melo_api::verify_prepared_realtime_snapshot(
            &base,
            &other_limit
        )),
    );
    r.value(
        "tuning",
        "validate_realtime_snapshot/base",
        &describe!(melo_api::validate_realtime_snapshot(base.clone())),
    );
    r.value(
        "tuning",
        "captured_realtime_snapshot/next",
        &describe!(melo_api::captured_realtime_snapshot(
            base.clone(),
            tuning(696.578, 1200.0, REFERENCE_HZ, 50.0, 60.0),
            2,
            5
        )),
    );
    r.value(
        "tuning",
        "captured_realtime_snapshot/stale_revision",
        &describe!(melo_api::captured_realtime_snapshot(
            base.clone(),
            tuning(696.578, 1200.0, REFERENCE_HZ, 50.0, 60.0),
            1,
            5
        )),
    );

    // Stated-state note frequencies and partials.
    let library = root.join("Sounds/library/temperaments");
    let mut temperament_files: Vec<_> = std::fs::read_dir(&library)
        .expect("temperament directory")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.to_string_lossy().ends_with(".temperament.json"))
        .collect();
    temperament_files.sort();
    let mut temperaments: Vec<(String, TemperamentData)> = Vec::new();
    for path in &temperament_files {
        let name = path
            .file_name()
            .expect("file name")
            .to_string_lossy()
            .replace(".temperament.json", "");
        let text = std::fs::read_to_string(path).expect("temperament file");
        match TemperamentData::from_json(&text) {
            Ok(data) => {
                r.value(
                    "tuning",
                    &format!("temperament_data/{name}"),
                    &format!("ok name={}", data.name()),
                );
                temperaments.push((name, data));
            }
            Err(error) => r.value(
                "tuning",
                &format!("temperament_data/{name}"),
                &format!("refused {}", crate::report::refusal(&error)),
            ),
        }
    }
    r.value(
        "tuning",
        "temperament_data/not_json",
        &describe!(TemperamentData::from_json("nonsense").map(|d| d.name().to_string())),
    );
    let syntonic = &temperaments
        .iter()
        .find(|(name, _)| name == "syntonic")
        .expect("syntonic")
        .1;
    let notes: [(i32, i32); 9] = [
        (0, 0),
        (1, -2),
        (0, 5),
        (-1, 3),
        (0, -7),
        (2, 1),
        (0, -1),
        (0, 12),
        (0, 99),
    ];
    let diamond_points: [(f32, f32); 7] = [
        (100.0, 0.0),
        (50.0, 60.0),
        (60.0, -80.0),
        (50.0, 100.0),
        (0.0, 0.0),
        (30.0, -40.0),
        (50.0, -100.0),
    ];
    for generator in [700.0, 696.578, 702.0] {
        for (x, y) in diamond_points {
            let state = melo_api::syntonic_realtime_snapshot(
                tuning(generator, 1200.0, REFERENCE_HZ, x, y),
                1,
                11,
            )
            .expect("state");
            for (n_per, n_gen) in notes {
                r.value("tuning", &format!("note_frequency/g{generator}/x{x}y{y}/n{n_per}_{n_gen}"), &describe!(melo_api::note_frequency(n_per, n_gen, &state, syntonic)));
            }
        }
    }
    let plain_state = melo_api::syntonic_realtime_snapshot(
        tuning(700.0, 1200.0, REFERENCE_HZ, 100.0, 0.0),
        1,
        11,
    )
    .expect("state");
    for limit in [5_u8, 7] {
        let state = melo_api::syntonic_realtime_snapshot(
            tuning(700.0, 1200.0, REFERENCE_HZ, 50.0, 60.0),
            1,
            limit,
        )
        .expect("state");
        r.value(
            "tuning",
            &format!("note_frequency/limit{limit}"),
            &describe!(melo_api::note_frequency(0, 5, &state, syntonic)),
        );
    }
    for (name, data) in &temperaments {
        if name != "syntonic" {
            r.value(
                "tuning",
                &format!("note_frequency/syntonic_state_with_{name}_data"),
                &describe!(melo_api::note_frequency(0, 0, &plain_state, data)),
            );
        }
    }
    let mut diamond_outside = plain_state.clone();
    diamond_outside.tuning.tone_diamond_y = 80.0;
    r.value(
        "tuning",
        "note_frequency/diamond_outside",
        &describe!(melo_api::note_frequency(0, 0, &diamond_outside, syntonic)),
    );

    // The Reference Pitch after a lattice interval, the Blue Axis bend of a
    // note-class, and the record of a note starting, under stated states.
    let intervals: [(i32, i32); 9] =
        [(0, 0), (0, 1), (0, -1), (1, 0), (-1, 0), (0, 7), (-2, 3), (4, 0), (i32::MAX, 0)];
    for generator in [700.0, 696.578, 702.0] {
        for reference in [REFERENCE_HZ, 21.0, 3900.0] {
            let state = melo_api::syntonic_realtime_snapshot(
                tuning(generator, 1200.0, reference, 50.0, 60.0),
                1,
                11,
            )
            .expect("state");
            for (n_per, n_gen) in intervals {
                r.value(
                    "tuning",
                    &format!("transposed_reference_pitch/g{generator}/r{reference}/d{n_per}_{n_gen}"),
                    &describe!(melo_api::transposed_reference_pitch(n_per, n_gen, &state, syntonic)),
                );
            }
        }
    }
    for blue_axis in [-1.0_f32, -0.474, -0.2, 0.0, 0.153, 0.3, 0.445, 1.0, 1.5, f32::NAN] {
        for n_gen in [-18, -17, -5, -4, 0, 4, 17, 18] {
            r.value(
                "tuning",
                &format!("blue_axis_bend_cents/t{blue_axis}/n{n_gen}"),
                &describe!(melo_api::blue_axis_bend_cents(n_gen, blue_axis)),
            );
        }
    }
    let starts: [(i32, i32); 9] =
        [(0, 0), (1, -5), (0, -4), (-1, 4), (2, 1), (6, -18), (100, 0), (-5, -17), (0, 18)];
    for generator in [700.0, 696.578] {
        let state = melo_api::syntonic_realtime_snapshot(
            tuning(generator, 1200.0, REFERENCE_HZ, 60.0, -80.0),
            7,
            11,
        )
        .expect("state");
        for blue_axis in [-1.0_f32, 0.0, 0.6] {
            let expression = melo_api::ExpressionSnapshotDto {
                arousal: 0.3,
                blue_axis,
                motion_vibrato_intensity: 0.0,
                tremolo_intensity: 0.0,
            };
            for (n_per, n_gen) in starts {
                r.value(
                    "tuning",
                    &format!("note_start_event/g{generator}/t{blue_axis}/n{n_per}_{n_gen}"),
                    &describe!(melo_api::note_start_event(
                        n_per, n_gen, 0.8, &expression, &state, syntonic, 3, 11
                    )),
                );
            }
        }
        let expression = melo_api::ExpressionSnapshotDto {
            arousal: 0.0,
            blue_axis: 0.0,
            motion_vibrato_intensity: 0.0,
            tremolo_intensity: 0.0,
        };
        for (label, strength, token) in [("strength", 1.5_f32, 11_u64), ("token", 0.5, 0)] {
            r.value(
                "tuning",
                &format!("note_start_event/g{generator}/refused_{label}"),
                &describe!(melo_api::note_start_event(0, 0, strength, &expression, &state, syntonic, 3, token)),
            );
        }
    }

    let shapings: [(&str, Option<PartialShapingDto>); 3] = [
        ("unshaped", None),
        (
            "shaped_mid",
            Some(PartialShapingDto {
                pluck_position: 80.0,
                pluck_size: 60.0,
                brightness: 40.0,
                material: 50.0,
                decay: 100.0,
            }),
        ),
        (
            "shaped_extreme",
            Some(PartialShapingDto {
                pluck_position: 0.0,
                pluck_size: 100.0,
                brightness: 100.0,
                material: 0.0,
                decay: 5.0,
            }),
        ),
    ];
    let mut storage = NotePartialsStorage::new();
    for (generator, x, y) in [
        (700.0, 100.0, 0.0),
        (696.578, 50.0, 60.0),
        (702.0, 60.0, -80.0),
        (696.578, 0.0, 0.0),
    ] {
        let state = melo_api::syntonic_realtime_snapshot(
            tuning(generator, 1200.0, REFERENCE_HZ, x, y),
            1,
            11,
        )
        .expect("state");
        for fundamental in [110.0_f32, 220.0, 440.5] {
            for (label, shaping) in &shapings {
                let id = format!("note_partials/g{generator}/x{x}y{y}/f{fundamental}/{label}");
                let text = match melo_api::note_partials(
                    fundamental,
                    &state,
                    syntonic,
                    shaping.as_ref(),
                    &mut storage,
                ) {
                    Ok(partials) => format!("ok {}", json!(&partials)),
                    Err(error) => format!("refused {}", crate::report::refusal(&error)),
                };
                r.value("tuning", &id, &text);
            }
        }
    }
    for fundamental in [0.0_f32, -1.0, f32::NAN, f32::INFINITY] {
        let text = match melo_api::note_partials(
            fundamental,
            &plain_state,
            syntonic,
            None,
            &mut storage,
        ) {
            Ok(partials) => format!("ok {}", json!(&partials)),
            Err(error) => format!("refused {}", crate::report::refusal(&error)),
        };
        r.value(
            "tuning",
            &format!("note_partials/refused_fundamental{fundamental}"),
            &text,
        );
    }
    if let Some((name, other)) = temperaments.iter().find(|(name, _)| name != "syntonic") {
        let text = match melo_api::note_partials(220.0, &plain_state, other, None, &mut storage) {
            Ok(partials) => format!("ok {}", json!(&partials)),
            Err(error) => format!("refused {}", crate::report::refusal(&error)),
        };
        r.value(
            "tuning",
            &format!("note_partials/syntonic_state_with_{name}_data"),
            &text,
        );
    }

    // Tone Diamond.
    r.value(
        "tuning",
        "tone_diamond_settings",
        &json!(&melo_api::tone_diamond_settings()),
    );

    // Intervals and labels.
    let names = melo_api::interval_names_json();
    r.value("tuning", "interval_names_json", &names);
    let parsed: serde_json::Value = serde_json::from_str(&names).expect("interval names JSON");
    let labels: Vec<String> = parsed
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|item| item["name"].as_str().map(str::to_string))
        .collect();
    for label in labels
        .iter()
        .map(String::as_str)
        .chain(["M3", "A4", "d5", "P8", "xx", "", "m9"])
    {
        r.value(
            "tuning",
            &format!("interval_for_label_json/{label}"),
            &describe!(melo_api::interval_for_label_json(label)),
        );
    }
    // Every catalogue name read back from its own vector, including the doubly
    // augmented and doubly diminished names, whose vectors lie outside the grid.
    r.header("tuning", "interval_for_vector_json/catalogue");
    for item in parsed.as_array().expect("array") {
        let (n_per, n_gen) = (item["nPer"].as_i64(), item["nGen"].as_i64());
        if let (Some(n_per), Some(n_gen)) = (n_per, n_gen) {
            r.line(
                &format!("vector({n_per},{n_gen})"),
                &melo_api::interval_for_vector_json(n_per as i32, n_gen as i32),
            );
        }
    }
    r.header("tuning", "interval_for_vector_json/grid");
    for n_per in -2..=2 {
        for n_gen in -8..=8 {
            r.line(
                &format!("vector({n_per},{n_gen})"),
                &melo_api::interval_for_vector_json(n_per, n_gen),
            );
        }
    }
    let packs = melo_api::note_label_pack_ids();
    r.value("tuning", "note_label_pack_ids", &packs.join(" "));
    r.header("tuning", "note_label_pack_display_name");
    for pack in &packs {
        r.line(pack, &describe!(melo_api::note_label_pack_display_name(pack)));
    }
    r.line(
        "no-such-pack",
        &describe!(melo_api::note_label_pack_display_name("no-such-pack")),
    );
    for pack in &packs {
        r.header("tuning", &format!("note_class_display_label/{pack}"));
        for n_gen in -17..=17 {
            r.line(
                &format!("nGen{n_gen}"),
                &describe!(melo_api::note_class_display_label(n_gen, pack)),
            );
        }
        r.line(
            "nGen18",
            &describe!(melo_api::note_class_display_label(18, pack)),
        );
        r.line(
            "nGen-18",
            &describe!(melo_api::note_class_display_label(-18, pack)),
        );
        r.header("tuning", &format!("note_name_display_label/{pack}"));
        for n_per in [-1, 0, 1, 2] {
            for n_gen in -17..=17 {
                r.line(
                    &format!("note({n_per},{n_gen})"),
                    &describe!(melo_api::note_name_display_label(n_per, n_gen, pack)),
                );
            }
        }
    }
    r.value(
        "tuning",
        "note_class_display_label/unknown_pack",
        &describe!(melo_api::note_class_display_label(0, "no-such-pack")),
    );
    r.value(
        "tuning",
        "note_name_display_label/unknown_pack",
        &describe!(melo_api::note_name_display_label(0, 0, "no-such-pack")),
    );
    r.header("tuning", "canonical_note_class_name");
    for n_gen in -18..=18 {
        r.line(
            &format!("nGen{n_gen}"),
            &describe!(melo_api::canonical_note_class_name(n_gen)),
        );
    }

    // The live-parameter table.
    r.value(
        "tuning",
        "live_param_schema_json",
        &describe!(melo_api::live_param_schema_json()),
    );
}
