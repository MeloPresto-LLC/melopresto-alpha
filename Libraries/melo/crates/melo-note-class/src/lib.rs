#![allow(non_snake_case)]

use dt_lattice::LatticePoint;
use std::str::FromStr;

pub const MIN_NGEN: i32 = -17;
pub const MAX_NGEN: i32 = 17;
/// Owner-selected identifier for the 35-member canonical naming contract.
pub const NOTE_CLASS_NAMES_CONTRACT: &str = "31NoteClassNames";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfScope {
    pub nGen: i32,
}

impl std::fmt::Display for OutOfScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "nGen = {} is outside MeloPresto scope [{MIN_NGEN}, +{MAX_NGEN}]", self.nGen)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoteClass {
    nGen: i32,
}

impl NoteClass {
    pub fn from_nGen(nGen: i32) -> Result<Self, OutOfScope> {
        if (MIN_NGEN..=MAX_NGEN).contains(&nGen) {
            Ok(Self { nGen })
        } else {
            Err(OutOfScope { nGen })
        }
    }

    pub fn from_point(point: LatticePoint) -> Result<Self, OutOfScope> {
        Self::from_nGen(point.nGen)
    }

    pub const fn nGen(self) -> i32 {
        self.nGen
    }

    pub const fn accidental_kind(self) -> AccidentalKind {
        match self.nGen {
            -17..=-11 => AccidentalKind::DoubleFlat,
            -10..=-4 => AccidentalKind::Flat,
            -3..=3 => AccidentalKind::Natural,
            4..=10 => AccidentalKind::Sharp,
            11..=17 => AccidentalKind::DoubleSharp,
            _ => panic!(),
        }
    }

    pub fn canonical_name(self) -> CanonicalNoteClassName {
        CanonicalNoteClassName::from_note_class(self)
    }

    pub fn from_canonical_name(name: CanonicalNoteClassName) -> Self {
        name.note_class()
    }
}

/// Accidental position in stack-of-fifths order.
///
/// The derived ordering is musically meaningful: it matches the left-to-right
/// order of a P5 stack on a Wicki-Hayden button-field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccidentalKind {
    DoubleFlat,
    Flat,
    Natural,
    Sharp,
    DoubleSharp,
}

/// Canonical MeloPresto note-class names in stack-of-fifths order.
///
/// These names are semantic identifiers for the 35 in-scope MeloPresto note classes,
/// not localized display labels. Alternative display traditions belong in the
/// SDK/adoption label-pack surface.
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CanonicalNoteClassName {
    Fu = -17,
    Du = -16,
    Su = -15,
    Ru = -14,
    Lu = -13,
    Mu = -12,
    Tu = -11,
    Fe = -10,
    De = -9,
    Se = -8,
    Ra = -7,
    Le = -6,
    Me = -5,
    Te = -4,
    Fa = -3,
    Do = -2,
    So = -1,
    Re = 0,
    La = 1,
    Mi = 2,
    Ti = 3,
    Fi = 4,
    Di = 5,
    Si = 6,
    Ri = 7,
    Li = 8,
    My = 9,
    Ty = 10,
    Fy = 11,
    Dy = 12,
    Sy = 13,
    Ry = 14,
    Ly = 15,
    Mw = 16,
    Tw = 17,
}

impl CanonicalNoteClassName {
    pub const ALL: [Self; 35] = [
        Self::Fu,
        Self::Du,
        Self::Su,
        Self::Ru,
        Self::Lu,
        Self::Mu,
        Self::Tu,
        Self::Fe,
        Self::De,
        Self::Se,
        Self::Ra,
        Self::Le,
        Self::Me,
        Self::Te,
        Self::Fa,
        Self::Do,
        Self::So,
        Self::Re,
        Self::La,
        Self::Mi,
        Self::Ti,
        Self::Fi,
        Self::Di,
        Self::Si,
        Self::Ri,
        Self::Li,
        Self::My,
        Self::Ty,
        Self::Fy,
        Self::Dy,
        Self::Sy,
        Self::Ry,
        Self::Ly,
        Self::Mw,
        Self::Tw,
    ];

    pub const fn nGen(self) -> i32 {
        self as i8 as i32
    }

    pub fn note_class(self) -> NoteClass {
        NoteClass::from_nGen(self.nGen()).expect("canonical names are always in MeloPresto scope")
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fu => "Fu",
            Self::Du => "Du",
            Self::Su => "Su",
            Self::Ru => "Ru",
            Self::Lu => "Lu",
            Self::Mu => "Mu",
            Self::Tu => "Tu",
            Self::Fe => "Fe",
            Self::De => "De",
            Self::Se => "Se",
            Self::Ra => "Ra",
            Self::Le => "Le",
            Self::Me => "Me",
            Self::Te => "Te",
            Self::Fa => "Fa",
            Self::Do => "Do",
            Self::So => "So",
            Self::Re => "Re",
            Self::La => "La",
            Self::Mi => "Mi",
            Self::Ti => "Ti",
            Self::Fi => "Fi",
            Self::Di => "Di",
            Self::Si => "Si",
            Self::Ri => "Ri",
            Self::Li => "Li",
            Self::My => "My",
            Self::Ty => "Ty",
            Self::Fy => "Fy",
            Self::Dy => "Dy",
            Self::Sy => "Sy",
            Self::Ry => "Ry",
            Self::Ly => "Ly",
            Self::Mw => "Mw",
            Self::Tw => "Tw",
        }
    }

    pub fn from_nGen(nGen: i32) -> Result<Self, OutOfScope> {
        Self::ALL
            .into_iter()
            .find(|name| name.nGen() == nGen)
            .ok_or(OutOfScope { nGen })
    }

    pub fn from_note_class(note_class: NoteClass) -> Self {
        Self::from_nGen(note_class.nGen()).expect("NoteClass validates the MeloPresto scope")
    }
}

