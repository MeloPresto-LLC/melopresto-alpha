// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! Length-to-uniqueness of the diatonic modes' tertian stacks.
//!
//! Each Xx-mode stacks diatonic thirds upward from Xx. A stack is "unique by
//! Xx-n" when its thirds up to scale degree n match no other diatonic mode's
//! thirds. These tests pin how far each mode must stack, and why: a stack
//! becomes unique on exactly the third that completes the Fa–Ti pair, the two
//! ends of the Re-centred stack of fifths.

use dt_lattice::LatticeVec;
use melo_intervals::{IntervalName, M3, MINOR_3};
use melo_note_class::NoteClass;
use melo_scale::Scale;

/// Thirds a stack can hold before the next third returns to the root.
const MAX_THIRDS: usize = 6;

struct DiatonicThirds {
    /// Diatonic note classes in step order, written from Re.
    classes: Vec<NoteClass>,
    steps: Vec<LatticeVec>,
}

impl DiatonicThirds {
    fn new() -> Self {
        let scale = Scale::diatonic();
        let re = NoteClass::from_nGen(0).unwrap();
        Self {
            classes: scale.note_classes_anchored_at(re).unwrap(),
            steps: scale.cycle().iter().map(|step| step.vector()).collect(),
        }
    }

    fn index_of(&self, name: &str) -> usize {
        self.classes
            .iter()
            .position(|class| class.canonical_name().as_str() == name)
            .unwrap_or_else(|| panic!("{name} is not a diatonic note class"))
    }

    fn name_at(&self, index: usize) -> &'static str {
        self.classes[index % 7].canonical_name().as_str()
    }

    /// The diatonic third that starts on scale step `index`.
    fn third_at(&self, index: usize) -> LatticeVec {
        self.steps[index % 7] + self.steps[(index + 1) % 7]
    }

    /// The first `count` thirds of the stack built upward from `root`.
    fn stack(&self, root: usize, count: usize) -> Vec<LatticeVec> {
        (0..count).map(|k| self.third_at(root + 2 * k)).collect()
    }

    /// Root plus the notes the first `count` thirds arrive on.
    fn stack_names(&self, root: usize, count: usize) -> Vec<&'static str> {
        (0..=count).map(|k| self.name_at(root + 2 * k)).collect()
    }

    /// Fewest thirds after which no other mode's stack shares this stack.
    fn thirds_to_uniqueness(&self, root: usize) -> usize {
        (1..=MAX_THIRDS)
            .find(|&count| {
                let own = self.stack(root, count);
                (0..7)
                    .filter(|&other| other != root)
                    .all(|other| self.stack(other, count) != own)
            })
            .expect("every diatonic mode is unique within six thirds")
    }
}

fn label(vector: LatticeVec) -> &'static str {
    IntervalName::from_vector(vector)
        .unwrap_or_else(|| panic!("{vector:?} has no interval name"))
        .label()
}

#[test]
fn every_diatonic_third_is_a_minor_or_major_third() {
    let thirds = DiatonicThirds::new();
    for index in 0..7 {
        let third = thirds.third_at(index);
        assert!(
            third == M3.vector() || third == MINOR_3.vector(),
            "third on {} is {third:?}",
            thirds.name_at(index)
        );
    }
}

#[test]
fn each_modes_tertian_stack_is_unique_by_the_pinned_degree() {
    let thirds = DiatonicThirds::new();
    // (mode, stack up to and including the distinguishing third, unique-by degree)
    let expected: [(&str, &[&str], usize); 7] = [
        ("Fa", &["M3", "m3", "M3", "m3", "M3"], 11),
        ("Do", &["M3", "m3", "M3", "m3", "m3"], 11),
        ("So", &["M3", "m3", "m3"], 7),
        ("Re", &["m3", "M3", "m3", "M3", "m3", "M3"], 13),
        ("La", &["m3", "M3", "m3", "M3", "m3", "m3"], 13),
        ("Mi", &["m3", "M3", "m3", "m3"], 9),
        ("Ti", &["m3", "m3"], 5),
    ];

    for (mode, stack, degree) in expected {
        let root = thirds.index_of(mode);
        let count = thirds.thirds_to_uniqueness(root);
        let labels = thirds
            .stack(root, count)
            .into_iter()
            .map(label)
            .collect::<Vec<_>>();
        assert_eq!(labels, stack, "{mode}-mode stack to uniqueness");
        assert_eq!(
            2 * count + 1,
            degree,
            "{mode}-mode is unique by {mode}{degree}"
        );
    }
}

