// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! A MeloPresto chord name as a structure, and its text in a caller's labels.
//!
//! The grammar is *The MeloPresto Chord-Naming System* sections 1.1 and 6:
//! `[ ! ] [ Rr @ ] [ application_base : ] shape [ + tail ] [ / bass ]`, where
//! a shape is a shape root's canonical stack truncated at a numeral, or a
//! stack of identical intervals `m3ᴺ` or `M3ᴺ`; and the documented-unknown name
//! `?@` followed by the note list (rule 17). The application base is the
//! note the shape is applied to; the shape root is the syllable whose mode's
//! stack is played.
//!
//! Only the anchors (the application base, and the analytical root when
//! stated) are note classes. A tail element is a degree of the shape root's
//! mode (a bare numeral) or an interval name measured from the shape root;
//! the bass is a degree of that mode or the simple interval from the shape
//! root up to the bass (`Plans/Chord_Naming_Interval_Adjuncts.md`, changes 1
//! to 4). A note-class label in the tail or as the bass is refused.
//!
//! Every degree and every interval of `Xx N + tail / bass` is read from the
//! shape root `Xx`, the bass included: the bass belongs to the shape. The
//! colon applies the whole shape to the application base, which keeps every
//! interval, and `Rr@` and `!` change no degree and no interval. A stack of
//! identical intervals has no shape root; its bass interval is read from the
//! stack's first note, the application base.
//!
//! A tail names only what the stack numeral and the bare numerals cannot: an
//! element at degree N + 2 that the mode supplies is the next third of the
//! stack and is written by raising the numeral (`Do9`, never `Do7+9`), and a
//! note the mode supplies is a bare numeral, never an interval (`Do5+6`,
//! never `Do5+M6`).

use crate::bass_degree::{BassDegree, ChordModeFrame};
use crate::diatonic;
use crate::interval_names;
use crate::labels::NoteClassLabels;
use melo_intervals::IntervalName;
use melo_note_class::NoteClass;
use std::fmt;

/// The superscript digits a symmetric count is written with, by value.
const SUPERSCRIPT_DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];

/// The accidental signs that never appear in a chord name outside a label
/// (section 1.2 rule 3).
const ACCIDENTAL_SIGNS: [char; 6] = ['♯', '♭', '♮', '#', '\u{1D12A}', '\u{1D12B}'];

/// The fewest identical intervals a symmetric shape stacks.
const MIN_SYMMETRIC_COUNT: u32 = 2;

/// The numerals that truncate a canonical stack (section 1.2 rule 2).
pub const STACK_NUMERALS: [u8; 6] = [3, 5, 7, 9, 11, 13];

/// The lowest and highest degree a bare numeral in the tail names (section 6, `tailnum`).
pub const TAIL_DEGREES: (u8, u8) = (2, 13);

/// One element of the adjunction tail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adjunct {
    /// A bare numeral: a degree of the shape root's mode.
    Degree(u8),
    /// A note the shape root's mode does not supply, as the interval from the
    /// shape root to it; the interval's number is the degree it is written at.
    Interval(IntervalName),
}

/// The stacked interval of a symmetric shape: the interval that a stack of
/// identical intervals repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackedInterval {
    MinorThird,
    MajorThird,
}

impl StackedInterval {
    pub const ALL: [Self; 2] = [Self::MinorThird, Self::MajorThird];

    /// The interval's name.
    pub const fn name(self) -> IntervalName {
        match self {
            Self::MinorThird => IntervalName::MinorThird,
            Self::MajorThird => IntervalName::MajorThird,
        }
    }
}

/// The shape of a functional chord name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// The canonical stack of `shape_root` truncated at `numeral` (none: the
    /// bare shape root, which needs a tail), with its adjunction tail.
    Tertian { shape_root: NoteClass, numeral: Option<u8>, tail: Vec<Adjunct> },
    /// A stack of `count` identical intervals `interval`, from the application base.
    Symmetric { interval: StackedInterval, count: u32 },
}

/// The bass a name states after its slash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BassSelector {
    /// A degree of the shape root's mode, transplanted with the shape.
    Degree(BassDegree),
    /// The exceptional bass, a note the shape root's mode does not supply or
    /// any bass of a symmetric shape, as the simple interval up to it from the
    /// shape root (from the stack's first note for a symmetric shape).
    Interval(IntervalName),
}

