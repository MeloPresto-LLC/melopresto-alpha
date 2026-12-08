// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! The interval names a chord name writes, read from the Kernel's one
//! catalogue (`melo_intervals::ALL_INTERVAL_NAMES`). An interval's generic
//! number is the number its label states after its quality letters (`m9` is
//! 9, `d8` is 8, `AA9` is 9); the catalogue holds at most one name for each
//! generator count and number.

use dt_lattice::LatticeVec;
use melo_intervals::{IntervalName, ALL_INTERVAL_NAMES};

/// The interval name written `text`: a name of the catalogue, never one of
/// the input spellings `P4` and `P5`.
pub(crate) fn from_text(text: &str) -> Option<IntervalName> {
    ALL_INTERVAL_NAMES.iter().copied().find(|name| name.label() == text)
}

/// The simple interval's vector for a generator count: the catalogue's
/// lowest interval with that count (`A1` for seven steps up, `d1` for seven
/// steps down, `P1` for none; `AA1` for fourteen steps up and `dd8` for
/// fourteen down, `dd2` for nineteen down). Intervals with one generator
/// count differ by whole octaves, so the lowest is the one with the lowest
/// number, which is 1 to 8.
fn simple_vector(n_gen: i32) -> Option<LatticeVec> {
    ALL_INTERVAL_NAMES
        .iter()
        .map(|name| name.vector())
        .filter(|vector| vector.nGen == n_gen)
        .min_by_key(|vector| vector.nPer)
}

/// The generic number of an interval name, as its label states it after its
/// quality letters: 1 to 8 for a simple interval, 8 to 14 for a compound one.
pub(crate) fn number(name: IntervalName) -> u32 {
    name.label()
        .trim_start_matches(|letter: char| letter.is_ascii_alphabetic())
        .parse()
        .expect("a catalogue label is quality letters and a number")
}

/// Whether an interval name is the simple interval of its generator count.
pub(crate) fn is_simple(name: IntervalName) -> bool {
    Some(name.vector()) == simple_vector(name.vector().nGen)
}

/// The interval name with generator count `n_gen` and generic number
/// `number`, when the catalogue has one.
pub(crate) fn named(n_gen: i32, number: u32) -> Option<IntervalName> {
    ALL_INTERVAL_NAMES
        .iter()
        .copied()
        .find(|name| name.vector().nGen == n_gen && self::number(*name) == number)
}

/// The simple interval name with generator count `n_gen`.
pub(crate) fn simple(n_gen: i32) -> Option<IntervalName> {
    let vector = simple_vector(n_gen)?;
    ALL_INTERVAL_NAMES.iter().copied().find(|name| name.vector() == vector)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_names_agree_with_the_labels() {
        for name in ALL_INTERVAL_NAMES {
            assert_eq!(named(name.vector().nGen, number(name)), Some(name), "{}", name.label());
        }
        assert_eq!(named(-5, 9).map(IntervalName::label), Some("m9"));
        assert_eq!(named(6, 11).map(IntervalName::label), Some("M11"));
        assert_eq!(named(7, 8).map(IntervalName::label), Some("A8"));
        assert_eq!(named(-7, 8).map(IntervalName::label), Some("d8"));
        assert_eq!(simple(7).map(IntervalName::label), Some("A1"));
        assert_eq!(simple(-7).map(IntervalName::label), Some("d1"));
        assert!(is_simple(IntervalName::DiminishedUnison) && !is_simple(IntervalName::DiminishedOctave));
        assert_eq!(named(7, 15), None); // no number above 14
        assert_eq!(named(14, 1).map(IntervalName::label), Some("AA1"));
        assert_eq!(named(16, 9).map(IntervalName::label), Some("AA9"));
        assert_eq!(named(-20, 5).map(IntervalName::label), Some("dd5"));
        assert_eq!(named(21, 1), None); // no triply augmented name
        assert_eq!(simple(-9).map(IntervalName::label), Some("d7"));
        assert!(is_simple(IntervalName::P1) && !is_simple(IntervalName::P8));
        // The simple doubly augmented and doubly diminished names: AA1 to AA7
        // and dd2 to dd8 in the current catalogue.
        let simple_doubly: Vec<&str> = ALL_INTERVAL_NAMES
            .iter()
            .copied()
            .filter(|name| name.label().len() > 2 && name.label().as_bytes()[0] == name.label().as_bytes()[1])
            .filter(|name| is_simple(*name))
            .map(IntervalName::label)
            .collect();
        assert_eq!(
            simple_doubly,
            ["AA1", "AA2", "dd2", "AA3", "dd3", "AA4", "dd4", "AA5", "dd5", "AA6", "dd6", "AA7", "dd7", "dd8"]
        );
    }
}
