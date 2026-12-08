use core::ops::Add;
use dt_lattice::LatticeVec;
use melo_octave::{
    AUGMENTED_SECOND, AUGMENTED_UNISON, DIMINISHED_FIFTH, DIMINISHED_SECOND, DIMINISHED_THIRD,
    MAJOR_FIFTH, MAJOR_FOURTH, MAJOR_SECOND, MAJOR_SEVENTH, MAJOR_SIXTH, MAJOR_THIRD, MINOR_FIFTH,
    MINOR_FOURTH, MINOR_SECOND, MINOR_SEVENTH, MINOR_SIXTH, MINOR_THIRD, P1, P8,
};

/// The augmented interval of a generic number: the larger of its pair plus an augmented unison.
const fn augmented(larger: LatticeVec) -> LatticeVec {
    LatticeVec::new(larger.nPer + AUGMENTED_UNISON.nPer, larger.nGen + AUGMENTED_UNISON.nGen)
}

/// Subtract an augmented unison from the minor or perfect interval.
const fn diminished(smaller: LatticeVec) -> LatticeVec {
    LatticeVec::new(smaller.nPer - AUGMENTED_UNISON.nPer, smaller.nGen - AUGMENTED_UNISON.nGen)
}

/// The doubly augmented interval of a generic number: its augmented
/// interval plus an augmented unison, written `AA`.
const fn doubly_augmented(augmented: IntervalName) -> LatticeVec {
    let vector = augmented.vector();
    LatticeVec::new(vector.nPer + AUGMENTED_UNISON.nPer, vector.nGen + AUGMENTED_UNISON.nGen)
}

/// The doubly diminished interval of a generic number: its diminished
/// interval less an augmented unison, written `dd`.
const fn doubly_diminished(diminished: IntervalName) -> LatticeVec {
    let vector = diminished.vector();
    LatticeVec::new(vector.nPer - AUGMENTED_UNISON.nPer, vector.nGen - AUGMENTED_UNISON.nGen)
}