/// A chord name with a shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionalName {
    /// False when the analytical root does not sound (the leading `!`).
    pub analytical_root_sounded: bool,
    /// `Rr@`: an analytical root other than the default one.
    pub analytical_root: Option<NoteClass>,
    /// The note the shape is applied to, written before the colon; none for
    /// a native tertian name, whose application base is its shape root.
    pub application_base: Option<NoteClass>,
    pub shape: Shape,
    pub bass: Option<BassSelector>,
}

/// A chord name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChordName {
    Functional(FunctionalName),
    /// Rule 17, `?@` and the note list: the bass first, then ascending
    /// generic degree above the bass. A note that has the bass's letter stands
    /// first when it lies sharpward of the bass (degree 1) and last when it
    /// lies flatward (the octave above the bass).
    DocumentedUnknown(Vec<NoteClass>),
}

/// The slot of a chord name a label was read in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameSlot {
    AnalyticalRoot,
    ApplicationBase,
}

/// Why a chord name is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChordNameError {
    /// The name is empty.
    Empty,
    /// The name starts or ends with white space.
    SurroundingBlank,
    /// An accidental sign stands in the name outside any label (rule 3).
    AccidentalSign { sign: char },
    /// More than one `!`, or a `!` not at the start.
    MisplacedSilentRootSign,
    /// The obsolete silent-root sign `~`.
    ObsoleteSilentRootSign,
    /// More than one slash.
    RepeatedSlash,
    /// More than one `@`.
    RepeatedAt,
    /// More than one colon.
    RepeatedColon,
    /// The text in a slot is not a label of the table.
    UnknownLabel { slot: NameSlot, text: String },
    /// The shape is neither a symmetric shape nor a shape root with a numeral or tail.
    UnreadableShape { text: String },
    /// The shape root is not one of the seven naturals.
    ShapeRootNotNatural { n_gen: i32 },
    /// The numeral after the shape root is not 3, 5, 7, 9, 11 or 13.
    NumeralNotStack { text: String },
    /// A bare shape root without a tail.
    BareShapeRoot,
    /// A symmetric count is less than two.
    SymmetricCountTooSmall { count: u32, min: u32 },
    /// An empty element in the tail.
    EmptyAdjunct,
    /// A bare numeral in the tail outside 2 to 13.
    TailDegreeOutOfRange { text: String },
    /// A note-class label in the tail, where a note outside the shape root's
    /// mode is written as an interval name.
    SyllableInTail { text: String },
    /// A tail element that is neither a numeral nor an interval name.
    UnreadableAdjunct { text: String },
    /// The tail does not ascend by written degree (rule 3).
    TailNotAscending,
    /// A tail element names a degree the stack already reached.
    TailDegreeReached { degree: u32 },
    /// A tail element names the note of the mode at `degree`, the next third
    /// of the stack, which the stack numeral `numeral` writes instead.
    TailContinuesStack { degree: u32, numeral: u8 },
    /// A tail interval names a note the shape root's mode supplies as `degree`.
    ModalTailAsInterval { degree: u32 },
    /// A symmetric shape without an application base (rule 10).
    SymmetricWithoutBase,
    /// The application base equals the shape root (rule 4: never `Xx:Xx`).
    BaseIsShapeRoot,
    /// `Rr@` states the default analytical root.
    RedundantAnalyticalRoot,
    /// A bass degree of a symmetric shape, which has no mode.
    SymmetricBassDegree,
    /// The bass degree lands outside the 35 note classes.
    BassDegreeOutsideField { degree: u8 },
    /// A note-class label as the bass, where an exceptional bass is written
    /// as an interval name.
    SyllableAsBass { text: String },
    /// The bass is neither a degree from 1 to 7 nor an interval name.
    UnreadableBass { text: String },
    /// The bass interval is not simple.
    BassIntervalNotSimple { text: String },
    /// The bass interval lands outside the 35 note classes.
    BassOutsideField { n_gen: i32 },
    /// An exceptional bass that the shape root's mode supplies as `degree`.
    ModalBassAsInterval { degree: u8 },
    /// A silent default root needs an explicit bass.
    SilentRootNeedsBass,
    /// The silent analytical root is the bass.
    SilentRootIsBass,
    /// A documented-unknown name contains a sign of the functional grammar.
    DocumentedUnknownSign { sign: char },
    /// A documented-unknown note list cannot be read as labels.
    DocumentedUnknownUnreadable { text: String },
    /// A documented-unknown note list has fewer than two notes.
    DocumentedUnknownTooFew,
    /// A documented-unknown note list repeats a note.
    DocumentedUnknownRepeated,
    /// A documented-unknown note list does not ascend by generic degree above the bass.
    DocumentedUnknownNotAscending,
}

