// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! A MeloPresto Sound that names a temperament or a body its library lacks is
//! refused where it enters the Kernel's sound-production component
//! (`ModalEngine`): when the component is built from a library, when a live
//! sound is adopted, and when a prepared instrument is adopted (owner
//! decision 2026-11-19). The refusals are `sound.temperament.unknown` and
//! `sound.body.unknown`, with the fields `path` and `name`; a refused
//! adoption leaves the component exactly as it was.

use melo_api::{ApiError, ApiErrorCode, ModalEngine};
use serde_json::Value;

/// One kind of library file (`temperaments`, `bodies`, `sounds`): the file
/// names and texts, in file-name order.
fn files(kind: &str, ext: &str) -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../Sounds/library")
        .join(kind);
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .expect("read library subdirectory")
        .map(|entry| entry.expect("dir entry").path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(ext))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(p).expect("read library file"))
        })
        .collect()
}

/// The shipped library as the three lists of the sound-library text.
struct Library {
    temperaments: Vec<(String, String)>,
    bodies: Vec<(String, String)>,
    sounds: Vec<(String, String)>,
}

impl Library {
    fn shipped() -> Self {
        Self {
            temperaments: files("temperaments", "json"),
            bodies: files("bodies", "json"),
            sounds: files("sounds", "melosound"),
        }
    }

    fn build(&self) -> Result<ModalEngine, ApiError> {
        fn texts(files: &[(String, String)]) -> Vec<&str> {
            files.iter().map(|(_, text)| text.as_str()).collect()
        }
        let sounds = self
            .sounds
            .iter()
            .map(|(file_name, text)| serde_json::json!({"file_name": file_name, "text": text}))
            .collect::<Vec<_>>();
        let text = serde_json::json!({
            "temperaments": texts(&self.temperaments),
            "bodies": texts(&self.bodies),
            "sounds": sounds,
        });
        ModalEngine::from_library_text(&text.to_string())
    }

    /// The position of the sound file `file_name` in the sound list.
    fn sound_index(&self, file_name: &str) -> usize {
        self.sounds.iter().position(|(name, _)| name == file_name).expect(file_name)
    }

    fn sound_json(&self, file_name: &str) -> Value {
        serde_json::from_str(&self.sounds[self.sound_index(file_name)].1).unwrap()
    }

    /// Rewrite one sound file's JSON.
    fn edit_sound(&mut self, file_name: &str, edit: impl FnOnce(&mut Value)) {
        let index = self.sound_index(file_name);
        let mut sound = self.sound_json(file_name);
        edit(&mut sound);
        self.sounds[index].1 = sound.to_string();
    }

    /// Drop every sound whose JSON matches `pred`.
    fn drop_sounds(&mut self, pred: impl Fn(&Value) -> bool) {
        self.sounds.retain(|(_, text)| !pred(&serde_json::from_str(text).unwrap()));
    }
}

fn field(error: &ApiError, name: &str) -> Value {
    error.field(name).cloned().unwrap_or(Value::Null)
}

/// What the component sounds like now: one note rendered for 4096 frames.
fn rendered(engine: &mut ModalEngine) -> Vec<f32> {
    engine.set_sample_rate(48_000.0).unwrap();
    engine.note_on_2032_auto(69, 0.8).unwrap();
    let (mut left, mut right) = (vec![0.0; 4096], vec![0.0; 4096]);
    engine.render_stereo(&mut left, &mut right);
    left.extend(right);
    left
}

/// The component's visible state: its sound, the sound's tuning and body.
fn state(engine: &ModalEngine) -> (String, f32, f32, f32, String) {
    (
        engine.current_instrument().to_string(),
        engine.tuning_generator_cents().unwrap(),
        engine.tuning_period_cents().unwrap(),
        engine.tuning_reference_tone().unwrap(),
        engine.body_model().unwrap(),
    )
}

