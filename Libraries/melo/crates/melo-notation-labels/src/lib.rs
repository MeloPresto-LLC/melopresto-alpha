//! SDK/adoption note-label packs.
//!
//! This crate owns localized and tradition-specific display labels. The musical
//! identity remains `CanonicalNoteClassName` in the Kernel.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub use melo_theory::{
    AccidentalKind, CanonicalNoteClassName, Note, NoteClass, OctaveNumber, OctaveOverflow,
    NOTE_CLASS_NAMES_CONTRACT,
};
use serde::{Deserialize, Serialize};

mod pronunciation;

pub use pronunciation::{
    builtin_pronunciation_profile, builtin_pronunciation_profile_ids, pronunciation_for_n_gen,
    validate_pronunciation_profile, PronunciationEntry, PronunciationError, PronunciationProfile,
};

/// Structured note label identity: note class plus MeloPresto octave number.
///
/// Rendering this as text is locale-dependent; the identity itself is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoteName {
    pub note_class: NoteClass,
    pub octave: OctaveNumber,
}

impl NoteName {
    pub const fn new(note_class: NoteClass, octave: OctaveNumber) -> Self {
        Self { note_class, octave }
    }

    pub fn from_note(note: Note) -> Result<Self, OctaveOverflow> {
        Ok(Self {
            note_class: note.note_class(),
            octave: note.octave_number()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackRights {
    pub copyright: String,
    pub license: String,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NoteLabelPack {
    pub schema: String,
    pub id: String,
    pub display_name: String,
    pub tradition: String,
    pub description: String,
    pub language: String,
    pub script: String,
    pub direction: String,
    pub canonical_basis: String,
    pub pitch_model: String,
    pub labels: BTreeMap<String, String>,
    pub source_notes: Vec<String>,
    pub rights: PackRights,
    #[serde(default)]
    pub review_status: Option<String>,
    #[serde(default)]
    pub provenance: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteLabelError {
    UnknownPack(String),
    InvalidPack {
        id: String,
        reason: String,
    },
    InvalidJson {
        id: String,
        reason: String,
    },
    MissingLabel {
        id: String,
        name: CanonicalNoteClassName,
    },
}

impl fmt::Display for NoteLabelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPack(id) => write!(f, "unknown note-label pack: {id}"),
            Self::InvalidPack { id, reason } => write!(f, "invalid note-label pack {id}: {reason}"),
            Self::InvalidJson { id, reason } => {
                write!(f, "invalid note-label pack JSON {id}: {reason}")
            }
            Self::MissingLabel { id, name } => write!(f, "note-label pack {id} is missing {name}"),
        }
    }
}

impl std::error::Error for NoteLabelError {}

struct BuiltinPack {
    id: &'static str,
    json: &'static str,
}

const BUILTIN_PACKS: &[BuiltinPack] = &[
    BuiltinPack {
        id: "melo-canonical-solfa",
        json: include_str!(
            "../../../../../sdk/notation/note-labels/packs/melo-canonical-solfa.json"
        ),
    },
    BuiltinPack {
        id: "western-letter",
        json: include_str!("../../../../../sdk/notation/note-labels/packs/western-letter.json"),
    },
    BuiltinPack {
        id: "sargam-current",
        json: include_str!("../../../../../sdk/notation/note-labels/packs/sargam-current.json"),
    },
    BuiltinPack {
        id: "french-solfege-current",
        json: include_str!(
            "../../../../../sdk/notation/note-labels/packs/french-solfege-current.json"
        ),
    },
    BuiltinPack {
        id: "jianpu-numeric",
        json: include_str!("../../../../../sdk/notation/note-labels/packs/jianpu-numeric.json"),
    },
    BuiltinPack {
        id: "scale-degree-caret",
        json: include_str!("../../../../../sdk/notation/note-labels/packs/scale-degree-caret.json"),
    },
    BuiltinPack {
        id: "roman-stufen",
        json: include_str!("../../../../../sdk/notation/note-labels/packs/roman-stufen.json"),
    },
    BuiltinPack {
        id: "hindustani-sargam-provisional",
        json: include_str!(
            "../../../../../sdk/notation/note-labels/packs/hindustani-sargam-provisional.json"
        ),
    },
    BuiltinPack {
        id: "carnatic-sargam-provisional",
        json: include_str!(
            "../../../../../sdk/notation/note-labels/packs/carnatic-sargam-provisional.json"
        ),
    },
    BuiltinPack {
        id: "byzantine-parallage-provisional",
        json: include_str!(
            "../../../../../sdk/notation/note-labels/packs/byzantine-parallage-provisional.json"
        ),
    },
    BuiltinPack {
        id: "chinese-gongche-provisional",
        json: include_str!(
            "../../../../../sdk/notation/note-labels/packs/chinese-gongche-provisional.json"
        ),
    },
    BuiltinPack {
        id: "jale-german",
        json: include_str!("../../../../../sdk/notation/note-labels/packs/jale-german.json"),
    },
    BuiltinPack {
        id: "slendro",
        json: include_str!("../../../../../sdk/notation/note-labels/packs/slendro.json"),
    },
];

fn parse_pack(builtin: &BuiltinPack) -> Result<NoteLabelPack, NoteLabelError> {
    let pack: NoteLabelPack =
        serde_json::from_str(builtin.json).map_err(|error| NoteLabelError::InvalidJson {
            id: builtin.id.to_string(),
            reason: error.to_string(),
        })?;
    validate_pack(&pack)?;
    if pack.id != builtin.id {
        return Err(NoteLabelError::InvalidPack {
            id: builtin.id.to_string(),
            reason: format!("embedded id is {}", pack.id),
        });
    }
    Ok(pack)
}

pub fn builtin_pack_ids() -> Vec<&'static str> {
    BUILTIN_PACKS.iter().map(|pack| pack.id).collect()
}

pub fn builtin_pack(id: &str) -> Result<NoteLabelPack, NoteLabelError> {
    let builtin = BUILTIN_PACKS
        .iter()
        .find(|pack| pack.id == id)
        .ok_or_else(|| NoteLabelError::UnknownPack(id.to_string()))?;
    parse_pack(builtin)
}

pub fn display_label(
    name: CanonicalNoteClassName,
    pack_id: &str,
) -> Result<String, NoteLabelError> {
    let pack = builtin_pack(pack_id)?;
    pack.labels
        .get(name.as_str())
        .cloned()
        .ok_or(NoteLabelError::MissingLabel { id: pack.id, name })
}

pub fn display_note_class(note_class: NoteClass, pack_id: &str) -> Result<String, NoteLabelError> {
    display_label(note_class.canonical_name(), pack_id)
}

/// The true minus sign (U+2212) of a negative octave number.
pub const OCTAVE_MINUS_SIGN: char = '\u{2212}';

/// The subscript minus sign (U+208B) of a negative octave number.
pub const OCTAVE_SUBSCRIPT_MINUS_SIGN: char = '\u{208B}';

/// An octave number as full-size text: decimal digits, with the true minus
/// sign (U+2212) before a negative number, never a hyphen.
///
/// This is the text for a renderer that sets its own subscript (an SVG
/// `tspan`, an HTML `sub`). A renderer of plain text uses
/// [`octave_number_subscript`].
pub fn octave_number_text(octave: OctaveNumber) -> String {
    let value = octave.as_i32();
    let digits = value.unsigned_abs().to_string();
    if value < 0 {
        format!("{OCTAVE_MINUS_SIGN}{digits}")
    } else {
        digits
    }
}

/// An octave number as subscript text: the subscript digits U+2080 to U+2089,
/// with the subscript minus sign (U+208B) before a negative number.
pub fn octave_number_subscript(octave: OctaveNumber) -> String {
    octave_number_text(octave)
        .chars()
        .map(|c| match c {
            OCTAVE_MINUS_SIGN => OCTAVE_SUBSCRIPT_MINUS_SIGN,
            digit => char::from_u32(0x2080 + digit.to_digit(10).expect("decimal digit"))
                .expect("subscript digit"),
        })
        .collect()
}

/// A note name as display text: the pack's label for the note class, followed
/// by the octave number as a subscript (`Re₀`, `Fa₋₂`).
pub fn display_note_name(note_name: NoteName, pack_id: &str) -> Result<String, NoteLabelError> {
    Ok(format!(
        "{}{}",
        display_note_class(note_name.note_class, pack_id)?,
        octave_number_subscript(note_name.octave)
    ))
}

fn has_exact_canonical_keys<'a>(keys: impl Iterator<Item = &'a str>) -> bool {
    let expected: BTreeSet<_> = CanonicalNoteClassName::ALL
        .iter()
        .map(|name| name.as_str())
        .collect();
    let actual: BTreeSet<_> = keys.collect();
    actual == expected
}

pub fn validate_pack(pack: &NoteLabelPack) -> Result<(), NoteLabelError> {
    if pack.schema != "note-label-pack/31NoteClassNames" {
        return invalid(pack, "schema must be note-label-pack/31NoteClassNames");
    }
    if pack.canonical_basis != NOTE_CLASS_NAMES_CONTRACT {
        return invalid(
            pack,
            "canonical_basis must be the Kernel's 31NoteClassNames contract",
        );
    }
    if pack.pitch_model != "relative-movable" {
        return invalid(pack, "pitch_model must be relative-movable");
    }

    if !has_exact_canonical_keys(pack.labels.keys().map(String::as_str)) {
        return invalid(pack, "labels must contain exactly the 35 canonical keys");
    }
    let unique_values: BTreeSet<_> = pack.labels.values().map(String::as_str).collect();
    if unique_values.len() != pack.labels.len() {
        return invalid(pack, "display labels must be one-to-one");
    }
    if !pack
        .labels
        .contains_key(CanonicalNoteClassName::Fu.as_str())
        || !pack
            .labels
            .contains_key(CanonicalNoteClassName::Tw.as_str())
    {
        return invalid(pack, "nGen=-17 and nGen=+17 must be keyed by Fu and Tw");
    }
    Ok(())
}

fn invalid<T>(pack: &NoteLabelPack, reason: &str) -> Result<T, NoteLabelError> {
    Err(NoteLabelError::InvalidPack {
        id: pack.id.clone(),
        reason: reason.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../")
            .canonicalize()
            .expect("repo root")
    }

    #[test]
    fn all_builtin_packs_validate() {
        for id in builtin_pack_ids() {
            let pack = builtin_pack(id).expect(id);
            assert_eq!(pack.schema, "note-label-pack/31NoteClassNames", "{id}");
            assert_eq!(pack.canonical_basis, "31NoteClassNames", "{id}");
            assert_eq!(pack.labels.len(), 35, "{id}");
        }
    }

    #[test]
    fn every_active_pack_file_is_embedded() {
        let pack_dir = root().join("sdk/notation/note-labels/packs");
        let mut file_ids = std::fs::read_dir(pack_dir)
            .expect("pack dir")
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                (path.extension().and_then(|ext| ext.to_str()) == Some("json"))
                    .then(|| path.file_stem()?.to_str().map(str::to_owned))
                    .flatten()
            })
            .collect::<Vec<_>>();
        let mut embedded_ids = builtin_pack_ids()
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        file_ids.sort();
        embedded_ids.sort();
        assert_eq!(embedded_ids, file_ids);
    }

