// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! The note-class label table a caller supplies for chord names.
//!
//! `melo-chord` holds no syllable text. A chord name is a structure over note
//! classes, degrees and intervals; the caller hands this crate a table that
//! gives each of the 35 note classes one label and reads a label back. The
//! table is refused for chord names when its labels cannot be told apart
//! inside a chord name.

use melo_note_class::{NoteClass, MAX_NGEN, MIN_NGEN};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The signs the chord-name grammar uses for its own structure: the silent
/// root, the analytical root, the application, the tail, the tail separator,
/// the bass, the documented-unknown name and the obsolete silent-root sign.
pub const GRAMMAR_SIGNS: [char; 8] = ['!', '@', ':', '+', ',', '/', '?', '~'];

/// One label for each of the 35 note classes, and the way back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteClassLabels {
    by_class: Vec<String>,
    by_label: BTreeMap<String, NoteClass>,
}

/// Why a label table cannot write and read chord names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelTableError {
    /// The table gives no label for the note class at `n_gen`.
    MissingClass { n_gen: i32 },
    /// The table gives the note class at `n_gen` twice.
    RepeatedClass { n_gen: i32 },
    /// The label of the note class at `n_gen` is empty.
    EmptyLabel { n_gen: i32 },
    /// Two note classes share one label.
    SharedLabel { label: String, n_gens: [i32; 2] },
    /// A label contains one of the grammar's own signs, or white space.
    LabelContainsSign { n_gen: i32, label: String, sign: char },
    /// A label ends with a digit, so a numeral written after it would merge with it.
    LabelEndsWithDigit { n_gen: i32, label: String },
    /// Labels written one after another, as a documented-unknown name writes
    /// them, can be read in two ways: `label` is a label that is also what is
    /// left over after one reading.
    ConcatenationAmbiguous { label: String },
}

impl fmt::Display for LabelTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingClass { n_gen } => write!(f, "the label table gives no label for nGen {n_gen}"),
            Self::RepeatedClass { n_gen } => write!(f, "the label table gives nGen {n_gen} twice"),
            Self::EmptyLabel { n_gen } => write!(f, "the label of nGen {n_gen} is empty"),
            Self::SharedLabel { label, n_gens } => {
                write!(f, "nGen {} and nGen {} share the label {label:?}", n_gens[0], n_gens[1])
            }
            Self::LabelContainsSign { n_gen, label, sign } => {
                write!(f, "the label {label:?} of nGen {n_gen} contains {sign:?}, a sign of the chord-name grammar")
            }
            Self::LabelEndsWithDigit { n_gen, label } => {
                write!(f, "the label {label:?} of nGen {n_gen} ends with a digit, so a numeral after it would merge with it")
            }
            Self::ConcatenationAmbiguous { label } => {
                write!(f, "labels written one after another can be read in two ways (through {label:?})")
            }
        }
    }
}

impl std::error::Error for LabelTableError {}

fn index(note_class: NoteClass) -> usize {
    (note_class.nGen() - MIN_NGEN) as usize
}

impl NoteClassLabels {
    /// Build the table from one `(note class, label)` entry per note class,
    /// refusing a table whose labels cannot be told apart inside a chord name.
    pub fn new(entries: impl IntoIterator<Item = (NoteClass, String)>) -> Result<Self, LabelTableError> {
        let count = (MAX_NGEN - MIN_NGEN + 1) as usize;
        let mut by_class: Vec<Option<String>> = vec![None; count];
        for (note_class, label) in entries {
            let slot = &mut by_class[index(note_class)];
            if slot.is_some() {
                return Err(LabelTableError::RepeatedClass { n_gen: note_class.nGen() });
            }
            *slot = Some(label);
        }
        let mut labels = Vec::with_capacity(count);
        let mut by_label = BTreeMap::new();
        for (offset, label) in by_class.into_iter().enumerate() {
            let n_gen = MIN_NGEN + offset as i32;
            let label = label.ok_or(LabelTableError::MissingClass { n_gen })?;
            if label.is_empty() {
                return Err(LabelTableError::EmptyLabel { n_gen });
            }
            if let Some(sign) = label.chars().find(|c| GRAMMAR_SIGNS.contains(c) || c.is_whitespace()) {
                return Err(LabelTableError::LabelContainsSign { n_gen, label, sign });
            }
            if label.chars().last().is_some_and(|c| c.is_ascii_digit()) {
                return Err(LabelTableError::LabelEndsWithDigit { n_gen, label });
            }
            let note_class = NoteClass::from_nGen(n_gen).expect("the table spans the note-class range");
            if let Some(other) = by_label.insert(label.clone(), note_class) {
                return Err(LabelTableError::SharedLabel { label, n_gens: [other.nGen(), n_gen] });
            }
            labels.push(label);
        }
        if let Some(label) = concatenation_ambiguity(&labels) {
            return Err(LabelTableError::ConcatenationAmbiguous { label });
        }
        Ok(Self { by_class: labels, by_label })
    }

