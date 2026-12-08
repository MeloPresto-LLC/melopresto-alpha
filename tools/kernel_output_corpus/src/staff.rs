// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The `staff` section: `melo-api` staff functions the Score bridge does not
//! reach.

use crate::bridge::States;
use crate::report::Report;
use serde_json::{json, Value};

/// How a refusal prints: a `melo-api` refusal as its code, fields and
/// message; a refusal of the SDK conversion crate (`melo-musicxml-conversion`,
/// which returns sentences) as its sentence.
trait Refusal {
    fn shown(&self) -> String;
}

impl Refusal for melo_api::ApiError {
    fn shown(&self) -> String {
        crate::report::refusal(self)
    }
}

impl Refusal for String {
    fn shown(&self) -> String {
        self.clone()
    }
}

fn describe(result: Result<String, impl Refusal>) -> String {
    match result {
        Ok(text) => format!("ok {text}"),
        Err(error) => format!("refused {}", error.shown()),
    }
}

/// A validation result: `Ok(())`, or the refusal.
fn validated(result: Result<(), melo_api::ApiError>) -> String {
    match result {
        Ok(()) => "Ok(())".to_string(),
        Err(error) => format!("refused {}", crate::report::refusal(&error)),
    }
}

fn at(numerator: i64, denominator: i64) -> Value {
    json!({"numerator": numerator, "denominator": denominator})
}