#[test]
fn a_library_whose_sound_names_a_missing_temperament_is_refused() {
    let mut library = Library::shipped();
    library.edit_sound("harpsichord.melosound", |sound| {
        sound["tuning"]["temperament"] = Value::from("no-such-temperament");
    });
    let index = library.sound_index("harpsichord.melosound");
    let error = library.build().err().expect("the library is refused");
    assert_eq!(error.code(), ApiErrorCode::SoundTemperamentUnknown);
    assert_eq!(field(&error, "path"), Value::from(format!("sounds[{index}].tuning.temperament")));
    assert_eq!(field(&error, "name"), Value::from("no-such-temperament"));
}

#[test]
fn a_library_whose_sound_names_a_missing_body_is_refused() {
    let mut library = Library::shipped();
    library.edit_sound("harpsichord.melosound", |sound| {
        sound["body"]["model"] = Value::from("NO SUCH BODY");
    });
    let index = library.sound_index("harpsichord.melosound");
    let error = library.build().err().expect("the library is refused");
    assert_eq!(error.code(), ApiErrorCode::SoundBodyUnknown);
    assert_eq!(field(&error, "path"), Value::from(format!("sounds[{index}].body.model")));
    assert_eq!(field(&error, "name"), Value::from("NO SUCH BODY"));
}

#[test]
fn a_library_whose_sound_names_both_is_refused_for_the_temperament() {
    let mut library = Library::shipped();
    library.edit_sound("harpsichord.melosound", |sound| {
        sound["tuning"]["temperament"] = Value::from("no-such-temperament");
        sound["body"]["model"] = Value::from("NO SUCH BODY");
    });
    let error = library.build().err().expect("the library is refused");
    assert_eq!(error.code(), ApiErrorCode::SoundTemperamentUnknown);
    assert_eq!(field(&error, "name"), Value::from("no-such-temperament"));
}

#[test]
fn a_library_names_the_first_refused_sound_in_the_order_it_was_handed() {
    let mut library = Library::shipped();
    for file in ["harpsichord.melosound", "magic-harp.melosound"] {
        library.edit_sound(file, |sound| {
            sound["body"]["model"] = Value::from(format!("NO BODY FOR {file}"));
        });
    }
    let first = library.sound_index("harpsichord.melosound").min(library.sound_index("magic-harp.melosound"));
    let error = library.build().err().expect("the library is refused");
    assert_eq!(field(&error, "path"), Value::from(format!("sounds[{first}].body.model")));
    assert_eq!(field(&error, "name"), Value::from(format!("NO BODY FOR {}", library.sounds[first].0)));
}

#[test]
fn a_temperament_name_that_differs_only_in_case_and_separators_is_accepted() {
    let mut library = Library::shipped();
    library.edit_sound("harpsichord.melosound", |sound| {
        sound["tuning"]["temperament"] = Value::from("Syn_Tonic");
    });
    let mut engine = library.build().expect("the normalized name is the syntonic temperament");
    engine.set_instrument("Harpsichord").unwrap();

    let mut live = library.sound_json("harpsichord.melosound");
    live["tuning"]["temperament"] = Value::from("SYN-TONIC");
    engine.set_live_melo_sound_json(&live.to_string()).expect("the live sound is adopted");

    let catalog = engine.instrument_catalog();
    let mut prepared = catalog.prepare("Harpsichord").expect("in the catalog").expect("prepared");
    engine.adopt_prepared_instrument(&mut prepared).expect("the prepared sound is adopted");
}

#[test]
fn a_sound_that_states_no_body_is_accepted() {
    let mut library = Library::shipped();
    library.edit_sound("harpsichord.melosound", |sound| {
        sound["body"]["model"] = Value::from("(none)");
    });
    let mut engine = library.build().expect("\"(none)\" states that the sound has no body");
    engine.set_instrument("Harpsichord").unwrap();
    assert_eq!(engine.body_model().unwrap(), "(none)");
    let catalog = engine.instrument_catalog();
    let mut prepared = catalog.prepare("Harpsichord").expect("in the catalog").expect("prepared");
    engine.adopt_prepared_instrument(&mut prepared).expect("the prepared sound is adopted");
    engine.set_live_melo_sound_json(&library.sound_json("harpsichord.melosound").to_string())
        .expect("the live sound is adopted");
}

