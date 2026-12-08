// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Chord names: the normal form, reading, writing and the notes of a name.
//!
//! The rules live in the Kernel's chord crate (`melo-chord`); these functions
//! translate between JSON and its types. A chord name is written and read in
//! the note-label pack the caller names; the normal form's shortest-name rule
//! counts the name as the pack `melo-canonical-solfa` writes it, so that one
//! chord has one name structure in every pack.

use crate::error::{api_error, json_unreadable, ApiError, ApiErrorCode};
use melo_chord::{
    Adjunct, BassDegree, BassDegreeError, BassSelector, ChordModeFrame, ChordName, ChordNameError, ChordNotesError,
    FieldFolder, FunctionalName, LabelTableError, NameSlot, NamingField, NoteClassLabels,
    Normalized, RecordError, Shape, StackedInterval, Unparseable, MODE_SUFFIX,
};
use melo_intervals::{IntervalName, ALL_INTERVAL_NAMES};
use melo_note_class::{AccidentalKind, CanonicalNoteClassName, NoteClass, MAX_NGEN, MIN_NGEN};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// The pack whose text the shortest-name rule counts.
const CANONICAL_PACK: &str = "melo-canonical-solfa";

/// The note-class label table of the pack `pack_id`, refused when its labels
/// cannot be told apart inside a chord name.
fn chord_labels(pack_id: &str) -> Result<NoteClassLabels, ApiError> {
    let pack = melo_notation_labels::builtin_pack(pack_id).map_err(ApiError::from)?;
    let mut entries = Vec::with_capacity(CanonicalNoteClassName::ALL.len());
    for name in CanonicalNoteClassName::ALL {
        let label = pack.labels.get(name.as_str()).ok_or_else(|| {
            ApiError::from(melo_notation_labels::NoteLabelError::MissingLabel { id: pack_id.to_string(), name })
        })?;
        entries.push((name.note_class(), label.clone()));
    }
    NoteClassLabels::new(entries).map_err(|error| label_table_error(pack_id, error))
}

fn label_table_error(pack_id: &str, error: LabelTableError) -> ApiError {
    use LabelTableError as E;
    let message = format!("the note-label pack {pack_id} cannot write chord names: {error}");
    match error {
        E::MissingClass { n_gen } => api_error!(ChordLabelPackClassMissing, message; pack_id: pack_id, n_gen: n_gen),
        E::RepeatedClass { n_gen } => api_error!(ChordLabelPackClassRepeated, message; pack_id: pack_id, n_gen: n_gen),
        E::EmptyLabel { n_gen } => api_error!(ChordLabelPackLabelEmpty, message; pack_id: pack_id, n_gen: n_gen),
        E::SharedLabel { label, n_gens } => {
            api_error!(ChordLabelPackLabelShared, message; pack_id: pack_id, label: label, n_gens: n_gens)
        }
        E::LabelContainsSign { n_gen, label, sign } => api_error!(ChordLabelPackLabelContainsSign, message;
            pack_id: pack_id, n_gen: n_gen, label: label, sign: sign.to_string()),
        E::LabelEndsWithDigit { n_gen, label } => {
            api_error!(ChordLabelPackLabelEndsWithDigit, message; pack_id: pack_id, n_gen: n_gen, label: label)
        }
        E::ConcatenationAmbiguous { label } => {
            api_error!(ChordLabelPackConcatenationAmbiguous, message; pack_id: pack_id, label: label)
        }
    }
}

fn slot_text(slot: NameSlot) -> &'static str {
    match slot {
        NameSlot::AnalyticalRoot => "analytical_root",
        NameSlot::ApplicationBase => "application_base",
    }
}

