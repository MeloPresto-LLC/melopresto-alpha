// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The `audio` section: renders through `melo_api::ModalEngine` and prints
//! one FNV-1a 64-bit hash of the rendered samples per case.
//!
//! The hash covers, block by block (512 frames, the last block shorter), the
//! little-endian bytes of every left sample and then every right sample.

use crate::report::{Fnv64, Report};
use melo_api::{DtTuning, HostVoiceLatticeDto, ModalEngine};
use serde_json::Value;
use std::fmt::Debug;
use std::path::Path;

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK: usize = 512;

struct Library {
    temperaments: Vec<String>,
    bodies: Vec<String>,
    sounds: Vec<String>,
    body_names: Vec<String>,
}

fn read_sorted(dir: &Path, suffix: &str) -> Vec<(String, String)> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .expect("library directory")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .to_string()
        })
        .filter(|name| name.ends_with(suffix))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let text = std::fs::read_to_string(dir.join(&name)).expect("library file");
            (name, text)
        })
        .collect()
}

impl Library {
    /// The library with every file kept for which `keep` holds.
    fn filtered(&self, keep: impl Fn(&str, &Value) -> bool) -> Self {
        let kept = |kind: &str, texts: &[String]| -> Vec<String> {
            texts
                .iter()
                .filter(|text| keep(kind, &serde_json::from_str(text).expect("library JSON")))
                .cloned()
                .collect()
        };
        Library {
            temperaments: kept("temperament", &self.temperaments),
            bodies: kept("body", &self.bodies),
            sounds: kept("sound", &self.sounds),
            body_names: self.body_names.clone(),
        }
    }

    /// The library with the sound named `name` rewritten by `edit`.
    fn with_sound(&self, name: &str, edit: impl Fn(&mut Value)) -> Self {
        let mut library = self.filtered(|_, _| true);
        for text in library.sounds.iter_mut() {
            let mut sound: Value = serde_json::from_str(text).expect("sound JSON");
            if sound["meta"]["name"] == name {
                edit(&mut sound);
                *text = sound.to_string();
            }
        }
        library
    }

    /// The text of the sound named `name`.
    fn sound(&self, name: &str) -> &str {
        self.sounds
            .iter()
            .find(|text| serde_json::from_str::<Value>(text).expect("sound JSON")["meta"]["name"] == name)
            .expect("sound in the library")
    }

    /// The library as the sound-library text the Kernel reads. The sounds'
    /// file names are their positions; the component does not read them.
    fn text(&self) -> String {
        let sounds: Vec<Value> = self
            .sounds
            .iter()
            .enumerate()
            .map(|(i, text)| serde_json::json!({"file_name": format!("{i}.melosound"), "text": text}))
            .collect();
        serde_json::json!({"temperaments": self.temperaments, "bodies": self.bodies, "sounds": sounds})
            .to_string()
    }

    fn try_engine(&self) -> Result<ModalEngine, melo_api::ApiError> {
        ModalEngine::from_library_text(&self.text())
    }

    fn read(root: &Path) -> Self {
        let base = root.join("Sounds/library");
        let temperaments = read_sorted(&base.join("temperaments"), ".temperament.json");
        let bodies = read_sorted(&base.join("bodies"), ".body.json");
        let sounds = read_sorted(&base.join("sounds"), ".melosound");
        Library {
            temperaments: temperaments.into_iter().map(|t| t.1).collect(),
            body_names: bodies
                .iter()
                .map(|b| b.0.replace(".body.json", ""))
                .collect(),
            bodies: bodies.into_iter().map(|b| b.1).collect(),
            sounds: sounds.into_iter().map(|s| s.1).collect(),
        }
    }

    fn engine(&self) -> ModalEngine {
        let mut engine = ModalEngine::from_library_text(&self.text()).expect("library loads");
        engine.set_sample_rate(SAMPLE_RATE).expect("sample rate");
        engine
    }

    fn engine_with(&self, instrument: &str) -> ModalEngine {
        let mut engine = self.engine();
        engine.set_instrument(instrument).expect("known instrument");
        engine
    }
}

/// How a refusal prints: a `melo-api` refusal as its code, fields and
/// message; the typed host-voice error (plain values) as itself.
trait Refusal {
    fn shown(&self) -> String;
}

impl Refusal for melo_api::ApiError {
    fn shown(&self) -> String {
        crate::report::refusal(self)
    }
}

impl Refusal for melo_api::HostVoiceErrorDto {
    fn shown(&self) -> String {
        format!("{self:?}")
    }
}

fn text<T: Debug>(result: Result<T, impl Refusal>) -> String {
    match result {
        Ok(value) => format!("ok {value:?}"),
        Err(error) => format!("refused {}", error.shown()),
    }
}

/// Renders `frames` frames in blocks, folding every sample into the hash.
fn render(engine: &mut ModalEngine, frames: usize, hash: &mut Fnv64) {
    let mut left = vec![0.0_f32; BLOCK];
    let mut right = vec![0.0_f32; BLOCK];
    let mut remaining = frames;
    while remaining > 0 {
        let count = remaining.min(BLOCK);
        engine.render_stereo(&mut left[..count], &mut right[..count]);
        hash.samples(&left[..count]);
        hash.samples(&right[..count]);
        remaining -= count;
    }
}

fn finish(r: &mut Report, id: &str, hash: &Fnv64, frames: usize, notes: &str) {
    r.header("audio", id);
    r.line("hash", &format!("{:016x} frames={frames}{notes}", hash.0));
}