pub fn run(r: &mut Report, states: &States) {
    let all = [
        ("plain700", &states.plain),
        ("mode696", &states.mode),
        ("keyed702", &states.keyed),
        ("pent720", &states.pentatonic),
    ];

    r.value(
        "staff",
        "glyph_rendering",
        &describe(melo_api::melo_staff_glyph_rendering_v1_json()),
    );

    // The lattice displacement between two conventional pitch names, and the
    // pitch name at a displacement from another; no playability limit.
    let pitch = |step: &str, alter: i32, octave: i32| json!({"step": step, "alter": alter, "octave": octave}).to_string();
    for (label, from, to) in [
        ("C4_G4", pitch("C", 0, 4), pitch("G", 0, 4)),
        ("C4_D4", pitch("C", 0, 4), pitch("D", 0, 4)),
        ("C4_C10", pitch("C", 0, 4), pitch("C", 0, 10)),
        ("C4_C-3", pitch("C", 0, 4), pitch("C", 0, -3)),
        ("Bb4_Ex2", pitch("B", -1, 4), pitch("E", 2, 2)),
        ("H4_C4", pitch("H", 0, 4), pitch("C", 0, 4)),
        ("C4_Cbbb4", pitch("C", 0, 4), pitch("C", -3, 4)),
        ("C4_C2000", pitch("C", 0, 4), pitch("C", 0, 2000)),
        ("C4_text", pitch("C", 0, 4), "\"C4\"".to_string()),
    ] {
        r.value(
            "staff",
            &format!("spelled_pitch_displacement/{label}"),
            &describe(melo_api::spelled_pitch_displacement_json(&from, &to)),
        );
    }
    for (label, from, n_per, n_gen) in [
        ("C4_0_1", pitch("C", 0, 4), 0, 1),
        ("C4_-1_2", pitch("C", 0, 4), -1, 2),
        ("C4_6_0", pitch("C", 0, 4), 6, 0),
        ("C4_-7_0", pitch("C", 0, 4), -7, 0),
        ("Bb4_-10_18", pitch("B", -1, 4), -10, 18),
        ("C4_0_20", pitch("C", 0, 4), 0, 20),
        ("C4_2000_0", pitch("C", 0, 4), 2000, 0),
        ("H4_0_0", pitch("H", 0, 4), 0, 0),
    ] {
        r.value(
            "staff",
            &format!("spelled_pitch_at_displacement/{label}"),
            &describe(melo_api::spelled_pitch_at_displacement_json(&from, n_per, n_gen)),
        );
    }

    // The Reference Pitch identity of a resolved staff state: the timeline's
    // initial pitch name and the key changes in effect at the state's time.
    let identity_state = |generator: f64, initial: Value, events: Value, read_at: Value| -> Result<String, melo_api::ApiError> {
        let mut configuration = states.plain["configuration"].clone();
        configuration["generator_cents"] = json!(generator);
        let configurations = json!([{"at": at(0, 1), "configuration": configuration}]);
        let timeline = json!({"schema": "melostaff-reference-v1", "initial": initial, "events": events});
        melo_api::melo_staff_request_v3_json(&configurations.to_string(), &timeline.to_string(), &read_at.to_string())
    };
    let d4 = json!({"step": "D", "alter": 0, "octave": 4});
    let three = json!([
        {"at": at(1, 4), "interval": {"nPer": -1, "nGen": 3}},
        {"at": at(3, 4), "interval": {"nPer": 3, "nGen": -5}},
        {"at": at(2, 1), "interval": {"nPer": -4, "nGen": 7}}]);
    let far = json!([{"at": at(1, 1), "interval": {"nPer": 0, "nGen": 9}}, {"at": at(2, 1), "interval": {"nPer": -1, "nGen": 2}}]);
    for (label, generator, initial, events, read_at) in [
        ("no_key_change", 700.0, d4.clone(), json!([]), at(0, 1)),
        ("three/before_first", 700.0, d4.clone(), three.clone(), at(1, 8)),
        ("three/at_first", 700.0, d4.clone(), three.clone(), at(1, 4)),
        ("three/between", 696.578, d4.clone(), three.clone(), at(1, 2)),
        ("three/after_second", 696.578, d4.clone(), three.clone(), at(1, 1)),
        ("three/after_all", 4800.0 / 7.0, d4.clone(), three.clone(), at(5, 1)),
        ("g685_714/Bbb1", 4800.0 / 7.0, json!({"step": "B", "alter": -2, "octave": 1}), far.clone(), at(3, 2)),
        ("g720/Fx7", 720.0, json!({"step": "F", "alter": 2, "octave": 7}), far.clone(), at(3, 1)),
    ] {
        r.value(
            "staff",
            &format!("reference_identity/{label}"),
            &describe(identity_state(generator, initial, events, read_at).and_then(|state| melo_api::melo_staff_state_v1_reference_identity_json(&state))),
        );
    }
    r.value(
        "staff",
        "reference_identity/not_a_request",
        &describe(melo_api::melo_staff_state_v1_reference_identity_json(r#"{"configuration":1}"#)),
    );

    // The melo-api functions behind the five bridge operations MeloPresto
    // Score never sends: the bridge no longer offers the operations, so the
    // functions are reached here.
    for (label, state) in all {
        let text = state.to_string();
        r.value(
            "staff",
            &format!("staff_lines/{label}"),
            &describe(melo_api::melo_staff_state_v1_staff_lines_json(&text)),
        );
        for (n_per, n_gen) in [(0, 0), (1, -2), (2, -2), (1, 3), (0, 7), (-1, -17), (3, 17), (0, 18)] {
            r.value(
                "staff",
                &format!("note_placement/{label}/{n_per}_{n_gen}"),
                &describe(melo_api::melo_staff_state_v1_note_placement_json(&text, n_per, n_gen)),
            );
            r.value(
                "staff",
                &format!("fallback_pitch/{label}/{n_per}_{n_gen}"),
                &describe(melo_api::melo_staff_state_v1_fallback_pitch_json(&text, n_per, n_gen)),
            );
        }
    }
    for (label, generator) in [("700", 700.0), ("equal7", 4800.0 / 7.0), ("720", 720.0), ("696_578", 696.578)] {
        let mut config = states.plain["configuration"].clone();
        config["generator_cents"] = json!(generator);
        let timeline = json!({"schema": "melo.musicxml-enrichment.v5",
            "reference_timeline": {"schema": "melostaff-reference-v1", "initial": {"step": "D", "alter": 0, "octave": 4},
                "events": [{"at": at(1, 4), "interval": {"nPer": -1, "nGen": 3}}]},
            "states": [{"measure_index": 1, "offset_divisions": 0, "configuration": config}]});
        r.value(
            "staff",
            &format!("musicxml_enrich_v5/{label}"),
            &describe(melo_musicxml_conversion::melo_musicxml_enrich_v5(crate::bridge::ENRICHMENT_SOURCE, &timeline.to_string()))
                .replace('\n', "\\n"),
        );
    }
    r.value(
        "staff",
        "musicxml_enrich_v5/no_timeline",
        &describe(melo_musicxml_conversion::melo_musicxml_enrich_v5(crate::bridge::ENRICHMENT_SOURCE, "{}")),
    );

    for (label, state) in all {
        let text = state.to_string();
        r.value(
            "staff",
            &format!("render_model/{label}"),
            &describe(melo_api::melo_staff_state_v1_render_model_json(&text)),
        );
        for key in [0, 21, 48, 60, 61, 62, 69, 73, 100, 127, 128, -1] {
            r.value(
                "staff",
                &format!("key_number_pitch_candidates/{label}/key{key}"),
                &describe(melo_api::melo_staff_key_number_pitch_candidates_json(&text, key)),
            );
        }
        r.value(
            "staff",
            &format!("frame_options_validate/{label}"),
            &validated(melo_api::melo_staff_frame_options_v1_validate_json(
                    r#"{"elide_empty_periods":true,"extra_cents":[1.0]}"#
                )),
        );
    }
    for options in [
        r#"{}"#,
        r#"{"elide_empty_periods":"yes"}"#,
        r#"{"min_band_periods":0}"#,
        "nonsense",
    ] {
        r.value(
            "staff",
            &format!("frame_options_validate/{options}"),
            &validated(melo_api::melo_staff_frame_options_v1_validate_json(options)),
        );
    }

    // Retuning in cents of one note between two states.
    let pairs = [
        ("plain_to_mode", &states.plain, &states.mode),
        ("mode_to_plain", &states.mode, &states.plain),
        ("plain_to_keyed", &states.plain, &states.keyed),
        ("keyed_to_pent", &states.keyed, &states.pentatonic),
        ("plain_to_plain", &states.plain, &states.plain),
    ];
    for (label, from, to) in pairs {
        for (n_per, n_gen) in [(0, 0), (1, -2), (0, 5), (-1, 3), (1, 7)] {
            let text = match melo_api::melo_staff_note_retuning_cents(
                &from.to_string(),
                &to.to_string(),
                n_per,
                n_gen,
            ) {
                Ok(cents) => format!("ok {cents}"),
                Err(error) => format!("refused {}", crate::report::refusal(&error)),
            };
            r.value(
                "staff",
                &format!("note_retuning_cents/{label}/{n_per}_{n_gen}"),
                &text,
            );
        }
    }
    r.value(
        "staff",
        "note_retuning_cents/not_a_state",
        &describe(
            melo_api::melo_staff_note_retuning_cents("{}", &states.plain.to_string(), 0, 0)
                .map(|c| c.to_string()),
        ),
    );

    // Stock MusicXML analysis.
    let c4 = json!({"step": "C", "alter": 0, "octave": 4});
    let analysis_requests = [
        (
            "c_major",
            json!({"schema": "melo.stock-musicxml-analysis.v1", "tonic": c4, "mode_rotation": 0,
            "melody": [c4, {"step": "E", "alter": 0, "octave": 4}, {"step": "G", "alter": 0, "octave": 4}, {"step": "C", "alter": 0, "octave": 5}],
            "pitches": [{"step": "B", "alter": 0, "octave": 2}, c4, {"step": "E", "alter": 0, "octave": 4}, {"step": "G", "alter": 0, "octave": 4}]}),
        ),
        (
            "c_sharp_la_mode",
            json!({"schema": "melo.stock-musicxml-analysis.v1", "tonic": {"step": "C", "alter": 1, "octave": 4}, "mode_rotation": 5,
            "melody": [{"step": "C", "alter": 1, "octave": 4}], "pitches": [{"step": "C", "alter": 1, "octave": 4}]}),
        ),
        (
            "d_flat",
            json!({"schema": "melo.stock-musicxml-analysis.v1", "tonic": {"step": "D", "alter": -1, "octave": 4}, "mode_rotation": 0,
            "melody": [{"step": "D", "alter": -1, "octave": 4}], "pitches": [{"step": "D", "alter": -1, "octave": 4}]}),
        ),
        (
            "wrong_schema",
            json!({"schema": "other", "tonic": c4, "mode_rotation": 0, "melody": [], "pitches": []}),
        ),
        (
            "empty_melody",
            json!({"schema": "melo.stock-musicxml-analysis.v1", "tonic": c4, "mode_rotation": 0, "melody": [], "pitches": []}),
        ),
    ];
    for (label, request) in &analysis_requests {
        r.value(
            "staff",
            &format!("stock_musicxml_analysis/{label}"),
            &describe(melo_musicxml_conversion::melo_stock_musicxml_analysis_v1_json(
                &request.to_string(),
            )),
        );
    }

    // Melo-Ready derivation and diatonic regions.
    for (label, generator) in [("700", 700.0), ("696_578", 696.578), ("720", 720.0)] {
        let mut configuration: Value = serde_json::from_str(
            &melo_api::melo_staff_default_configuration_v3_json().expect("default"),
        )
        .expect("JSON");
        configuration["generator_cents"] = json!(generator);
        configuration["tonic_ambit"] = Value::Null;
        let request = json!({"schema": "melopresto.melo-ready-derivation.v1",
            "reference_timeline": {"schema": "melostaff-reference-v1", "initial": {"step": "D", "alter": 0, "octave": 4}, "events": []},
            "staves": [
                {"id": "voice", "number": 1, "configurations": [{"at": at(0, 1), "configuration": configuration}]},
                {"id": "keyboard", "number": 2, "configurations": [{"at": at(0, 1), "configuration": configuration}]}],
            "notes": [
                {"id": "melody-c", "staff_id": "voice", "at": at(0, 1), "duration": at(1, 4), "pitch": {"step": "C", "alter": 0, "octave": 4}},
                {"id": "melody-e", "staff_id": "voice", "at": at(1, 4), "duration": at(1, 4), "pitch": {"step": "E", "alter": 0, "octave": 4}},
                {"id": "bass", "staff_id": "keyboard", "at": at(0, 1), "duration": at(1, 2), "pitch": {"step": "C", "alter": 0, "octave": 2}}],
            "melody_note_ids": ["melody-c", "melody-e"],
            "ambit_reference": {"staff_id": "voice", "at": at(0, 1)}});
        r.value(
            "staff",
            &format!("melo_ready_derivation/{label}"),
            &describe(melo_musicxml_conversion::melo_ready_derivation_v1_json(
                &request.to_string(),
            )),
        );
        let mut with_query = request.clone();
        with_query["queries"] = json!([{"id": "declared-root", "staff_id": "voice", "at": at(0, 1), "pitch": {"step": "C", "alter": 0, "octave": 1}}]);
        r.value(
            "staff",
            &format!("melo_ready_derivation/{label}/query"),
            &describe(melo_musicxml_conversion::melo_ready_derivation_v1_json(
                &with_query.to_string(),
            )),
        );
        let mut silent = request.clone();
        let second = silent["staves"][1]["configurations"][0]["configuration"].clone();
        silent["staves"][1]["configurations"]
            .as_array_mut()
            .expect("array")
            .push(json!({"at": at(1, 2), "configuration": second}));
        silent["staves"][1]["empty_span_range"] =
            json!({"low_key": 41, "high_key": 60, "vocal_role": "bass"});
        r.value(
            "staff",
            &format!("melo_ready_derivation/{label}/silent_span"),
            &describe(melo_musicxml_conversion::melo_ready_derivation_v1_json(&silent.to_string())),
        );
        silent["staves"][1]["empty_span_range"]["vocal_role"] = json!("invented");
        r.value(
            "staff",
            &format!("melo_ready_derivation/{label}/invented_role"),
            &describe(melo_musicxml_conversion::melo_ready_derivation_v1_json(&silent.to_string())),
        );
    }
    r.value(
        "staff",
        "melo_ready_derivation/wrong_schema",
        &describe(melo_musicxml_conversion::melo_ready_derivation_v1_json(
            r#"{"schema":"other"}"#,
        )),
    );
    let regions = json!({"schema": "melopresto.melo-ready-diatonic-regions.v1", "reference_register_policy": "preserve-opening-reference-octave",
        "generator_cents": 696.5784284662087, "period_cents": 1200.0,
        "regions": [
            {"id": "d-minor", "at": at(0, 1), "tonic": {"step": "D", "alter": 0, "octave": 4}, "mode_rotation": 5},
            {"id": "f-major", "at": at(4, 1), "tonic": {"step": "F", "alter": 0, "octave": 4}, "mode_rotation": 0},
            {"id": "d-minor-return", "at": at(27, 4), "tonic": {"step": "D", "alter": 0, "octave": 4}, "mode_rotation": 5}]});
    r.value(
        "staff",
        "melo_ready_diatonic_regions/three_regions",
        &describe(melo_musicxml_conversion::melo_ready_diatonic_regions_v1_json(
            &regions.to_string(),
        )),
    );
    let mut at_700 = regions.clone();
    at_700["generator_cents"] = json!(700.0);
    r.value(
        "staff",
        "melo_ready_diatonic_regions/generator_700",
        &describe(melo_musicxml_conversion::melo_ready_diatonic_regions_v1_json(
            &at_700.to_string(),
        )),
    );
    let mut bad_policy = regions.clone();
    bad_policy["reference_register_policy"] = json!("other");
    r.value(
        "staff",
        "melo_ready_diatonic_regions/other_policy",
        &describe(melo_musicxml_conversion::melo_ready_diatonic_regions_v1_json(
            &bad_policy.to_string(),
        )),
    );

    // Octave and note helpers used by import.
    for tonic in ["C", "D", "F", "G"] {
        for (alter, octave, mode) in [(0, 4, 0), (-1, 3, 5), (1, 5, 2)] {
            r.value(
                "staff",
                &format!("diatonic_import_state/{tonic}{alter}_{octave}_mode{mode}"),
                &describe(melo_api::diatonic_import_state_json(
                    tonic.to_string(),
                    alter,
                    octave,
                    mode,
                )),
            );
        }
    }

    tone_diamond(r, states);
}

/// A score that states a Tone Diamond point beside its generator and period
/// (owner decision 2026-11-17): the point travels with the configuration and
/// the request, and its notes sound at the pulled frequencies sound
/// production gives them.
fn tone_diamond(r: &mut Report, states: &States) {
    let timeline = &states.plain["reference_timeline"];
    let configuration = |generator: f64, point: Value| {
        let mut configuration = states.plain["configuration"].clone();
        configuration["generator_cents"] = json!(generator);
        if !point.is_null() {
            configuration["tone_diamond"] = point;
        }
        configuration
    };
    for (label, generator, point) in [
        ("696_578/x60_y40", 696.578, json!({"x": 60.0, "y": 40.0})),
        ("700/x50_y-80", 700.0, json!({"x": 50.0, "y": -80.0})),
        ("700/x25_y0", 700.0, json!({"x": 25.0, "y": 0.0})),
    ] {
        let stated = configuration(generator, point);
        let request = melo_api::melo_staff_request_v3_json(
            &json!([{"at": at(0, 1), "configuration": stated}]).to_string(),
            &timeline.to_string(),
            &at(0, 1).to_string(),
        );
        r.value("staff", &format!("tone_diamond/request/{label}"), &describe(request.clone()));
        let Ok(text) = request else { continue };
        for (n_per, n_gen) in [(0, 0), (0, 1), (1, -2), (-1, 2), (0, 3), (0, 4), (1, -3), (2, -6)] {
            r.value(
                "staff",
                &format!("tone_diamond/note_sounding_pitch/{label}/{n_per}_{n_gen}"),
                &describe(melo_api::melo_staff_state_v1_note_sounding_pitch_json(&text, n_per, n_gen)),
            );
        }
        r.value(
            "staff",
            &format!("tone_diamond/key_number_pitch_candidates/{label}/key64"),
            &describe(melo_api::melo_staff_key_number_pitch_candidates_json(&text, 64)),
        );
        r.value(
            "staff",
            &format!("tone_diamond/transpose_note/{label}/1_-2_by_2_4"),
            &describe(melo_api::melo_staff_state_v1_transpose_note_json(&text, 1, -2, 2, 4)),
        );
        let plain = melo_api::melo_staff_request_v3_json(
            &json!([{"at": at(0, 1), "configuration": configuration(generator, Value::Null)}]).to_string(),
            &timeline.to_string(),
            &at(0, 1).to_string(),
        )
        .expect("the same staff without a point");
        r.value(
            "staff",
            &format!("tone_diamond/note_retuning_cents_from_plain/{label}/0_4"),
            &match melo_api::melo_staff_note_retuning_cents(&plain, &text, 0, 4) {
                Ok(cents) => format!("ok {cents}"),
                Err(error) => format!("refused {}", crate::report::refusal(&error)),
            },
        );
        let stored = stated.to_string();
        for shared in [false, true] {
            r.value(
                "staff",
                &format!("tone_diamond/musicxml_configuration_xml/{label}/shared_{shared}"),
                &describe(melo_api::melo_musicxml_staff_configuration_v5_xml(&stored, Some(1), shared)),
            );
        }
        let xml = melo_api::melo_musicxml_staff_configuration_v5_xml(&stored, Some(1), false)
            .expect("staff-state XML")
            .replacen("<melo:staff-state", "<melo:staff-state xmlns:melo=\"urn:melopresto:musicxml:5\"", 1);
        r.value(
            "staff",
            &format!("tone_diamond/musicxml_configuration_json/{label}"),
            &describe(melo_api::melo_musicxml_staff_configuration_v5_json(&xml)),
        );
    }
    for (label, point) in [
        ("outside_left", json!({"x": 10.0, "y": 60.0})),
        ("outside_right", json!({"x": 95.0, "y": -20.0})),
        ("y_above_range", json!({"x": 50.0, "y": 101.0})),
        ("missing_y", json!({"x": 50.0})),
    ] {
        r.value(
            "staff",
            &format!("tone_diamond/stored_configuration_refused/{label}"),
            &describe(melo_api::melo_staff_stored_configuration_v3_json(&configuration(700.0, point).to_string())),
        );
    }
    let history = json!([
        {"at": at(0, 1), "configuration": configuration(700.0, Value::Null)},
        {"at": at(1, 1), "configuration": configuration(700.0, json!({"x": 50.0, "y": 60.0}))}]);
    for (label, time) in [("before_change", at(1, 2)), ("after_change", at(3, 2))] {
        r.value(
            "staff",
            &format!("tone_diamond/request_history/{label}"),
            &describe(melo_api::melo_staff_request_v3_json(&history.to_string(), &timeline.to_string(), &time.to_string())),
        );
    }
}