impl fmt::Display for ChordNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "a chord name is a non-empty string"),
            Self::SurroundingBlank => write!(f, "a chord name carries no surrounding blanks"),
            Self::AccidentalSign { sign } => write!(f, "no accidental sign appears in a chord name; found {sign:?}"),
            Self::MisplacedSilentRootSign => write!(f, "one leading ! only"),
            Self::ObsoleteSilentRootSign => write!(f, "the silent-root sign is !, not ~"),
            Self::RepeatedSlash => write!(f, "one slash only"),
            Self::RepeatedAt => write!(f, "one @ only"),
            Self::RepeatedColon => write!(f, "one colon only"),
            Self::UnknownLabel { slot, text } => write!(f, "{text:?} is not a note-class label ({slot:?})"),
            Self::UnreadableShape { text } => write!(f, "{text:?} is not a chord shape"),
            Self::ShapeRootNotNatural { n_gen } => write!(f, "the shape root at nGen {n_gen} is not a natural"),
            Self::NumeralNotStack { text } => write!(f, "the stack numeral {text} is not 3, 5, 7, 9, 11 or 13"),
            Self::BareShapeRoot => write!(f, "a bare shape root is a base only when a tail follows"),
            Self::SymmetricCountTooSmall { count, .. } => write!(f, "a symmetric shape stacks at least two intervals; got {count}"),
            Self::EmptyAdjunct => write!(f, "an empty tail element"),
            Self::TailDegreeOutOfRange { text } => write!(f, "a tail numeral names a degree from 2 to 13; got {text}"),
            Self::SyllableInTail { text } => {
                write!(f, "the note-class label {text:?} in the tail; write the interval from the shape root")
            }
            Self::UnreadableAdjunct { text } => write!(f, "{text:?} is neither a numeral nor an interval name"),
            Self::TailNotAscending => write!(f, "tail elements ascend by written degree"),
            Self::TailDegreeReached { degree } => write!(f, "a tail element names degree {degree}, which the stack reached"),
            Self::TailContinuesStack { degree, numeral } => {
                write!(f, "a tail element names degree {degree}, the next third of the stack; write the numeral {numeral}")
            }
            Self::ModalTailAsInterval { degree } => write!(f, "the mode supplies this note; write +{degree}"),
            Self::SymmetricWithoutBase => write!(f, "a symmetric shape states its application base"),
            Self::BaseIsShapeRoot => write!(f, "the application base is the shape root"),
            Self::RedundantAnalyticalRoot => write!(f, "the stated analytical root is the default one"),
            Self::SymmetricBassDegree => write!(f, "a symmetric shape has no mode; its bass is an exceptional bass"),
            Self::BassDegreeOutsideField { degree } => write!(f, "bass degree {degree} is outside the 35 note classes"),
            Self::SyllableAsBass { text } => {
                write!(f, "the note-class label {text:?} as the bass; write the interval from the shape root")
            }
            Self::UnreadableBass { text } => write!(f, "{text:?} is neither a bass degree nor an interval name"),
            Self::BassIntervalNotSimple { text } => write!(f, "the bass interval {text} is not simple"),
            Self::BassOutsideField { n_gen } => write!(f, "the bass lands at nGen {n_gen}, outside the 35 note classes"),
            Self::ModalBassAsInterval { degree } => write!(f, "the mode supplies this bass; write /{degree}"),
            Self::SilentRootNeedsBass => write!(f, "a silent root needs an explicit bass"),
            Self::SilentRootIsBass => write!(f, "the silent root cannot be the bass"),
            Self::DocumentedUnknownSign { sign } => write!(f, "a documented-unknown name takes no {sign:?}"),
            Self::DocumentedUnknownUnreadable { text } => write!(f, "{text:?} is not a list of note-class labels"),
            Self::DocumentedUnknownTooFew => write!(f, "a documented-unknown name lists at least two notes"),
            Self::DocumentedUnknownRepeated => write!(f, "a documented-unknown name lists each note once"),
            Self::DocumentedUnknownNotAscending => {
                write!(f, "a documented-unknown name ascends by generic degree above the bass")
            }
        }
    }
}