impl From<ChordNameError> for ApiError {
    fn from(error: ChordNameError) -> Self {
        use ChordNameError as E;
        let message = error.to_string();
        match error {
            E::Empty => api_error!(ChordNameEmpty, message),
            E::SurroundingBlank => api_error!(ChordNameSurroundingBlank, message),
            E::AccidentalSign { sign } => api_error!(ChordNameAccidentalSign, message; sign: sign.to_string()),
            E::MisplacedSilentRootSign => api_error!(ChordNameSilentRootSignMisplaced, message),
            E::ObsoleteSilentRootSign => api_error!(ChordNameSilentRootSignObsolete, message),
            E::RepeatedSlash => api_error!(ChordNameSlashRepeated, message),
            E::RepeatedAt => api_error!(ChordNameAtRepeated, message),
            E::RepeatedColon => api_error!(ChordNameColonRepeated, message),
            E::UnknownLabel { slot, text } => api_error!(ChordNameLabelUnknown, message; slot: slot_text(slot), text: text),
            E::UnreadableShape { text } => api_error!(ChordNameShapeUnreadable, message; text: text),
            E::ShapeRootNotNatural { n_gen } => api_error!(ChordNameShapeRootNotNatural, message; n_gen: n_gen),
            E::NumeralNotStack { text } => api_error!(ChordNameNumeralNotStack, message; text: text),
            E::BareShapeRoot => api_error!(ChordNameShapeRootBare, message),
            E::SymmetricCountTooSmall { count, min } => {
                api_error!(ChordNameSymmetricCountTooSmall, message; value: count, min: min)
            }
            E::EmptyAdjunct => api_error!(ChordNameAdjunctEmpty, message),
            E::TailDegreeOutOfRange { text } => api_error!(ChordNameTailDegreeOutOfRange, message;
                text: text, min: melo_chord::TAIL_DEGREES.0, max: melo_chord::TAIL_DEGREES.1),
            E::SyllableInTail { text } => api_error!(ChordNameSyllableInTail, message; text: text),
            E::UnreadableAdjunct { text } => api_error!(ChordNameAdjunctUnreadable, message; text: text),
            E::TailNotAscending => api_error!(ChordNameTailNotAscending, message),
            E::TailDegreeReached { degree } => api_error!(ChordNameTailDegreeReached, message; degree: degree),
            E::TailContinuesStack { degree, numeral } => {
                api_error!(ChordNameTailContinuesStack, message; degree: degree, numeral: numeral)
            }
            E::ModalTailAsInterval { degree } => api_error!(ChordNameModalTailAsInterval, message; degree: degree),
            E::SymmetricWithoutBase => api_error!(ChordNameSymmetricWithoutBase, message),
            E::BaseIsShapeRoot => api_error!(ChordNameBaseIsShapeRoot, message),
            E::RedundantAnalyticalRoot => api_error!(ChordNameAnalyticalRootRedundant, message),
            E::SymmetricBassDegree => api_error!(ChordNameSymmetricBassDegree, message),
            E::BassDegreeOutsideField { degree } => api_error!(ChordNameBassDegreeOutsideField, message; degree: degree),
            E::SyllableAsBass { text } => api_error!(ChordNameSyllableAsBass, message; text: text),
            E::UnreadableBass { text } => api_error!(ChordNameBassUnreadable, message; text: text),
            E::BassIntervalNotSimple { text } => api_error!(ChordNameBassIntervalNotSimple, message; text: text),
            E::BassOutsideField { n_gen } => {
                api_error!(ChordNameBassOutsideField, message; n_gen: n_gen, min: MIN_NGEN, max: MAX_NGEN)
            }
            E::ModalBassAsInterval { degree } => api_error!(ChordNameModalBassAsInterval, message; degree: degree),
            E::SilentRootNeedsBass => api_error!(ChordNameSilentRootNeedsBass, message),
            E::SilentRootIsBass => api_error!(ChordNameSilentRootIsBass, message),
            E::DocumentedUnknownSign { sign } => {
                api_error!(ChordNameDocumentedUnknownSign, message; sign: sign.to_string())
            }
            E::DocumentedUnknownUnreadable { text } => api_error!(ChordNameDocumentedUnknownUnreadable, message; text: text),
            E::DocumentedUnknownTooFew => api_error!(ChordNameDocumentedUnknownTooFew, message),
            E::DocumentedUnknownRepeated => api_error!(ChordNameDocumentedUnknownRepeated, message),
            E::DocumentedUnknownNotAscending => api_error!(ChordNameDocumentedUnknownNotAscending, message),
        }
    }
}

impl From<ChordNotesError> for ApiError {
    fn from(error: ChordNotesError) -> Self {
        use ChordNotesError as E;
        let message = error.to_string();
        match error {
            E::Name(error) => error.into(),
            E::TailRepeatsNote { n_gen } => api_error!(ChordNameTailRepeatsNote, message; n_gen: n_gen),
            E::OutsideField { n_gen } => {
                api_error!(ChordNameOutsideField, message; n_gen: n_gen, min: MIN_NGEN, max: MAX_NGEN)
            }
            E::SilentRootSounds { n_gen } => api_error!(ChordNameSilentRootSounds, message; n_gen: n_gen),
        }
    }
}