#[test]
fn ti_mode_alone_is_unique_by_its_fifth() {
    let thirds = DiatonicThirds::new();
    let unique_by_fifth = (0..7)
        .filter(|&root| thirds.thirds_to_uniqueness(root) == 2)
        .map(|root| thirds.name_at(root))
        .collect::<Vec<_>>();
    assert_eq!(unique_by_fifth, ["Ti"]);
}

#[test]
fn fa_and_ti_are_the_ends_of_the_re_centred_stack_of_fifths() {
    let thirds = DiatonicThirds::new();
    let lowest = thirds
        .classes
        .iter()
        .min_by_key(|class| class.nGen())
        .unwrap();
    let highest = thirds
        .classes
        .iter()
        .max_by_key(|class| class.nGen())
        .unwrap();
    assert_eq!(lowest.canonical_name().as_str(), "Fa");
    assert_eq!(highest.canonical_name().as_str(), "Ti");
    assert_eq!(lowest.nGen(), -highest.nGen());
}

#[test]
fn stack_becomes_unique_exactly_when_it_holds_both_fa_and_ti() {
    let thirds = DiatonicThirds::new();
    for root in 0..7 {
        let holds_fa_and_ti = (1..=MAX_THIRDS)
            .find(|&count| {
                let names = thirds.stack_names(root, count);
                names.contains(&"Fa") && names.contains(&"Ti")
            })
            .unwrap();
        assert_eq!(
            thirds.thirds_to_uniqueness(root),
            holds_fa_and_ti,
            "{}-mode",
            thirds.name_at(root)
        );
    }
}

#[test]
fn distinguishing_interval_is_minor_into_fa_and_major_into_ti() {
    let thirds = DiatonicThirds::new();
    // (mode, note the distinguishing third arrives on, that note's simple interval above the root)
    let expected = [
        ("Ti", "Fa", IntervalName::MinorFifth),
        ("So", "Fa", IntervalName::MinorSeventh),
        ("Mi", "Fa", IntervalName::MinorSecond),
        ("Do", "Fa", IntervalName::MinorFourth),
        ("La", "Fa", IntervalName::MinorSixth),
        ("Fa", "Ti", IntervalName::MajorFourth),
        ("Re", "Ti", IntervalName::MajorSixth),
    ];

    for (mode, arrival, interval) in expected {
        let root = thirds.index_of(mode);
        let count = thirds.thirds_to_uniqueness(root);
        assert_eq!(
            thirds.name_at(root + 2 * count),
            arrival,
            "{mode}-mode arrival"
        );

        let compound = thirds
            .stack(root, count)
            .into_iter()
            .fold(LatticeVec::new(0, 0), |sum, third| sum + third);
        // A stack of `count` thirds spans 2·count scale steps; drop whole octaves.
        let simple =
            (0..2 * count / 7).fold(compound, |vector, _| vector - IntervalName::P8.vector());
        assert_eq!(
            IntervalName::from_vector(simple),
            Some(interval),
            "{mode}-mode distinguishing interval"
        );
    }
}

#[test]
fn only_adjacent_minor_third_pair_is_ti_re_fa_and_thirds_mirror_around_re() {
    let thirds = DiatonicThirds::new();
    let re = thirds.index_of("Re");
    // The full thirds cycle read upward from Re.
    let cycle = thirds.stack(re, 7);

    let m3_pairs = (0..7)
        .filter(|&k| cycle[k] == MINOR_3.vector() && cycle[(k + 1) % 7] == MINOR_3.vector())
        .map(|k| thirds.stack_names(re + 2 * k, 2))
        .collect::<Vec<_>>();
    assert_eq!(m3_pairs, [vec!["Ti", "Re", "Fa"]]);

    let mut reversed = cycle.clone();
    reversed.reverse();
    assert_eq!(cycle, reversed, "thirds cycle from Re is a palindrome");
}