    #[test]
    fn four_current_packs_match_golden_fixtures() {
        let expected = [
            (
                "melo-canonical-solfa",
                [
                    "Fu", "Du", "Su", "Ru", "Lu", "Mu", "Tu", "Fe", "De", "Se", "Ra", "Le", "Me",
                    "Te", "Fa", "Do", "So", "Re", "La", "Mi", "Ti", "Fi", "Di", "Si", "Ri", "Li",
                    "My", "Ty", "Fy", "Dy", "Sy", "Ry", "Ly", "Mw", "Tw",
                ],
            ),
            (
                "western-letter",
                [
                    "F♭♭", "C♭♭", "G♭♭", "D♭♭", "A♭♭", "E♭♭", "B♭♭", "F♭", "C♭", "G♭", "D♭", "A♭",
                    "E♭", "B♭", "F", "C", "G", "D", "A", "E", "B", "F♯", "C♯", "G♯", "D♯", "A♯",
                    "E♯", "B♯", "F♯♯", "C♯♯", "G♯♯", "D♯♯", "A♯♯", "E♯♯", "B♯♯",
                ],
            ),
            (
                "sargam-current",
                [
                    "Ma↓↓",
                    "Sa↓↓",
                    "Pa↓↓",
                    "Re↓↓",
                    "Dha↓↓",
                    "Ga↓↓",
                    "Ni↓↓",
                    "Ma↓",
                    "Sa↓",
                    "Pa↓",
                    "Re↓",
                    "Dha↓",
                    "Ga↓",
                    "Ni↓",
                    "Ma",
                    "Sa",
                    "Pa",
                    "Re",
                    "Dha",
                    "Ga",
                    "Ni",
                    "Ma↑",
                    "Sa↑",
                    "Pa↑",
                    "Re↑",
                    "Dha↑",
                    "Ga↑",
                    "Ni↑",
                    "Ma↑↑",
                    "Sa↑↑",
                    "Pa↑↑",
                    "Re↑↑",
                    "Dha↑↑",
                    "Ga↑↑",
                    "Ni↑↑",
                ],
            ),
            (
                "french-solfege-current",
                [
                    "Fa♭♭",
                    "Do♭♭",
                    "Sol♭♭",
                    "Re♭♭",
                    "La♭♭",
                    "Mi♭♭",
                    "Si♭♭",
                    "Fa♭",
                    "Do♭",
                    "Sol♭",
                    "Re♭",
                    "La♭",
                    "Mi♭",
                    "Si♭",
                    "Fa",
                    "Do",
                    "Sol",
                    "Re",
                    "La",
                    "Mi",
                    "Si",
                    "Fa♯",
                    "Do♯",
                    "Sol♯",
                    "Re♯",
                    "La♯",
                    "Mi♯",
                    "Si♯",
                    "Fa♯♯",
                    "Do♯♯",
                    "Sol♯♯",
                    "Re♯♯",
                    "La♯♯",
                    "Mi♯♯",
                    "Si♯♯",
                ],
            ),
        ];

        for (id, labels) in expected {
            let rendered = CanonicalNoteClassName::ALL
                .iter()
                .map(|name| display_label(*name, id).expect(id))
                .collect::<Vec<_>>();
            assert_eq!(rendered, labels, "{id}");
        }
    }

