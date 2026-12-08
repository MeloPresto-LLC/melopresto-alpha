// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The MeloPresto Sound library as the MeloPresto Jammer app hands it to this
//! engine at start-up (`KERN-014`: content is loaded, not compiled in). The app
//! ships the library as the APK (Android application package) asset
//! `melo_sound_library.json`, which its Gradle build writes from
//! `Sounds/library/` with the `melo_synth_library` program of
//! `melo-synth-bridge`. The text has the form the web binding takes
//! (`sdk/README.md`, "Giving the web binding the sound library"):
//!
//! `{"temperaments": [file text, ...], "bodies": [file text, ...],
//!   "sounds": [{"file_name": name, "text": file text}, ...]}`
//!
//! The engine reads the text for facts alone: the temperaments a stated
//! tuning state may belong to, and the tuning of the MeloPresto Sound that
//! free play starts in. It makes no sound from it; the synthesizer that
//! plays (MeloPresto Synth, in its own process) reads its own copy.

// The JNI entry point that reads the text exists only on Android.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

/// The three lists `melo-api` read from the library text the app handed over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JammerLibrary {
    lists: melo_api::SoundLibraryTextDto,
}

impl JammerLibrary {
    /// Reads the library text through `melo-api`; refuses text that is not in
    /// the form above.
    pub(crate) fn parse(library_json: &str) -> Result<Self, String> {
        let lists = melo_api::read_sound_library_text(library_json)?;
        Ok(Self { lists })
    }

    /// The text of every temperament file, in file-name order.
    pub(crate) fn temperament_texts(&self) -> &[String] {
        &self.lists.temperaments
    }

    /// The text of every MeloPresto Sound file, in file-name order.
    pub(crate) fn sound_texts(&self) -> impl Iterator<Item = &str> {
        self.lists.sounds.iter().map(|(_, text)| text.as_str())
    }
}

/// The library text the app ships, written from `Sounds/library/` the way the
/// `melo_synth_library` program writes it, for this crate's tests.
#[cfg(test)]
pub(crate) fn test_library_text() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
        let kind = |folder: &str, suffix: &str| -> Vec<(String, String)> {
            let mut names = std::fs::read_dir(dir.join(folder))
                .expect("library folder")
                .map(|entry| entry.expect("library entry").file_name().to_string_lossy().into_owned())
                .filter(|name| name.ends_with(suffix))
                .collect::<Vec<_>>();
            names.sort();
            names
                .into_iter()
                .map(|name| {
                    let text = std::fs::read_to_string(dir.join(folder).join(&name)).expect("library file");
                    (name, text)
                })
                .collect()
        };
        let texts = |list: Vec<(String, String)>| {
            serde_json::Value::Array(list.into_iter().map(|(_, text)| text.into()).collect())
        };
        let sounds = kind("sounds", ".melosound")
            .into_iter()
            .map(|(file_name, text)| serde_json::json!({"file_name": file_name, "text": text}))
            .collect::<Vec<_>>();
        serde_json::json!({
            "temperaments": texts(kind("temperaments", ".temperament.json")),
            "bodies": texts(kind("bodies", ".body.json")),
            "sounds": sounds,
        })
        .to_string()
    })
}

/// The library of [`test_library_text`], read as the engine reads it.
#[cfg(test)]
pub(crate) fn test_library() -> &'static JammerLibrary {
    static LIBRARY: std::sync::OnceLock<JammerLibrary> = std::sync::OnceLock::new();
    LIBRARY.get_or_init(|| JammerLibrary::parse(test_library_text()).expect("the library text reads"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_text_reads_and_bad_text_is_refused() {
        let library = test_library();
        assert_eq!(library.lists.temperaments.len(), 6);
        assert_eq!(library.lists.bodies.len(), 37);
        assert_eq!(library.lists.sounds.len(), 30);
        assert!(JammerLibrary::parse("not json").is_err());
        assert!(JammerLibrary::parse("{\"temperaments\":[],\"bodies\":[]}").is_err());
        assert!(JammerLibrary::parse(
            "{\"temperaments\":[],\"bodies\":[],\"sounds\":[{\"text\":\"{}\"}]}"
        )
        .is_err());
    }
}
