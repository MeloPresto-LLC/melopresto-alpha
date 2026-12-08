// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! From a chord name to the notes it denotes.
//!
//! The shape is built in the shape root's frame and carried as one unit onto
//! the application base (section 1.2 rule 4). The analytical root never adds
//! a member: `@` records an interpretation. No arithmetic here folds by
//! twelve; a note that leaves the 35 note classes is refused.

use crate::chord_name::{Adjunct, ChordName, ChordNameError, FunctionalName, Shape};
use crate::diatonic::{self, NamingField};
use crate::IntervalStack;
use melo_intervals::Interval;
use melo_note::Note;
use melo_note_class::NoteClass;
use std::fmt;

/// The notes a chord name denotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordNotes {
    /// The construction's notes in written order: the stack, then the tail,
    /// carried onto the application base; a documented-unknown name's list as written.
    pub stack: Vec<NoteClass>,
    /// The sounding note classes in enumerative order: by generic degree
    /// above the application base, never by pitch (a documented-unknown
    /// name's list as written).
    pub sounding: Vec<NoteClass>,
    /// The lowest-sounding note class.
    pub bass: NoteClass,
    /// Whether the bass is a member of the construction (an inversion) or
    /// sounds beneath a chord that does not contain it (a pedal or foreign bass).
    pub bass_is_member: bool,
}

/// Why a name that the grammar reads denotes no notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChordNotesError {
    /// The structure breaks the grammar.
    Name(ChordNameError),
    /// The tail names a note the stack or an earlier tail element carries.
    TailRepeatsNote { n_gen: i32 },
    /// Carrying the shape onto the application base leaves the 35 note
    /// classes; `n_gen` is where the note would land.
    OutsideField { n_gen: i32 },
    /// The analytical root is marked silent but the construction sounds it.
    SilentRootSounds { n_gen: i32 },
}

impl fmt::Display for ChordNotesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(error) => error.fmt(f),
            Self::TailRepeatsNote { n_gen } => write!(f, "the tail repeats the note at nGen {n_gen}"),
            Self::OutsideField { n_gen } => write!(f, "the construction reaches nGen {n_gen}, outside the 35 note classes"),
            Self::SilentRootSounds { n_gen } => {
                write!(f, "the analytical root at nGen {n_gen} is marked silent but the construction sounds it")
            }
        }
    }
}

impl std::error::Error for ChordNotesError {}

impl From<ChordNameError> for ChordNotesError {
    fn from(error: ChordNameError) -> Self {
        Self::Name(error)
    }
}

fn class(n_gen: i32) -> NoteClass {
    NoteClass::from_nGen(n_gen).expect("checked against the field")
}

/// The construction's notes in the sounding frame, written order.
fn construction(name: &FunctionalName) -> Result<Vec<i32>, ChordNotesError> {
    let base = name.base().nGen();
    let notes: Vec<i32> = match &name.shape {
        Shape::Tertian { shape_root, numeral, tail } => {
            let root = shape_root.nGen();
            let mut frame = diatonic::canonical_stack(root, numeral.unwrap_or(1));
            for adjunct in tail {
                let note = match adjunct {
                    Adjunct::Degree(degree) => diatonic::degree_n_gen(root, u32::from(*degree)),
                    Adjunct::Interval(interval) => root + interval.vector().nGen,
                };
                if frame.contains(&note) {
                    return Err(ChordNotesError::TailRepeatsNote { n_gen: note });
                }
                frame.push(note);
            }
            frame.into_iter().map(|note| note + base - root).collect()
        }
        Shape::Symmetric { interval, count } => {
            let stack = IntervalStack::new(vec![Interval::named(interval.name()); *count as usize]);
            let start = Note::from_lattice(0, base).map_err(|error| ChordNotesError::OutsideField { n_gen: error.nGen })?;
            stack
                .apply(start)
                .map_err(|error| ChordNotesError::OutsideField { n_gen: error.nGen })?
                .into_iter()
                .map(|note| note.point().nGen)
                .collect()
        }
    };
    if let Some(note) = notes.iter().find(|note| !NamingField::Whole.contains(**note)) {
        return Err(ChordNotesError::OutsideField { n_gen: *note });
    }
    Ok(notes)
}

/// Order note classes by generic degree above `base`, then by nGen.
pub(crate) fn enumerative_order(notes: &mut [i32], base: i32) {
    let tonic = diatonic::nominal(base);
    notes.sort_by_key(|note| (diatonic::generic_degree(tonic, *note), *note));
}

impl ChordName {
    /// Everything the name denotes: its construction, sounding notes and bass.
    pub fn notes(&self) -> Result<ChordNotes, ChordNotesError> {
        self.check()?;
        let name = match self {
            Self::DocumentedUnknown(notes) => {
                return Ok(ChordNotes { stack: notes.clone(), sounding: notes.clone(), bass: notes[0], bass_is_member: true })
            }
            Self::Functional(name) => name,
        };
        let stack = construction(name)?;
        let base = name.base().nGen();
        let root = name.root().nGen();
        let root_is_base = root == base;
        if !name.analytical_root_sounded && !root_is_base && stack.contains(&root) {
            return Err(ChordNotesError::SilentRootSounds { n_gen: root });
        }
        let bass = name.resolve_bass()?.map_or(base, NoteClass::nGen);
        let mut members: Vec<i32> = stack.clone();
        if !name.analytical_root_sounded && root_is_base {
            members.retain(|note| *note != root);
        }
        let bass_is_member = members.contains(&bass);
        let mut sounding = members;
        if !bass_is_member {
            sounding.push(bass);
        }
        sounding.sort_unstable();
        sounding.dedup();
        enumerative_order(&mut sounding, base);
        Ok(ChordNotes {
            stack: stack.into_iter().map(class).collect(),
            sounding: sounding.into_iter().map(class).collect(),
            bass: class(bass),
            bass_is_member,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::tests::canonical;

    fn sounding(text: &str) -> Vec<String> {
        let labels = canonical();
        let notes = ChordName::parse(text, &labels).unwrap().notes().unwrap();
        notes.sounding.iter().map(|note| labels.label(*note).to_string()).collect()
    }

    #[test]
    fn names_denote_their_notes() {
        assert_eq!(sounding("Fa3+A6"), ["Fa", "La", "Ri"]);
        assert_eq!(sounding("Re:So7+A12"), ["Re", "Fi", "La", "Li", "Do"]);
        assert_eq!(sounding("So7/4"), ["So", "Ti", "Do", "Re", "Fa"]);
        assert_eq!(sounding("Ti:m3³"), ["Ti", "Re", "Fa", "Le"]);
    }

    #[test]
    fn a_construction_off_the_field_is_refused() {
        let labels = canonical();
        let name = ChordName::parse("Fu:m3³", &labels).unwrap();
        assert!(matches!(name.notes(), Err(ChordNotesError::OutsideField { .. })));
        let name = ChordName::parse("Do5+10", &labels).unwrap();
        assert_eq!(name.notes(), Err(ChordNotesError::TailRepeatsNote { n_gen: 2 }));
    }
}