    #[test]
    fn slendro_pack_renames_five_solfa_names_and_la_double_flat() {
        // Owner request 2026-11-27: every canonical label, except that Do Re
        // Mi So La take the Indonesian slendro number names Ji Ro Lu Ma Nem;
        // La double-flat (canonical Lu) becomes Lo so that Lu names Mi alone
        // (owner answer 4a).
        let renamed = [
            (CanonicalNoteClassName::Do, "Ji"),
            (CanonicalNoteClassName::Re, "Ro"),
            (CanonicalNoteClassName::Mi, "Lu"),
            (CanonicalNoteClassName::So, "Ma"),
            (CanonicalNoteClassName::La, "Nem"),
            (CanonicalNoteClassName::Lu, "Lo"),
        ];
        for name in CanonicalNoteClassName::ALL {
            let expected = renamed
                .iter()
                .find(|(renamed, _)| *renamed == name)
                .map_or(name.as_str(), |(_, label)| label);
            assert_eq!(display_label(name, "slendro").unwrap(), expected, "{name}");
        }
        assert_eq!(builtin_pack("slendro").unwrap().display_name, "Slendro");
    }

    #[test]
    fn canonical_pack_renders_canonical_strings() {
        for name in CanonicalNoteClassName::ALL {
            assert_eq!(
                display_label(name, "melo-canonical-solfa").unwrap(),
                name.as_str()
            );
        }
    }