impl std::error::Error for ChordNameError {}

/// Write a symmetric count in superscript digits.
fn superscript(count: u32) -> String {
    count.to_string().chars().map(|digit| SUPERSCRIPT_DIGITS[digit.to_digit(10).unwrap() as usize]).collect()
}

impl Shape {
    /// The shape root of a tertian shape.
    pub fn shape_root(&self) -> Option<NoteClass> {
        match self {
            Self::Tertian { shape_root, .. } => Some(*shape_root),
            Self::Symmetric { .. } => None,
        }
    }

    fn write(&self, labels: &NoteClassLabels) -> String {
        match self {
            Self::Tertian { shape_root, numeral, tail } => {
                let mut text = labels.label(*shape_root).to_string();
                if let Some(numeral) = numeral {
                    text.push_str(&numeral.to_string());
                }
                if !tail.is_empty() {
                    text.push('+');
                    let parts: Vec<String> = tail
                        .iter()
                        .map(|adjunct| match adjunct {
                            Adjunct::Degree(degree) => degree.to_string(),
                            Adjunct::Interval(interval) => interval.label().to_string(),
                        })
                        .collect();
                    text.push_str(&parts.join(","));
                }
                text
            }
            Self::Symmetric { interval, count } => format!("{}{}", interval.name().label(), superscript(*count)),
        }
    }
}

impl FunctionalName {
    /// The note the shape is applied to: the stated base, or a native
    /// tertian name's shape root.
    pub fn base(&self) -> NoteClass {
        self.application_base
            .or_else(|| self.shape.shape_root())
            .expect("a checked symmetric name states its application base")
    }

    /// The analytical root: `Rr` when stated, the application base otherwise.
    pub fn root(&self) -> NoteClass {
        self.analytical_root.unwrap_or_else(|| self.base())
    }

    fn frame(&self) -> Option<ChordModeFrame> {
        let shape_root = self.shape.shape_root()?;
        ChordModeFrame::new(shape_root, self.base()).ok()
    }

    /// The bass note the bass selector names.
    pub(crate) fn resolve_bass(&self) -> Result<Option<NoteClass>, ChordNameError> {
        match self.bass {
            None => Ok(None),
            Some(BassSelector::Degree(degree)) => {
                let frame = self.frame().ok_or(ChordNameError::SymmetricBassDegree)?;
                frame
                    .resolve(degree)
                    .map(Some)
                    .map_err(|_| ChordNameError::BassDegreeOutsideField { degree: degree.get() })
            }
            Some(BassSelector::Interval(interval)) => {
                // The interval is read from the shape root (or a symmetric
                // stack's first note); applying the shape to the base keeps
                // it, so the bass is that interval above the base.
                if !interval_names::is_simple(interval) {
                    return Err(ChordNameError::BassIntervalNotSimple { text: interval.label().to_string() });
                }
                let n_gen = self.base().nGen() + interval.vector().nGen;
                let note = NoteClass::from_nGen(n_gen).map_err(|_| ChordNameError::BassOutsideField { n_gen })?;
                if let Some(frame) = self.frame() {
                    if let Ok(degree) = frame.degree_of(note) {
                        return Err(ChordNameError::ModalBassAsInterval { degree: degree.get() });
                    }
                }
                Ok(Some(note))
            }
        }
    }

