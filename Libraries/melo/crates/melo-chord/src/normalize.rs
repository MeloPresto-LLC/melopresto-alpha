// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0

//! The normal form: one note set and its stated interpretation, one chord
//! name (*The MeloPresto Chord-Naming System* section 1.4).
//!
//! [`normalize`] returns exactly one of five results: a functional name, a
//! `?@` note-list name, a missing interpretation, an object outside what the
//! rules name, or a record that cannot be read as chord evidence.
//!
//! When a record states no analytical root, four rules give one from the
//! notes, the bass, the mode and the next chord ([`AnalyticalRootSource`]).
//! A missing interpretation is then a record whose notes do not stack in
//! thirds and whose bass is not stated among the notes.
//!
//! Membership decides whether a bass reads as an inversion or as a pedal or
//! foreign bass (rule 7): a bass listed among the notes is a member, and a
//! bass not listed sounds beneath a chord that does not contain it.

use crate::bass_degree::ChordModeFrame;
use crate::chord_name::{note_list_place, Adjunct, BassSelector, ChordName, FunctionalName, Shape, StackedInterval, STACK_NUMERALS, TAIL_DEGREES};
use crate::diatonic::{self, NamingField};
use crate::interval_names;
use crate::labels::NoteClassLabels;
use crate::IntervalStack;
use melo_intervals::{Interval, IntervalName};
use melo_note::Note;
use melo_note_class::NoteClass;
use std::collections::{BTreeMap, BTreeSet};

/// One fold is twelve steps on the generator axis. Twelve fifths close seven
/// octaves only at a generator of 700 cents (section 5.5), which is why a
/// fold is an enharmonic respelling made only where a field cannot hold a
/// note, at the point where a record is read, and nowhere in the naming.
pub const FOLD_STEP: i64 = 12;

/// The symmetric shapes the normalizer writes. The octave closures `m3⁴` and
/// `M3³` are read but never written.
const WRITTEN_SYMMETRIC_SHAPES: [(StackedInterval, u32); 3] = [
    (StackedInterval::MinorThird, 2),
    (StackedInterval::MinorThird, 3),
    (StackedInterval::MajorThird, 2),
];

/// One of the seven naturals: a shape root, or the tonic of a mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Natural(NoteClass);

impl Natural {
    /// The note class when it is one of the seven naturals.
    pub fn new(note_class: NoteClass) -> Option<Self> {
        diatonic::is_natural(note_class.nGen()).then_some(Self(note_class))
    }

    pub const fn note_class(self) -> NoteClass {
        self.0
    }
}

/// The reasons section 1.5 gives for an object standing outside what the rules name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutOfScopeReason {
    LinearSonority,
    VoicingAsIdentity,
    NoteClassNamespace,
}

/// One chord as a source states it: notes on the generator axis measured
/// from Re (nGen, before any fold), the mode, the bass, and the
/// interpretation. Nothing in it is guessed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordRecord {
    /// The sounding note classes.
    pub notes: Vec<i64>,
    /// The tonic of the mode the chord sounds in.
    pub mode_tonic: Natural,
    /// The lowest-sounding note class; none means the application base.
    pub bass: Option<i64>,
    /// The analytical root, established from the source; when none, the rules
    /// for an unstated analytical root give one ([`AnalyticalRootSource`]).
    pub analytical_root: Option<i64>,
    /// Whether the stated analytical root sounds.
    pub analytical_root_sounded: bool,
    /// The application base; none means the analytical root.
    pub application_base: Option<i64>,
    /// The stated shape root.
    pub shape_root: Option<Natural>,
    /// The tonic of the mode a simple mixture was borrowed from (rule 16).
    pub borrowed_from_mode: Option<Natural>,
    /// The application base of the next chord that is not a repeat of this
    /// chord, as the source writes it (nGen, before any fold); none when the
    /// source has no next chord, as in a live performance.
    pub next_application_base: Option<i64>,
    /// The bass of that next chord, as the source writes it (nGen, before any
    /// fold); none when the source has no next chord.
    pub next_bass: Option<i64>,
}

/// Where the analytical root of a name came from. When a record states no
/// analytical root, the rules are tried in the order of the variants after
/// `Stated`, and the first that applies gives the analytical root. The rules
/// read the notes as the record writes them, before any fold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalyticalRootSource {
    /// The record states the analytical root.
    Stated,
    /// The notes are a triad whose fifth is the bass, the bass is a fifth
    /// above the tonic of the mode, and the next chord has the same bass and
    /// that bass as its application base: the bass.
    SixFourOverDominant,
    /// A note an augmented sixth above the bass sounds: the bass.
    AugmentedSixth,
    /// The one note from which the notes stack in thirds with no gap, as a
    /// triad, a seventh chord or a ninth chord.
    StackOfThirds,
    /// No other rule applies: the bass.
    Bass,
}

impl AnalyticalRootSource {
    pub const ALL: [Self; 5] =
        [Self::Stated, Self::SixFourOverDominant, Self::AugmentedSixth, Self::StackOfThirds, Self::Bass];

    /// The source as a reply writes it.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Stated => "stated",
            Self::SixFourOverDominant => "six-four-over-dominant",
            Self::AugmentedSixth => "augmented-sixth",
            Self::StackOfThirds => "stack-of-thirds",
            Self::Bass => "bass",
        }
    }
}

/// Where the shape root of a functional name came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeRootSource {
    /// The notes leave one shortest name.
    Notes,
    /// The record states the shape root, or the mode a mixture was borrowed from.
    Stated,
    /// The next chord's application base is a fifth below this chord's.
    NextChord,
    /// The White Note at the same place in the parallel mode.
    ParallelMode,
    /// A major triad whose application base is two or more fifths above the tonic.
    FifthsAboveTonic,
}

impl ShapeRootSource {
    pub const ALL: [Self; 5] = [Self::Notes, Self::Stated, Self::NextChord, Self::ParallelMode, Self::FifthsAboveTonic];

    /// The source as a record or a reply writes it.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Notes => "notes",
            Self::Stated => "stated",
            Self::NextChord => "next-chord",
            Self::ParallelMode => "parallel-mode",
            Self::FifthsAboveTonic => "fifths-above-tonic",
        }
    }
}

/// What is known about a chord before it is named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChordEvidence {
    /// The source states that the object stands outside what the rules name.
    StatedOutOfScope(OutOfScopeReason),
    Chord(ChordRecord),
}

/// Why a record cannot be read as chord evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unparseable {
    /// The analytical root sounds but is not among the notes.
    RootNotSounding { root: NoteClass, notes: Vec<NoteClass> },
    /// The analytical root is marked silent but is among the notes.
    SilentRootSounds,
    /// The stated application base is not among the notes.
    BaseNotSounding { base: NoteClass, notes: Vec<NoteClass> },
    /// A silent analytical root that is also the application base needs a stated bass.
    SilentRootNeedsBass,
    /// The silent analytical root is the bass.
    SilentRootIsBass,
    /// The stated shape root or borrowed mode yields no name for the notes,
    /// though another shape root does.
    StatedFunctionYieldsNoName { notes: Vec<NoteClass> },
    /// No chord name denotes the notes, and no `?@` note-list name can be
    /// written for them: fewer than two notes.
    NoName { notes: Vec<NoteClass> },
}