    #[test]
    fn invalid_pack_id_fails_clearly() {
        assert!(matches!(
            builtin_pack("missing"),
            Err(NoteLabelError::UnknownPack(id)) if id == "missing"
        ));
    }

    #[test]
    fn note_name_renders_through_pack() {
        let note_name = NoteName::new(
            CanonicalNoteClassName::Re.note_class(),
            OctaveNumber::new(0),
        );
        assert_eq!(
            display_note_name(note_name, "melo-canonical-solfa").unwrap(),
            "Re\u{2080}"
        );
    }

    #[test]
    fn octave_number_is_a_subscript_with_a_true_minus_sign() {
        let label = |name: CanonicalNoteClassName, octave: i32| {
            display_note_name(
                NoteName::new(name.note_class(), OctaveNumber::new(octave)),
                "melo-canonical-solfa",
            )
            .unwrap()
        };
        assert_eq!(label(CanonicalNoteClassName::Do, 1), "Do\u{2081}");
        assert_eq!(label(CanonicalNoteClassName::Fa, -2), "Fa\u{208B}\u{2082}");
        assert_eq!(label(CanonicalNoteClassName::Ti, 10), "Ti\u{2081}\u{2080}");
        for octave in [-12, -2, -1, 0, 1, 9, 10, 123, i32::MIN, i32::MAX] {
            let subscript = octave_number_subscript(OctaveNumber::new(octave));
            let plain = octave_number_text(OctaveNumber::new(octave));
            assert!(
                !subscript.contains('-') && !plain.contains('-'),
                "octave {octave} is written with a hyphen"
            );
            assert!(
                !subscript.chars().any(|c| c.is_ascii_digit()),
                "octave {octave} has a full-size digit in its subscript form"
            );
            assert_eq!(plain.starts_with('\u{2212}'), octave < 0);
            assert_eq!(subscript.starts_with('\u{208B}'), octave < 0);
            assert_eq!(
                plain.trim_start_matches('\u{2212}'),
                octave.unsigned_abs().to_string()
            );
            assert_eq!(subscript.chars().count(), plain.chars().count());
        }
    }
}