    /// Check everything the grammar requires of the structure.
    pub fn check(&self) -> Result<(), ChordNameError> {
        match &self.shape {
            Shape::Tertian { shape_root, numeral, tail } => {
                if !diatonic::is_natural(shape_root.nGen()) {
                    return Err(ChordNameError::ShapeRootNotNatural { n_gen: shape_root.nGen() });
                }
                if let Some(numeral) = numeral {
                    if !STACK_NUMERALS.contains(numeral) {
                        return Err(ChordNameError::NumeralNotStack { text: numeral.to_string() });
                    }
                }
                for adjunct in tail {
                    if let Adjunct::Degree(degree) = adjunct {
                        if !(TAIL_DEGREES.0..=TAIL_DEGREES.1).contains(degree) {
                            return Err(ChordNameError::TailDegreeOutOfRange { text: degree.to_string() });
                        }
                    }
                }
                if numeral.is_none() && tail.is_empty() {
                    return Err(ChordNameError::BareShapeRoot);
                }
                check_tail_ascends(shape_root.nGen(), numeral.unwrap_or(1), tail)?;
                if self.application_base == Some(*shape_root) {
                    return Err(ChordNameError::BaseIsShapeRoot);
                }
            }
            Shape::Symmetric { count, .. } => {
                if *count < MIN_SYMMETRIC_COUNT {
                    return Err(ChordNameError::SymmetricCountTooSmall { count: *count, min: MIN_SYMMETRIC_COUNT });
                }
                if self.application_base.is_none() {
                    return Err(ChordNameError::SymmetricWithoutBase);
                }
            }
        }
        let default_root = self.base();
        if self.analytical_root == Some(default_root) {
            return Err(ChordNameError::RedundantAnalyticalRoot);
        }
        let bass = self.resolve_bass()?;
        if !self.analytical_root_sounded {
            if self.analytical_root.is_none() && self.bass.is_none() {
                return Err(ChordNameError::SilentRootNeedsBass);
            }
            if bass == Some(self.root()) {
                return Err(ChordNameError::SilentRootIsBass);
            }
        }
        Ok(())
    }

    /// The name without its bass.
    pub fn write_identity(&self, labels: &NoteClassLabels) -> String {
        let mut text = String::new();
        if !self.analytical_root_sounded {
            text.push('!');
        }
        if let Some(root) = self.analytical_root {
            text.push_str(labels.label(root));
            text.push('@');
        }
        if let Some(base) = self.application_base {
            text.push_str(labels.label(base));
            text.push(':');
        }
        text.push_str(&self.shape.write(labels));
        text
    }

    pub fn write(&self, labels: &NoteClassLabels) -> String {
        let mut text = self.write_identity(labels);
        match self.bass {
            None => {}
            Some(BassSelector::Degree(degree)) => text.push_str(&format!("/{}", degree.get())),
            Some(BassSelector::Interval(interval)) => {
                text.push('/');
                text.push_str(interval.label());
            }
        }
        text
    }
}

/// The ordering key of a tail element: its written degree, then its note.
pub(crate) fn adjunct_key(shape_root: i32, adjunct: Adjunct) -> (u32, i32) {
    match adjunct {
        Adjunct::Degree(degree) => (u32::from(degree), diatonic::degree_n_gen(shape_root, u32::from(degree))),
        Adjunct::Interval(interval) => (interval_names::number(interval), shape_root + interval.vector().nGen),
    }
}

fn check_tail_ascends(shape_root: i32, numeral: u8, tail: &[Adjunct]) -> Result<(), ChordNameError> {
    let keys: Vec<(u32, i32)> = tail.iter().map(|adjunct| adjunct_key(shape_root, *adjunct)).collect();
    if keys.windows(2).any(|pair| pair[1] <= pair[0]) {
        return Err(ChordNameError::TailNotAscending);
    }
    // An element is written no lower than `diatonic::tail_degree` puts it.
    if let Some((degree, _)) = keys
        .iter()
        .find(|(degree, _)| *degree < diatonic::tail_degree(numeral, ((*degree - 1) % 7 + 1) as u8))
    {
        return Err(ChordNameError::TailDegreeReached { degree: *degree });
    }
    check_tail_not_redundant(numeral, &keys, tail)
}

/// A tail names only what the stack numeral and the bare numerals cannot.
/// The note of the mode at degree `numeral + 2` is the next third of the
/// stack, written by raising the numeral; any other note of the mode is a
/// bare numeral, never an interval.
fn check_tail_not_redundant(numeral: u8, keys: &[(u32, i32)], tail: &[Adjunct]) -> Result<(), ChordNameError> {
    let next = u32::from(numeral) + 2;
    for ((degree, note), adjunct) in keys.iter().zip(tail) {
        if !diatonic::is_natural(*note) {
            continue;
        }
        if *degree == next {
            if let Ok(next_numeral) = u8::try_from(next) {
                if STACK_NUMERALS.contains(&next_numeral) {
                    return Err(ChordNameError::TailContinuesStack { degree: *degree, numeral: next_numeral });
                }
            }
        }
        if let Adjunct::Interval(_) = adjunct {
            return Err(ChordNameError::ModalTailAsInterval { degree: *degree });
        }
    }
    Ok(())
}