/// The normalizer's result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Normalized {
    /// The one canonical name, with the count of notes folded by twelve
    /// fifths when the record was read, and where its shape root came from.
    /// When a rule for an unstated shape root chose it, `shape_roots` lists
    /// the shape roots a source could state, in canonical-solfa text order;
    /// otherwise the list is empty.
    Named {
        name: FunctionalName,
        folds: u32,
        analytical_root_from: AnalyticalRootSource,
        shape_root_from: ShapeRootSource,
        shape_roots: Vec<NoteClass>,
    },
    /// The `?@` note-list name (`notes`, the bass first), written on one of
    /// two grounds. No shape root was stated, several give equally short
    /// names, and no rule for an unstated shape root chooses among them:
    /// `shape_roots` lists the shape roots a source could state, in
    /// canonical-solfa text order. Or no shape root gives the chord a name:
    /// `shape_roots` is empty.
    DocumentedUnknown {
        notes: Vec<NoteClass>,
        shape_roots: Vec<NoteClass>,
        folds: u32,
        /// The analytical root the name was looked for from, which a `?@`
        /// note-list name does not show.
        analytical_root: NoteClass,
        analytical_root_from: AnalyticalRootSource,
    },
    /// The analytical root is not stated and no rule gives one: the notes do
    /// not stack in thirds and no bass is stated among them. The notes are
    /// listed by nGen.
    InsufficientInterpretation { candidates: Vec<NoteClass>, folds: u32 },
    /// The object stands outside what the rules name; `note_classes` lists
    /// the notes when the normalizer found that, and is empty when the
    /// source stated it.
    OutOfScope { reason: OutOfScopeReason, note_classes: Vec<NoteClass> },
    Unparseable(Unparseable),
}

#[derive(Debug, Clone)]
struct Candidate {
    name: FunctionalName,
    text: String,
    count: usize,
    symmetric: bool,
    shape_root: Option<NoteClass>,
    has_colon: bool,
    tail_length: usize,
}

fn class(n_gen: i32) -> NoteClass {
    NoteClass::from_nGen(n_gen).expect("inside the naming field")
}

fn classes(notes: &BTreeSet<i32>) -> Vec<NoteClass> {
    notes.iter().copied().map(class).collect()
}

/// Bring a note into `field` by whole folds of twelve fifths, counting the folds.
fn fold(n_gen: i64, field: NamingField) -> (i32, u32) {
    let (low, high) = field.bounds();
    let (low, high) = (i64::from(low), i64::from(high));
    let (value, folds) = if n_gen > high {
        let folds = (n_gen - high + FOLD_STEP - 1) / FOLD_STEP;
        (n_gen - folds * FOLD_STEP, folds)
    } else if n_gen < low {
        let folds = (low - n_gen + FOLD_STEP - 1) / FOLD_STEP;
        (n_gen + folds * FOLD_STEP, folds)
    } else {
        (n_gen, 0)
    };
    (value as i32, u32::try_from(folds).unwrap_or(u32::MAX))
}

struct Frame {
    target: BTreeSet<i32>,
    bass: Option<i32>,
    root: Option<i32>,
    base: Option<i32>,
    folds: u32,
}

/// Brings notes into a naming field by whole folds of twelve fifths, as the
/// normalizer reads a record: each distinct incoming position is folded once
/// and its folds are counted once.
#[derive(Debug, Clone)]
pub struct FieldFolder {
    field: NamingField,
    seen: BTreeMap<i64, i32>,
    folds: u32,
}

impl FieldFolder {
    pub fn new(field: NamingField) -> Self {
        Self { field, seen: BTreeMap::new(), folds: 0 }
    }

    /// The note `raw` (nGen) inside the field.
    pub fn bring_in(&mut self, raw: i64) -> i32 {
        let (field, folds) = (self.field, &mut self.folds);
        *self.seen.entry(raw).or_insert_with(|| {
            let (value, count) = fold(raw, field);
            *folds = folds.saturating_add(count);
            value
        })
    }

    /// The folds counted so far.
    pub fn folds(&self) -> u32 {
        self.folds
    }
}

fn read_frame(record: &ChordRecord, field: NamingField) -> Frame {
    let mut folder = FieldFolder::new(field);
    let target = record.notes.iter().map(|note| folder.bring_in(*note)).collect();
    let bass = record.bass.map(|note| folder.bring_in(note));
    let root = record.analytical_root.map(|note| folder.bring_in(note));
    let base = record.application_base.map(|note| folder.bring_in(note));
    Frame { target, bass, root, base, folds: folder.folds() }
}

/// The tail carrying the notes after a stack, or why there is none.
enum Tail {
    Legal(Vec<Adjunct>),
    /// No tail of the grammar carries the notes.
    Illegal,
    /// A note needs an interval name the catalogue does not have (decision 7
    /// of the port: no interval name, no candidate).
    Unnamable,
}

/// The tail carrying `rest` after a stack truncated at `numeral`: a note the
/// shape root's mode supplies is a bare numeral, any other note the interval
/// from the shape root to it, numbered by the degree it is written at.
fn tail_for(shape_root: i32, numeral: u8, rest: &BTreeSet<i32>) -> Tail {
    let mut entries: Vec<(u32, i32, Adjunct)> = Vec::new();
    let mut unnamable = false;
    for note in rest {
        let simple = diatonic::generic_degree(shape_root, *note);
        let degree = diatonic::tail_degree(numeral, simple);
        let adjunct = if diatonic::is_natural(*note) {
            if !(u32::from(TAIL_DEGREES.0)..=u32::from(TAIL_DEGREES.1)).contains(&degree) {
                return Tail::Illegal;
            }
            Adjunct::Degree(degree as u8)
        } else {
            match interval_names::named(note - shape_root, degree) {
                Some(interval) => Adjunct::Interval(interval),
                None => {
                    unnamable = true;
                    continue;
                }
            }
        };
        entries.push((degree, *note, adjunct));
    }
    if unnamable {
        return Tail::Unnamable;
    }
    entries.sort_by_key(|entry| (entry.0, entry.1));
    if entries.windows(2).any(|pair| (pair[1].0, pair[1].1) <= (pair[0].0, pair[0].1)) {
        return Tail::Illegal;
    }
    Tail::Legal(entries.into_iter().map(|entry| entry.2).collect())
}

/// What a candidate's bass is written as.
enum WrittenBass {
    Stated(Option<BassSelector>),
    /// The bass needs an interval name the catalogue does not have.
    Unnamable,
}

