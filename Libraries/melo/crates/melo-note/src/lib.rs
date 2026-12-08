#![allow(non_snake_case)]

use dt_lattice::{LatticePoint, LatticeVec};
use melo_note_class::{NoteClass, OutOfScope};
use melo_octave::{octave_number, syntonic_octave_offset, OctaveNumber, OctaveOverflow};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Note {
    point: LatticePoint,
}

impl Note {
    pub fn from_lattice(nPer: i32, nGen: i32) -> Result<Self, OutOfScope> {
        NoteClass::from_nGen(nGen)?;
        Ok(Self {
            point: LatticePoint::new(nPer, nGen),
        })
    }

    pub fn from_class_and_octave(
        note_class: NoteClass,
        octave: OctaveNumber,
    ) -> Result<Self, OctaveOverflow> {
        let nGen = note_class.nGen();
        let nPer = octave
            .as_i32()
            .checked_sub(syntonic_octave_offset(nGen))
            .ok_or(OctaveOverflow)?;
        Ok(Self::from_lattice(nPer, nGen).expect("NoteClass carries an in-scope nGen"))
    }

    pub const fn point(self) -> LatticePoint {
        self.point
    }

    pub fn note_class(self) -> NoteClass {
        NoteClass::from_point(self.point).expect("Note validates its NoteClass")
    }

    pub fn octave_number(self) -> Result<OctaveNumber, OctaveOverflow> {
        octave_number(self.point)
    }

    pub fn transpose(self, interval: LatticeVec) -> Result<Self, OutOfScope> {
        let point = self.point + interval;
        Self::from_lattice(point.nPer, point.nGen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_round_trips_class_and_octave() {
        let re_class = NoteClass::from_nGen(0).unwrap();
        let re = Note::from_class_and_octave(re_class, OctaveNumber::new(0)).unwrap();
        assert_eq!(re.point(), LatticePoint::new(0, 0));
        assert_eq!(re.note_class(), re_class);
        assert_eq!(re.octave_number(), Ok(OctaveNumber::new(0)));
    }

    #[test]
    fn de_uses_lower_octave_even_with_large_nPer_coordinate() {
        let de_class = NoteClass::from_nGen(-9).unwrap();
        let de = Note::from_class_and_octave(de_class, OctaveNumber::new(-1)).unwrap();
        assert_eq!(de.point(), LatticePoint::new(5, -9));
        assert_eq!(de.octave_number(), Ok(OctaveNumber::new(-1)));
    }

    #[test]
    fn transposition_rejects_notes_outside_melo_scope() {
        let ti_double_sharp = Note::from_lattice(-9, 17).unwrap();
        assert!(ti_double_sharp.transpose(melo_octave::MAJOR_FIFTH).is_err());
    }

    #[test]
    fn from_class_and_octave_survives_extreme_octave() {
        // `octave − offset` leaves i32 range near the boundary; that must
        // surface as an error, never a wrap or panic (adversarial review
        // 2026-08-25, octave-overflow family).
        let ti_double_sharp = NoteClass::from_nGen(17).unwrap();
        assert_eq!(
            Note::from_class_and_octave(ti_double_sharp, OctaveNumber::new(i32::MIN)),
            Err(OctaveOverflow)
        );
    }

    #[test]
    fn octave_number_survives_extreme_nPer() {
        // `from_lattice` accepts any nPer by documented contract, so the
        // octave query on an extreme-nPer note must report overflow rather
        // than wrap or panic (adversarial review 2026-08-25).
        let note = Note::from_lattice(i32::MAX, 17).unwrap();
        assert_eq!(note.octave_number(), Err(OctaveOverflow));
    }
}