// --- the structure of a name as JSON ----------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AdjunctDto {
    Degree(u8),
    Interval(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ShapeDto {
    Tertian { shape_root: i32, numeral: Option<u8>, tail: Vec<AdjunctDto> },
    Symmetric { interval: String, count: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum BassDto {
    Degree(u8),
    Interval(String),
}

/// A chord name's structure: note classes as nGen, degrees and intervals.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ChordNameDto {
    Functional {
        analytical_root_sounded: bool,
        analytical_root: Option<i32>,
        application_base: Option<i32>,
        shape: ShapeDto,
        bass: Option<BassDto>,
    },
    DocumentedUnknown { notes: Vec<i32> },
}

/// The catalogue's interval name written `text`.
fn interval(text: &str) -> Result<IntervalName, ApiError> {
    ALL_INTERVAL_NAMES.iter().copied().find(|name| name.label() == text).ok_or_else(|| {
        api_error!(ChordStructureIntervalUnknown, format!("{text} is not an interval name"); text: text)
    })
}

fn note(n_gen: i32) -> Result<NoteClass, ApiError> {
    NoteClass::from_nGen(n_gen).map_err(ApiError::from)
}

impl From<&ChordName> for ChordNameDto {
    fn from(name: &ChordName) -> Self {
        match name {
            ChordName::DocumentedUnknown(notes) => Self::DocumentedUnknown { notes: notes.iter().map(|n| n.nGen()).collect() },
            ChordName::Functional(name) => Self::Functional {
                analytical_root_sounded: name.analytical_root_sounded,
                analytical_root: name.analytical_root.map(NoteClass::nGen),
                application_base: name.application_base.map(NoteClass::nGen),
                shape: match &name.shape {
                    Shape::Tertian { shape_root, numeral, tail } => ShapeDto::Tertian {
                        shape_root: shape_root.nGen(),
                        numeral: *numeral,
                        tail: tail
                            .iter()
                            .map(|adjunct| match adjunct {
                                Adjunct::Degree(degree) => AdjunctDto::Degree(*degree),
                                Adjunct::Interval(interval) => AdjunctDto::Interval(interval.label().to_string()),
                            })
                            .collect(),
                    },
                    Shape::Symmetric { interval, count } => {
                        ShapeDto::Symmetric { interval: interval.name().label().to_string(), count: *count }
                    }
                },
                bass: name.bass.map(|bass| match bass {
                    BassSelector::Degree(degree) => BassDto::Degree(degree.get()),
                    BassSelector::Interval(interval) => BassDto::Interval(interval.label().to_string()),
                }),
            },
        }
    }
}

impl TryFrom<ChordNameDto> for ChordName {
    type Error = ApiError;

    fn try_from(dto: ChordNameDto) -> Result<Self, ApiError> {
        Ok(match dto {
            ChordNameDto::DocumentedUnknown { notes } => {
                ChordName::DocumentedUnknown(notes.into_iter().map(note).collect::<Result<_, _>>()?)
            }
            ChordNameDto::Functional { analytical_root_sounded, analytical_root, application_base, shape, bass } => {
                ChordName::Functional(FunctionalName {
                    analytical_root_sounded,
                    analytical_root: analytical_root.map(note).transpose()?,
                    application_base: application_base.map(note).transpose()?,
                    shape: match shape {
                        ShapeDto::Tertian { shape_root, numeral, tail } => Shape::Tertian {
                            shape_root: note(shape_root)?,
                            numeral,
                            tail: tail
                                .into_iter()
                                .map(|adjunct| match adjunct {
                                    AdjunctDto::Degree(degree) => Ok(Adjunct::Degree(degree)),
                                    AdjunctDto::Interval(text) => interval(&text).map(Adjunct::Interval),
                                })
                                .collect::<Result<_, ApiError>>()?,
                        },
                        ShapeDto::Symmetric { interval, count } => {
                            let found = StackedInterval::ALL
                                .into_iter()
                                .find(|candidate| candidate.name().label() == interval)
                                .ok_or_else(|| {
                                    api_error!(ChordStructureStackedIntervalUnknown,
                                        format!("{interval} is not the stacked interval of a symmetric shape"); text: interval.clone())
                                })?;
                            Shape::Symmetric { interval: found, count }
                        }
                    },
                    bass: match bass {
                        None => None,
                        Some(BassDto::Interval(text)) => Some(BassSelector::Interval(interval(&text)?)),
                        Some(BassDto::Degree(degree)) => Some(BassSelector::Degree(BassDegree::new(degree).map_err(|error| {
                            let (min, max) = match error {
                                BassDegreeError::InvalidDegree { min, max, .. } => (min, max),
                                _ => unreachable!("BassDegree::new refuses only a degree outside its range"),
                            };
                            api_error!(ChordStructureBassDegreeOutOfRange,
                                format!("bass degree {degree} is not {min} to {max}"); value: degree, min: min, max: max)
                        })?)),
                    },
                })
            }
        })
    }
}

fn reply(value: &impl Serialize) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(crate::error::json_reply_unwritable)
}

fn labelled(labels: &NoteClassLabels, note: NoteClass) -> Value {
    json!({"n_gen": note.nGen(), "label": labels.label(note)})
}

/// A chord name written in the pack `melo-canonical-solfa`, read and with
/// its notes resolved: what `chord_evidence_validate` checks a name with.
pub(crate) fn canonical_name_and_notes(name: &str) -> Result<(ChordName, melo_chord::ChordNotes), ApiError> {
    let labels = chord_labels(CANONICAL_PACK)?;
    let parsed = ChordName::parse(name, &labels)?;
    let notes = parsed.notes()?;
    Ok((parsed, notes))
}

// --- the four functions ------------------------------------------------------

/// The structure of the chord name `name`, written in the note-label pack
/// `pack_id`, or the reason the grammar refuses it.
pub fn chord_name_parse_json(name: &str, pack_id: &str) -> Result<String, ApiError> {
    let labels = chord_labels(pack_id)?;
    let parsed = ChordName::parse(name, &labels)?;
    reply(&ChordNameDto::from(&parsed))
}

/// The text of a chord name's structure in the note-label pack `pack_id`:
/// `{"name": …, "identity": …}`, where the identity is the name without its bass.
pub fn chord_name_write_json(structure_json: &str, pack_id: &str) -> Result<String, ApiError> {
    let labels = chord_labels(pack_id)?;
    let dto: ChordNameDto = serde_json::from_str(structure_json).map_err(|error| {
        json_unreadable(ApiErrorCode::ChordStructureUnreadable, &error, error.to_string())
    })?;
    let name = ChordName::try_from(dto)?;
    name.check()?;
    reply(&json!({"name": name.write(&labels), "identity": name.write_identity(&labels)}))
}

/// The notes of the chord name `name`, written in the note-label pack
/// `pack_id`: the construction in written order (`stack`), the sounding
/// note classes by generic degree above the application base (`sounding`),
/// the bass, and whether the bass is a member of the construction.
pub fn chord_name_notes_json(name: &str, pack_id: &str) -> Result<String, ApiError> {
    let labels = chord_labels(pack_id)?;
    let notes = ChordName::parse(name, &labels)?.notes()?;
    reply(&json!({
        "stack": notes.stack.iter().map(|note| labelled(&labels, *note)).collect::<Vec<_>>(),
        "sounding": notes.sounding.iter().map(|note| labelled(&labels, *note)).collect::<Vec<_>>(),
        "bass": labelled(&labels, notes.bass),
        "bass_is_member": notes.bass_is_member,
    }))
}

/// A record that cannot be read: an `Unparseable` result with its code.
fn unreadable(code: ApiErrorCode, fields: Value) -> Value {
    json!({"result": "Unparseable", "code": code.text(), "fields": fields})
}

/// A chord record that `melo-chord` cannot read, as an `Unparseable` result
/// with its code.
fn record_unreadable(error: RecordError) -> Value {
    use ApiErrorCode as C;
    use RecordError as E;
    match error {
        E::SourceTonicPresent => unreadable(C::ChordRecordSourceTonicPresent, json!({})),
        E::OutOfScopeReasonUnknown { value } => unreadable(C::ChordRecordOutOfScopeReasonUnknown, json!({"value": value})),
        E::ModeUnknown { value } => unreadable(C::ChordRecordModeUnknown, json!({"value": value})),
        E::NotesMissing => unreadable(C::ChordRecordNotesMissing, json!({})),
        E::NotesNotIntegers { value } => unreadable(C::ChordRecordNotesNotIntegers, json!({"value": value})),
        E::BassNotInteger { value } => unreadable(C::ChordRecordBassNotInteger, json!({"value": value})),
        E::AnalyticalRootNotInteger { value } => unreadable(C::ChordRecordAnalyticalRootNotInteger, json!({"value": value})),
        E::ApplicationBaseNotInteger { value } => {
            unreadable(C::ChordRecordApplicationBaseNotInteger, json!({"value": value}))
        }
        E::NextApplicationBaseNotInteger { value } => {
            unreadable(C::ChordRecordNextApplicationBaseNotInteger, json!({"value": value}))
        }
        E::NextBassNotInteger { value } => unreadable(C::ChordRecordNextBassNotInteger, json!({"value": value})),
        E::SoundedNotBoolean { value } => unreadable(C::ChordRecordSoundedNotBoolean, json!({"value": value})),
        E::ShapeRootUnknown { value } => unreadable(C::ChordRecordShapeRootUnknown, json!({"value": value})),
        E::BorrowedModeUnknown { value } => unreadable(C::ChordRecordBorrowedModeUnknown, json!({"value": value})),
    }
}

fn n_gens(notes: &[NoteClass]) -> Vec<i32> {
    notes.iter().map(|note| note.nGen()).collect()
}

fn unparseable(reason: Unparseable) -> Value {
    use ApiErrorCode as C;
    match reason {
        Unparseable::RootNotSounding { root, notes } => {
            unreadable(C::ChordRecordRootNotSounding, json!({"root": root.nGen(), "notes": n_gens(&notes)}))
        }
        Unparseable::SilentRootSounds => unreadable(C::ChordRecordSilentRootSounds, json!({})),
        Unparseable::BaseNotSounding { base, notes } => {
            unreadable(C::ChordRecordBaseNotSounding, json!({"base": base.nGen(), "notes": n_gens(&notes)}))
        }
        Unparseable::SilentRootNeedsBass => unreadable(C::ChordRecordSilentRootNeedsBass, json!({})),
        Unparseable::SilentRootIsBass => unreadable(C::ChordRecordSilentRootIsBass, json!({})),
        Unparseable::StatedFunctionYieldsNoName { notes } => {
            unreadable(C::ChordRecordStatedFunctionYieldsNoName, json!({"notes": n_gens(&notes)}))
        }
        Unparseable::NoName { notes } => unreadable(C::ChordRecordNoName, json!({"notes": n_gens(&notes)})),
    }
}

/// Name one chord record, written in the note-label pack `pack_id`.
///
/// The record is a JSON object: `notes_nGen` (the sounding note classes,
/// nGen measured from Re), `mode` (`Do-mode` … `Ti-mode`, the tonic written
/// in the pack), and optionally `bass_nGen`, `analytical_root_nGen`,
/// `analytical_root_sounded` (true when absent), `application_base_nGen`,
/// `shape_root` (a natural's label in the pack), `borrowed_from_mode`,
/// `next_application_base_nGen` and `next_bass_nGen` (the application base
/// and the bass of the next chord that is not a repeat of this chord; absent
/// when the source has no next chord) and `out_of_scope_reason`
/// (`linear-sonority`, `voicing-as-identity` or `note-class-namespace`).
/// When the record states no `analytical_root_nGen`, the Kernel's rules give
/// the analytical root from the notes, the bass, the mode and the next
/// chord. The reply is one of five results, by `result`:
/// `Named` (`name`, `identity` without the bass, `structure`, `folds`,
/// `analytical_root`, `analytical_root_from`: `stated`, `six-four-over-dominant`,
/// `augmented-sixth`, `stack-of-thirds` or `bass`,
/// `shape_root_from`: `notes`, `stated`, `next-chord`, `parallel-mode` or
/// `fifths-above-tonic`, and `shape_roots`: the shape roots a source could
/// state when a rule chose the shape root, otherwise empty), `DocumentedUnknown` (the `?@` note-list name of a
/// chord whose shape root is not stated and that no rule names, or of a
/// chord that no shape root names, for which `shape_roots` is empty: `name`,
/// `identity`, `structure`, `shape_roots` a source could state, `folds`,
/// `analytical_root` and `analytical_root_from`),
/// `InsufficientInterpretation` (no analytical root is stated, the notes do
/// not stack in thirds and no bass is stated among them: `missing`, `candidates`, `folds`),
/// `OutOfScope` (`reason`, `note_classes`) and `Unparseable` (`code` and
/// `fields`, a code of the same list as the refusals).
pub fn chord_name_normalize_json(record_json: &str, pack_id: &str) -> Result<String, ApiError> {
    let labels = chord_labels(pack_id)?;
    let canonical = chord_labels(CANONICAL_PACK)?;
    let value: Value = serde_json::from_str(record_json)
        .map_err(|error| json_unreadable(ApiErrorCode::ChordRecordUnreadable, &error, error.to_string()))?;
    let Value::Object(record) = value else {
        return Err(api_error!(ChordRecordNotObject, "a chord record is a JSON object"));
    };
    let evidence = match melo_chord::read_record(&record, &labels) {
        Ok(evidence) => evidence,
        Err(error) => return reply(&record_unreadable(error)),
    };
    let label_list = |notes: &[NoteClass]| notes.iter().map(|note| labels.label(*note).to_string()).collect::<Vec<_>>();
    let result = match melo_chord::normalize(&evidence, &canonical) {
        Normalized::Named { name, folds, analytical_root_from, shape_root_from, shape_roots } => {
            let analytical_root = labels.label(name.root()).to_string();
            let name = ChordName::Functional(name);
            json!({
                "result": "Named",
                "name": name.write(&labels),
                "identity": name.write_identity(&labels),
                "structure": ChordNameDto::from(&name),
                "folds": folds,
                "analytical_root": analytical_root,
                "analytical_root_from": analytical_root_from.token(),
                "shape_root_from": shape_root_from.token(),
                "shape_roots": label_list(&shape_roots),
            })
        }
        Normalized::DocumentedUnknown { notes, shape_roots, folds, analytical_root, analytical_root_from } => {
            let name = ChordName::DocumentedUnknown(notes);
            json!({
                "result": "DocumentedUnknown",
                "name": name.write(&labels),
                "identity": name.write_identity(&labels),
                "structure": ChordNameDto::from(&name),
                "shape_roots": label_list(&shape_roots),
                "folds": folds,
                "analytical_root": labels.label(analytical_root),
                "analytical_root_from": analytical_root_from.token(),
            })
        }
        Normalized::InsufficientInterpretation { candidates, folds } => json!({
            "result": "InsufficientInterpretation",
            "missing": "analytical_root_nGen",
            "candidates": label_list(&candidates),
            "folds": folds,
        }),
        Normalized::OutOfScope { reason, note_classes } => json!({
            "result": "OutOfScope",
            "reason": reason.token(),
            "note_classes": label_list(&note_classes),
        }),
        Normalized::Unparseable(reason) => unparseable(reason),
    };
    reply(&result)
}

// --- the tables the grammar is built on, and the fold -----------------------

fn accidental_text(kind: AccidentalKind) -> &'static str {
    match kind {
        AccidentalKind::DoubleFlat => "double_flat",
        AccidentalKind::Flat => "flat",
        AccidentalKind::Natural => "natural",
        AccidentalKind::Sharp => "sharp",
        AccidentalKind::DoubleSharp => "double_sharp",
    }
}

