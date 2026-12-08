// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! Reading a chord record: one chord as a source states it, written as a
//! JSON object, read into [`ChordEvidence`].
//!
//! The reader checks the fields in a fixed order and stops at the first that
//! cannot be read. A field that is absent or null is not stated. Two rules
//! of the record belong here: `analytical_root_sounded` that is not stated
//! means the analytical root sounds, and notes written as a value that states
//! nothing (false, zero, an empty text, list or object) are missing.

use crate::labels::NoteClassLabels;
use crate::normalize::{ChordEvidence, ChordRecord, Natural, OutOfScopeReason};
use serde_json::{Map, Value};

/// The suffix of a mode's name after its tonic's label (`Do-mode`).
pub const MODE_SUFFIX: &str = "-mode";

impl OutOfScopeReason {
    /// Every reason, in the order section 1.5 gives them.
    pub const ALL: [Self; 3] = [Self::LinearSonority, Self::VoicingAsIdentity, Self::NoteClassNamespace];

    /// The token a chord record writes the reason with.
    pub const fn token(self) -> &'static str {
        match self {
            Self::LinearSonority => "linear-sonority",
            Self::VoicingAsIdentity => "voicing-as-identity",
            Self::NoteClassNamespace => "note-class-namespace",
        }
    }
}

/// Why a chord record cannot be read. A variant with `value` carries the
/// field's value as the record wrote it.
#[derive(Debug, Clone, PartialEq)]
pub enum RecordError {
    /// The record states a tonic (`tonic_nGen`); a chord record states its mode instead.
    SourceTonicPresent,
    /// `out_of_scope_reason` is not one of the reasons' tokens.
    OutOfScopeReasonUnknown { value: Value },
    /// `mode` is not a natural's label in the pack followed by [`MODE_SUFFIX`].
    ModeUnknown { value: Value },
    /// `notes_nGen` is not stated.
    NotesMissing,
    /// `notes_nGen` is not a list of integers.
    NotesNotIntegers { value: Value },
    /// `bass_nGen` is not an integer.
    BassNotInteger { value: Value },
    /// `analytical_root_nGen` is not an integer.
    AnalyticalRootNotInteger { value: Value },
    /// `application_base_nGen` is not an integer.
    ApplicationBaseNotInteger { value: Value },
    /// `next_application_base_nGen` is not an integer.
    NextApplicationBaseNotInteger { value: Value },
    /// `next_bass_nGen` is not an integer.
    NextBassNotInteger { value: Value },
    /// `analytical_root_sounded` is not true or false.
    SoundedNotBoolean { value: Value },
    /// `shape_root` is not a natural's label in the pack.
    ShapeRootUnknown { value: Value },
    /// `borrowed_from_mode` is not a natural's label in the pack followed by [`MODE_SUFFIX`].
    BorrowedModeUnknown { value: Value },
}

fn natural_label(labels: &NoteClassLabels, value: &Value, suffix: &str) -> Option<Natural> {
    let text = value.as_str()?.strip_suffix(suffix)?;
    Natural::new(labels.note_class(text)?)
}

/// A value that states nothing: false, zero, an empty text, list or object.
fn states_nothing(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(value) => !value,
        Value::Number(number) => number.as_f64() == Some(0.0),
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
    }
}