/// The exceptional bass `note` as a simple interval: the bass interval is read
/// from the shape root, and the applied shape keeps it, so it is the interval
/// from `base` up to `note`.
fn interval_bass(base: i32, note: i32) -> WrittenBass {
    match interval_names::simple(note - base) {
        Some(interval) => WrittenBass::Stated(Some(BassSelector::Interval(interval))),
        None => WrittenBass::Unnamable,
    }
}

/// Rule 16: the shape root of a borrowed chord is the same scale-degree
/// number in the mode borrowed from.
fn borrowed_shape_root(home: Natural, borrowed: Natural, base: i32) -> i32 {
    let degree = diatonic::generic_degree(home.note_class().nGen(), base);
    diatonic::degree_n_gen(borrowed.note_class().nGen(), u32::from(degree))
}

/// The chords the rules for an unstated shape root read: a triad or a seventh
/// chord of the major family (carried by Do, Fa and So) or of the minor family
/// (carried by Re, Mi and La), with or without a tail. The family is read from
/// the shape roots of that family that could carry the chord, and the stack
/// from the numeral their names share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StackKind {
    major: bool,
    seventh: bool,
}

impl StackKind {
    /// `named` holds, for each shortest name, its shape root and its stack numeral.
    fn of(named: &[(i32, Option<u8>)]) -> Option<Self> {
        let any_in = |family: [i32; 3]| named.iter().any(|(root, _)| family.contains(root));
        let (major, minor) = (any_in(MAJOR_FAMILY), any_in(MINOR_FAMILY));
        if major == minor {
            return None;
        }
        let family = if major { MAJOR_FAMILY } else { MINOR_FAMILY };
        let numerals: BTreeSet<Option<u8>> =
            named.iter().filter(|(root, _)| family.contains(root)).map(|(_, numeral)| *numeral).collect();
        let seventh = match numerals.iter().collect::<Vec<_>>().as_slice() {
            [Some(5)] => false,
            [Some(7)] => true,
            _ => return None,
        };
        Some(Self { major, seventh })
    }
}

const FA: i32 = -3;
const DO: i32 = -2;
const SO: i32 = -1;
const RE: i32 = 0;
const LA: i32 = 1;
const MI: i32 = 2;
const MAJOR_FAMILY: [i32; 3] = [DO, FA, SO];
const MINOR_FAMILY: [i32; 3] = [RE, MI, LA];

/// The shape root of a chord whose record states none, when several White
/// Notes carry the chord's shape, and the rule that chose it. `named` holds,
/// for each shortest name, its shape root and its stack numeral.
///
/// The rules were measured against analysts' labels in Do-mode and La-mode
/// sections only, on triads and seventh chords of the major and minor
/// families, so they answer for those chords in those two modes only. In order:
///
/// 1. Next chord: when the next chord's application base is a fifth below
///    this chord's, a major triad takes So and a minor seventh chord takes Re.
/// 2. Parallel mode: the chord takes the White Note at the same place in the
///    parallel mode (La-mode for a Do-mode section, Do-mode for a La-mode
///    section). Analysts split on two chords, which this rule leaves: a major
///    chord two fifths below the tonic, and a minor chord a fifth above it.
/// 3. Fifths above the tonic: a major triad whose application base is two or
///    more fifths above the tonic takes So.
fn unstated_shape_root(
    record: &ChordRecord,
    base: i32,
    named: &[(i32, Option<u8>)],
) -> Option<(i32, ShapeRootSource)> {
    let tonic = record.mode_tonic.note_class().nGen();
    let parallel_tonic = match tonic {
        DO => LA,
        LA => DO,
        _ => return None,
    };
    let kind = StackKind::of(named)?;
    let offered = |shape_root: i32| named.iter().any(|(root, _)| *root == shape_root);
    let written_base = record.application_base.or(record.analytical_root);
    if let (Some(next), Some(own)) = (record.next_application_base, written_base) {
        if next - own == -1 {
            if kind.major && !kind.seventh && offered(SO) {
                return Some((SO, ShapeRootSource::NextChord));
            }
            if !kind.major && kind.seventh && offered(RE) {
                return Some((RE, ShapeRootSource::NextChord));
            }
        }
    }
    let above_tonic = base - tonic;
    let analysts_split = if kind.major { above_tonic == -2 } else { above_tonic == 1 };
    let in_parallel_mode = parallel_tonic + above_tonic;
    if !analysts_split && diatonic::is_natural(in_parallel_mode) && offered(in_parallel_mode) {
        return Some((in_parallel_mode, ShapeRootSource::ParallelMode));
    }
    if kind.major && !kind.seventh && above_tonic >= 2 && offered(SO) {
        return Some((SO, ShapeRootSource::FifthsAboveTonic));
    }
    None
}

/// The notes of the `?@` note-list name: the bass first, then ascending
/// generic degree above the bass; none when the notes cannot be written so.
fn documented_unknown(target: &BTreeSet<i32>, bass: i32) -> Option<Vec<NoteClass>> {
    let mut above: Vec<i32> = target.iter().copied().filter(|note| *note != bass).collect();
    above.sort_by_key(|note| note_list_place(bass, *note));
    let notes: Vec<NoteClass> = std::iter::once(bass).chain(above).map(class).collect();
    ChordName::DocumentedUnknown(notes.clone()).check().ok().map(|()| notes)
}

struct Search<'a> {
    /// Set when a candidate was given up because it needs an interval name
    /// the catalogue does not have.
    unnamable: std::cell::Cell<bool>,
    target: &'a BTreeSet<i32>,
    bass: Option<i32>,
    base: i32,
    root: i32,
    sounded: bool,
    field: NamingField,
    canonical: &'a NoteClassLabels,
}