impl ChordName {
    /// The name without its bass.
    pub fn write_identity(&self, labels: &NoteClassLabels) -> String {
        match self {
            Self::Functional(name) => name.write_identity(labels),
            Self::DocumentedUnknown(notes) => {
                let mut text = String::from("?@");
                for note in notes {
                    text.push_str(labels.label(*note));
                }
                text
            }
        }
    }

    /// The whole name in `labels`.
    pub fn write(&self, labels: &NoteClassLabels) -> String {
        match self {
            Self::Functional(name) => name.write(labels),
            Self::DocumentedUnknown(_) => self.write_identity(labels),
        }
    }

    /// Check everything the grammar requires of the structure.
    pub fn check(&self) -> Result<(), ChordNameError> {
        match self {
            Self::Functional(name) => name.check(),
            Self::DocumentedUnknown(notes) => check_documented_unknown(notes),
        }
    }

    /// Read a chord name written in `labels`.
    pub fn parse(text: &str, labels: &NoteClassLabels) -> Result<Self, ChordNameError> {
        parse(text, labels)
    }
}

/// The place of `note` in a note list over `bass`: its generic degree above
/// the bass, then its nGen. A note that has the bass's letter and lies
/// flatward of the bass is the octave above the bass (degree 8), so it stands
/// after the seventh; one that lies sharpward stands first (degree 1).
pub(crate) fn note_list_place(bass: i32, note: i32) -> (u8, i32) {
    let degree = diatonic::generic_degree(diatonic::nominal(bass), note);
    (if degree == 1 && note < bass { 8 } else { degree }, note)
}

fn check_documented_unknown(notes: &[NoteClass]) -> Result<(), ChordNameError> {
    if notes.len() < 2 {
        return Err(ChordNameError::DocumentedUnknownTooFew);
    }
    for (index, note) in notes.iter().enumerate() {
        if notes[..index].contains(note) {
            return Err(ChordNameError::DocumentedUnknownRepeated);
        }
    }
    let bass = notes[0].nGen();
    let places: Vec<(u8, i32)> = notes[1..].iter().map(|note| note_list_place(bass, note.nGen())).collect();
    if places.windows(2).any(|pair| pair[1] <= pair[0]) {
        return Err(ChordNameError::DocumentedUnknownNotAscending);
    }
    Ok(())
}

fn label_in(labels: &NoteClassLabels, text: &str, slot: NameSlot) -> Result<NoteClass, ChordNameError> {
    labels.note_class(text).ok_or_else(|| ChordNameError::UnknownLabel { slot, text: text.to_string() })
}

fn parse(name: &str, labels: &NoteClassLabels) -> Result<ChordName, ChordNameError> {
    if name.is_empty() {
        return Err(ChordNameError::Empty);
    }
    if name.trim() != name {
        return Err(ChordNameError::SurroundingBlank);
    }
    if let Some(sign) = ACCIDENTAL_SIGNS.iter().find(|sign| name.contains(**sign) && !labels.any_label_contains(**sign)) {
        return Err(ChordNameError::AccidentalSign { sign: *sign });
    }
    if let Some(list) = name.strip_prefix("?@") {
        return parse_documented_unknown(list, labels);
    }
    let sounded = !name.starts_with('!');
    let rest = if sounded { name } else { &name[1..] };
    if rest.is_empty() || rest.contains('!') {
        return Err(ChordNameError::MisplacedSilentRootSign);
    }
    if name.contains('~') {
        return Err(ChordNameError::ObsoleteSilentRootSign);
    }
    let (rest, bass) = match rest.split_once('/') {
        None => (rest, None),
        Some((rest, raw)) => {
            if raw.contains('/') {
                return Err(ChordNameError::RepeatedSlash);
            }
            let bytes = raw.as_bytes();
            let bass = if bytes.len() == 1 && (b'1'..=b'7').contains(&bytes[0]) {
                BassSelector::Degree(BassDegree::new(bytes[0] - b'0').expect("one digit from 1 to 7"))
            } else if let Some(interval) = interval_names::from_text(raw) {
                BassSelector::Interval(interval)
            } else if labels.note_class(raw).is_some() {
                return Err(ChordNameError::SyllableAsBass { text: raw.to_string() });
            } else {
                return Err(ChordNameError::UnreadableBass { text: raw.to_string() });
            };
            (rest, Some(bass))
        }
    };
    let (rest, analytical_root) = match rest.split_once('@') {
        None => (rest, None),
        Some((raw, rest)) => {
            if rest.contains('@') {
                return Err(ChordNameError::RepeatedAt);
            }
            (rest, Some(label_in(labels, raw, NameSlot::AnalyticalRoot)?))
        }
    };
    let (rest, application_base) = match rest.split_once(':') {
        None => (rest, None),
        Some((raw, rest)) => {
            if rest.contains(':') {
                return Err(ChordNameError::RepeatedColon);
            }
            (rest, Some(label_in(labels, raw, NameSlot::ApplicationBase)?))
        }
    };
    let shape = parse_shape(rest, labels)?;
    let name = FunctionalName { analytical_root_sounded: sounded, analytical_root, application_base, shape, bass };
    name.check()?;
    Ok(ChordName::Functional(name))
}