/// Read a chord record whose labels are those of `labels`.
pub fn read_record(record: &Map<String, Value>, labels: &NoteClassLabels) -> Result<ChordEvidence, RecordError> {
    if record.contains_key("tonic_nGen") {
        return Err(RecordError::SourceTonicPresent);
    }
    let field = |key: &str| record.get(key).filter(|value| !value.is_null());
    if let Some(reason) = field("out_of_scope_reason") {
        return match OutOfScopeReason::ALL.into_iter().find(|known| reason.as_str() == Some(known.token())) {
            Some(reason) => Ok(ChordEvidence::StatedOutOfScope(reason)),
            None => Err(RecordError::OutOfScopeReasonUnknown { value: reason.clone() }),
        };
    }
    let mode = record.get("mode").cloned().unwrap_or(Value::Null);
    let mode_tonic = natural_label(labels, &mode, MODE_SUFFIX).ok_or(RecordError::ModeUnknown { value: mode })?;
    let notes = match field("notes_nGen") {
        None => return Err(RecordError::NotesMissing),
        Some(value) if states_nothing(value) => return Err(RecordError::NotesMissing),
        Some(value) => value
            .as_array()
            .and_then(|items| items.iter().map(Value::as_i64).collect::<Option<Vec<i64>>>())
            .ok_or_else(|| RecordError::NotesNotIntegers { value: value.clone() })?,
    };
    let optional_integer = |key: &str, error: fn(Value) -> RecordError| -> Result<Option<i64>, RecordError> {
        match field(key) {
            None => Ok(None),
            Some(value) => value.as_i64().map(Some).ok_or_else(|| error(value.clone())),
        }
    };
    let bass = optional_integer("bass_nGen", |value| RecordError::BassNotInteger { value })?;
    let analytical_root = optional_integer("analytical_root_nGen", |value| RecordError::AnalyticalRootNotInteger { value })?;
    let application_base =
        optional_integer("application_base_nGen", |value| RecordError::ApplicationBaseNotInteger { value })?;
    let next_application_base =
        optional_integer("next_application_base_nGen", |value| RecordError::NextApplicationBaseNotInteger { value })?;
    let next_bass = optional_integer("next_bass_nGen", |value| RecordError::NextBassNotInteger { value })?;
    let analytical_root_sounded = match record.get("analytical_root_sounded") {
        None => true,
        Some(Value::Bool(value)) => *value,
        Some(value) => return Err(RecordError::SoundedNotBoolean { value: value.clone() }),
    };
    let shape_root = match field("shape_root") {
        None => None,
        Some(value) => Some(
            natural_label(labels, value, "").ok_or_else(|| RecordError::ShapeRootUnknown { value: value.clone() })?,
        ),
    };
    let borrowed_from_mode = match field("borrowed_from_mode") {
        None => None,
        Some(value) => Some(
            natural_label(labels, value, MODE_SUFFIX)
                .ok_or_else(|| RecordError::BorrowedModeUnknown { value: value.clone() })?,
        ),
    };
    Ok(ChordEvidence::Chord(ChordRecord {
        notes,
        mode_tonic,
        bass,
        analytical_root,
        analytical_root_sounded,
        application_base,
        shape_root,
        borrowed_from_mode,
        next_application_base,
        next_bass,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::tests::canonical;
    use serde_json::json;

    fn read(record: Value) -> Result<ChordEvidence, RecordError> {
        read_record(record.as_object().unwrap(), &canonical())
    }

    #[test]
    fn an_unstated_sounded_flag_means_the_root_sounds() {
        let Ok(ChordEvidence::Chord(record)) = read(json!({"notes_nGen": [-2, 2, -1], "mode": "Do-mode"})) else {
            panic!("the record reads")
        };
        assert!(record.analytical_root_sounded);
        let Ok(ChordEvidence::Chord(record)) =
            read(json!({"notes_nGen": [-2, 2, -1], "mode": "Do-mode", "analytical_root_sounded": false}))
        else {
            panic!("the record reads")
        };
        assert!(!record.analytical_root_sounded);
    }

    #[test]
    fn notes_that_state_nothing_are_missing() {
        for notes in [json!(null), json!(false), json!(0), json!(""), json!([]), json!({})] {
            assert_eq!(read(json!({"notes_nGen": notes, "mode": "Do-mode"})), Err(RecordError::NotesMissing));
        }
        assert_eq!(
            read(json!({"notes_nGen": "Do", "mode": "Do-mode"})),
            Err(RecordError::NotesNotIntegers { value: json!("Do") })
        );
    }
}
