//! Pure MeloPresto theory facade.
//!
//! This crate re-exports the foundational musical structures that everything
//! else in MeloPresto depends on: lattice points and vectors, intervals, note-class
//! identity, notes, scales and interval-stacks.
//!
//! It deliberately excludes UI rendering, platform input, song-file concerns,
//! and gameplay. Those live in higher layers.

pub use dt_lattice::{LatticePoint, LatticeVec};
pub use melo_chord::{IntervalStack, TriadQuality};
pub use melo_intervals::{Interval, IntervalName};
pub use melo_note::Note;
pub use melo_note_class::{
    AccidentalKind, CanonicalNoteClassName, NoteClass, MAX_NGEN, MIN_NGEN,
    NOTE_CLASS_NAMES_CONTRACT,
};
pub use melo_octave::{OctaveNumber, OctaveOverflow};
pub use melo_scale::Scale;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theory_front_door_can_build_a_major_triad() {
        let root = Note::from_lattice(0, 0).unwrap();
        let stack = IntervalStack::triad(TriadQuality::Major);
        assert_eq!(stack.apply(root).unwrap().len(), 3);
    }
}