fn parse_symmetric(text: &str) -> Option<Result<Shape, ChordNameError>> {
    let interval = StackedInterval::ALL.into_iter().find(|interval| text.starts_with(interval.name().label()))?;
    let raw = &text[interval.name().label().len()..];
    let count: Option<u64> = if let Some(digits) = raw.strip_prefix('^') {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some(digits.parse().unwrap_or(u64::MAX))
    } else {
        if raw.is_empty() {
            return None;
        }
        let mut value: u64 = 0;
        for c in raw.chars() {
            let digit = SUPERSCRIPT_DIGITS.iter().position(|d| *d == c)? as u64;
            value = value.saturating_mul(10).saturating_add(digit);
        }
        Some(value)
    };
    let count = u32::try_from(count?).unwrap_or(u32::MAX);
    if count < MIN_SYMMETRIC_COUNT {
        return Some(Err(ChordNameError::SymmetricCountTooSmall { count, min: MIN_SYMMETRIC_COUNT }));
    }
    Some(Ok(Shape::Symmetric { interval, count }))
}

fn parse_shape(text: &str, labels: &NoteClassLabels) -> Result<Shape, ChordNameError> {
    if let Some(shape) = parse_symmetric(text) {
        return shape;
    }
    let unreadable = || ChordNameError::UnreadableShape { text: text.to_string() };
    let mut readings = labels.labels().filter_map(|label| {
        let rest = text.strip_prefix(label)?;
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let after = &rest[digits..];
        if after.is_empty() || after.starts_with('+') {
            Some((label, &rest[..digits], after.strip_prefix('+')))
        } else {
            None
        }
    });
    let (label, raw_numeral, raw_tail) = readings.next().ok_or_else(unreadable)?;
    if readings.next().is_some() {
        return Err(unreadable());
    }
    let shape_root = labels.note_class(label).expect("a label of the table");
    if !diatonic::is_natural(shape_root.nGen()) {
        return Err(ChordNameError::ShapeRootNotNatural { n_gen: shape_root.nGen() });
    }
    let numeral = if raw_numeral.is_empty() {
        None
    } else {
        let value: u64 = raw_numeral.parse().unwrap_or(u64::MAX);
        match u8::try_from(value) {
            Ok(value) if STACK_NUMERALS.contains(&value) => Some(value),
            _ => return Err(ChordNameError::NumeralNotStack { text: raw_numeral.to_string() }),
        }
    };
    let tail = match raw_tail {
        None => Vec::new(),
        Some(raw) => raw.split(',').map(|part| parse_adjunct(part, labels)).collect::<Result<Vec<_>, _>>()?,
    };
    Ok(Shape::Tertian { shape_root, numeral, tail })
}

fn parse_adjunct(text: &str, labels: &NoteClassLabels) -> Result<Adjunct, ChordNameError> {
    if text.is_empty() {
        return Err(ChordNameError::EmptyAdjunct);
    }
    if text.bytes().all(|b| b.is_ascii_digit()) {
        let value: u64 = text.parse().unwrap_or(u64::MAX);
        return match u8::try_from(value) {
            Ok(degree) if (TAIL_DEGREES.0..=TAIL_DEGREES.1).contains(&degree) => Ok(Adjunct::Degree(degree)),
            _ => Err(ChordNameError::TailDegreeOutOfRange { text: text.to_string() }),
        };
    }
    if let Some(interval) = interval_names::from_text(text) {
        return Ok(Adjunct::Interval(interval));
    }
    if labels.note_class(text).is_some() {
        return Err(ChordNameError::SyllableInTail { text: text.to_string() });
    }
    Err(ChordNameError::UnreadableAdjunct { text: text.to_string() })
}