#[test]
fn a_live_sound_naming_a_missing_temperament_or_body_is_refused_and_nothing_changes() {
    let library = Library::shipped();
    let mut engine = library.build().unwrap();
    let mut twin = library.build().unwrap();
    for e in [&mut engine, &mut twin] {
        e.set_instrument("Magic harp").unwrap();
    }
    let before = state(&engine);

    let mut sound = library.sound_json("harpsichord.melosound");
    sound["tuning"]["temperament"] = Value::from("no-such-temperament");
    let error = engine.set_live_melo_sound_json(&sound.to_string()).unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::SoundTemperamentUnknown);
    assert_eq!(field(&error, "path"), Value::from("tuning.temperament"));
    assert_eq!(field(&error, "name"), Value::from("no-such-temperament"));

    let mut sound = library.sound_json("harpsichord.melosound");
    sound["body"]["model"] = Value::from("NO SUCH BODY");
    let error = engine.set_live_melo_sound_json(&sound.to_string()).unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::SoundBodyUnknown);
    assert_eq!(field(&error, "path"), Value::from("body.model"));
    assert_eq!(field(&error, "name"), Value::from("NO SUCH BODY"));

    assert_eq!(state(&engine), before);
    assert_eq!(rendered(&mut engine), rendered(&mut twin));
}

/// A component built from the shipped library without the magic temperament
/// (and so without the sounds that name it).
fn library_without_magic() -> Library {
    let mut library = Library::shipped();
    library.temperaments.retain(|(name, _)| name != "magic.temperament.json");
    library.drop_sounds(|sound| sound["tuning"]["temperament"] == "magic");
    library
}

/// A component built from the shipped library without the body HARP (and so
/// without the sounds that name it).
fn library_without_harp() -> Library {
    let mut library = Library::shipped();
    library.bodies.retain(|(_, text)| serde_json::from_str::<Value>(text).unwrap()["name"] != "HARP");
    library.drop_sounds(|sound| sound["body"]["model"] == "HARP");
    library
}

#[test]
fn a_prepared_sound_naming_a_temperament_the_component_lacks_is_refused_and_nothing_changes() {
    let full = Library::shipped().build().unwrap();
    let catalog = full.instrument_catalog();
    let mut prepared = catalog.prepare("Magic harp").expect("in the catalog").expect("prepared");

    let library = library_without_magic();
    let mut engine = library.build().unwrap();
    let mut twin = library.build().unwrap();
    let before = state(&engine);
    let error = engine.adopt_prepared_instrument(&mut prepared).unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::SoundTemperamentUnknown);
    assert_eq!(field(&error, "path"), Value::from("tuning.temperament"));
    assert_eq!(field(&error, "name"), Value::from("magic"));
    assert_eq!(prepared.name(), "Magic harp", "the refused instrument stays prepared");
    assert_eq!(state(&engine), before);
    assert_eq!(rendered(&mut engine), rendered(&mut twin));
}

#[test]
fn a_prepared_sound_naming_a_body_the_component_lacks_is_refused_and_nothing_changes() {
    let full = Library::shipped().build().unwrap();
    let catalog = full.instrument_catalog();
    let mut prepared = catalog.prepare("Harpsichord").expect("in the catalog").expect("prepared");

    let library = library_without_harp();
    let mut engine = library.build().unwrap();
    let mut twin = library.build().unwrap();
    let before = state(&engine);
    let error = engine.adopt_prepared_instrument(&mut prepared).unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::SoundBodyUnknown);
    assert_eq!(field(&error, "path"), Value::from("body.model"));
    assert_eq!(field(&error, "name"), Value::from("HARP"));
    assert_eq!(prepared.name(), "Harpsichord", "the refused instrument stays prepared");
    assert_eq!(state(&engine), before);
    assert_eq!(rendered(&mut engine), rendered(&mut twin));
}