impl Search<'_> {
    fn candidate(&self, name: FunctionalName, symmetric: bool, tail_length: usize) -> Option<Candidate> {
        name.check().ok()?;
        let text = name.write(self.canonical);
        Some(Candidate {
            count: text.chars().count(),
            text,
            symmetric,
            shape_root: name.shape.shape_root(),
            has_colon: name.application_base.is_some(),
            tail_length,
            name,
        })
    }

    /// The bass a candidate writes before the builder omits a default one.
    fn stated_bass(&self, root_is_base: bool) -> Option<i32> {
        let base_may_default = self.sounded || !root_is_base;
        if base_may_default && self.bass.is_none_or(|bass| bass == self.base) {
            None
        } else {
            self.bass
        }
    }

    /// Every legal register-1 name whose sounding notes are exactly the target.
    fn register1(&self, home: Natural, shape_root: Option<Natural>, borrowed: Option<Natural>) -> Vec<Candidate> {
        let mut found = Vec::new();
        let (base, root) = (self.base, self.root);
        let root_is_base = root == base;
        if root_is_base {
            if self.sounded && !self.target.contains(&base) {
                return found;
            }
            if !self.sounded && self.target.contains(&base) {
                return found;
            }
        } else if !self.target.contains(&base) {
            return found;
        }
        for candidate_root in diatonic::naturals() {
            if let Some(stated) = shape_root {
                if stated.note_class().nGen() != candidate_root {
                    continue;
                }
            }
            if let (Some(borrowed), None) = (borrowed, shape_root) {
                if candidate_root != borrowed_shape_root(home, borrowed, base) {
                    continue;
                }
            }
            let delta = base - candidate_root;
            let mut frame: BTreeSet<i32> = self.target.iter().map(|note| note - delta).collect();
            if root_is_base && !self.sounded {
                frame.insert(candidate_root);
            }
            if frame.iter().any(|note| !self.field.contains(*note)) {
                continue;
            }
            for numeral in std::iter::once(None).chain(STACK_NUMERALS.iter().copied().map(Some)) {
                let stack: BTreeSet<i32> = diatonic::canonical_stack(candidate_root, numeral.unwrap_or(1)).into_iter().collect();
                if !stack.is_subset(&frame) {
                    continue;
                }
                let rest: BTreeSet<i32> = frame.difference(&stack).copied().collect();
                if numeral.is_none() && rest.is_empty() {
                    continue;
                }
                let tail = match tail_for(candidate_root, numeral.unwrap_or(1), &rest) {
                    Tail::Legal(tail) => Some(tail),
                    Tail::Illegal => continue,
                    Tail::Unnamable => None,
                };
                let bass = self.tertian_bass(candidate_root, root_is_base);
                let (Some(tail), WrittenBass::Stated(bass)) = (tail, bass) else {
                    if self.bass_degree_resolves(candidate_root, root_is_base) {
                        self.unnamable.set(true);
                    }
                    continue;
                };
                let tail_length = tail.len();
                let name = self.build_tertian(candidate_root, numeral, tail, bass);
                if let Some(candidate) = self.candidate(name, false, tail_length) {
                    found.push(candidate);
                }
            }
        }
        found
    }

    /// The bass a tertian candidate writes after the builder omits a default
    /// one: none, a degree of the shape root's mode, or an interval.
    fn written_bass_note(&self, root_is_base: bool) -> Option<i32> {
        let analytical_root_stated = self.root != self.base;
        let bass = self.stated_bass(root_is_base);
        if bass == Some(self.base) && (self.sounded || analytical_root_stated) {
            None
        } else {
            bass
        }
    }

    fn mode_frame(&self, shape_root: i32) -> ChordModeFrame {
        ChordModeFrame::new(class(shape_root), class(self.base)).expect("a natural shape root has a mode frame")
    }

    fn tertian_bass(&self, shape_root: i32, root_is_base: bool) -> WrittenBass {
        match self.written_bass_note(root_is_base) {
            None => WrittenBass::Stated(None),
            Some(note) => match self.mode_frame(shape_root).degree_of(class(note)) {
                Ok(degree) => WrittenBass::Stated(Some(BassSelector::Degree(degree))),
                Err(_) => interval_bass(self.base, note),
            },
        }
    }

    /// Whether a candidate's bass degree, if it has one, lands inside the 35
    /// note classes: the one rule other than interval names that can refuse
    /// a candidate the search builds.
    fn bass_degree_resolves(&self, shape_root: i32, root_is_base: bool) -> bool {
        match self.written_bass_note(root_is_base) {
            None => true,
            Some(note) => match self.mode_frame(shape_root).degree_of(class(note)) {
                Ok(degree) => self.mode_frame(shape_root).resolve(degree).is_ok(),
                Err(_) => true,
            },
        }
    }

    fn build_tertian(&self, shape_root: i32, numeral: Option<u8>, tail: Vec<Adjunct>, bass: Option<BassSelector>) -> FunctionalName {
        FunctionalName {
            analytical_root_sounded: self.sounded,
            analytical_root: (self.root != self.base).then(|| class(self.root)),
            application_base: (self.base != shape_root).then(|| class(self.base)),
            shape: Shape::Tertian { shape_root: class(shape_root), numeral, tail },
            bass,
        }
    }

    /// Every legal register-2 name whose sounding notes are exactly the target.
    fn register2(&self) -> Vec<Candidate> {
        let mut found = Vec::new();
        let (base, root) = (self.base, self.root);
        let root_is_base = root == base;
        for (interval, count) in WRITTEN_SYMMETRIC_SHAPES {
            // A stack that leaves the 35 note classes cannot equal the target.
            let stack = IntervalStack::new(vec![Interval::named(interval.name()); count as usize]);
            let Ok(start) = Note::from_lattice(0, base) else { continue };
            let Ok(stacked) = stack.apply(start) else { continue };
            let notes: BTreeSet<i32> = stacked.into_iter().map(|note| note.point().nGen).collect();
            let mut sounding = notes.clone();
            if root_is_base && !self.sounded {
                sounding.remove(&base);
            }
            if !self.sounded && !root_is_base && notes.contains(&root) {
                continue;
            }
            if &sounding != self.target {
                continue;
            }
            if notes.iter().any(|note| !self.field.contains(*note)) {
                continue;
            }
            let analytical_root = (root != base).then(|| class(root));
            let bass = match self.written_bass_note(root_is_base) {
                None => None,
                Some(note) => match interval_bass(base, note) {
                    WrittenBass::Stated(bass) => bass,
                    WrittenBass::Unnamable => {
                        self.unnamable.set(true);
                        continue;
                    }
                },
            };
            let name = FunctionalName {
                analytical_root_sounded: self.sounded,
                analytical_root,
                application_base: Some(class(base)),
                shape: Shape::Symmetric { interval, count },
                bass,
            };
            if let Some(candidate) = self.candidate(name, true, 0) {
                found.push(candidate);
            }
        }
        found
    }
}

