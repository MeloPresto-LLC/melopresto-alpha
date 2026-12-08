// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! The agreed grammar of `Plans/Chord_Naming_Interval_Adjuncts.md` (changes 1
//! to 4): a note the shape root's mode does not supply is written in the tail
//! as an interval from the shape root, the exceptional bass as the simple
//! interval from the shape root up to the bass, and the anchors stay
//! note-class labels. The rows are the plan's table of examples.

use melo_chord::{
    normalize, ChordEvidence, ChordName, ChordNameError, ChordRecord, Natural, NoteClassLabels, Normalized,
};
use melo_note_class::CanonicalNoteClassName;

fn canonical() -> NoteClassLabels {
    NoteClassLabels::new(CanonicalNoteClassName::ALL.iter().map(|name| (name.note_class(), name.as_str().to_string())))
        .unwrap()
}

fn natural(label: &str) -> Natural {
    Natural::new(canonical().note_class(label).unwrap()).unwrap()
}

/// The sounding notes of a name, by generic degree above its application base.
fn sounding(name: &str) -> Vec<String> {
    let labels = canonical();
    let parsed = ChordName::parse(name, &labels).unwrap_or_else(|error| panic!("{name}: {error:?}"));
    assert_eq!(parsed.write(&labels), name);
    let notes = parsed.notes().unwrap_or_else(|error| panic!("{name}: {error:?}"));
    notes.sounding.iter().map(|note| labels.label(*note).to_string()).collect()
}

fn named(notes: &[i64], root: i64, mode: &str, shape_root: Option<&str>, bass: Option<i64>) -> String {
    let labels = canonical();
    let record = ChordRecord {
        notes: notes.to_vec(),
        mode_tonic: natural(mode),
        bass,
        analytical_root: Some(root),
        analytical_root_sounded: true,
        application_base: None,
        shape_root: shape_root.map(natural),
        borrowed_from_mode: None,
        next_application_base: None,
        next_bass: None,
    };
    match normalize(&ChordEvidence::Chord(record), &labels) {
        Normalized::Named { name, .. } => name.write(&labels),
        other => panic!("{notes:?}: {other:?}"),
    }
}

#[test]
fn the_plans_names_denote_their_chords() {
    assert_eq!(sounding("Mi:So7+m9"), ["Mi", "Fa", "Si", "Ti", "Re"]);
    assert_eq!(sounding("Mi:So7+m9,m13"), ["Mi", "Fa", "Si", "Ti", "Do", "Re"]);
    assert_eq!(sounding("Mi:So7+m10"), ["Mi", "So", "Si", "Ti", "Re"]);
    assert_eq!(sounding("Mi:So7+A9"), ["Mi", "Fy", "Si", "Ti", "Re"]);
    assert_eq!(sounding("Re:So7+A12"), ["Re", "Fi", "La", "Li", "Do"]);
    assert_eq!(sounding("La5+M6"), ["La", "Do", "Mi", "Fi"]);
    assert_eq!(sounding("La5+M7"), ["La", "Do", "Mi", "Si"]);
    assert_eq!(sounding("Do7+M11"), ["Do", "Mi", "Fi", "So", "Ti"]);
    assert_eq!(sounding("Fa3+A6"), ["Fa", "La", "Ri"]);
    assert_eq!(sounding("Fa5+A6"), ["Fa", "La", "Do", "Ri"]);
    assert_eq!(sounding("Fa5+A6,m7"), ["Fa", "La", "Do", "Ri", "Me"]);
    assert_eq!(sounding("Ti:m3³/d7"), ["Ti", "Re", "Fa", "Le"]);
}

#[test]
fn a_tail_interval_is_numbered_by_the_degree_it_is_written_at() {
    // A tail element names a degree above the stack's numeral (rule 3), and
    // an interval's number is that degree. The plan's table writes `Mi7+M3`
    // and `Re:So7+A5`; after a seventh the major third above Mi is `M10`, and
    // the augmented fifth above So is `A12`.
    assert_eq!(sounding("Mi7+M10"), ["Mi", "So", "Si", "Ti", "Re"]);
    assert!(matches!(
        ChordName::parse("Mi7+M3", &canonical()),
        Err(ChordNameError::TailDegreeReached { degree: 3 })
    ));
    assert!(matches!(
        ChordName::parse("Re:So7+A5", &canonical()),
        Err(ChordNameError::TailDegreeReached { degree: 5 })
    ));
}