fn field_json(field: NamingField) -> Value {
    let (min, max) = field.bounds();
    json!({"min": min, "max": max})
}

/// The tables the chord grammar is built on, read from `melo-chord`,
/// `melo-note-class`, `melo-intervals` and the note-label pack `pack_id`,
/// for a program outside the Kernel that answers small lookups from them.
///
/// The reply is one JSON object: `fields` (the lowest and highest nGen of the
/// `inner` field of 21 note classes and the `whole` field of 35, the two
/// fields the normalizer names on); `fold_step` (the generator steps of one
/// fold); `note_classes` (every note class in nGen order: `n_gen`, `label`
/// in the pack, the `natural` it is an inflected form of, and its
/// `accidental` kind); `diatonic_steps` (the seven naturals in scale order
/// from Do, `n_gen` and `label`); `modes` (each natural's `tonic` and the
/// mode's `name` as the pack writes it); `stack_numerals`; `tail_degrees`
/// (`min` and `max` of a bare numeral in the tail); `shape_roots` (for each
/// natural: `n_gen`, `label`, the six `third_species` of its canonical stack,
/// the stack's note classes at each numeral as `stacks` keyed by the numeral,
/// 1 being the bare shape root, and `generic_degrees`, the simple generic
/// degree above the shape root of each note class in the order of
/// `note_classes`); `tail_numbers` (for each `numeral`, 1 and the stack
/// numerals, the number a tail element is written with for the simple
/// degrees 1 to 7, as `melo_chord::tail_degree` decides it);
/// `stacked_intervals` (the intervals a stack of identical intervals may
/// repeat: `label` and `n_gen`); and `bass_degree_rows`
/// (for each shape root and application base, the note classes on the
/// modal bass degrees 1 to 7, null where a degree falls outside the 35 note
/// classes).
pub fn chord_naming_tables_json(pack_id: &str) -> Result<String, ApiError> {
    let labels = chord_labels(pack_id)?;
    let all: Vec<NoteClass> = (MIN_NGEN..=MAX_NGEN).map(|n_gen| NoteClass::from_nGen(n_gen).expect("in scope")).collect();
    let note_classes: Vec<Value> = all
        .iter()
        .map(|note| {
            json!({
                "n_gen": note.nGen(),
                "label": labels.label(*note),
                "natural": melo_chord::nominal(note.nGen()),
                "accidental": accidental_text(note.accidental_kind()),
            })
        })
        .collect();
    let naturals: Vec<NoteClass> = melo_chord::naturals().map(|n_gen| NoteClass::from_nGen(n_gen).expect("a natural")).collect();
    let numerals: Vec<u8> = std::iter::once(1).chain(melo_chord::STACK_NUMERALS).collect();
    let shape_roots: Vec<Value> = naturals
        .iter()
        .map(|root| {
            let n_gen = root.nGen();
            let full = melo_chord::canonical_stack(n_gen, 13);
            let species: Vec<&str> = full
                .windows(2)
                .map(|pair| {
                    StackedInterval::ALL
                        .into_iter()
                        .map(StackedInterval::name)
                        .find(|third| third.vector().nGen == pair[1] - pair[0])
                        .expect("a canonical stack is built of the two thirds")
                        .label()
                })
                .collect();
            let stacks: Map<String, Value> = numerals
                .iter()
                .map(|numeral| (numeral.to_string(), json!(melo_chord::canonical_stack(n_gen, *numeral))))
                .collect();
            let degrees: Vec<u8> = all.iter().map(|note| melo_chord::generic_degree(n_gen, note.nGen())).collect();
            json!({
                "n_gen": n_gen,
                "label": labels.label(*root),
                "third_species": species,
                "stacks": stacks,
                "generic_degrees": degrees,
            })
        })
        .collect();
    let tail_numbers: Vec<Value> = numerals
        .iter()
        .map(|numeral| {
            let numbers: Vec<u32> = (1..=7).map(|simple| melo_chord::tail_degree(*numeral, simple)).collect();
            json!({"numeral": numeral, "simple_degrees": numbers})
        })
        .collect();
    let bass_degree_rows: Vec<Value> = naturals
        .iter()
        .flat_map(|root| all.iter().map(move |base| (*root, *base)))
        .map(|(root, base)| {
            let frame = ChordModeFrame::new(root, base).expect("a natural is a diatonic shape root");
            let degrees: Vec<Option<i32>> = (1..=7)
                .map(|degree| frame.resolve(BassDegree::new(degree).expect("1 to 7")).ok().map(NoteClass::nGen))
                .collect();
            json!({"shape_root_ngen": root.nGen(), "application_base_ngen": base.nGen(), "degree_ngens": degrees})
        })
        .collect();
    reply(&json!({
        "pack": pack_id,
        "fields": {"inner": field_json(NamingField::Inner), "whole": field_json(NamingField::Whole)},
        "fold_step": melo_chord::FOLD_STEP,
        "note_classes": note_classes,
        "diatonic_steps": naturals.iter().map(|note| labelled(&labels, *note)).collect::<Vec<_>>(),
        "modes": naturals
            .iter()
            .map(|tonic| json!({"tonic": tonic.nGen(), "name": format!("{}{MODE_SUFFIX}", labels.label(*tonic))}))
            .collect::<Vec<_>>(),
        "stack_numerals": melo_chord::STACK_NUMERALS,
        "tail_degrees": {"min": melo_chord::TAIL_DEGREES.0, "max": melo_chord::TAIL_DEGREES.1},
        "shape_roots": shape_roots,
        "tail_numbers": tail_numbers,
        "stacked_intervals": StackedInterval::ALL
            .into_iter()
            .map(|interval| json!({"label": interval.name().label(), "n_gen": interval.name().vector().nGen}))
            .collect::<Vec<_>>(),
        "bass_degree_rows": bass_degree_rows,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FieldDto {
    Inner,
    Whole,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FoldRequestDto {
    #[serde(rename = "notes_nGen")]
    notes: Vec<i64>,
    field: FieldDto,
}

/// Bring a list of note classes (nGen) into one of the two naming fields by
/// whole folds of twelve fifths, exactly as `chord_name_normalize_json` reads
/// a record's notes: each distinct position is folded once and counted once.
///
/// The request is `{"notes_nGen": [...], "field": "inner" | "whole"}`; the
/// reply is `{"notes_nGen": [...], "folds": n}`, the folded notes in the
/// request's order and the number of folds.
pub fn chord_notes_fold_json(notes_json: &str) -> Result<String, ApiError> {
    let request: FoldRequestDto = serde_json::from_str(notes_json)
        .map_err(|error| json_unreadable(ApiErrorCode::ChordFoldRequestUnreadable, &error, error.to_string()))?;
    let mut folder = FieldFolder::new(match request.field {
        FieldDto::Inner => NamingField::Inner,
        FieldDto::Whole => NamingField::Whole,
    });
    let notes: Vec<i32> = request.notes.iter().map(|note| folder.bring_in(*note)).collect();
    reply(&json!({"notes_nGen": notes, "folds": folder.folds()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(result: Result<String, ApiError>) -> ApiError {
        result.expect_err("refused")
    }

    #[test]
    fn packs_that_cannot_tell_labels_apart_are_refused_for_chord_names() {
        let mut refusals = Vec::new();
        for pack in melo_notation_labels::builtin_pack_ids() {
            if let Err(error) = chord_labels(pack) {
                refusals.push((pack, error.code_text()));
            }
        }
        assert_eq!(
            refusals,
            [
                ("jianpu-numeric", "chord.label_pack.label_ends_with_digit"),
                ("roman-stufen", "chord.label_pack.concatenation_ambiguous"),
            ]
        );
    }

    #[test]
    fn a_record_is_named_in_the_callers_pack() {
        let record = r#"{"notes_nGen":[2,6,3,0,-3],"mode":"La-mode","analytical_root_nGen":2,"shape_root":"So"}"#;
        let reply: Value = serde_json::from_str(&chord_name_normalize_json(record, "melo-canonical-solfa").unwrap()).unwrap();
        assert_eq!(reply["name"], "Mi:So7+m9");
        let french = r#"{"notes_nGen":[2,6,3,0,-3],"mode":"La-mode","analytical_root_nGen":2,"shape_root":"Sol"}"#;
        let reply: Value = serde_json::from_str(&chord_name_normalize_json(french, "french-solfege-current").unwrap()).unwrap();
        assert_eq!(reply["name"], "Mi:Sol7+m9");
        let jale = r#"{"notes_nGen":[2,6,3,0,-3],"mode":"su-mode","analytical_root_nGen":2,"shape_root":"ro"}"#;
        let reply: Value = serde_json::from_str(&chord_name_normalize_json(jale, "jale-german").unwrap()).unwrap();
        assert_eq!(reply["name"], "mi:ro7+m9");
    }

    #[test]
    fn names_read_and_write_through_the_structure() {
        let structure = chord_name_parse_json("Ti:m3³/d7", "melo-canonical-solfa").unwrap();
        assert_eq!(
            structure,
            r#"{"kind":"functional","analytical_root_sounded":true,"analytical_root":null,"application_base":3,"shape":{"kind":"symmetric","interval":"m3","count":3},"bass":{"interval":"d7"}}"#
        );
        let written: Value = serde_json::from_str(&chord_name_write_json(&structure, "western-letter").unwrap()).unwrap();
        assert_eq!(written["name"], "B:m3³/d7");
        let notes: Value = serde_json::from_str(&chord_name_notes_json("Fa5+A6,m7", "melo-canonical-solfa").unwrap()).unwrap();
        let sounding: Vec<&str> = notes["sounding"].as_array().unwrap().iter().map(|n| n["label"].as_str().unwrap()).collect();
        assert_eq!(sounding, ["Fa", "La", "Do", "Ri", "Me"]);
    }

    #[test]
    fn refusals_carry_their_codes() {
        let error = refused(chord_name_parse_json("Mi:So7+Le", "melo-canonical-solfa"));
        assert_eq!(error.code_text(), "chord.name.syllable_in_tail");
        assert_eq!(error.field("text"), Some(&Value::from("Le")));
        let error = refused(chord_name_parse_json("Ti:m3³/Le", "melo-canonical-solfa"));
        assert_eq!(error.code_text(), "chord.name.syllable_as_bass");
        let error = refused(chord_name_parse_json("Do5", "roman-stufen"));
        assert_eq!(error.code_text(), "chord.label_pack.concatenation_ambiguous");
        let error = refused(chord_name_parse_json("Do5", "no-such-pack"));
        assert_eq!(error.code_text(), "labels.pack.unknown");
        let error = refused(chord_name_write_json("{", "melo-canonical-solfa"));
        assert_eq!(error.code_text(), "chord.structure.unreadable");
        let error = refused(chord_name_notes_json("Fu:m3³", "melo-canonical-solfa"));
        assert_eq!(error.code_text(), "chord.name.outside_field");
        let reply: Value =
            serde_json::from_str(&chord_name_normalize_json(r#"{"mode":"Do-mode","notes_nGen":[]}"#, "melo-canonical-solfa").unwrap())
                .unwrap();
        assert_eq!(reply["code"], "chord.record.notes_missing");
    }

    #[test]
    fn the_tables_are_read_from_the_kernel() {
        let tables: Value = serde_json::from_str(&chord_naming_tables_json("melo-canonical-solfa").unwrap()).unwrap();
        assert_eq!(tables["fields"]["inner"], json!({"min": -10, "max": 10}));
        assert_eq!(tables["fields"]["whole"], json!({"min": -17, "max": 17}));
        assert_eq!(tables["fold_step"], 12);
        assert_eq!(tables["note_classes"].as_array().unwrap().len(), 35);
        assert_eq!(tables["note_classes"][0], json!({"n_gen": -17, "label": "Fu", "natural": -3, "accidental": "double_flat"}));
        let steps: Vec<&str> = tables["diatonic_steps"].as_array().unwrap().iter().map(|s| s["label"].as_str().unwrap()).collect();
        assert_eq!(steps, ["Do", "Re", "Mi", "Fa", "So", "La", "Ti"]);
        assert_eq!(tables["modes"][4], json!({"tonic": -1, "name": "So-mode"}));
        let so = &tables["shape_roots"][4];
        assert_eq!(so["third_species"], json!(["M3", "m3", "m3", "M3", "m3", "M3"]));
        assert_eq!(so["stacks"]["7"], json!([-1, 3, 0, -3]));
        // Ri (nGen 7) is the sixth degree above Fa.
        assert_eq!(tables["shape_roots"][3]["generic_degrees"][7 + 17], 6);
        assert_eq!(tables["tail_numbers"][2], json!({"numeral": 5, "simple_degrees": [8, 9, 10, 11, 12, 6, 7]}));
        assert_eq!(tables["bass_degree_rows"].as_array().unwrap().len(), 7 * 35);
        let french: Value = serde_json::from_str(&chord_naming_tables_json("french-solfege-current").unwrap()).unwrap();
        assert_eq!(french["modes"][4]["name"], "Sol-mode");
        assert_eq!(refused(chord_naming_tables_json("jianpu-numeric")).code_text(), "chord.label_pack.label_ends_with_digit");
    }

    #[test]
    fn notes_fold_into_a_field_as_the_normalizer_reads_them() {
        let reply = chord_notes_fold_json(r#"{"notes_nGen":[11,11,-2,-23],"field":"inner"}"#).unwrap();
        assert_eq!(reply, r#"{"folds":3,"notes_nGen":[-1,-1,-2,1]}"#);
        let reply = chord_notes_fold_json(r#"{"notes_nGen":[11,-23],"field":"whole"}"#).unwrap();
        assert_eq!(reply, r#"{"folds":1,"notes_nGen":[11,-11]}"#);
        let error = refused(chord_notes_fold_json(r#"{"notes_nGen":[1],"field":"wide"}"#));
        assert_eq!(error.code_text(), "chord.fold_request.unreadable");
    }

    #[test]
    fn a_chord_whose_names_need_a_missing_interval_is_out_of_scope() {
        // So Ti Re and Si: Si over So is an augmented unison written at the
        // eighth degree, the augmented octave A8.
        let record = r#"{"notes_nGen":[-1,0,3,6],"mode":"Do-mode","analytical_root_nGen":-1,"shape_root":"So"}"#;
        let reply: Value = serde_json::from_str(&chord_name_normalize_json(record, "melo-canonical-solfa").unwrap()).unwrap();
        assert_eq!(reply["result"], "Named", "{reply}");
        assert_eq!(reply["name"], "So5+A8");
        // Ty and Fe: twenty steps apart on the generator axis, Fe a doubly
        // diminished fifth above the shape root Ti in the frame of Ty.
        let record = r#"{"notes_nGen":[10,-10],"mode":"Do-mode","analytical_root_nGen":10}"#;
        let reply: Value = serde_json::from_str(&chord_name_normalize_json(record, "melo-canonical-solfa").unwrap()).unwrap();
        assert_eq!(reply["name"], "Ty:Ti+dd5", "{reply}");
        // Fu and Me over Ty: the bass is twenty-seven steps above the
        // application base Fu, which no simple interval of the catalogue spans.
        let record = r#"{"notes_nGen":[-17,-5],"mode":"Do-mode","analytical_root_nGen":-17,"bass_nGen":10}"#;
        let reply: Value = serde_json::from_str(&chord_name_normalize_json(record, "melo-canonical-solfa").unwrap()).unwrap();
        assert_eq!(reply["result"], "OutOfScope", "{reply}");
        assert_eq!(reply["reason"], "note-class-namespace");
    }
}