/// Name `evidence` on one field.
fn normalize_on(evidence: &ChordEvidence, canonical: &NoteClassLabels, field: NamingField) -> Normalized {
    let record = match evidence {
        ChordEvidence::StatedOutOfScope(reason) => {
            return Normalized::OutOfScope { reason: *reason, note_classes: Vec::new() }
        }
        ChordEvidence::Chord(record) => record,
    };
    let frame = read_frame(record, field);
    let folds = frame.folds;
    let Some(root) = frame.root else {
        return Normalized::InsufficientInterpretation { candidates: classes(&frame.target), folds };
    };
    let base = frame.base.unwrap_or(root);
    let root_is_base = root == base;
    let sounded = record.analytical_root_sounded;
    let target = &frame.target;
    if sounded && !target.contains(&root) {
        return Normalized::Unparseable(Unparseable::RootNotSounding { root: class(root), notes: classes(target) });
    }
    if !sounded && target.contains(&root) {
        return Normalized::Unparseable(Unparseable::SilentRootSounds);
    }
    if !root_is_base && !target.contains(&base) {
        return Normalized::Unparseable(Unparseable::BaseNotSounding { base: class(base), notes: classes(target) });
    }
    if !sounded && root_is_base && frame.bass.is_none() {
        return Normalized::Unparseable(Unparseable::SilentRootNeedsBass);
    }
    if !sounded && frame.bass == Some(root) {
        return Normalized::Unparseable(Unparseable::SilentRootIsBass);
    }

    let search = Search { unnamable: std::cell::Cell::new(false), target, bass: frame.bass, base, root, sounded, field, canonical };
    let stated = record.shape_root.is_some() || record.borrowed_from_mode.is_some();
    let mut candidates = Vec::new();
    if !stated {
        candidates.extend(search.register2());
    }
    candidates.extend(search.register1(record.mode_tonic, record.shape_root, record.borrowed_from_mode));
    if candidates.is_empty() {
        if search.unnamable.get() {
            return Normalized::OutOfScope { reason: OutOfScopeReason::NoteClassNamespace, note_classes: classes(target) };
        }
        if stated && !search.register1(record.mode_tonic, None, None).is_empty() {
            return Normalized::Unparseable(Unparseable::StatedFunctionYieldsNoName { notes: classes(target) });
        }
        return Normalized::Unparseable(Unparseable::NoName { notes: classes(target) });
    }

    let best = candidates.iter().map(|candidate| candidate.count).min().expect("not empty");
    let shortlist: Vec<Candidate> = candidates.into_iter().filter(|candidate| candidate.count == best).collect();
    if let Some(winner) = shortlist.iter().filter(|candidate| candidate.symmetric).min_by(|a, b| a.text.cmp(&b.text)) {
        return Normalized::Named {
            name: winner.name.clone(),
            folds,
            analytical_root_from: AnalyticalRootSource::Stated,
            shape_root_from: ShapeRootSource::Notes,
            shape_roots: Vec::new(),
        };
    }
    let mut shape_roots: Vec<NoteClass> = shortlist.iter().filter_map(|candidate| candidate.shape_root).collect();
    shape_roots.sort_by(|a, b| canonical.label(*a).cmp(canonical.label(*b)));
    shape_roots.dedup();
    let mut shape_root_from = if stated { ShapeRootSource::Stated } else { ShapeRootSource::Notes };
    let mut chosen = None;
    let mut offered = Vec::new();
    if !stated && shape_roots.len() > 1 {
        let named: Vec<(i32, Option<u8>)> = shortlist
            .iter()
            .filter_map(|candidate| match &candidate.name.shape {
                Shape::Tertian { shape_root, numeral, .. } => Some((shape_root.nGen(), *numeral)),
                Shape::Symmetric { .. } => None,
            })
            .collect();
        let Some((shape_root, rule)) = unstated_shape_root(record, base, &named) else {
            return match documented_unknown(target, frame.bass.unwrap_or(base)) {
                Some(notes) => Normalized::DocumentedUnknown {
                    notes,
                    shape_roots,
                    folds,
                    analytical_root: class(root),
                    analytical_root_from: AnalyticalRootSource::Stated,
                },
                None => Normalized::Unparseable(Unparseable::NoName { notes: classes(target) }),
            };
        };
        chosen = Some(class(shape_root));
        shape_root_from = rule;
        offered = shape_roots;
    }
    let winner = shortlist
        .iter()
        .filter(|candidate| chosen.is_none() || candidate.shape_root == chosen)
        .min_by(|a, b| (a.has_colon, a.tail_length, &a.text).cmp(&(b.has_colon, b.tail_length, &b.text)))
        .expect("not empty");
    Normalized::Named {
        name: winner.name.clone(),
        folds,
        analytical_root_from: AnalyticalRootSource::Stated,
        shape_root_from,
        shape_roots: offered,
    }
}

/// The generic-degree patterns of a stack of thirds with no gap: a triad, a
/// seventh chord and a ninth chord.
const STACKS_OF_THIRDS: [&[u8]; 3] = [&[1, 3, 5], &[1, 3, 5, 7], &[1, 2, 3, 5, 7]];

/// The simple generic degree, 1 through 7, of `note` above `root`, both as a
/// record writes them.
fn generic_degree_above(root: i64, note: i64) -> u8 {
    diatonic::generic_degree(0, (note - root).rem_euclid(7) as i32)
}

/// The one note from which `notes` stack in thirds with no gap.
fn stack_of_thirds_root(notes: &BTreeSet<i64>) -> Option<i64> {
    let mut roots = notes.iter().copied().filter(|root| {
        let mut degrees: Vec<u8> = notes.iter().map(|note| generic_degree_above(*root, *note)).collect();
        degrees.sort_unstable();
        STACKS_OF_THIRDS.contains(&degrees.as_slice())
    });
    match (roots.next(), roots.next()) {
        (Some(root), None) => Some(root),
        _ => None,
    }
}

/// The analytical root of a record that states none, and the rule that gives
/// it: the rules of [`AnalyticalRootSource`], in order. A bass counts only
/// when it is stated among the notes; an unstated bass is the application base.
fn unstated_analytical_root(record: &ChordRecord) -> Option<(i64, AnalyticalRootSource)> {
    let notes: BTreeSet<i64> = record.notes.iter().copied().collect();
    let bass = record.bass.or(record.application_base).filter(|bass| notes.contains(bass));
    let stack_root = stack_of_thirds_root(&notes);
    if let (Some(bass), Some(stack_root)) = (bass, stack_root) {
        let tonic = i64::from(record.mode_tonic.note_class().nGen());
        let triad_on_its_fifth = notes.len() == 3 && generic_degree_above(stack_root, bass) == 5;
        let next_chord_stands_on_the_bass = record.next_bass == Some(bass) && record.next_application_base == Some(bass);
        if triad_on_its_fifth && bass - tonic == 1 && next_chord_stands_on_the_bass {
            return Some((bass, AnalyticalRootSource::SixFourOverDominant));
        }
    }
    let augmented_sixth = i64::from(IntervalName::AugmentedSixth.vector().nGen);
    match (bass, stack_root) {
        (Some(bass), _) if notes.contains(&(bass + augmented_sixth)) => Some((bass, AnalyticalRootSource::AugmentedSixth)),
        (_, Some(root)) => Some((root, AnalyticalRootSource::StackOfThirds)),
        (Some(bass), None) => Some((bass, AnalyticalRootSource::Bass)),
        (None, None) => None,
    }
}

/// Whether bringing `record` into `field` moves every note, the bass, the
/// analytical root and the application base by the same distance.
fn folds_uniformly(record: &ChordRecord, field: NamingField) -> bool {
    let stated = record.notes.iter().copied().chain(record.bass).chain(record.analytical_root).chain(record.application_base);
    let distances: BTreeSet<i64> = stated.map(|note| i64::from(fold(note, field).0) - note).collect();
    distances.len() <= 1
}