#[test]
fn the_normalizer_writes_the_plans_names() {
    assert_eq!(named(&[2, 6, 3, 0, -3], 2, "La", Some("So"), None), "Mi:So7+m9");
    assert_eq!(named(&[2, 6, 3, 0, -3, -2], 2, "La", Some("So"), None), "Mi:So7+m9,m13");
    assert_eq!(named(&[2, 6, 3, 0, -1], 2, "La", Some("So"), None), "Mi:So7+m10");
    assert_eq!(named(&[2, 6, 3, 0, -1], 2, "La", Some("Mi"), None), "Mi7+M10");
    assert_eq!(named(&[2, 6, 3, 0, 11], 2, "La", Some("So"), None), "Mi:So7+A9");
    assert_eq!(named(&[0, 4, 1, -2, 8], 0, "Do", Some("So"), None), "Re:So7+A12");
    assert_eq!(named(&[1, -2, 2, 4], 1, "La", Some("La"), None), "La5+M6");
    assert_eq!(named(&[1, -2, 2, 6], 1, "La", Some("La"), None), "La5+M7");
    assert_eq!(named(&[-2, 2, -1, 3, 4], -2, "Do", Some("Do"), None), "Do7+M11");
    assert_eq!(named(&[-3, 1, 7], -3, "La", Some("Fa"), None), "Fa3+A6");
    assert_eq!(named(&[-3, 1, -2, 7], -3, "La", Some("Fa"), None), "Fa5+A6");
    assert_eq!(named(&[-3, 1, -2, 7, -5], -3, "La", Some("Fa"), None), "Fa5+A6,m7");
    assert_eq!(named(&[3, 0, -3, -6], 3, "La", None, Some(-6)), "Ti:m3³/d7");
}

#[test]
fn the_earlier_spellings_are_refused() {
    let labels = canonical();
    assert!(matches!(
        ChordName::parse("Mi:So7+Le", &labels),
        Err(ChordNameError::SyllableInTail { text }) if text == "Le"
    ));
    assert!(matches!(
        ChordName::parse("Ti:m3³/Le", &labels),
        Err(ChordNameError::SyllableAsBass { text }) if text == "Le"
    ));
    assert!(matches!(
        ChordName::parse("Do:So5+M11/Ti", &labels),
        Err(ChordNameError::SyllableAsBass { .. })
    ));
}

#[test]
fn an_interval_bass_is_simple_and_measured_from_the_application_base() {
    // Do:So5+Fi/Ti in the earlier grammar: Fi is a major seventh above So,
    // and the bass Ti a major seventh above Do.
    assert_eq!(sounding("Do:So5+M7/M7"), ["Do", "Mi", "So", "Ti"]);
    let labels = canonical();
    assert!(matches!(ChordName::parse("Ti:m3³/d14", &labels), Err(ChordNameError::BassIntervalNotSimple { .. })));
    // A bass the shape root's mode supplies is a degree.
    assert!(matches!(ChordName::parse("Do5/M3", &labels), Err(ChordNameError::ModalBassAsInterval { degree: 3 })));
}

/// The sounding notes of a name as a set of labels.
fn sounding_set(name: &str) -> std::collections::BTreeSet<String> {
    sounding(name).into_iter().collect()
}

fn set(labels: &[&str]) -> std::collections::BTreeSet<String> {
    labels.iter().map(|label| label.to_string()).collect()
}

#[test]
fn a_doubly_augmented_or_doubly_diminished_interval_names_a_tail_note_and_a_bass() {
    // `Nomenclature.md` section 4: a doubly augmented interval is an augmented
    // interval plus A1, written AA; a doubly diminished interval is a
    // diminished interval less A1, written dd. The earlier `Le:Fa5+Sy` (Fa La
    // Do Sy over Le) is `Le:Fa5+AA9`: Sy is sixteen fifths above Fa, an AA9.
    assert_eq!(sounding_set("Le:Fa5+AA9"), set(&["Le", "Do", "Me", "Ty"]));
    assert_eq!(named(&[-6, -5, -2, 10], -6, "Do", Some("Fa"), None), "Le:Fa5+AA9");
    // The earlier `Si:Ti5+Tu/3`: Tu is fourteen fifths below Ti, a dd8 after the fifth.
    assert_eq!(sounding_set("Si:Ti5+dd8/3"), set(&["Si", "Ti", "Re", "Se"]));
    assert_eq!(named(&[-8, 0, 3, 6], 6, "Do", Some("Ti"), Some(3)), "Si:Ti5+dd8/3");
    // A bass: the simple interval for fourteen fifths up is AA1 and for
    // fourteen fifths down dd8, as A1 and d8 are for seven.
    let labels = canonical();
    let bass = |name: &str| {
        let parsed = ChordName::parse(name, &labels).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!(parsed.write(&labels), name);
        labels.label(parsed.notes().unwrap().bass).to_string()
    };
    assert_eq!(bass("Do5/AA1"), "Dy");
    assert_eq!(bass("Do5/dd8"), "Du");
    assert_eq!(bass("Fe:Do5/AA4"), "Ty");
    assert!(matches!(ChordName::parse("Do5/AA8", &labels), Err(ChordNameError::BassIntervalNotSimple { .. })));
    assert!(matches!(ChordName::parse("Do5/dd9", &labels), Err(ChordNameError::BassIntervalNotSimple { .. })));
    assert!(matches!(ChordName::parse("Do5+2A9", &labels), Err(ChordNameError::UnreadableAdjunct { .. })));
    assert!(matches!(ChordName::parse("Do5/AA 1", &labels), Err(ChordNameError::UnreadableBass { .. })));
}