impl std::fmt::Display for CanonicalNoteClassName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseCanonicalNoteClassNameError;

impl FromStr for CanonicalNoteClassName {
    type Err = ParseCanonicalNoteClassNameError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|name| name.as_str() == s)
            .ok_or(ParseCanonicalNoteClassNameError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_classes_cover_the_35_name_vocabulary() {
        assert_eq!(NOTE_CLASS_NAMES_CONTRACT, "31NoteClassNames");
        assert!(NoteClass::from_nGen(-17).is_ok());
        assert!(NoteClass::from_nGen(17).is_ok());
        assert!(NoteClass::from_nGen(-18).is_err());
        assert!(NoteClass::from_nGen(18).is_err());
    }

    #[test]
    fn canonical_names_are_in_nGen_order() {
        let pairs: Vec<_> = CanonicalNoteClassName::ALL
            .iter()
            .map(|name| (name.nGen(), name.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                (-17, "Fu"),
                (-16, "Du"),
                (-15, "Su"),
                (-14, "Ru"),
                (-13, "Lu"),
                (-12, "Mu"),
                (-11, "Tu"),
                (-10, "Fe"),
                (-9, "De"),
                (-8, "Se"),
                (-7, "Ra"),
                (-6, "Le"),
                (-5, "Me"),
                (-4, "Te"),
                (-3, "Fa"),
                (-2, "Do"),
                (-1, "So"),
                (0, "Re"),
                (1, "La"),
                (2, "Mi"),
                (3, "Ti"),
                (4, "Fi"),
                (5, "Di"),
                (6, "Si"),
                (7, "Ri"),
                (8, "Li"),
                (9, "My"),
                (10, "Ty"),
                (11, "Fy"),
                (12, "Dy"),
                (13, "Sy"),
                (14, "Ry"),
                (15, "Ly"),
                (16, "Mw"),
                (17, "Tw"),
            ]
        );
    }

    #[test]
    fn canonical_name_round_trips_nGen_note_class_and_strings() {
        for name in CanonicalNoteClassName::ALL {
            assert_eq!(
                CanonicalNoteClassName::from_nGen(name.nGen()).unwrap(),
                name
            );
            assert_eq!(name.note_class().canonical_name(), name);
            assert_eq!(NoteClass::from_canonical_name(name).canonical_name(), name);
            assert_eq!(
                name.to_string().parse::<CanonicalNoteClassName>().unwrap(),
                name
            );
        }
    }

    #[test]
    fn out_of_scope_nGenes_fail_for_canonical_names() {
        assert_eq!(
            CanonicalNoteClassName::from_nGen(-18),
            Err(OutOfScope { nGen: -18 })
        );
        assert_eq!(
            CanonicalNoteClassName::from_nGen(18),
            Err(OutOfScope { nGen: 18 })
        );
    }

    #[test]
    fn double_accidental_edges_have_canonical_names() {
        assert_eq!(
            CanonicalNoteClassName::from_nGen(-17).unwrap(),
            CanonicalNoteClassName::Fu
        );
        assert_eq!(CanonicalNoteClassName::Fu.as_str(), "Fu");
        assert_eq!("Fu".parse::<CanonicalNoteClassName>().unwrap().nGen(), -17);
        assert_eq!(
            CanonicalNoteClassName::from_nGen(17).unwrap(),
            CanonicalNoteClassName::Tw
        );
        assert_eq!(CanonicalNoteClassName::Tw.as_str(), "Tw");
        assert_eq!("Tw".parse::<CanonicalNoteClassName>().unwrap().nGen(), 17);
    }

    #[test]
    fn accidental_kind_covers_all_five_name_sets() {
        let expected = [
            (-17, AccidentalKind::DoubleFlat),
            (-11, AccidentalKind::DoubleFlat),
            (-10, AccidentalKind::Flat),
            (-4, AccidentalKind::Flat),
            (-3, AccidentalKind::Natural),
            (3, AccidentalKind::Natural),
            (4, AccidentalKind::Sharp),
            (10, AccidentalKind::Sharp),
            (11, AccidentalKind::DoubleSharp),
            (17, AccidentalKind::DoubleSharp),
        ];
        for (nGen, accidental_kind) in expected {
            assert_eq!(
                NoteClass::from_nGen(nGen).unwrap().accidental_kind(),
                accidental_kind
            );
        }
    }

    #[test]
    fn pure_theory_can_use_canonical_variants_without_display_packs() {
        let name = CanonicalNoteClassName::Di;
        assert_eq!(name.note_class().nGen(), 5);
        assert_eq!(NoteClass::from_nGen(5).unwrap().canonical_name(), name);
    }
}