/// A compound interval: a simple interval plus an octave, written with the
/// same quality letter and its number raised by seven.
const fn compound(simple: LatticeVec) -> LatticeVec {
    LatticeVec::new(simple.nPer + P8.nPer, simple.nGen + P8.nGen)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntervalName {
    P1,
    MinorSecond,
    MajorSecond,
    MinorThird,
    MajorThird,
    MinorFourth,
    MajorFourth,
    MinorFifth,
    MajorFifth,
    MinorSixth,
    MajorSixth,
    MinorSeventh,
    MajorSeventh,
    P8,
    AugmentedUnison,
    DiminishedSecond,
    AugmentedSecond,
    DiminishedThird,
    DiminishedFifth,
    AugmentedThird,
    DiminishedFourth,
    AugmentedFourth,
    AugmentedFifth,
    AugmentedSixth,
    DiminishedSixth,
    AugmentedSeventh,
    DiminishedSeventh,
    AugmentedOctave,
    DiminishedOctave,
    MinorNinth,
    MajorNinth,
    AugmentedNinth,
    DiminishedNinth,
    MinorTenth,
    MajorTenth,
    AugmentedTenth,
    DiminishedTenth,
    MinorEleventh,
    MajorEleventh,
    AugmentedEleventh,
    DiminishedEleventh,
    MinorTwelfth,
    MajorTwelfth,
    AugmentedTwelfth,
    DiminishedTwelfth,
    MinorThirteenth,
    MajorThirteenth,
    AugmentedThirteenth,
    DiminishedThirteenth,
    MinorFourteenth,
    MajorFourteenth,
    AugmentedFourteenth,
    DiminishedFourteenth,
    DoublyAugmentedUnison,
    DoublyAugmentedSecond,
    DoublyDiminishedSecond,
    DoublyAugmentedThird,
    DoublyDiminishedThird,
    DoublyAugmentedFourth,
    DoublyDiminishedFourth,
    DoublyAugmentedFifth,
    DoublyDiminishedFifth,
    DoublyAugmentedSixth,
    DoublyDiminishedSixth,
    DoublyAugmentedSeventh,
    DoublyDiminishedSeventh,
    DoublyAugmentedOctave,
    DoublyDiminishedOctave,
    DoublyAugmentedNinth,
    DoublyDiminishedNinth,
    DoublyAugmentedTenth,
    DoublyDiminishedTenth,
    DoublyAugmentedEleventh,
    DoublyDiminishedEleventh,
    DoublyAugmentedTwelfth,
    DoublyDiminishedTwelfth,
    DoublyAugmentedThirteenth,
    DoublyDiminishedThirteenth,
    DoublyAugmentedFourteenth,
    DoublyDiminishedFourteenth,
    DiminishedUnison,
}

impl IntervalName {
    /// One row per interval: (label, canonical lattice vector).
    const fn data(self) -> (&'static str, LatticeVec) {
        match self {
            Self::P1 => ("P1", P1),
            Self::MinorSecond => ("m2", MINOR_SECOND),
            Self::MajorSecond => ("M2", MAJOR_SECOND),
            Self::MinorThird => ("m3", MINOR_THIRD),
            Self::MajorThird => ("M3", MAJOR_THIRD),
            Self::MinorFourth => ("m4", MINOR_FOURTH),
            Self::MajorFourth => ("M4", MAJOR_FOURTH),
            Self::MinorFifth => ("m5", MINOR_FIFTH),
            Self::MajorFifth => ("M5", MAJOR_FIFTH),
            Self::MinorSixth => ("m6", MINOR_SIXTH),
            Self::MajorSixth => ("M6", MAJOR_SIXTH),
            Self::MinorSeventh => ("m7", MINOR_SEVENTH),
            Self::MajorSeventh => ("M7", MAJOR_SEVENTH),
            Self::P8 => ("P8", P8),
            Self::AugmentedUnison => ("A1", AUGMENTED_UNISON),
            Self::DiminishedUnison => ("d1", diminished(P1)),
            Self::DiminishedSecond => ("d2", DIMINISHED_SECOND),
            Self::AugmentedSecond => ("A2", AUGMENTED_SECOND),
            Self::DiminishedThird => ("d3", DIMINISHED_THIRD),
            Self::DiminishedFifth => ("d5", DIMINISHED_FIFTH),
            Self::AugmentedThird => ("A3", augmented(MAJOR_THIRD)),
            Self::DiminishedFourth => ("d4", diminished(MINOR_FOURTH)),
            Self::AugmentedFourth => ("A4", augmented(MAJOR_FOURTH)),
            Self::AugmentedFifth => ("A5", augmented(MAJOR_FIFTH)),
            Self::AugmentedSixth => ("A6", augmented(MAJOR_SIXTH)),
            Self::DiminishedSixth => ("d6", diminished(MINOR_SIXTH)),
            Self::AugmentedSeventh => ("A7", augmented(MAJOR_SEVENTH)),
            Self::DiminishedSeventh => ("d7", diminished(MINOR_SEVENTH)),
            Self::AugmentedOctave => ("A8", augmented(P8)),
            Self::DiminishedOctave => ("d8", diminished(P8)),
            Self::MinorNinth => ("m9", compound(MINOR_SECOND)),
            Self::MajorNinth => ("M9", compound(MAJOR_SECOND)),
            Self::AugmentedNinth => ("A9", compound(AUGMENTED_SECOND)),
            Self::DiminishedNinth => ("d9", compound(DIMINISHED_SECOND)),
            Self::MinorTenth => ("m10", compound(MINOR_THIRD)),
            Self::MajorTenth => ("M10", compound(MAJOR_THIRD)),
            Self::AugmentedTenth => ("A10", compound(augmented(MAJOR_THIRD))),
            Self::DiminishedTenth => ("d10", compound(DIMINISHED_THIRD)),
            Self::MinorEleventh => ("m11", compound(MINOR_FOURTH)),
            Self::MajorEleventh => ("M11", compound(MAJOR_FOURTH)),
            Self::AugmentedEleventh => ("A11", compound(augmented(MAJOR_FOURTH))),
            Self::DiminishedEleventh => ("d11", compound(diminished(MINOR_FOURTH))),
            Self::MinorTwelfth => ("m12", compound(MINOR_FIFTH)),
            Self::MajorTwelfth => ("M12", compound(MAJOR_FIFTH)),
            Self::AugmentedTwelfth => ("A12", compound(augmented(MAJOR_FIFTH))),
            Self::DiminishedTwelfth => ("d12", compound(DIMINISHED_FIFTH)),
            Self::MinorThirteenth => ("m13", compound(MINOR_SIXTH)),
            Self::MajorThirteenth => ("M13", compound(MAJOR_SIXTH)),
            Self::AugmentedThirteenth => ("A13", compound(augmented(MAJOR_SIXTH))),
            Self::DiminishedThirteenth => ("d13", compound(diminished(MINOR_SIXTH))),
            Self::MinorFourteenth => ("m14", compound(MINOR_SEVENTH)),
            Self::MajorFourteenth => ("M14", compound(MAJOR_SEVENTH)),
            Self::AugmentedFourteenth => ("A14", compound(augmented(MAJOR_SEVENTH))),
            Self::DiminishedFourteenth => ("d14", compound(diminished(MINOR_SEVENTH))),
            Self::DoublyAugmentedUnison => ("AA1", doubly_augmented(Self::AugmentedUnison)),
            Self::DoublyAugmentedSecond => ("AA2", doubly_augmented(Self::AugmentedSecond)),
            Self::DoublyDiminishedSecond => ("dd2", doubly_diminished(Self::DiminishedSecond)),
            Self::DoublyAugmentedThird => ("AA3", doubly_augmented(Self::AugmentedThird)),
            Self::DoublyDiminishedThird => ("dd3", doubly_diminished(Self::DiminishedThird)),
            Self::DoublyAugmentedFourth => ("AA4", doubly_augmented(Self::AugmentedFourth)),
            Self::DoublyDiminishedFourth => ("dd4", doubly_diminished(Self::DiminishedFourth)),
            Self::DoublyAugmentedFifth => ("AA5", doubly_augmented(Self::AugmentedFifth)),
            Self::DoublyDiminishedFifth => ("dd5", doubly_diminished(Self::DiminishedFifth)),
            Self::DoublyAugmentedSixth => ("AA6", doubly_augmented(Self::AugmentedSixth)),
            Self::DoublyDiminishedSixth => ("dd6", doubly_diminished(Self::DiminishedSixth)),
            Self::DoublyAugmentedSeventh => ("AA7", doubly_augmented(Self::AugmentedSeventh)),
            Self::DoublyDiminishedSeventh => ("dd7", doubly_diminished(Self::DiminishedSeventh)),
            Self::DoublyAugmentedOctave => ("AA8", doubly_augmented(Self::AugmentedOctave)),
            Self::DoublyDiminishedOctave => ("dd8", doubly_diminished(Self::DiminishedOctave)),
            Self::DoublyAugmentedNinth => ("AA9", doubly_augmented(Self::AugmentedNinth)),
            Self::DoublyDiminishedNinth => ("dd9", doubly_diminished(Self::DiminishedNinth)),
            Self::DoublyAugmentedTenth => ("AA10", doubly_augmented(Self::AugmentedTenth)),
            Self::DoublyDiminishedTenth => ("dd10", doubly_diminished(Self::DiminishedTenth)),
            Self::DoublyAugmentedEleventh => ("AA11", doubly_augmented(Self::AugmentedEleventh)),
            Self::DoublyDiminishedEleventh => ("dd11", doubly_diminished(Self::DiminishedEleventh)),
            Self::DoublyAugmentedTwelfth => ("AA12", doubly_augmented(Self::AugmentedTwelfth)),
            Self::DoublyDiminishedTwelfth => ("dd12", doubly_diminished(Self::DiminishedTwelfth)),
            Self::DoublyAugmentedThirteenth => ("AA13", doubly_augmented(Self::AugmentedThirteenth)),
            Self::DoublyDiminishedThirteenth => ("dd13", doubly_diminished(Self::DiminishedThirteenth)),
            Self::DoublyAugmentedFourteenth => ("AA14", doubly_augmented(Self::AugmentedFourteenth)),
            Self::DoublyDiminishedFourteenth => ("dd14", doubly_diminished(Self::DiminishedFourteenth)),
        }
    }

    pub const fn label(self) -> &'static str {
        self.data().0
    }

    pub const fn vector(self) -> LatticeVec {
        self.data().1
    }

    /// The interval written `label`: every name of [`ALL_INTERVAL_NAMES`],
    /// written exactly (`AA9`, `dd5`), and the input spellings `P4` (read
    /// as `m4`) and `P5` (read as `M5`), which no MeloPresto name uses. `A4` is the augmented fourth, `M4` + `A1`.
    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "P4" => Some(Self::MinorFourth),
            "P5" => Some(Self::MajorFifth),
            _ => ALL_INTERVAL_NAMES.iter().copied().find(|name| name.label() == label),
        }
    }

    pub fn from_vector(vector: LatticeVec) -> Option<Self> {
        ALL_INTERVAL_NAMES
            .iter()
            .copied()
            .find(|name| name.vector() == vector)
    }
}