/// One chord's canonical name, or one typed non-result.
///
/// When the record states no analytical root, the rules for an unstated
/// analytical root give one (six-four over the dominant, augmented sixth,
/// stack of thirds, the bass, in that order), the record is named as if it
/// stated that root as sounding, and the result says which rule gave it.
///
/// A candidate name whose tail or bass would need an interval name the
/// catalogue (`melo_intervals::ALL_INTERVAL_NAMES`) does not have is not
/// a candidate; when that leaves the chord with no name, the result is
/// `OutOfScope` with the reason `NoteClassNamespace` and the chord's note
/// classes.
///
/// The normalizer first names the chord on the inner field (the 21 note
/// classes with at most one flat or sharp), folding by twelve fifths any
/// note outside it. A name found there with no fold is the result, so that a
/// chord that names on the inner field keeps that name. Otherwise it names
/// the chord again on the whole field of 35 note classes, and takes that
/// result when it is a name with no fold, or when the inner field found no
/// name and the whole field, with no fold, found names that need an interval
/// name the catalogue lacks; failing that, the inner field's result stands.
/// A name that a rule for an unstated shape root gives on the whole field,
/// or the `?@` note-list name there, also stands, unless the inner field
/// names the same chord respelled, with every note folded by the same distance.
///
/// A name whose tail continues the stack (`Do7+9`) or writes a note of the
/// mode as an interval (`Do5+M6`) is refused by [`FunctionalName::check`], so
/// it is never a candidate; the search writes every note of the mode as a
/// bare numeral, and the stack numeral, not the length rule, settles where
/// the stack stops. The length rule chooses among the remaining names, for
/// example between a tertian name and a stack of identical intervals.
///
/// Rule 13 ("the shortest name by character count is canonical") and the
/// lexicographic tiebreaks are decided on the name as written in
/// `canonical`, which is the table of the label pack `melo-canonical-solfa`,
/// whatever pack the caller displays the result in, so that one chord has one
/// structure in every language. Among names of equal length a symmetric name
/// wins (rule 14). When no shape root is stated and the shortest names have
/// several shape roots, the rules for an unstated shape root choose one (the
/// next chord, the parallel mode, fifths above the tonic, in that order); when
/// none applies, the result is the `?@` note-list name. A chord that no shape
/// root names at all also takes the `?@` note-list name. Among the remaining
/// names, which share one shape root, the order is: no colon before a colon,
/// then fewer tail elements, then the canonical text.
pub fn normalize(evidence: &ChordEvidence, canonical: &NoteClassLabels) -> Normalized {
    let found = match evidence {
        ChordEvidence::Chord(record) if record.analytical_root.is_none() => unstated_analytical_root(record),
        _ => None,
    };
    let (ChordEvidence::Chord(record), Some((root, rule))) = (evidence, found) else {
        return normalize_fields(evidence, canonical);
    };
    let completed = ChordRecord { analytical_root: Some(root), analytical_root_sounded: true, ..record.clone() };
    match normalize_fields(&ChordEvidence::Chord(completed), canonical) {
        Normalized::Named { name, folds, shape_root_from, shape_roots, .. } => {
            Normalized::Named { name, folds, analytical_root_from: rule, shape_root_from, shape_roots }
        }
        Normalized::DocumentedUnknown { notes, shape_roots, folds, analytical_root, .. } => {
            Normalized::DocumentedUnknown { notes, shape_roots, folds, analytical_root, analytical_root_from: rule }
        }
        other => other,
    }
}

/// Name `evidence` on the inner field and, failing a name with no fold there,
/// on the whole field, and choose between the two results.
fn normalize_fields(evidence: &ChordEvidence, canonical: &NoteClassLabels) -> Normalized {
    let inner = normalize_on(evidence, canonical, NamingField::Inner);
    if matches!(inner, Normalized::Named { folds: 0, .. }) {
        return inner;
    }
    let whole = normalize_on(evidence, canonical, NamingField::Whole);
    let inner_has_no_name = matches!(
        inner,
        Normalized::Unparseable(Unparseable::NoName { .. } | Unparseable::StatedFunctionYieldsNoName { .. })
    );
    let whole_folds = match evidence {
        ChordEvidence::Chord(record) => read_frame(record, NamingField::Whole).folds,
        ChordEvidence::StatedOutOfScope(_) => 0,
    };
    let whole_lacks_an_interval_name = whole_folds == 0
        && matches!(whole, Normalized::OutOfScope { reason: OutOfScopeReason::NoteClassNamespace, ref note_classes } if !note_classes.is_empty());
    let whole_names_from_the_record = matches!(
        whole,
        Normalized::Named { folds: 0, shape_root_from: ShapeRootSource::Notes | ShapeRootSource::Stated, .. }
    );
    // A rule-given name or a `?@` note-list name on the whole field keeps the
    // notes as written. It stands unless the inner field names the same
    // chord respelled: every note folded by the same distance, which keeps
    // every interval of the chord.
    let whole_keeps_the_notes =
        matches!(whole, Normalized::Named { folds: 0, .. } | Normalized::DocumentedUnknown { folds: 0, .. });
    let inner_respells_the_chord = matches!(inner, Normalized::Named { .. })
        && matches!(evidence, ChordEvidence::Chord(record) if folds_uniformly(record, NamingField::Inner));
    let chosen = if whole_names_from_the_record
        || (inner_has_no_name && whole_lacks_an_interval_name)
        || (whole_keeps_the_notes && !inner_respells_the_chord)
    {
        whole
    } else {
        inner
    };
    match (evidence, &chosen) {
        (ChordEvidence::Chord(record), Normalized::Unparseable(Unparseable::NoName { .. })) => {
            note_list_name_of(record).unwrap_or(chosen)
        }
        _ => chosen,
    }
}

