// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The MeloPresto Sound library as the audio host hands it over: one JSON text
//! holding the text of the temperament, body and MeloPresto Sound files
//! (`KERN-014`: content is loaded, not compiled in). The form is the one the
//! web binding takes (`sdk/README.md`, "Giving the web binding the sound
//! library"):
//!
//! `{"temperaments": [file text, ...], "bodies": [file text, ...],
//!   "sounds": [{"file_name": name, "text": file text}, ...]}`
//!
//! Each kind is in file-name order. The VST3 plug-in reads this text from
//! `Contents/Resources/melo_sound_library.json` inside its bundle; the
//! `melo_synth_library` tool writes that file from `Sounds/library/`, keeping
//! only syntonic sounds while retaining the other temperaments for stated tuning.
//! Presets carry their own rights metadata (`meta.rights`, LIC-004); see
//! `NOTICE.md` for the 2032 lineage.

use std::path::Path;

/// The file name of the library text inside the plug-in bundle's
/// `Contents/Resources/` folder.
pub const LIBRARY_FILE_NAME: &str = "melo_sound_library.json";

/// The files of one kind in `dir`, by file name, as `(file name, text)`.
fn read_kind(dir: &Path, suffix: &str) -> std::io::Result<Vec<(String, String)>> {
    let mut names = std::fs::read_dir(dir)?
        .map(|entry| entry.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.retain(|name| name.ends_with(suffix));
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let text = std::fs::read_to_string(dir.join(&name))?;
            Ok((name, text))
        })
        .collect()
}

/// Writes the library text from a library folder laid out like
/// `Sounds/library/` (`temperaments/*.temperament.json`, `bodies/*.body.json`,
/// `sounds/*.melosound`). Tests use the full library to check the adapter.
pub fn library_text_from_dir(library_dir: &Path) -> std::io::Result<String> {
    library_text_from_dir_with_temperament(library_dir, None)
}

/// Writes the library shipped by MeloPresto Synth and Jammer: every
/// temperament and body remains available for stated tuning, while only
/// syntonic MeloPresto Sounds are packaged as instrument choices.
pub fn syntonic_library_text_from_dir(library_dir: &Path) -> std::io::Result<String> {
    library_text_from_dir_with_temperament(library_dir, Some("syntonic"))
}

fn library_text_from_dir_with_temperament(
    library_dir: &Path,
    temperament: Option<&str>,
) -> std::io::Result<String> {
    let texts = |kind: &str, suffix: &str| -> std::io::Result<Vec<serde_json::Value>> {
        Ok(read_kind(&library_dir.join(kind), suffix)?
            .into_iter()
            .map(|(_, text)| serde_json::Value::String(text))
            .collect())
    };
    let temperaments = texts("temperaments", ".temperament.json")?;
    let bodies = texts("bodies", ".body.json")?;
    let chosen_sounds = read_kind(&library_dir.join("sounds"), ".melosound")?
        .into_iter()
        .filter_map(|(file_name, text)| {
            let sound = match melo_api::read_melo_sound_json_str(&text) {
                Ok(sound) => sound,
                Err(error) => {
                    return Some(Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("{file_name}: {error}"),
                    )))
                }
            };
            (temperament.is_none_or(|wanted| sound.tuning.temperament.eq_ignore_ascii_case(wanted)))
                .then_some(Ok((file_name, text)))
        })
        .collect::<std::io::Result<Vec<_>>>()?;
    let sounds = chosen_sounds
        .into_iter()
        .map(|(file_name, text)| {
            let mut sound = serde_json::Map::new();
            sound.insert("file_name".into(), file_name.into());
            sound.insert("text".into(), text.into());
            serde_json::Value::Object(sound)
        })
        .collect::<Vec<_>>();
    // Written by hand so the keys keep the web form's order.
    Ok(format!(
        "{{\"temperaments\":{},\"bodies\":{},\"sounds\":{}}}",
        serde_json::Value::Array(temperaments),
        serde_json::Value::Array(bodies),
        serde_json::Value::Array(sounds),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packaged_library_contains_only_syntonic_sounds() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
        let text = syntonic_library_text_from_dir(&dir).expect("packaged library reads");
        let library = melo_api::read_sound_library_text(&text).expect("packaged library parses");
        assert_eq!(library.sounds.len(), 19);
        for (_, sound_text) in &library.sounds {
            let sound = melo_api::read_melo_sound_json_str(sound_text).expect("sound parses");
            assert_eq!(sound.tuning.temperament, "syntonic", "{}", sound.meta.name);
        }
        assert!(library
            .sounds
            .iter()
            .any(|(_, text)| text.contains("\"name\": \"Pipes\"")));
    }

    #[test]
    fn library_text_round_trips_and_bad_text_is_refused() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
        let text = library_text_from_dir(&dir).expect("Sounds/library reads");
        let library =
            melo_api::read_sound_library_text(&text).expect("the written text reads back");
        assert_eq!(library.temperaments.len(), 6);
        assert_eq!(library.bodies.len(), 37);
        assert_eq!(library.sounds.len(), 30);
        assert_eq!(library.sounds[0].0, "astra-lute.melosound");
        assert!(melo_api::read_sound_library_text("not json").is_err());
        assert!(melo_api::read_sound_library_text("{\"temperaments\":[],\"bodies\":[]}").is_err());
        assert!(melo_api::read_sound_library_text(
            "{\"temperaments\":[],\"bodies\":[],\"sounds\":[{\"text\":\"{}\"}]}"
        )
        .is_err());
    }
}