/// The two notes most cases play.
fn two_notes(engine: &mut ModalEngine) -> String {
    let a = engine.note_on_2032_auto(50, 0.8);
    let b = engine.note_on_2032_auto(57, 0.7);
    format!(" note_on={}/{}", a.is_ok(), b.is_ok())
}

pub fn run(r: &mut Report, root: &Path) {
    let library = Library::read(root);
    // The sound-library text, read and refused.
    let shipped = melo_api::read_sound_library_text(&library.text()).expect("library text");
    r.value(
        "audio",
        "read_sound_library_text/shipped",
        &format!(
            "temperaments={} bodies={} sounds={}",
            shipped.temperaments.len(),
            shipped.bodies.len(),
            shipped.sounds.len()
        ),
    );
    for (case, text) in [
        ("not_json", "not json".to_string()),
        ("no_temperaments", r#"{"bodies":[],"sounds":[]}"#.to_string()),
        ("body_not_text", r#"{"temperaments":[],"bodies":[1],"sounds":[]}"#.to_string()),
        ("sounds_not_list", r#"{"temperaments":[],"bodies":[],"sounds":{}}"#.to_string()),
        ("sound_without_file_name", r#"{"temperaments":[],"bodies":[],"sounds":[{"text":"{}"}]}"#.to_string()),
        ("sound_text_not_text", r#"{"temperaments":[],"bodies":[],"sounds":[{"file_name":"a","text":1}]}"#.to_string()),
    ] {
        let read = match melo_api::read_sound_library_text(&text) {
            Ok(_) => "ok".to_string(),
            Err(error) => format!("refused {}", crate::report::refusal(&error)),
        };
        let built = match ModalEngine::from_library_text(&text) {
            Ok(_) => "ok".to_string(),
            Err(error) => format!("refused {}", crate::report::refusal(&error)),
        };
        r.value("audio", &format!("read_sound_library_text/{case}"), &read);
        r.value("audio", &format!("from_library_text/{case}"), &built);
    }
    let probe = library.engine();
    let catalog = probe.instrument_catalog();
    let names: Vec<String> = probe.instruments().to_vec();
    r.header("audio", "catalog");
    for name in &names {
        let diamond = catalog
            .tone_diamond(name)
            .map(|d| format!("x={} y={}", d.x, d.y))
            .unwrap_or_default();
        r.line(
            name,
            &format!(
                "temperament={} tone_diamond=({diamond})",
                catalog.temperament(name).unwrap_or("?")
            ),
        );
    }
    r.line("voice_capacity", &probe.voice_capacity().to_string());
    r.line("temperament_count", &probe.temperament_count().to_string());
    r.line("current_instrument", probe.current_instrument());
    r.line(
        "param_schema_json_equals_live_param_schema_json",
        &(probe.param_schema_json() == melo_api::live_param_schema_json()).to_string(),
    );
    drop(probe);

    // (a) Every instrument, which covers every temperament: two notes held
    // for 0.5 s, one released, then the tail.
    for name in &names {
        let mut engine = library.engine_with(name);
        let mut hash = Fnv64::new();
        let notes = two_notes(&mut engine);
        render(&mut engine, 24_000, &mut hash);
        let _ = engine.note_off_2032_auto(50);
        render(&mut engine, 4_800, &mut hash);
        let _ = engine.note_off_2032_auto(57);
        render(&mut engine, 7_200, &mut hash);
        finish(r, &format!("instrument/{name}"), &hash, 36_000, &notes);
    }

    // The instrument the parameter sweeps use: Harpsichord, a Syntonic
    // instrument whose Tone Diamond point sits between the diamond's vertices,
    // so that tuning and just-intonation changes are audible in its output.
    let catalog = library.engine().instrument_catalog();
    let syntonic = names
        .iter()
        .find(|name| {
            name.as_str() == "Harpsichord"
                && catalog
                    .temperament(name)
                    .is_some_and(|t| t.eq_ignore_ascii_case("syntonic"))
        })
        .or_else(|| {
            names.iter().find(|name| {
                catalog
                    .temperament(name)
                    .is_some_and(|t| t.eq_ignore_ascii_case("syntonic"))
            })
        })
        .expect("a syntonic instrument")
        .clone();
    r.value("audio", "sweep_instrument", &syntonic);

    // (b) Every f32 parameter of the live-parameter table at its minimum,
    // its maximum and one interior value, set before the notes sound and set
    // while they are held. The two notes are note 50 and a Te (a Blue Axis
    // class); note 50 is released two thirds of the way through, so release
    // settings sound. A parameter that only sounds in some context (a bow
    // exciter, vibrato, arousal) is repeated in that context.
    let schema: Value = serde_json::from_str(&melo_api::live_param_schema_json().expect("schema"))
        .expect("schema JSON");
    let te_note = melo_api::dtf0_note_for_period_generator(0, -4).expect("Te is in the table");
    let sweep_notes = |engine: &mut ModalEngine| -> String {
        let a = engine.note_on_2032_auto(50, 0.8);
        let b = engine.note_on_2032_auto(te_note, 0.7);
        format!(" note_on={}/{}", a.is_ok(), b.is_ok())
    };
    let input: Vec<f32> = (0..BLOCK)
        .map(|i| ((i * 37) % 200) as f32 / 100.0 - 1.0)
        .collect();
    for row in schema.as_array().expect("schema array") {
        if row["type"] != "f32" {
            continue;
        }
        let id = row["id"].as_str().expect("id");
        let (min, max) = (
            row["min"].as_f64().expect("min") as f32,
            row["max"].as_f64().expect("max") as f32,
        );
        let interior = min + (max - min) * 0.37;
        let context: Option<&str> = if id.starts_with("exciter.bow")
            || id.starts_with("exciter.noise")
            || id.starts_with("exciter.continuous")
        {
            Some("continuous")
        } else if id == "exciter.impact_hardness" {
            Some("impact")
        } else if id == "exciter.mic_gain" {
            Some("mic")
        } else if id.starts_with("vibrato.") {
            Some("vibrato")
        } else if id.starts_with("expression_axis.arousal.") {
            Some("arousal")
        } else {
            None
        };
        for (label, value) in [("min", min), ("max", max), ("interior", interior)] {
            // Set before the notes.
            let mut engine = library.engine_with(&syntonic);
            let mut hash = Fnv64::new();
            let set = text(engine.set_param_f32(id, value));
            let notes = sweep_notes(&mut engine);
            render(&mut engine, 8_000, &mut hash);
            let _ = engine.note_off_2032_auto(50);
            render(&mut engine, 4_000, &mut hash);
            finish(
                r,
                &format!("param_before/{id}/{label}={value}"),
                &hash,
                12_000,
                &format!("{notes} set={set}"),
            );
            // Set while the notes are held.
            let mut engine = library.engine_with(&syntonic);
            let mut hash = Fnv64::new();
            let notes = sweep_notes(&mut engine);
            render(&mut engine, 2_048, &mut hash);
            let set = text(engine.set_param_f32(id, value));
            render(&mut engine, 5_952, &mut hash);
            let _ = engine.note_off_2032_auto(50);
            render(&mut engine, 4_000, &mut hash);
            let after = text(engine.get_param_f32(id));
            finish(
                r,
                &format!("param_held/{id}/{label}={value}"),
                &hash,
                12_000,
                &format!("{notes} set={set} readback={after}"),
            );
            if let Some(context) = context {
                let mut engine = library.engine_with(&syntonic);
                let mut hash = Fnv64::new();
                let context_set = match context {
                    "continuous" | "impact" | "mic" => text(engine.set_exciter_mode(context)),
                    "vibrato" => text(engine.set_vibrato_amount(0.02)),
                    _ => text(engine.set_arousal(0.6)),
                };
                let set = text(engine.set_param_f32(id, value));
                let notes = sweep_notes(&mut engine);
                let mut left = vec![0.0_f32; BLOCK];
                let mut right = vec![0.0_f32; BLOCK];
                for block in 0..24 {
                    if block == 16 {
                        let _ = engine.note_off_2032_auto(50);
                    }
                    engine.render_stereo_with_input(&input, &mut left, &mut right);
                    hash.samples(&left);
                    hash.samples(&right);
                }
                finish(
                    r,
                    &format!("param_in_{context}_context/{id}/{label}={value}"),
                    &hash,
                    24 * BLOCK,
                    &format!("{notes} context={context_set} set={set}"),
                );
            }
        }
    }
    // Refused values and names.
    for (id, value) in [
        ("resonator.brightness", -1.0_f32),
        ("resonator.brightness", 201.0),
        ("expression_axis.arousal", 1.5),
        ("fx.reverb.mix", f32::NAN),
        ("no.such.parameter", 1.0),
    ] {
        let mut engine = library.engine_with(&syntonic);
        r.value(
            "audio",
            &format!("param_refused/{id}/{value}"),
            &text(engine.set_param_f32(id, value)),
        );
    }

    // A single live control set outside its range is refused and changes
    // nothing; each limit is accepted. One control of each kind: a tuning
    // number, a resonator number, an exciter number and an expression
    // control.
    for (id, min, max) in [
        ("tuning.period_cents", 1.0_f32, 2400.0_f32),
        ("resonator.brightness", 0.0, 200.0),
        ("exciter.impact_hardness", 0.0, 100.0),
        ("expression_axis.arousal", -1.0, 1.0),
    ] {
        for (label, value) in [
            ("below_min", min - 1.0),
            ("min", min),
            ("max", max),
            ("above_max", max + 1.0),
            ("nan", f32::NAN),
        ] {
            let mut engine = library.engine_with(&syntonic);
            let before = text(engine.get_param_f32(id));
            let set = text(engine.set_param_f32(id, value));
            let after = text(engine.get_param_f32(id));
            r.value(
                "audio",
                &format!("live_control_range/{id}/{label}={value}"),
                &format!("{set} before={before} after={after}"),
            );
        }
    }

    // (c) Typed setters that the table does not list as typed or at all.
    for (label, setter) in [
        ("dynamics_macro", 0usize),
        ("motion_vibrato_intensity", 1),
        ("tremolo_intensity", 2),
        ("output_volume", 3),
        ("master", 4),
        ("blue_axis", 5),
        ("vibrato_amount", 6),
        ("vibrato_attack", 7),
        ("vibrato_speed", 8),
    ] {
        let values: &[f32] = match setter {
            0..=2 => &[0.0, 0.25, 0.5, 1.0, 1.5, -0.1],
            3 => &[0.0, 0.5, 1.0, 1.5],
            4 => &[0.0, 0.25, 1.0, 2.0, 8.0],
            5 => &[-1.0, -0.5, 0.0, 0.5, 1.0, 2.0],
            6 => &[0.0, 0.01, 0.03, 0.05],
            7 => &[0.0, 500.0, 5000.0],
            _ => &[0.5, 5.0, 14.0, 20.0],
        };
        for value in values {
            let mut engine = library.engine_with(&syntonic);
            let mut hash = Fnv64::new();
            let set = match setter {
                0 => text(engine.set_dynamics_macro(*value)),
                1 => text(engine.set_motion_vibrato_intensity(*value)),
                2 => text(engine.set_tremolo_intensity(*value)),
                3 => text(engine.set_output_volume(*value)),
                4 => text(engine.set_master(*value)),
                5 => text(engine.set_blue_axis(*value)),
                6 => text(engine.set_vibrato_amount(*value)),
                7 => text(engine.set_vibrato_attack(*value)),
                _ => text(engine.set_vibrato_speed(*value)),
            };
            // Blue classes Me, Te and Fi sound through the 2032 table.
            let blue: Vec<u16> = [-5_i16, -4, 4]
                .iter()
                .filter_map(|k| melo_api::dtf0_note_for_period_generator(0, *k))
                .collect();
            let mut notes = two_notes(&mut engine);
            for note in &blue {
                notes.push_str(&format!(
                    " blue_note{note}={}",
                    engine.note_on_2032_auto(*note, 0.6).is_ok()
                ));
            }
            render(&mut engine, 12_000, &mut hash);
            let expression = text(engine.realtime_expression_snapshot());
            finish(
                r,
                &format!("typed/{label}/{value}"),
                &hash,
                12_000,
                &format!("{notes} set={set} expression={expression}"),
            );
        }
    }
    // Enumerated and structured live parameters.
    for mode in [
        "impact",
        "continuous",
        "mic",
        "bow",
        "0",
        "1",
        "2",
        "nonsense",
    ] {
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let set = text(engine.set_exciter_mode(mode));
        let notes = two_notes(&mut engine);
        render(&mut engine, 12_000, &mut hash);
        let readback = text(engine.exciter_mode());
        finish(
            r,
            &format!("exciter_mode/{mode}"),
            &hash,
            12_000,
            &format!("{notes} set={set} readback={readback}"),
        );
    }
    for body in library
        .body_names
        .iter()
        .map(String::as_str)
        .chain(["no-such-body"])
    {
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let set = text(engine.set_body_model(body));
        let notes = two_notes(&mut engine);
        render(&mut engine, 6_000, &mut hash);
        finish(
            r,
            &format!("body_model/{body}"),
            &hash,
            6_000,
            &format!("{notes} set={set}"),
        );
    }
    // Replace the instrument's sound with another sound's document.
    for (index, document) in library.sounds.iter().enumerate().step_by(7) {
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let set = text(engine.set_live_melo_sound_json(document));
        let notes = two_notes(&mut engine);
        render(&mut engine, 6_000, &mut hash);
        finish(
            r,
            &format!("live_sound_document/sound{index}"),
            &hash,
            6_000,
            &format!("{notes} set={set}"),
        );
    }
    {
        let mut engine = library.engine_with(&syntonic);
        r.value(
            "audio",
            "live_sound_document/not_json",
            &text(engine.set_live_melo_sound_json("nonsense")),
        );
    }
    // A sound that writes a number in 2032's `[value, ramp]` list form.
    {
        let mut engine = library.engine_with(&syntonic);
        let mut document: Value = serde_json::from_str(&library.sounds[0]).expect("a shipped sound is JSON");
        document["resonator"]["decay"] = serde_json::json!([111, 1]);
        r.value(
            "audio",
            "live_sound_document/number_written_as_list",
            &text(engine.set_live_melo_sound_json(&document.to_string())),
        );
    }
    // A sound that leaves its noise envelope out (all four numbers zero).
    {
        let mut engine = library.engine_with(&syntonic);
        let mut document: Value = serde_json::from_str(&library.sounds[0]).expect("a shipped sound is JSON");
        document["exciter"]["noise"] =
            serde_json::json!({"attack": 0, "decay": 0, "sustain": 0, "release": 0});
        r.value(
            "audio",
            "live_sound_document/envelope_missing",
            &text(engine.set_live_melo_sound_json(&document.to_string())),
        );
    }
    // Microphone input through the input-taking render path.
    {
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let set = text(engine.set_exciter_mode("mic"));
        let notes = two_notes(&mut engine);
        let input: Vec<f32> = (0..BLOCK)
            .map(|i| ((i * 37) % 200) as f32 / 100.0 - 1.0)
            .collect();
        let mut left = vec![0.0_f32; BLOCK];
        let mut right = vec![0.0_f32; BLOCK];
        for _ in 0..16 {
            engine.render_stereo_with_input(&input, &mut left, &mut right);
            hash.samples(&left);
            hash.samples(&right);
        }
        finish(
            r,
            "mic_input_render",
            &hash,
            16 * BLOCK,
            &format!("{notes} set={set}"),
        );
    }
    // Switching instrument while notes are held, by name and by preparation.
    for target in names.iter().step_by(9) {
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let notes = two_notes(&mut engine);
        render(&mut engine, 4_096, &mut hash);
        let set = text(engine.set_instrument(target));
        render(&mut engine, 8_192, &mut hash);
        finish(
            r,
            &format!("switch_instrument/{target}"),
            &hash,
            12_288,
            &format!("{notes} set={set}"),
        );
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let notes = two_notes(&mut engine);
        render(&mut engine, 4_096, &mut hash);
        let adopted = match library.engine().instrument_catalog().prepare(target) {
            Some(Ok(mut prepared)) => match engine.adopt_prepared_instrument(&mut prepared) {
                Ok(()) => format!("adopted previous={}", prepared.name()),
                Err(error) => format!("adoption refused {}", error.shown()),
            },
            Some(Err(error)) => format!("prepare refused {}", error.shown()),
            None => "prepare refused".to_string(),
        };
        render(&mut engine, 8_192, &mut hash);
        finish(
            r,
            &format!("adopt_prepared/{target}"),
            &hash,
            12_288,
            &format!("{notes} {adopted} current={}", engine.current_instrument()),
        );
    }
    sound_names(r, &library);
    {
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let notes = two_notes(&mut engine);
        render(&mut engine, 4_096, &mut hash);
        engine.all_off();
        render(&mut engine, 4_096, &mut hash);
        let held = engine.active_voice_count();
        engine.all_voices_reset();
        render(&mut engine, 2_048, &mut hash);
        finish(
            r,
            "all_off_then_reset",
            &hash,
            10_240,
            &format!(
                "{notes} active_after_all_off={held} active_after_reset={}",
                engine.active_voice_count()
            ),
        );
    }

    // (d) Tuning changes while notes sound.
    type Change = (&'static str, Box<dyn Fn(&mut ModalEngine) -> String>);
    let mut changes: Vec<Change> = Vec::new();
    for value in [696.578_f32, 702.0, 685.8, 720.0] {
        changes.push((
            Box::leak(format!("generator_cents/{value}").into_boxed_str()),
            Box::new(move |e| text(e.set_tuning_generator_cents(value))),
        ));
    }
    for value in [1195.0_f32, 1210.0, 2400.0] {
        changes.push((
            Box::leak(format!("period_cents/{value}").into_boxed_str()),
            Box::new(move |e| text(e.set_tuning_period_cents(value))),
        ));
    }
    for value in [261.6255653005986_f32, 440.0, 20.0, 4000.0, 10.0] {
        changes.push((
            Box::leak(format!("reference_tone/{value}").into_boxed_str()),
            Box::new(move |e| text(e.set_tuning_reference_tone(value))),
        ));
    }
    for value in [0.0_f32, 1.0, 2.0, 3.0] {
        changes.push((
            Box::leak(format!("prime_limit/{value}").into_boxed_str()),
            Box::new(move |e| text(e.set_prime_limit(value))),
        ));
    }
    for value in [0.0_f32, 50.0, 100.0, 101.0] {
        changes.push((
            Box::leak(format!("tone_diamond_x/{value}").into_boxed_str()),
            Box::new(move |e| text(e.set_tone_diamond_x(value))),
        ));
    }
    for value in [-100.0_f32, -80.0, 0.0, 60.0, 100.0, 120.0] {
        changes.push((
            Box::leak(format!("tone_diamond_y/{value}").into_boxed_str()),
            Box::new(move |e| text(e.set_tone_diamond_y(value))),
        ));
    }
    // The point with both coordinates together: the four vertices, the
    // centre, and one point inside the square but outside the diamond.
    for (x, y) in [(0.0_f32, 0.0_f32), (100.0, 0.0), (50.0, 100.0), (50.0, -100.0), (50.0, 0.0), (10.0, 90.0)] {
        changes.push((
            Box::leak(format!("tone_diamond/{x},{y}").into_boxed_str()),
            Box::new(move |e| text(e.set_tone_diamond(x, y))),
        ));
    }
    for temperament in [
        "Syntonic",
        "Hanson",
        "Magic",
        "Mavila",
        "Dbl_Meantone",
        "Srutal",
        "NoSuchTemperament",
    ] {
        changes.push((
            Box::leak(format!("snapshot_temperament/{temperament}").into_boxed_str()),
            Box::new(move |e| {
                text(e.set_tuning_snapshot(temperament, 700.0, 1200.0, 293.664_77, 2.0, 100.0, 0.0))
            }),
        ));
    }
    for (generator, period, reference, prime, x, y) in [
        (
            696.578_f32,
            1200.0_f32,
            293.664_77_f32,
            2.0_f32,
            50.0_f32,
            60.0_f32,
        ),
        (702.0, 1198.0, 440.0, 0.0, 60.0, -80.0),
        (700.0, 1200.0, 261.625_58, 1.0, 0.0, 0.0),
    ] {
        changes.push((
            Box::leak(
                format!("snapshot_numbers/{generator}_{period}_{reference}_{prime}_{x}_{y}")
                    .into_boxed_str(),
            ),
            Box::new(move |e| {
                text(e.set_tuning_snapshot("Syntonic", generator, period, reference, prime, x, y))
            }),
        ));
        changes.push((
            Box::leak(
                format!("prepared_numeric/{generator}_{period}_{reference}_{x}_{y}")
                    .into_boxed_str(),
            ),
            Box::new(move |e| {
                match DtTuning::new(f64::from(period), f64::from(generator), f64::from(reference), x, y) {
                    Ok(prepared) => format!(
                        "prepared; apply {}",
                        text(e.apply_prepared_numeric_tuning(&prepared))
                    ),
                    Err(error) => format!("prepare refused {error}"),
                }
            }),
        ));
    }
    changes.push((
        "prepared_numeric/refused_diamond",
        Box::new(
            |e| match DtTuning::new(1200.0, 700.0, 293.0, 200.0, 0.0) {
                Ok(prepared) => format!(
                    "prepared; apply {}",
                    text(e.apply_prepared_numeric_tuning(&prepared))
                ),
                Err(error) => format!("prepare refused {error}"),
            },
        ),
    ));
    for (n_per, n_gen) in [(0, 1), (1, -2), (-1, 3), (0, 0), (0, -1), (3, -5), (50, 50)] {
        changes.push((
            Box::leak(format!("transpose_reference/{n_per}_{n_gen}").into_boxed_str()),
            Box::new(move |e| text(e.transpose_reference_by_lattice_interval(n_per, n_gen))),
        ));
    }
    for (id, change) in &changes {
        for instrument in [&syntonic, names.last().expect("an instrument")] {
            let mut engine = library.engine_with(instrument);
            let mut hash = Fnv64::new();
            let notes = two_notes(&mut engine);
            render(&mut engine, 4_096, &mut hash);
            let outcome = change(&mut engine);
            render(&mut engine, 8_192, &mut hash);
            let tuning = text(engine.realtime_tuning_snapshot());
            finish(
                r,
                &format!("tuning_change/{id}/{instrument}"),
                &hash,
                12_288,
                &format!("{notes} change={outcome} tuning_after={tuning}"),
            );
        }
    }
    // A prepared snapshot of the stated state, on a stopped engine.
    for (generator, x, y) in [
        (700.0, 100.0, 0.0),
        (696.578, 50.0, 60.0),
        (702.0, 60.0, -80.0),
    ] {
        let snapshot = melo_api::syntonic_realtime_snapshot(
            melo_api::DtTuningDto {
                period_cents: 1200.0,
                generator_cents: generator,
                reference_tone_hz: 293.6647679174076,
                tone_diamond_x: x,
                tone_diamond_y: y,
            },
            1,
            11,
        )
        .expect("snapshot");
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let prepared = match melo_api::prepare_modal_realtime_snapshot(&mut engine, snapshot.clone()) {
            Ok(actual) => format!("ok {}", serde_json::to_string(&actual).expect("JSON")),
            Err(error) => format!("refused {}", crate::report::refusal(&error)),
        };
        let verified = engine
            .realtime_tuning_snapshot()
            .map(|t| t.generator_cents)
            .ok();
        let notes = two_notes(&mut engine);
        render(&mut engine, 8_192, &mut hash);
        finish(
            r,
            &format!("prepare_modal_realtime_snapshot/g{generator}_x{x}_y{y}"),
            &hash,
            8_192,
            &format!("{notes} prepared={prepared} generator_after={verified:?}"),
        );
        // Refused while a voice is sounding.
        let mut busy = library.engine_with(&syntonic);
        let _ = busy.note_on_2032_auto(50, 0.8);
        r.value(
            "audio",
            &format!("prepare_modal_realtime_snapshot/busy/g{generator}"),
            &match melo_api::prepare_modal_realtime_snapshot(&mut busy, snapshot) {
                Ok(_) => "ok".to_string(),
                Err(error) => format!("refused {}", crate::report::refusal(&error)),
            },
        );
    }

    // (e) Host voices with an explicit sounding frequency and a lattice note.
    let lattice = |n_per: i32, n_gen: i32| HostVoiceLatticeDto {
        nPer: n_per,
        nGen: n_gen,
    };
    type Scenario = (&'static str, Box<dyn Fn(&mut ModalEngine) -> String>);
    let scenarios: Vec<Scenario> = vec![
        (
            "retune_generator_while_held",
            Box::new(|e| text(e.set_tuning_generator_cents(696.578))),
        ),
        (
            "retune_tone_diamond_y_while_held",
            Box::new(|e| text(e.set_tone_diamond_y(60.0))),
        ),
        (
            "retune_reference_while_held",
            Box::new(|e| text(e.set_tuning_reference_tone(261.625_58))),
        ),
        (
            "blue_axis_while_held",
            Box::new(|e| text(e.set_blue_axis(0.7))),
        ),
        (
            "blue_axis_negative_while_held",
            Box::new(|e| text(e.set_blue_axis(-0.7))),
        ),
        (
            "transpose_reference_while_held",
            Box::new(|e| text(e.transpose_reference_by_lattice_interval(1, -2))),
        ),
        (
            "expression_cents_while_held",
            Box::new(|e| {
                format!(
                    "{} {}",
                    text(e.host_voice_set_expression_cents(1, 25.0)),
                    text(e.host_voice_set_expression_cents(2, -40.0))
                )
            }),
        ),
        (
            "lattice_replaced_while_held",
            Box::new(|e| {
                text(e.host_voice_set_lattice(2, HostVoiceLatticeDto { nPer: 0, nGen: 1 }))
            }),
        ),
        (
            "expression_then_retune",
            Box::new(|e| {
                format!(
                    "{} {}",
                    text(e.host_voice_set_expression_cents(1, 12.5)),
                    text(e.set_tuning_generator_cents(702.0))
                )
            }),
        ),
    ];
    for (id, change) in &scenarios {
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let started = format!(
            "start1={} start2={} start3={}",
            text(engine.host_voice_start(1, 220.0, 0.8, Some(lattice(0, 0)))),
            text(engine.host_voice_start(2, 330.5, 0.7, Some(lattice(0, -4)))),
            text(engine.host_voice_start(3, 441.0, 0.6, None)),
        );
        render(&mut engine, 4_096, &mut hash);
        let outcome = change(&mut engine);
        render(&mut engine, 4_096, &mut hash);
        let released = format!("release1={}", text(engine.host_voice_release(1)));
        render(&mut engine, 4_096, &mut hash);
        let info = format!(
            "voice1={:?} voice2={:?} voice3={:?} count={}",
            engine.host_voice(1),
            engine.host_voice(2),
            engine.host_voice(3),
            engine.host_voice_count()
        );
        engine.host_voices_release_all();
        render(&mut engine, 4_096, &mut hash);
        finish(
            r,
            &format!("host_voices/{id}"),
            &hash,
            16_384,
            &format!(" {started} change={outcome} {released} {info}"),
        );
    }
    {
        let mut engine = library.engine_with(&syntonic);
        let mut lines = Vec::new();
        lines.push(format!(
            "start_ok={}",
            text(engine.host_voice_start(1, 220.0, 0.8, None))
        ));
        lines.push(format!(
            "duplicate={}",
            text(engine.host_voice_start(1, 330.0, 0.8, None))
        ));
        lines.push(format!(
            "zero_hz={}",
            text(engine.host_voice_start(2, 0.0, 0.8, None))
        ));
        lines.push(format!(
            "nan_hz={}",
            text(engine.host_voice_start(2, f32::NAN, 0.8, None))
        ));
        lines.push(format!(
            "infinite_velocity={}",
            text(engine.host_voice_start(2, 440.0, f32::INFINITY, None))
        ));
        lines.push(format!(
            "velocity_above_one={}",
            text(engine.host_voice_start(2, 440.0, 1.5, None))
        ));
        lines.push(format!(
            "out_of_scope_lattice={}",
            text(engine.host_voice_start(2, 440.0, 0.8, Some(lattice(0, 99))))
        ));
        lines.push(format!(
            "unknown_release={}",
            text(engine.host_voice_release(9))
        ));
        lines.push(format!(
            "unknown_expression={}",
            text(engine.host_voice_set_expression_cents(9, 1.0))
        ));
        lines.push(format!(
            "nan_expression={}",
            text(engine.host_voice_set_expression_cents(1, f32::NAN))
        ));
        lines.push(format!(
            "unknown_lattice={}",
            text(engine.host_voice_set_lattice(9, lattice(0, 0)))
        ));
        lines.push(format!(
            "bad_lattice={}",
            text(engine.host_voice_set_lattice(1, lattice(0, 99)))
        ));
        r.value("audio", "host_voices/refusals", &lines.join(" | "));
        // Filling every voice slot steals deterministically.
        let mut hash = Fnv64::new();
        let capacity = engine.voice_capacity();
        let mut starts = Vec::new();
        for id in 10..(10 + capacity as u32 + 3) {
            starts.push(format!(
                "{id}:{}",
                text(engine.host_voice_start(id, 110.0 + id as f32 * 7.0, 0.5, None))
            ));
            render(&mut engine, 256, &mut hash);
        }
        render(&mut engine, 4_096, &mut hash);
        finish(
            r,
            "host_voices/steal",
            &hash,
            4_096 + 256 * (capacity + 3),
            &format!(" {}", starts.join(" ")),
        );
    }

    // (f) Realtime note-on with explicit strength.
    for (label, strength) in [
        ("0", 0.0_f32),
        ("0.5", 0.5),
        ("1", 1.0),
        ("1.5", 1.5),
        ("-0.1", -0.1),
        ("nan", f32::NAN),
    ] {
        let mut engine = library.engine_with(&syntonic);
        let mut hash = Fnv64::new();
        let on = text(engine.realtime_note_on_2032(50, strength, 7, 1001, 3));
        render(&mut engine, 8_192, &mut hash);
        let off = text(engine.realtime_note_off_2032(50, 8, 1001, 3));
        render(&mut engine, 4_096, &mut hash);
        finish(
            r,
            &format!("realtime_note_on_2032/strength{label}"),
            &hash,
            12_288,
            &format!(" on={on} off={off}"),
        );
    }
    {
        let mut engine = library.engine_with(&syntonic);
        r.value(
            "audio",
            "realtime_note_on_2032/zero_voice_token",
            &text(engine.realtime_note_on_2032(50, 0.5, 1, 0, 1)),
        );
        r.value(
            "audio",
            "realtime_note_on_2032/note_outside_table",
            &text(engine.realtime_note_on_2032(60_000, 0.5, 1, 5, 1)),
        );
        r.value(
            "audio",
            "realtime_note_off_2032/zero_voice_token",
            &text(engine.realtime_note_off_2032(50, 1, 0, 1)),
        );
    }

    // (g) A note's pitch, as a frequency, under the component's current
    // tuning, without starting it, for a few notes and tunings, and the
    // refusals. A Blue Axis bend is not included, so Te (0, -4) at Blue Axis
    // 0.7 states the same frequency as at the axis's centre.
    type Tuning = (&'static str, Box<dyn Fn(&mut ModalEngine) -> String>);
    let tunings: Vec<Tuning> = vec![
        ("sound", Box::new(|_| "kept".to_string())),
        ("generator_cents/696.578", Box::new(|e| text(e.set_tuning_generator_cents(696.578)))),
        ("reference_tone/440", Box::new(|e| text(e.set_tuning_reference_tone(440.0)))),
        ("tone_diamond/50,60", Box::new(|e| text(e.set_tone_diamond(50.0, 60.0)))),
        ("blue_axis/0.7", Box::new(|e| text(e.set_blue_axis(0.7)))),
    ];
    for (id, change) in &tunings {
        for instrument in [&syntonic, names.last().expect("an instrument")] {
            let mut engine = library.engine_with(instrument);
            let changed = change(&mut engine);
            let notes: Vec<String> = [(0, 0), (0, -2), (1, 1), (0, -4), (-1, 5)]
                .iter()
                .map(|&(n_per, n_gen)| format!("({n_per},{n_gen})={}", text(engine.note_frequency(n_per, n_gen))))
                .collect();
            r.value(
                "audio",
                &format!("note_frequency/{id}/{instrument}"),
                &format!("change={changed} {} active={}", notes.join(" "), engine.active_voice_count()),
            );
        }
    }
    {
        let engine = library.engine_with(&syntonic);
        r.value("audio", "note_frequency/refused/n_gen_18", &text(engine.note_frequency(0, 18)));
        r.value("audio", "note_frequency/refused/n_per_17", &text(engine.note_frequency(17, 0)));
        let silent = library
            .filtered(|kind, _| kind != "sound")
            .try_engine()
            .expect("a library with no sound loads");
        r.value("audio", "note_frequency/refused/no_sound", &text(silent.note_frequency(0, 0)));
    }
}

/// The refusal of a sound that names a temperament or a body its library
/// lacks, at each place a sound enters the sound-production component: the
/// library handed to it, a live sound, and a prepared instrument. A name
/// that differs only in what the temperament lookup normalizes (case, `-`,
/// `_`) and the body `(none)` are accepted.
fn sound_names(r: &mut Report, library: &Library) {
    type Edit = fn(&mut Value);
    let edits: [(&str, Edit); 5] = [
        ("temperament_unknown", |s| s["tuning"]["temperament"] = Value::from("no-such-temperament")),
        ("body_unknown", |s| s["body"]["model"] = Value::from("NO SUCH BODY")),
        ("both_unknown", |s| {
            s["tuning"]["temperament"] = Value::from("no-such-temperament");
            s["body"]["model"] = Value::from("NO SUCH BODY");
        }),
        ("temperament_normalized", |s| s["tuning"]["temperament"] = Value::from("SYN-TONIC")),
        ("body_none", |s| s["body"]["model"] = Value::from("(none)")),
    ];
    for (case, edit) in edits {
        let edited = library.with_sound("Harpsichord", edit);
        let built = edited.try_engine().map(|mut engine| {
            let set = engine.set_instrument("Harpsichord").is_ok();
            format!("set_instrument={set} body={:?}", engine.body_model())
        });
        r.value("audio", &format!("sound_names/library/{case}"), &text(built));

        let mut engine = library.engine_with("Harpsichord");
        let live = edited.sound("Harpsichord");
        let set = text(engine.set_live_melo_sound_json(live));
        r.value(
            "audio",
            &format!("sound_names/live/{case}"),
            &format!("{set} current={} body={:?}", engine.current_instrument(), engine.body_model()),
        );
    }

    // A prepared instrument from a catalog whose library has what the sound
    // names, adopted by a component whose library lacks it.
    let full = library.engine();
    let catalog = full.instrument_catalog();
    let lacking: [(&str, &str, Library); 3] = [
        (
            "temperament_unknown",
            "Magic harp",
            library.filtered(|kind, v| match kind {
                "temperament" => v["name"] != "Magic",
                "sound" => v["tuning"]["temperament"] != "magic",
                _ => true,
            }),
        ),
        (
            "body_unknown",
            "Harpsichord",
            library.filtered(|kind, v| match kind {
                "body" => v["name"] != "HARP",
                "sound" => v["body"]["model"] != "HARP",
                _ => true,
            }),
        ),
        (
            "both_unknown",
            "Magic harp",
            library.filtered(|kind, v| match kind {
                "temperament" => v["name"] != "Magic",
                "body" => v["name"] != "HARP",
                "sound" => v["tuning"]["temperament"] != "magic" && v["body"]["model"] != "HARP",
                _ => true,
            }),
        ),
    ];
    for (case, target, lacking) in lacking {
        let mut engine = lacking.try_engine().expect("the smaller library loads");
        let before = engine.current_instrument().to_string();
        let adopted = match catalog.prepare(target) {
            Some(Ok(mut prepared)) => text(engine.adopt_prepared_instrument(&mut prepared)),
            Some(Err(error)) => format!("prepare refused {}", error.shown()),
            None => "not in the catalog".to_string(),
        };
        r.value(
            "audio",
            &format!("sound_names/prepared/{case}"),
            &format!("{adopted} current_before={before} current_after={}", engine.current_instrument()),
        );
    }
    for (case, edit) in [edits[3], edits[4]] {
        let edited = library.with_sound("Harpsichord", edit).try_engine().expect("accepted");
        let mut engine = library.engine();
        let adopted = match edited.instrument_catalog().prepare("Harpsichord") {
            Some(Ok(mut prepared)) => text(engine.adopt_prepared_instrument(&mut prepared)),
            Some(Err(error)) => format!("prepare refused {}", error.shown()),
            None => "not in the catalog".to_string(),
        };
        r.value(
            "audio",
            &format!("sound_names/prepared/{case}"),
            &format!("{adopted} current={} body={:?}", engine.current_instrument(), engine.body_model()),
        );
    }
}