/// The `?@` note-list name of a chord that no shape root names: the notes as
/// the whole field holds them, the bass first. None when the record states
/// no analytical root or the notes cannot make a note-list name.
fn note_list_name_of(record: &ChordRecord) -> Option<Normalized> {
    let frame = read_frame(record, NamingField::Whole);
    let root = frame.root?;
    let bass = frame.bass.or(frame.base).unwrap_or(root);
    let notes = documented_unknown(&frame.target, bass)?;
    Some(Normalized::DocumentedUnknown {
        notes,
        shape_roots: Vec::new(),
        folds: frame.folds,
        analytical_root: class(root),
        analytical_root_from: AnalyticalRootSource::Stated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::labels::tests::canonical;

    fn natural(n_gen: i32) -> Natural {
        Natural::new(NoteClass::from_nGen(n_gen).unwrap()).unwrap()
    }

    fn record(notes: &[i64], root: i64) -> ChordRecord {
        ChordRecord {
            notes: notes.to_vec(),
            mode_tonic: natural(-2),
            bass: None,
            analytical_root: Some(root),
            analytical_root_sounded: true,
            application_base: None,
            shape_root: None,
            borrowed_from_mode: None,
            next_application_base: None,
            next_bass: None,
        }
    }

    fn in_la_mode(mut record: ChordRecord) -> ChordRecord {
        record.mode_tonic = natural(1);
        record
    }

    fn followed_by(mut record: ChordRecord, next: i64) -> ChordRecord {
        record.next_application_base = Some(next);
        record
    }

    fn source_of(record: ChordRecord) -> ShapeRootSource {
        match normalize(&ChordEvidence::Chord(record), &canonical()) {
            Normalized::Named { shape_root_from, .. } => shape_root_from,
            other => panic!("{other:?}"),
        }
    }

    /// The `?@` note-list name of a record that no rule names, and the shape roots a source could state.
    fn note_list_of(record: ChordRecord) -> (String, Vec<String>) {
        let labels = canonical();
        match normalize(&ChordEvidence::Chord(record), &labels) {
            Normalized::DocumentedUnknown { notes, shape_roots, .. } => (
                ChordName::DocumentedUnknown(notes).write(&labels),
                shape_roots.iter().map(|root| labels.label(*root).to_string()).collect(),
            ),
            other => panic!("{other:?}"),
        }
    }

    fn name_of(record: ChordRecord) -> String {
        let labels = canonical();
        match normalize(&ChordEvidence::Chord(record), &labels) {
            Normalized::Named { name, .. } => name.write(&labels),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn worked_examples_name() {
        assert_eq!(name_of(record(&[-2, 2, -1], -2)), "Do5");
        let mut dominant = record(&[0, 4, 1, -2], 0);
        dominant.bass = Some(4);
        dominant.shape_root = Some(natural(-1));
        assert_eq!(name_of(dominant), "Re:So7/3");
        assert_eq!(name_of(record(&[3, 0, -3, -6], 3)), "Ti:m3³");
    }

    #[test]
    fn the_source_of_a_shape_root_is_reported() {
        assert_eq!(source_of(record(&[-2, 2, -1], -2)), ShapeRootSource::Notes);
        let mut stated = record(&[0, 4, 1], 0);
        stated.shape_root = Some(natural(-3));
        assert_eq!(source_of(stated), ShapeRootSource::Stated);
        assert_eq!(source_of(record(&[0, 4, 1], 0)), ShapeRootSource::FifthsAboveTonic);
        assert_eq!(source_of(record(&[-2, -5, -1], -2)), ShapeRootSource::ParallelMode);
        assert_eq!(source_of(followed_by(record(&[0, 4, 1], 0), -1)), ShapeRootSource::NextChord);
    }

    #[test]
    fn a_rule_given_name_lists_the_shape_roots_a_source_could_state() {
        let labels = canonical();
        let offered = |record: ChordRecord| match normalize(&ChordEvidence::Chord(record), &labels) {
            Normalized::Named { shape_roots, .. } => shape_roots.iter().map(|root| labels.label(*root).to_string()).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(offered(record(&[0, 4, 1], 0)), ["Do", "Fa", "So"]);
        assert!(offered(record(&[-2, 2, -1], -2)).is_empty());
    }

    #[test]
    fn a_chord_takes_the_white_note_at_the_same_place_in_the_parallel_mode() {
        // Do-mode section: the chords of La-mode on the same tonic.
        assert_eq!(name_of(record(&[-2, -5, -1], -2)), "Do:La5");
        assert_eq!(name_of(record(&[-3, -6, -2], -3)), "Fa:Re5");
        assert_eq!(name_of(record(&[-5, -1, -4], -5)), "Me:Do5");
        assert_eq!(name_of(record(&[-6, -2, -5], -6)), "Le:Fa5");
        // La-mode section: the chords of Do-mode on the same tonic.
        assert_eq!(name_of(in_la_mode(record(&[1, 5, 2], 1))), "La:Do5");
        assert_eq!(name_of(in_la_mode(record(&[2, 6, 3], 2))), "Mi:So5");
        assert_eq!(name_of(in_la_mode(record(&[0, 4, 1], 0))), "Re:Fa5");
        assert_eq!(name_of(in_la_mode(record(&[3, 0, 4], 3))), "Ti:Re5");
    }

    #[test]
    fn a_major_triad_two_or_more_fifths_above_the_tonic_takes_so() {
        assert_eq!(name_of(record(&[0, 4, 1], 0)), "Re:So5");
        assert_eq!(name_of(record(&[1, 5, 2], 1)), "La:So5");
        assert_eq!(name_of(record(&[2, 6, 3], 2)), "Mi:So5");
        assert_eq!(name_of(in_la_mode(record(&[3, 7, 4], 3))), "Ti:So5");
    }

    #[test]
    fn the_next_chord_a_fifth_below_names_the_shape_root_first() {
        // The parallel mode reads La-Di-Mi in a La-mode section as Do; a next chord on Re reads it as So.
        assert_eq!(name_of(followed_by(in_la_mode(record(&[1, 5, 2], 1)), 0)), "La:So5");
        assert_eq!(name_of(followed_by(record(&[-1, -4, 0, -3], -1), -2)), "So:Re7");
        // A next chord anywhere else changes nothing.
        assert_eq!(name_of(followed_by(in_la_mode(record(&[1, 5, 2], 1)), 2)), "La:Do5");
    }

    #[test]
    fn a_triad_with_a_tail_is_read_as_its_triad() {
        // Me-So-Te with an added Fa in a Do-mode section: the parallel mode reads Me as Do.
        assert_eq!(name_of(record(&[-5, -1, -4, -3], -5)), "Me:Do5+9");
        // Re-Fi-La with an added Mi: two fifths above the tonic.
        assert_eq!(name_of(record(&[0, 4, 1, 2], 0)), "Re:So5+9");
    }

    #[test]
    fn the_next_chord_never_renames_a_chord_the_notes_name() {
        let named = followed_by(record(&[-2, 2, -1], -2), -3);
        assert_eq!(name_of(named.clone()), "Do5");
        assert_eq!(source_of(named), ShapeRootSource::Notes);
    }

    #[test]
    fn a_chord_no_rule_names_takes_the_note_list_name() {
        let do_fa_so = vec!["Do".to_string(), "Fa".to_string(), "So".to_string()];
        // Analysts split on a major triad two fifths below the tonic and on a minor chord a fifth above it.
        assert_eq!(note_list_of(record(&[-4, 0, -3], -4)), ("?@TeReFa".to_string(), do_fa_so.clone()));
        assert_eq!(note_list_of(record(&[-1, -4, 0, -3], -1)).0, "?@SoTeReFa");
        // The rules were measured in Do-mode and La-mode sections only.
        let mut in_so_mode = record(&[0, 4, 1], 0);
        in_so_mode.mode_tonic = natural(-1);
        assert_eq!(note_list_of(followed_by(in_so_mode, -1)), ("?@ReFiLa".to_string(), do_fa_so));
        // The bass is written first.
        let mut inverted = record(&[-4, 0, -3], -4);
        inverted.bass = Some(0);
        assert_eq!(note_list_of(inverted).0, "?@ReFaTe");
        // A stack that is neither a triad nor a seventh chord: the dyad Ra-Fa,
        // and the major ninth chord Te-Re-Fa-La-Do.
        assert_eq!(note_list_of(record(&[-7, -3], -7)).0, "?@RaFa");
        assert_eq!(note_list_of(record(&[-4, 0, -3, 1, -2], -4)).0, "?@TeDoReFaLa");
    }

    #[test]
    fn a_rule_given_name_on_the_whole_field_does_not_displace_a_respelled_chord() {
        // Every note folds by the same distance to So-Ti-Re, which the notes name.
        assert_eq!(name_of(record(&[11, 12, 15], 11)), "So5");
    }

    #[test]
    fn a_rule_names_a_chord_that_only_the_whole_field_holds_as_written() {
        // Ri-Fy-Li in a La-mode section: the inner field would fold Fy alone and change the chord.
        let result = normalize(&ChordEvidence::Chord(in_la_mode(record(&[7, 11, 8], 7))), &canonical());
        let Normalized::Named { name, folds, shape_root_from, .. } = result else { panic!("{result:?}") };
        assert_eq!((name.write(&canonical()).as_str(), folds, shape_root_from), ("Ri:So5", 0, ShapeRootSource::FifthsAboveTonic));
    }

    /// A record that states the notes and the bass and no analytical root.
    fn rootless(notes: &[i64], bass: i64) -> ChordRecord {
        let mut record = record(notes, 0);
        record.analytical_root = None;
        record.bass = Some(bass);
        record
    }

    /// The name and the rule that gave the analytical root.
    fn name_and_root_rule(record: ChordRecord) -> (String, AnalyticalRootSource) {
        let labels = canonical();
        match normalize(&ChordEvidence::Chord(record), &labels) {
            Normalized::Named { name, analytical_root_from, .. } => (name.write(&labels), analytical_root_from),
            Normalized::DocumentedUnknown { notes, analytical_root_from, .. } => {
                (ChordName::DocumentedUnknown(notes).write(&labels), analytical_root_from)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_record_with_no_analytical_root_takes_the_note_that_stacks_in_thirds() {
        let mut inverted = record(&[2, -1, -2], 0);
        inverted.analytical_root = None;
        inverted.bass = Some(2);
        assert_eq!(name_of(inverted), "Do5/3");
    }

    #[test]
    fn the_rule_that_gave_the_analytical_root_is_reported() {
        use AnalyticalRootSource::{AugmentedSixth, Bass, SixFourOverDominant, StackOfThirds, Stated};
        assert_eq!(name_and_root_rule(record(&[-2, 2, -1], -2)), ("Do5".to_string(), Stated));
        // Every inversion of a triad and of a seventh chord, and a ninth chord.
        assert_eq!(name_and_root_rule(rootless(&[-2, 2, -1], -2)), ("Do5".to_string(), StackOfThirds));
        assert_eq!(name_and_root_rule(rootless(&[-2, 2, -1], 2)), ("Do5/3".to_string(), StackOfThirds));
        assert_eq!(name_and_root_rule(rootless(&[-2, 2, -1], -1)), ("Do5/5".to_string(), StackOfThirds));
        assert_eq!(name_and_root_rule(rootless(&[-1, 3, 0, -3], -3)), ("So7/7".to_string(), StackOfThirds));
        assert_eq!(name_and_root_rule(rootless(&[-1, 3, 0, -3, 1], -1)), ("So9".to_string(), StackOfThirds));
        // A triad on the bass with an added sixth has the notes of a seventh chord: the sixth is the root.
        assert_eq!(name_and_root_rule(rootless(&[-2, 2, -1, 1], -2)), ("La7/3".to_string(), StackOfThirds));
        // The notes do not stack in thirds: the bass.
        assert_eq!(name_and_root_rule(rootless(&[-2, -3, -1], -2)).1, Bass);
        // Le-Do-Me-Fi: Fi is an augmented sixth above Le, so the bass Le is the root, not the stack-of-thirds note Fi.
        assert_eq!(name_and_root_rule(rootless(&[-6, -2, -5, 4], -6)).1, AugmentedSixth);
        // So-Do-Mi in a Do-mode section, followed by a chord on the bass So: the bass So.
        let mut six_four = rootless(&[-1, -2, 2], -1);
        six_four.next_bass = Some(-1);
        six_four.next_application_base = Some(-1);
        assert_eq!(name_and_root_rule(six_four.clone()).1, SixFourOverDominant);
        // The same notes when the next chord has another bass, or another application base, or the bass is
        // not a fifth above the tonic, or there is no next chord: the stack-of-thirds note Do.
        let mut moving_bass = six_four.clone();
        moving_bass.next_bass = Some(3);
        let mut other_base = six_four.clone();
        other_base.next_application_base = Some(-2);
        let last = rootless(&[-1, -2, 2], -1);
        for record in [moving_bass, other_base, in_la_mode(six_four), last] {
            assert_eq!(name_and_root_rule(record), ("Do5/5".to_string(), StackOfThirds));
        }
    }

    #[test]
    fn a_rule_given_analytical_root_then_takes_the_shape_root_rules() {
        // Fi-La-Re with the bass Fi: the root Re by the stack of thirds, then So by fifths above the tonic.
        let (name, rule) = name_and_root_rule(rootless(&[4, 1, 0], 4));
        assert_eq!((name.as_str(), rule), ("Re:So5/3", AnalyticalRootSource::StackOfThirds));
        // Re-Fa-Te with the bass Re in a Do-mode section: no rule names the shape root.
        let result = normalize(&ChordEvidence::Chord(rootless(&[0, -3, -4], 0)), &canonical());
        let Normalized::DocumentedUnknown { analytical_root, analytical_root_from, .. } = result else { panic!("{result:?}") };
        assert_eq!((analytical_root.nGen(), analytical_root_from), (-4, AnalyticalRootSource::StackOfThirds));
    }

    #[test]
    fn a_record_with_no_stack_of_thirds_and_no_bass_among_the_notes_keeps_no_name() {
        let mut no_bass = record(&[-2, -3, -1], 0);
        no_bass.analytical_root = None;
        let stated_outside = rootless(&[-2, -3, -1], 5);
        for record in [no_bass, stated_outside] {
            let result = normalize(&ChordEvidence::Chord(record), &canonical());
            assert!(matches!(result, Normalized::InsufficientInterpretation { .. }), "{result:?}");
        }
        // An unstated bass is the application base.
        let mut on_its_base = record(&[-2, -3, -1], 0);
        on_its_base.analytical_root = None;
        on_its_base.application_base = Some(-2);
        assert_eq!(name_and_root_rule(on_its_base).1, AnalyticalRootSource::Bass);
    }

    #[test]
    fn a_chord_that_no_shape_root_names_takes_the_note_list_name() {
        // Several shape roots give a name and no rule chooses. Do has the letter of the bass Di and lies
        // flatward of the bass: Do is the octave above the bass and stands last.
        let mut unnamed = record(&[-2, 5, 6, 9, 10], 5);
        unnamed.bass = Some(5);
        assert_eq!(note_list_of(unnamed), ("?@DiMySiTyDo".to_string(), vec!["Do".to_string(), "Fa".to_string()]));
        // No shape root gives a name: the note-list name, with no shape root to offer.
        let mut nameless = record(&[-16, -4, -3, 10, 16], 10);
        nameless.bass = Some(10);
        assert_eq!(note_list_of(nameless), ("?@TyDuMwFaTe".to_string(), Vec::new()));
    }
}