/// Every interval name of the catalogue (`Nomenclature.md` section 4): the
/// nineteen names the catalogue began with, first and in their order, so that
/// a vector that had a name keeps it; then, for each generic number 2 to 8,
/// the augmented name (the larger of the pair plus `A1`) and the diminished
/// name (the smaller of the pair less `A1`) that those lack; then the
/// compound names 9 to 14 (a simple interval plus `P8`, with the simple
/// interval's quality letter and its number raised by seven); then, for each
/// generic number 1 to 14, the doubly augmented name (the augmented interval
/// plus `A1`, written `AA`) and the doubly diminished name (the diminished
/// interval less `A1`, written `dd`, currently listed for 2 to 14).
/// The diminished unison comes last to preserve the existing order.
pub const ALL_INTERVAL_NAMES: [IntervalName; 81] = [
    IntervalName::P1,
    IntervalName::MinorSecond,
    IntervalName::MajorSecond,
    IntervalName::MinorThird,
    IntervalName::MajorThird,
    IntervalName::MinorFourth,
    IntervalName::MajorFourth,
    IntervalName::MinorFifth,
    IntervalName::MajorFifth,
    IntervalName::MinorSixth,
    IntervalName::MajorSixth,
    IntervalName::MinorSeventh,
    IntervalName::MajorSeventh,
    IntervalName::P8,
    IntervalName::AugmentedUnison,
    IntervalName::DiminishedSecond,
    IntervalName::AugmentedSecond,
    IntervalName::DiminishedThird,
    IntervalName::DiminishedFifth,
    IntervalName::AugmentedThird,
    IntervalName::DiminishedFourth,
    IntervalName::AugmentedFourth,
    IntervalName::AugmentedFifth,
    IntervalName::AugmentedSixth,
    IntervalName::DiminishedSixth,
    IntervalName::AugmentedSeventh,
    IntervalName::DiminishedSeventh,
    IntervalName::AugmentedOctave,
    IntervalName::DiminishedOctave,
    IntervalName::MinorNinth,
    IntervalName::MajorNinth,
    IntervalName::AugmentedNinth,
    IntervalName::DiminishedNinth,
    IntervalName::MinorTenth,
    IntervalName::MajorTenth,
    IntervalName::AugmentedTenth,
    IntervalName::DiminishedTenth,
    IntervalName::MinorEleventh,
    IntervalName::MajorEleventh,
    IntervalName::AugmentedEleventh,
    IntervalName::DiminishedEleventh,
    IntervalName::MinorTwelfth,
    IntervalName::MajorTwelfth,
    IntervalName::AugmentedTwelfth,
    IntervalName::DiminishedTwelfth,
    IntervalName::MinorThirteenth,
    IntervalName::MajorThirteenth,
    IntervalName::AugmentedThirteenth,
    IntervalName::DiminishedThirteenth,
    IntervalName::MinorFourteenth,
    IntervalName::MajorFourteenth,
    IntervalName::AugmentedFourteenth,
    IntervalName::DiminishedFourteenth,
    IntervalName::DoublyAugmentedUnison,
    IntervalName::DoublyAugmentedSecond,
    IntervalName::DoublyDiminishedSecond,
    IntervalName::DoublyAugmentedThird,
    IntervalName::DoublyDiminishedThird,
    IntervalName::DoublyAugmentedFourth,
    IntervalName::DoublyDiminishedFourth,
    IntervalName::DoublyAugmentedFifth,
    IntervalName::DoublyDiminishedFifth,
    IntervalName::DoublyAugmentedSixth,
    IntervalName::DoublyDiminishedSixth,
    IntervalName::DoublyAugmentedSeventh,
    IntervalName::DoublyDiminishedSeventh,
    IntervalName::DoublyAugmentedOctave,
    IntervalName::DoublyDiminishedOctave,
    IntervalName::DoublyAugmentedNinth,
    IntervalName::DoublyDiminishedNinth,
    IntervalName::DoublyAugmentedTenth,
    IntervalName::DoublyDiminishedTenth,
    IntervalName::DoublyAugmentedEleventh,
    IntervalName::DoublyDiminishedEleventh,
    IntervalName::DoublyAugmentedTwelfth,
    IntervalName::DoublyDiminishedTwelfth,
    IntervalName::DoublyAugmentedThirteenth,
    IntervalName::DoublyDiminishedThirteenth,
    IntervalName::DoublyAugmentedFourteenth,
    IntervalName::DoublyDiminishedFourteenth,
    IntervalName::DiminishedUnison,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Interval {
    name: Option<IntervalName>,
    vector: LatticeVec,
}

impl Interval {
    pub const fn named(name: IntervalName) -> Self {
        Self {
            name: Some(name),
            vector: name.vector(),
        }
    }

    pub fn raw(vector: LatticeVec) -> Self {
        Self {
            name: IntervalName::from_vector(vector),
            vector,
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        if let Some(rest) = label.strip_prefix('-') {
            let interval = Self::from_label(rest)?;
            return Some(Self::raw(-interval.vector()));
        }

        IntervalName::from_label(label).map(Self::named)
    }

    pub const fn name(self) -> Option<IntervalName> {
        self.name
    }

    pub const fn vector(self) -> LatticeVec {
        self.vector
    }

    pub fn label(self) -> Option<&'static str> {
        self.name.map(IntervalName::label)
    }
}

impl Add for Interval {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self::raw(self.vector + rhs.vector)
    }
}

