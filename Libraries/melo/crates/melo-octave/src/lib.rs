#![allow(non_snake_case)]
//! `melo-octave` — the syntonic naming layer over the generic `dt-lattice` substrate.
//!
//! Holds the syntonic-temperament interval-vector constants (`P1`, `P8`, `M5` =
//! `MAJOR_FIFTH`, …) and octave numbering (`OctaveNumber`, `syntonic_octave_offset`).
//! These are syntonic-temperament facts, not generic lattice facts, so they live
//! here in a MeloPresto crate rather than in `dt-lattice` (`NAM-005`).

use dt_lattice::{LatticePoint, LatticeVec, GENERATOR_AXIS, PERIOD_AXIS};

/// How many periods up the syntonic octave of a note `nGen` generators along the
/// chain sits — the meantone fifth-chain reduction `(700·nGen + 200) / 1200`.
/// Total over all of `i32`: computed in `i64`, and the reduced value always
/// fits `i32` because `|700·nGen + 200| / 1200 < 2³¹` for every `i32` `nGen`.
pub fn syntonic_octave_offset(nGen: i32) -> i32 {
    let offset = (700 * i64::from(nGen) + 200).div_euclid(1200);
    i32::try_from(offset).expect("|700·nGen + 200| / 1200 < 2³¹ for every i32 nGen")
}

/// Octave arithmetic left `i32` range: the combination of `nPer` and the
/// syntonic octave offset (or of an octave number and that offset) has no
/// `i32` representation. Reachable only within ten periods of the `i32`
/// boundary — far outside musical use, but raw FFI coordinates can get
/// there, so it is reported rather than wrapped or panicked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OctaveOverflow;

pub const P1: LatticeVec = LatticeVec::new(0, 0);
pub const P8: LatticeVec = PERIOD_AXIS;

pub const MINOR_SECOND: LatticeVec = LatticeVec::new(3, -5);
pub const MAJOR_SECOND: LatticeVec = LatticeVec::new(-1, 2);
pub const MINOR_THIRD: LatticeVec = LatticeVec::new(2, -3);
pub const MAJOR_THIRD: LatticeVec = LatticeVec::new(-2, 4);
pub const MINOR_FOURTH: LatticeVec = LatticeVec::new(1, -1);
pub const MAJOR_FOURTH: LatticeVec = LatticeVec::new(-3, 6);
pub const MINOR_FIFTH: LatticeVec = LatticeVec::new(4, -6);
pub const MAJOR_FIFTH: LatticeVec = GENERATOR_AXIS;
pub const MINOR_SIXTH: LatticeVec = LatticeVec::new(3, -4);
pub const MAJOR_SIXTH: LatticeVec = LatticeVec::new(-1, 3);
pub const MINOR_SEVENTH: LatticeVec = LatticeVec::new(2, -2);
pub const MAJOR_SEVENTH: LatticeVec = LatticeVec::new(-2, 5);

pub const AUGMENTED_UNISON: LatticeVec = LatticeVec::new(-4, 7);
pub const DIMINISHED_SECOND: LatticeVec = LatticeVec::new(7, -12);
pub const AUGMENTED_SECOND: LatticeVec = LatticeVec::new(-5, 9);
pub const DIMINISHED_THIRD: LatticeVec = LatticeVec::new(6, -10);
// d5 = m5 - A1 = (8, -13) = 500c. Distinct from m5 = (4, -6) = 600c.
pub const DIMINISHED_FIFTH: LatticeVec = LatticeVec::new(8, -13);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OctaveNumber(i32);

impl OctaveNumber {
    pub const fn new(value: i32) -> Self {
        Self(value)
    }

    pub fn containing(point: LatticePoint) -> Result<Self, OctaveOverflow> {
        point
            .nPer
            .checked_add(syntonic_octave_offset(point.nGen))
            .map(Self)
            .ok_or(OctaveOverflow)
    }

    pub const fn as_i32(self) -> i32 {
        self.0
    }
}

/// Free-function form of [`OctaveNumber::containing`], for callers that previously
/// used the `LatticePoint::octave_number()` method (removed from `dt-lattice`).
pub fn octave_number(point: LatticePoint) -> Result<OctaveNumber, OctaveOverflow> {
    OctaveNumber::containing(point)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dt_lattice::{LatticePoint, LatticeVec, GENERATOR_AXIS, PERIOD_AXIS};

    #[test]
    fn interval_composition_is_vector_addition() {
        assert_eq!(MAJOR_THIRD + MINOR_THIRD, MAJOR_FIFTH);
        assert_eq!(MINOR_THIRD + MAJOR_THIRD, MAJOR_FIFTH);
        assert_eq!(MAJOR_SECOND + MINOR_FOURTH, MAJOR_FIFTH);
    }

    #[test]
    fn rank2_axes_match_syntonic_aliases() {
        assert_eq!(PERIOD_AXIS, P8);
        assert_eq!(GENERATOR_AXIS, MAJOR_FIFTH);
        assert_eq!(LatticeVec::new(1, 0).regular_cents(1200.0, 700.0), 1200.0);
        assert_eq!(LatticeVec::new(0, 1).regular_cents(1200.0, 700.0), 700.0);
    }

    #[test]
    fn octave_number_uses_both_coordinates() {
        let de = LatticePoint::new(5, -9);
        assert_eq!(octave_number(de), Ok(OctaveNumber::new(-1)));
        assert_eq!(OctaveNumber::containing(de), Ok(OctaveNumber::new(-1)));
    }

    #[test]
    fn points_subtract_to_intervals() {
        let re = LatticePoint::new(0, 0);
        let mi = re + MAJOR_SECOND;
        assert_eq!(mi - re, MAJOR_SECOND);
    }

    #[test]
    fn syntonic_octave_offset_is_total_over_i32() {
        // The true mathematical offset `(700·nGen + 200) div 1200` fits i32
        // for every i32 nGen, so the function is total: no input may panic
        // or wrap (adversarial review 2026-08-25, octave-overflow family).
        for nGen in [
            i32::MIN,
            i32::MIN + 1,
            -17,
            -1,
            0,
            1,
            17,
            i32::MAX - 1,
            i32::MAX,
        ] {
            let expected = (700 * i64::from(nGen) + 200).div_euclid(1200);
            assert_eq!(i64::from(syntonic_octave_offset(nGen)), expected);
        }
    }

    #[test]
    fn octave_arithmetic_reports_overflow_instead_of_wrapping() {
        // `nPer + offset` genuinely leaves i32 range at the extremes; that
        // must surface as a value the caller can observe, never a wrap or
        // panic (adversarial review 2026-08-25, octave-overflow family).
        assert_eq!(
            OctaveNumber::containing(LatticePoint::new(i32::MAX, 17)),
            Err(OctaveOverflow)
        );
        assert_eq!(
            octave_number(LatticePoint::new(i32::MIN, -17)),
            Err(OctaveOverflow)
        );
    }
}
