use melo_intervals::{Interval, M3, MINOR_3};
use melo_note::Note;
use melo_note_class::OutOfScope;

mod bass_degree;
pub use bass_degree::{BassDegree, BassDegreeError, ChordModeFrame};

mod chord_name;
mod chord_notes;
mod diatonic;
mod interval_names;
mod labels;
mod normalize;
mod record;
pub use chord_name::{
    Adjunct, BassSelector, ChordName, ChordNameError, FunctionalName, NameSlot, Shape, StackedInterval,
    STACK_NUMERALS, TAIL_DEGREES,
};
pub use chord_notes::{ChordNotes, ChordNotesError};
pub use diatonic::{canonical_stack, generic_degree, naturals, nominal, tail_degree, NamingField};
pub use labels::{LabelTableError, NoteClassLabels, GRAMMAR_SIGNS};
pub use record::{read_record, RecordError, MODE_SUFFIX};
pub use normalize::{
    normalize, ChordEvidence, ChordRecord, FieldFolder, Natural, Normalized, OutOfScopeReason, ShapeRootSource,
    Unparseable, FOLD_STEP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriadQuality {
    Major,
    Minor,
    Diminished,
    Augmented,
}

/// An interval-stack (`Nomenclature.md` section 4): a stack of intervals,
/// each measured up from the note below it. An interval-stack has no starting
/// note, no scale and no mode; [`IntervalStack::apply`] applies it to a
/// starting note. A chord shape (an invariant stack of specific thirds, such
/// as So7) is one kind of interval-stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntervalStack {
    intervals: Vec<Interval>,
}

impl IntervalStack {
    pub fn new(intervals: Vec<Interval>) -> Self {
        Self { intervals }
    }

    /// The named triad's interval-stack: two thirds.
    pub fn triad(quality: TriadQuality) -> Self {
        let intervals = match quality {
            TriadQuality::Major => vec![M3, MINOR_3],
            TriadQuality::Minor => vec![MINOR_3, M3],
            TriadQuality::Diminished => vec![MINOR_3, MINOR_3],
            TriadQuality::Augmented => vec![M3, M3],
        };
        Self::new(intervals)
    }

    /// The stacked intervals, lowest first.
    pub fn intervals(&self) -> &[Interval] {
        &self.intervals
    }

    /// The notes the stack gives when it is applied to `start`: `start`, then
    /// each interval stacked on the note before it. A note outside the 35
    /// note classes is refused with the nGen where it would land.
    pub fn apply(&self, start: Note) -> Result<Vec<Note>, OutOfScope> {
        let mut notes = Vec::with_capacity(self.intervals.len() + 1);
        let mut note = start;
        notes.push(note);
        for interval in &self.intervals {
            note = note.transpose(interval.vector())?;
            notes.push(note);
        }
        Ok(notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dt_lattice::LatticePoint;
    use melo_intervals::IntervalName;

    fn points(notes: Vec<Note>) -> Vec<LatticePoint> {
        notes.into_iter().map(|note| note.point()).collect()
    }

    #[test]
    fn an_interval_stack_has_no_starting_note_and_applies_to_any_note() {
        let stack = IntervalStack::new(vec![M3, MINOR_3, M3]);
        assert_eq!(stack.intervals(), [M3, MINOR_3, M3]);
        let re = Note::from_lattice(0, 0).unwrap();
        assert_eq!(
            points(stack.apply(re).unwrap()),
            [LatticePoint::new(0, 0), LatticePoint::new(-2, 4), LatticePoint::new(0, 1), LatticePoint::new(-2, 5)]
        );
        let do_ = Note::from_lattice(1, -2).unwrap();
        assert_eq!(
            points(stack.apply(do_).unwrap()),
            [LatticePoint::new(1, -2), LatticePoint::new(-1, 2), LatticePoint::new(1, -1), LatticePoint::new(-1, 3)]
        );
    }

    #[test]
    fn major_triad_is_a_major_then_a_minor_third() {
        let stack = IntervalStack::triad(TriadQuality::Major);
        assert_eq!(stack.intervals(), [M3, MINOR_3]);
        let re = Note::from_lattice(0, 0).unwrap();
        assert_eq!(
            points(stack.apply(re).unwrap()),
            [LatticePoint::new(0, 0), LatticePoint::new(-2, 4), LatticePoint::new(0, 1)]
        );
    }

    #[test]
    fn diminished_triad_spans_a_minor_fifth() {
        let re = Note::from_lattice(0, 0).unwrap();
        let notes = IntervalStack::triad(TriadQuality::Diminished).apply(re).unwrap();
        let span = notes[2].point() - notes[0].point();
        assert_eq!(span, IntervalName::MinorFifth.vector());
    }

    #[test]
    fn a_note_outside_the_note_classes_is_refused_where_it_lands() {
        let top = Note::from_lattice(0, 15).unwrap();
        assert_eq!(
            IntervalStack::triad(TriadQuality::Major).apply(top),
            Err(OutOfScope { nGen: 19 })
        );
    }
}
