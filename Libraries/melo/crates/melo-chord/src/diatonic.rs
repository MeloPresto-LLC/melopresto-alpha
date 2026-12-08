// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! The diatonic arithmetic chord names are read in: degrees of a mode,
//! generic degrees, canonical stacks, and the two note-class fields the
//! normalizer searches. Everything here is derived from `melo-scale`'s
//! diatonic scale and `melo-note-class`'s accidental kinds.

use melo_note_class::{AccidentalKind, NoteClass, MAX_NGEN, MIN_NGEN};
use melo_scale::Scale;
use std::sync::OnceLock;

/// The seven naturals' nGen in ascending scale-step order, starting at Re.
fn steps() -> &'static [i32; 7] {
    static STEPS: OnceLock<[i32; 7]> = OnceLock::new();
    STEPS.get_or_init(|| {
        let re = NoteClass::from_nGen(0).expect("Re is in scope");
        let classes = Scale::diatonic()
            .note_classes_anchored_at(re)
            .expect("the native diatonic scale is in scope");
        std::array::from_fn(|index| classes[index].nGen())
    })
}

/// Whether the note class at `n_gen` is one of the seven naturals.
pub(crate) fn is_natural(n_gen: i32) -> bool {
    NoteClass::from_nGen(n_gen).is_ok_and(|class| class.accidental_kind() == AccidentalKind::Natural)
}

/// The natural that `n_gen` is an inflected form of: each seven steps on the
/// generator axis is one further accidental.
pub fn nominal(n_gen: i32) -> i32 {
    (n_gen + 3).rem_euclid(7) - 3
}

fn step_index(natural: i32) -> usize {
    steps().iter().position(|step| *step == natural).expect("a natural is a diatonic step")
}

/// The simple generic degree, 1 through 7, of `n_gen` above the natural `tonic`,
/// read from the note's nominal.
pub fn generic_degree(tonic: i32, n_gen: i32) -> u8 {
    let from = step_index(nominal(tonic));
    let to = step_index(nominal(n_gen));
    ((to + 7 - from) % 7) as u8 + 1
}

/// The natural standing on `degree` (one-based, compound allowed) of the mode
/// whose tonic is the natural `tonic`.
pub(crate) fn degree_n_gen(tonic: i32, degree: u32) -> i32 {
    let start = step_index(tonic);
    steps()[(start + degree as usize - 1) % 7]
}

/// The number a tail element is written with after a stack truncated at
/// `numeral` (1 for a bare shape root), given the simple generic degree
/// (1 to 7) of its note above the shape root. This function alone decides
/// the rule, for the reader of names and for the normalizer alike.
///
/// The rule as built: the smallest degree above the numeral that names the
/// same simple degree, whether the element is a bare numeral or an interval
/// name, and whether or not it alters a degree the stack already holds
/// (`Mi7+M10`, `Re:So7+A12`, `Do5+9`). The other reading the owner was asked
/// about (an interval that alters a degree the stack holds keeps its simple
/// number: `Mi7+M3`, `Re:So7+A5`) is a change to this function followed by
/// regenerating the gold set and the names the tools wrote.
pub fn tail_degree(numeral: u8, simple: u8) -> u32 {
    let mut degree = u32::from(simple);
    while degree <= u32::from(numeral) {
        degree += 7;
    }
    degree
}

/// The canonical stack of the natural `shape_root` truncated at `numeral`
/// (1 for the bare shape root), in the shape root's frame: the naturals on
/// the odd degrees 1, 3, 5 … `numeral` of the shape root's mode.
pub fn canonical_stack(shape_root: i32, numeral: u8) -> Vec<i32> {
    (1..=u32::from(numeral)).step_by(2).map(|degree| degree_n_gen(shape_root, degree)).collect()
}

/// The two note-class fields the normalizer names chords on. The inner field
/// is the 21 note classes with at most one flat or sharp; the whole field is
/// every note class of `melo-note-class`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamingField {
    Inner,
    Whole,
}

impl NamingField {
    pub fn contains(self, n_gen: i32) -> bool {
        match NoteClass::from_nGen(n_gen) {
            Err(_) => false,
            Ok(class) => match self {
                Self::Whole => true,
                Self::Inner => matches!(
                    class.accidental_kind(),
                    AccidentalKind::Flat | AccidentalKind::Natural | AccidentalKind::Sharp
                ),
            },
        }
    }

    /// The lowest and highest nGen of the field.
    pub fn bounds(self) -> (i32, i32) {
        let mut inside = (MIN_NGEN..=MAX_NGEN).filter(|n_gen| self.contains(*n_gen));
        let low = inside.next().expect("a field is not empty");
        let high = inside.last().unwrap_or(low);
        (low, high)
    }
}

/// The seven naturals in Do-to-Ti step order, the order the normalizer
/// tries shape roots in.
pub fn naturals() -> impl Iterator<Item = i32> {
    let start = step_index(-2);
    (0..7).map(move |offset| steps()[(start + offset) % 7])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canonical_stacks_are_the_circle_of_thirds() {
        // Do5 = Do Mi So; So7 = So Ti Re Fa; Ti5 = Ti Re Fa.
        assert_eq!(canonical_stack(-2, 5), vec![-2, 2, -1]);
        assert_eq!(canonical_stack(-1, 7), vec![-1, 3, 0, -3]);
        assert_eq!(canonical_stack(3, 5), vec![3, 0, -3]);
        assert_eq!(canonical_stack(-2, 13).len(), 7);
    }

    #[test]
    fn degrees_read_from_the_nominal() {
        assert_eq!(generic_degree(-2, 7), generic_degree(-2, 0)); // Ri and Re
        assert_eq!(generic_degree(-3, 7), 6); // Ri over Fa
        assert_eq!(tail_degree(5, 2), 9);
        assert_eq!(tail_degree(3, 4), 4);
        assert_eq!(tail_degree(13, 1), 15);
    }

    #[test]
    fn the_fields_come_from_the_accidental_kinds() {
        assert_eq!(NamingField::Inner.bounds(), (-10, 10));
        assert_eq!(NamingField::Whole.bounds(), (MIN_NGEN, MAX_NGEN));
        assert_eq!(naturals().collect::<Vec<_>>(), vec![-2, 0, 2, -3, -1, 1, 3]);
    }
}