    /// The label of a note class.
    pub fn label(&self, note_class: NoteClass) -> &str {
        &self.by_class[index(note_class)]
    }

    /// The note class a label names.
    pub fn note_class(&self, label: &str) -> Option<NoteClass> {
        self.by_label.get(label).copied()
    }

    /// Every label, in nGen order.
    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.by_class.iter().map(String::as_str)
    }

    /// Whether some label contains `sign`.
    pub(crate) fn any_label_contains(&self, sign: char) -> bool {
        self.by_class.iter().any(|label| label.contains(sign))
    }

    /// Every way to read `text` as labels written one after another. The
    /// table is uniquely decodable, so there is at most one; the search stops
    /// at two all the same.
    pub(crate) fn split_concatenation(&self, text: &str) -> Option<Vec<NoteClass>> {
        fn walk(table: &NoteClassLabels, rest: &str, path: &mut Vec<NoteClass>, found: &mut Vec<Vec<NoteClass>>) {
            if found.len() > 1 {
                return;
            }
            if rest.is_empty() {
                found.push(path.clone());
                return;
            }
            for (label, note_class) in &table.by_label {
                if let Some(after) = rest.strip_prefix(label.as_str()) {
                    path.push(*note_class);
                    walk(table, after, path, found);
                    path.pop();
                }
            }
        }
        let mut found = Vec::new();
        walk(self, text, &mut Vec::new(), &mut found);
        if found.len() == 1 {
            found.pop()
        } else {
            None
        }
    }
}

/// The Sardinas-Patterson test: whether some text can be split into labels
/// in two ways. Returns a label reached by a dangling suffix when it can.
fn concatenation_ambiguity(labels: &[String]) -> Option<String> {
    let codes: BTreeSet<&str> = labels.iter().map(String::as_str).collect();
    let mut current: BTreeSet<String> = BTreeSet::new();
    for a in &codes {
        for b in &codes {
            if a != b {
                if let Some(rest) = b.strip_prefix(a) {
                    current.insert(rest.to_string());
                }
            }
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while !current.is_empty() {
        if let Some(label) = current.iter().find(|suffix| codes.contains(suffix.as_str())) {
            return Some(label.clone());
        }
        let mut next = BTreeSet::new();
        for suffix in &current {
            for code in &codes {
                if let Some(rest) = code.strip_prefix(suffix.as_str()) {
                    if !rest.is_empty() {
                        next.insert(rest.to_string());
                    }
                }
                if let Some(rest) = suffix.strip_prefix(code) {
                    if !rest.is_empty() {
                        next.insert(rest.to_string());
                    }
                }
            }
        }
        next.retain(|suffix| !seen.contains(suffix));
        seen.extend(next.iter().cloned());
        current = next;
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use melo_note_class::CanonicalNoteClassName;

    /// The canonical solfa names of `melo-note-class`, as a test's label table.
    pub(crate) fn canonical() -> NoteClassLabels {
        NoteClassLabels::new(
            CanonicalNoteClassName::ALL.iter().map(|name| (name.note_class(), name.as_str().to_string())),
        )
        .expect("canonical solfa names chord names")
    }

    fn with(replace: &[(i32, &str)]) -> Result<NoteClassLabels, LabelTableError> {
        NoteClassLabels::new(CanonicalNoteClassName::ALL.iter().map(|name| {
            let label = replace
                .iter()
                .find(|(n_gen, _)| *n_gen == name.nGen())
                .map(|(_, label)| label.to_string())
                .unwrap_or_else(|| name.as_str().to_string());
            (name.note_class(), label)
        }))
    }

    #[test]
    fn canonical_labels_read_back() {
        let table = canonical();
        assert_eq!(table.label(NoteClass::from_nGen(0).unwrap()), "Re");
        assert_eq!(table.note_class("Tw").map(NoteClass::nGen), Some(17));
        assert_eq!(table.split_concatenation("DoMuSo").map(|v| v.len()), Some(3));
    }

    #[test]
    fn indistinguishable_tables_are_refused() {
        assert!(matches!(with(&[(0, "Do")]), Err(LabelTableError::SharedLabel { .. })));
        assert!(matches!(with(&[(0, "R+")]), Err(LabelTableError::LabelContainsSign { sign: '+', .. })));
        assert!(matches!(with(&[(0, "R 1")]), Err(LabelTableError::LabelContainsSign { sign: ' ', .. })));
        assert!(matches!(with(&[(0, "♭2")]), Err(LabelTableError::LabelEndsWithDigit { .. })));
        assert!(matches!(with(&[(0, "")]), Err(LabelTableError::EmptyLabel { .. })));
        // "I" + "VI" and "IV" + "I" spell the same text.
        assert!(matches!(
            with(&[(-2, "I"), (1, "VI"), (-3, "IV")]),
            Err(LabelTableError::ConcatenationAmbiguous { .. })
        ));
        // A label that is a prefix of another is not by itself ambiguous.
        assert!(with(&[(-2, "Do"), (-9, "Do♭")]).is_ok());
    }
}