fn parse_documented_unknown(list: &str, labels: &NoteClassLabels) -> Result<ChordName, ChordNameError> {
    if let Some(sign) = ['!', '~', ':', '/', '@'].into_iter().find(|sign| list.contains(*sign)) {
        return Err(ChordNameError::DocumentedUnknownSign { sign });
    }
    let notes = labels
        .split_concatenation(list)
        .ok_or_else(|| ChordNameError::DocumentedUnknownUnreadable { text: list.to_string() })?;
    check_documented_unknown(&notes)?;
    Ok(ChordName::DocumentedUnknown(notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::tests::canonical;

    fn round_trips(text: &str) {
        let labels = canonical();
        let name = ChordName::parse(text, &labels).unwrap_or_else(|error| panic!("{text}: {error}"));
        assert_eq!(name.write(&labels), text);
    }

    fn refused(text: &str) -> ChordNameError {
        ChordName::parse(text, &canonical()).expect_err(text)
    }

    #[test]
    fn worked_names_round_trip() {
        for text in [
            "Do5", "So7", "Re:So7/3", "Do5+9", "So9+13", "Do+2,5", "Fa3+4,A6", "Fa5+A6,m7", "Ti:m3³",
            "Ti:m3³/d7", "Fi@Te:M3²", "!So7/3", "!Ti@Te:M3²/M6", "Do:So5+M7/M7", "La@Re:So7", "?@DoMuSo",
            "Mu:Do3", "Do3+A6", "Do5/1", "Do5+A8", "Do5+d8", "Do5/d1", "Do5/A1",
            // A note with the bass's letter: Di first above the bass Do; Do last above the bass Di.
            "?@DoDiMiSo", "?@DiMiSoDo",
        ] {
            round_trips(text);
        }
    }

    #[test]
    fn forbidden_names_are_refused() {
        assert_eq!(refused("Do5+Re♭"), ChordNameError::AccidentalSign { sign: '♭' });
        assert!(matches!(refused("Fa3+Ri"), ChordNameError::SyllableInTail { .. }));
        assert!(matches!(refused("Do5+2"), ChordNameError::TailDegreeReached { .. }));
        assert_eq!(refused("Do:Do5"), ChordNameError::BaseIsShapeRoot);
        assert_eq!(refused("m3³"), ChordNameError::SymmetricWithoutBase);
        assert_eq!(refused("So7+13,9"), ChordNameError::TailNotAscending);
        assert_eq!(refused("Do5/M3"), ChordNameError::ModalBassAsInterval { degree: 3 });
        assert_eq!(refused("Ti:m3³/3"), ChordNameError::SymmetricBassDegree);
        assert!(matches!(refused("?@DoXuSo"), ChordNameError::DocumentedUnknownUnreadable { .. }));
        assert_eq!(refused("?@SoReTi"), ChordNameError::DocumentedUnknownNotAscending);
        assert_eq!(refused("?@DiDoMiSo"), ChordNameError::DocumentedUnknownNotAscending);
        assert_eq!(refused("?@DoMiSoDi"), ChordNameError::DocumentedUnknownNotAscending);
        assert_eq!(refused("Do5/A8"), ChordNameError::BassIntervalNotSimple { text: "A8".into() });
        assert_eq!(refused("Do5/d8"), ChordNameError::BassIntervalNotSimple { text: "d8".into() });
        assert_eq!(refused("Do5+A1"), ChordNameError::TailDegreeReached { degree: 1 });
        assert_eq!(refused("Do7+9"), ChordNameError::TailContinuesStack { degree: 9, numeral: 9 });
        assert_eq!(refused("So7+9,13"), ChordNameError::TailContinuesStack { degree: 9, numeral: 9 });
        assert_eq!(refused("Do+3,5"), ChordNameError::TailContinuesStack { degree: 3, numeral: 3 });
        assert_eq!(refused("Re:So5+m7"), ChordNameError::TailContinuesStack { degree: 7, numeral: 7 });
        assert_eq!(refused("Do5+M6"), ChordNameError::ModalTailAsInterval { degree: 6 });
        assert_eq!(refused("Do5+M9"), ChordNameError::ModalTailAsInterval { degree: 9 });
    }
}
