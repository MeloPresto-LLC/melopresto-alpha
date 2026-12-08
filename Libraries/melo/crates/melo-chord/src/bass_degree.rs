// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

use melo_note_class::NoteClass;
use melo_scale::Scale;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BassDegreeError {
    /// The degree is outside the simple modal degrees `min..=max`.
    InvalidDegree { degree: u8, min: u8, max: u8 },
    NonDiatonicShape { n_gen: i32 },
    OutOfScope { n_gen: i32 },
    OutsideMode { n_gen: i32 },
}

/// A simple modal degree. Register and upper-voice placement are independent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BassDegree(u8);

impl BassDegree {
    /// The simple modal degrees.
    const DEGREES: std::ops::RangeInclusive<u8> = 1..=7;

    pub fn new(degree: u8) -> Result<Self, BassDegreeError> {
        if Self::DEGREES.contains(&degree) {
            Ok(Self(degree))
        } else {
            Err(BassDegreeError::InvalidDegree { degree, min: *Self::DEGREES.start(), max: *Self::DEGREES.end() })
        }
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

/// The declared diatonic shape mode, transplanted onto the construction base.
/// API-002: adapters consume this resolution rather than infer a generic degree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordModeFrame {
    degrees: [i32; 7],
}

impl ChordModeFrame {
    pub fn new(
        shape_root: NoteClass,
        application_base: NoteClass,
    ) -> Result<Self, BassDegreeError> {
        let native = Scale::diatonic()
            .note_classes_anchored_at(NoteClass::from_nGen(0).expect("Re is in scope"))
            .expect("native diatonic scale is in scope");
        let start = native.iter().position(|note| *note == shape_root).ok_or(
            BassDegreeError::NonDiatonicShape {
                n_gen: shape_root.nGen(),
            },
        )?;
        let delta = application_base.nGen() - shape_root.nGen();
        Ok(Self {
            degrees: std::array::from_fn(|index| native[(start + index) % 7].nGen() + delta),
        })
    }

    pub fn resolve(&self, degree: BassDegree) -> Result<NoteClass, BassDegreeError> {
        let n_gen = self.degrees[usize::from(degree.get() - 1)];
        NoteClass::from_nGen(n_gen).map_err(|_| BassDegreeError::OutOfScope { n_gen })
    }

    pub fn degree_of(&self, bass: NoteClass) -> Result<BassDegree, BassDegreeError> {
        self.degrees
            .iter()
            .position(|ngen| *ngen == bass.nGen())
            .map(|index| BassDegree((index + 1) as u8))
            .ok_or(BassDegreeError::OutsideMode { n_gen: bass.nGen() })
    }
}