pub const P1_INTERVAL: Interval = Interval::named(IntervalName::P1);
pub const M3: Interval = Interval::named(IntervalName::MajorThird);

pub const MINOR_3: Interval = Interval::named(IntervalName::MinorThird);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_intervals_have_canonical_vectors() {
        assert_eq!(IntervalName::MajorSecond.vector(), LatticeVec::new(-1, 2));
        assert_eq!(IntervalName::MinorSecond.vector(), LatticeVec::new(3, -5));
        assert_eq!(IntervalName::MajorFifth.vector(), LatticeVec::new(0, 1));
    }

    #[test]
    fn diminished_unison_is_the_opposite_of_the_augmented_unison() {
        let d1 = Interval::from_label("d1").expect("diminished unison").vector();
        assert_eq!(d1, LatticeVec::new(4, -7));
        assert_eq!(d1 + AUGMENTED_UNISON, P1);
        assert_eq!(d1 + P8, Interval::from_label("d8").unwrap().vector());
    }

    #[test]
    fn triadic_thirds_compose_to_the_fifth() {
        assert_eq!((M3 + MINOR_3).vector(), IntervalName::MajorFifth.vector());
        assert_eq!((MINOR_3 + M3).vector(), IntervalName::MajorFifth.vector());
    }

    #[test]
    fn every_interval_name_round_trips_through_label_and_vector() {
        for name in ALL_INTERVAL_NAMES {
            assert_eq!(IntervalName::from_label(name.label()), Some(name));
            assert_eq!(IntervalName::from_vector(name.vector()), Some(name));
        }
    }

    #[test]
    fn the_one_catalogue_follows_its_rule_and_is_one_to_one() {
        let labels: std::collections::BTreeSet<_> = ALL_INTERVAL_NAMES.iter().map(|name| name.label()).collect();
        let vectors: std::collections::BTreeSet<_> =
            ALL_INTERVAL_NAMES.iter().map(|name| (name.vector().nPer, name.vector().nGen)).collect();
        assert_eq!(ALL_INTERVAL_NAMES.len(), 81);
        assert_eq!(labels.len(), ALL_INTERVAL_NAMES.len());
        assert_eq!(vectors.len(), ALL_INTERVAL_NAMES.len());
        let first: Vec<&str> = ALL_INTERVAL_NAMES[..19].iter().map(|name| name.label()).collect();
        assert_eq!(
            first,
            ["P1", "m2", "M2", "m3", "M3", "m4", "M4", "m5", "M5", "m6", "M6", "m7", "M7", "P8", "A1", "d2", "A2", "d3", "d5"]
        );
        let label = |text: &str| IntervalName::from_label(text).unwrap_or_else(|| panic!("{text}")).vector();
        let a1 = IntervalName::AugmentedUnison.vector();
        let p8 = IntervalName::P8.vector();
        // A5 = M5 + A1; d7 = m7 - A1; m9 = m2 + P8; M11 = M4 + P8; A8 = P8 + A1; d8 = P8 - A1.
        assert_eq!(label("A5"), IntervalName::MajorFifth.vector() + a1);
        assert_eq!(label("d7"), IntervalName::MinorSeventh.vector() - a1);
        assert_eq!(label("m9"), IntervalName::MinorSecond.vector() + p8);
        assert_eq!(label("M11"), IntervalName::MajorFourth.vector() + p8);
        assert_eq!(label("A6"), LatticeVec::new(-5, 10));
        assert_eq!(label("A8"), p8 + a1);
        assert_eq!(label("d8"), p8 - a1);
        // A4 is the augmented fourth, as d5 is the minor fifth less A1.
        assert_eq!(label("A4"), IntervalName::MajorFourth.vector() + a1);
        assert_eq!(label("d5"), IntervalName::MinorFifth.vector() - a1);
        assert_eq!(IntervalName::from_vector(label("A5")).map(IntervalName::label), Some("A5"));
        assert_eq!(IntervalName::from_vector(p8 - a1).map(IntervalName::label), Some("d8"));
        // The input spellings P4 and P5 stay; no number above 14.
        assert_eq!(label("P4"), IntervalName::MinorFourth.vector());
        assert_eq!(label("P5"), IntervalName::MajorFifth.vector());
        assert_eq!(IntervalName::from_label("M15"), None);
        // A doubly augmented interval is an augmented interval plus A1, written
        // AA; a doubly diminished interval is a diminished interval less A1,
        // written dd (`Nomenclature.md` section 4).
        assert_eq!(label("AA9"), label("A9") + a1);
        assert_eq!(label("AA1"), a1 + a1);
        assert_eq!(label("AA4"), label("A4") + a1);
        assert_eq!(label("dd5"), label("d5") - a1);
        assert_eq!(label("dd8"), label("d8") - a1);
        assert_eq!(label("dd14"), label("d14") - a1);
        assert_eq!(IntervalName::from_vector(label("A9") + a1).map(IntervalName::label), Some("AA9"));
        for number in 1..=14 {
            assert_eq!(label(&format!("AA{number}")), label(&format!("A{number}")) + a1, "AA{number}");
        }
        for number in 2..=14 {
            assert_eq!(label(&format!("dd{number}")), label(&format!("d{number}")) - a1, "dd{number}");
        }
        // Preserve the published order, including the doubly altered names.
        let added: Vec<&str> = ALL_INTERVAL_NAMES[53..].iter().map(|name| name.label()).collect();
        assert_eq!(
            added,
            [
                "AA1", "AA2", "dd2", "AA3", "dd3", "AA4", "dd4", "AA5", "dd5", "AA6", "dd6", "AA7", "dd7", "AA8", "dd8",
                "AA9", "dd9", "AA10", "dd10", "AA11", "dd11", "AA12", "dd12", "AA13", "dd13", "AA14", "dd14", "d1"
            ]
        );
        // These spellings are outside the current catalogue.
        for text in ["dd1", "AAA9", "ddd5", "2A9", "A+9", "AA 9", "aa9", "Aa9", "AA15", "dd15", "AA0"] {
            assert_eq!(IntervalName::from_label(text), None, "{text}");
        }
    }

    #[test]
    fn label_parser_accepts_ji_ms_and_common_aliases() {
        assert_eq!(Interval::from_label("P5").unwrap().vector(), IntervalName::MajorFifth.vector());
        assert_eq!(
            Interval::from_label("d5").unwrap().vector(),
            LatticeVec::new(8, -13)
        );
        assert_ne!(
            Interval::from_label("d5").unwrap().vector(),
            IntervalName::MinorFifth.vector(),
            "d5 (500¢) must stay distinct from m5 (600¢)"
        );
        assert_eq!(
            Interval::from_label("-d2").unwrap().vector(),
            LatticeVec::new(-7, 12)
        );
    }
}
