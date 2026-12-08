//! Stable maker-facing API for MeloPresto.
//!
//! `melo-api` is an Apache-2.0 adoption surface over the canonical MeloPresto
//! implementation crates. It exposes DTOs and small wrapper functions instead
//! of making browser, mobile, and hardware consumers track every internal crate.

#![allow(non_snake_case)]

mod error;
pub use error::{ApiError, ApiErrorCode};

mod realtime_conformance;
mod realtime_platform;
mod realtime_projector;
pub use realtime_projector::{
    melo_realtime_projector_midi1, melo_realtime_projector_prepare, melo_realtime_projector_project, MpeEnable, NoteIdentity, RealtimeProjector,
    RealtimeProjectorError, RealtimeProjectorInput, RealtimeProjectorInputKind, RealtimeProjectorMidi1, RealtimeProjectorPolicy,
    RealtimeProjectorRecord, RealtimeProjectorRecordKind, RealtimeProjectorRoute, MIDI_CONTROLLER_CHANNEL_PRESSURE,
    MIDI_CONTROLLER_PITCH_BEND, REALTIME_PROJECTOR_NOTE_RECORDS, REALTIME_PROJECTOR_SETUP_RECORDS,
    REALTIME_PROJECTOR_KEY_TABLE_CHANNELS, REALTIME_PROJECTOR_VOICE_CAPACITY,
};
pub use melo_midi::MpePolicy;
mod song;
mod song_source;
pub use song_source::{SongDocumentDto, SongPerformance, SongSourceState, SongSourceV4};
mod musicxml_v5;
pub use musicxml_v5::{melo_musicxml_reference_timeline_v5_xml, melo_musicxml_staff_configuration_v5_xml,
    melo_musicxml_reference_timeline_v5_json, melo_musicxml_staff_configuration_v5_json};
mod song_import;
mod chord_evidence;
mod chord_name;
pub use chord_name::{
    chord_name_normalize_json, chord_name_notes_json, chord_name_parse_json, chord_name_write_json, chord_naming_tables_json,
    chord_notes_fold_json,
};
pub use chord_evidence::chord_evidence_validate;
pub use song_import::import_v2_song_json;
#[cfg(feature = "song-schema")]
pub use song::song_schema_json;
pub use song::{diatonic_import_state_json, diatonic_song_notation_json, parse_song, song_excerpt_json, song_reanalyze_json, song_validate_json, song_initial_context_json, song_state_snapshot_json};
mod instrument_geometry;
pub use instrument_geometry::{
    whobawi_pane_layout_json, whobawi_pane_view_anchors_for_notes_json, whobawi_staff_guide_json,
    whobawi_touch_hits_json, WhobawiPreparedHits,
};
mod universal_defaults;
pub use universal_defaults::universal_defaults_json;
mod native_midi;
pub use native_midi::{
    sysex8_encode_bytes, MidiSysex8Decoder, NativeMidi2Port, NativeMidiEventDto,
    NativeMidiReceiveError,
};

pub use realtime_conformance::realtime_export_conformance_snapshot;
pub use realtime_platform::{
    PlatformDispatch, PlatformDispatchKind, PreparedPlatformVoice, RealtimePlatformSession,
};

use std::collections::HashMap;

use dt_geometry as geometry;
use dt_lattice::{LatticePoint, LatticeVec};
use dt_tuning::{
    dtf0_jk_pair_2032, dtf0_note_for_jk_2032, Dtf0JiSide, Dtf0Output,
};
use melo_chord::{IntervalStack, TriadQuality};
use melo_intervals::{Interval, IntervalName, ALL_INTERVAL_NAMES};
use melo_note::Note;
use melo_note_class::{AccidentalKind, CanonicalNoteClassName, NoteClass, MAX_NGEN, MIN_NGEN};
use melo_octave::{syntonic_octave_offset, OctaveNumber};
use melo_realtime_export::{
    DomainError as ExportDomainError, DtDefinition, DtSnapshot, ExportEvent,
    ExportEventKind, ExpressionSnapshot, LatticePoint as ExportLatticePoint, SoundingPitch,
    TemperamentFingerprint, VoiceId,
};
use melo_scale::Scale;
use melo_sound::{
    read_body_str, read_temperament_str, HostVoiceError as KernelHostVoiceError,
    HostVoiceLattice as KernelHostVoiceLattice, HostVoiceStart as KernelHostVoiceStart, MeloSound,
    ModalEngine as KernelModalEngine, ToneDiamond,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The current tuning: period, generator, Reference Pitch and Tone Diamond
/// point, checked when it is made.
pub use dt_tuning::DtTuning;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LatticePointDto {
    pub nPer: i32,
    pub nGen: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LatticeVectorDto {
    pub nPer: i32,
    pub nGen: i32,
}

/// The one JSON-stringify error mapping every `_json` surface repeats.
fn to_json<T: serde::Serialize>(value: &T) -> Result<String, ApiError> {
    serde_json::to_string(value).map_err(error::json_reply_unwritable)
}

impl From<LatticePointDto> for LatticePoint {
    fn from(value: LatticePointDto) -> Self {
        Self::new(value.nPer, value.nGen)
    }
}

impl From<LatticePoint> for LatticePointDto {
    fn from(value: LatticePoint) -> Self {
        Self {
            nPer: value.nPer,
            nGen: value.nGen,
        }
    }
}

impl From<LatticeVectorDto> for LatticeVec {
    fn from(value: LatticeVectorDto) -> Self {
        Self::new(value.nPer, value.nGen)
    }
}

impl From<LatticeVec> for LatticeVectorDto {
    fn from(value: LatticeVec) -> Self {
        Self {
            nPer: value.nPer,
            nGen: value.nGen,
        }
    }
}

/// The canonical Blue Axis alignment positions (dimensionless axis-units in
/// [-1, +1]) from the kernel blues dataset — the single authority for where the
/// JI landings sit, for any display that marks them.
/// Delegates to the kernel (`API-002`).
pub fn blue_axis_alignment_positions() -> Vec<f32> {
    melo_sound::blues_blue_axis_alignment_positions()
}

/// Whether a DTf0 note is one of the Blue Notes, the note classes the Blue
/// Axis bends (Me, Te and Fi). Allocation-free.
pub fn blue_axis_note_is_blue(note: u16) -> bool {
    dtf0_jk_pair_2032(note).is_some_and(|(_, k)| melo_sound::blues_blue_axis_is_blue_class(k))
}

mod error_theory;

fn out_of_scope_error(e: melo_note_class::OutOfScope) -> ApiError {
    e.into()
}

pub fn canonical_note_class_name(nGen: i32) -> Result<String, ApiError> {
    CanonicalNoteClassName::from_nGen(nGen)
        .map(|name| name.as_str().to_string())
        .map_err(out_of_scope_error)
}

pub fn canonical_note_class_catalog() -> Vec<(i32, String)> {
    (MIN_NGEN..=MAX_NGEN)
        .map(|nGen| {
            (
                nGen,
                CanonicalNoteClassName::from_nGen(nGen)
                    .expect("Kernel bounds and canonical catalog agree")
                    .as_str()
                    .to_string(),
            )
        })
        .collect()
}

pub fn note_label_pack_ids() -> Vec<String> {
    melo_notation_labels::builtin_pack_ids()
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The display name of the note-label pack `pack_id`: the name the pack gives
/// itself (its `display_name`), which an application shows where a user
/// chooses a note-name set (owner answer 1a, 2026-11-27, `KERN-016`). An
/// unknown pack is refused with `labels.pack.unknown`.
pub fn note_label_pack_display_name(pack_id: &str) -> Result<String, ApiError> {
    Ok(melo_notation_labels::builtin_pack(pack_id)?.display_name)
}

pub fn note_class_display_label(nGen: i32, pack_id: &str) -> Result<String, ApiError> {
    let name = CanonicalNoteClassName::from_nGen(nGen).map_err(out_of_scope_error)?;
    melo_notation_labels::display_label(name, pack_id).map_err(ApiError::from)
}

/// The display label of the note at lattice point `(nPer, nGen)`: the pack's
/// label for the note class, followed by the octave number as a subscript
/// with a subscript minus sign (`Re₀`, `Fa₋₂`). This is the one authority for
/// that text; callers do not join a class label and an octave number themselves.
pub fn note_name_display_label(nPer: i32, nGen: i32, pack_id: &str) -> Result<String, ApiError> {
    let note_class = NoteClass::from_nGen(nGen).map_err(out_of_scope_error)?;
    let octave = OctaveNumber::containing(LatticePoint::new(nPer, nGen))
        .map_err(|_| error_theory::octave_number_overflow(nPer, nGen))?;
    melo_notation_labels::display_note_name(
        melo_notation_labels::NoteName::new(note_class, octave),
        pack_id,
    )
    .map_err(ApiError::from)
}

/// An octave number as subscript text: subscript digits, with the subscript
/// minus sign (U+208B) before a negative number.
pub fn octave_number_subscript_text(octave: i32) -> String {
    melo_notation_labels::octave_number_subscript(OctaveNumber::new(octave))
}

/// An octave number as full-size text for a renderer that sets its own
/// subscript: decimal digits, with the true minus sign (U+2212) before a
/// negative number.
pub fn octave_number_display_text(octave: i32) -> String {
    melo_notation_labels::octave_number_text(OctaveNumber::new(octave))
}

pub fn is_diatonic(nGen: i32) -> bool {
    matches!(
        NoteClass::from_nGen(nGen).map(NoteClass::accidental_kind),
        Ok(AccidentalKind::Natural)
    )
}

pub fn octave_number(nPer: i32, nGen: i32) -> Result<i32, ApiError> {
    NoteClass::from_nGen(nGen).map_err(out_of_scope_error)?;
    OctaveNumber::containing(LatticePoint::new(nPer, nGen))
        .map(OctaveNumber::as_i32)
        .map_err(|_| error_theory::octave_number_overflow(nPer, nGen))
}

pub fn octave_offset(nGen: i32) -> i32 {
    syntonic_octave_offset(nGen)
}

/// Conventional UI octave entry uses the Kernel's canonical note constructor.
pub fn note_for_class_octave_json(n_gen:i32,octave:i32)->Result<String, ApiError> {
    let class=NoteClass::from_nGen(n_gen).map_err(out_of_scope_error)?;
    let note=Note::from_class_and_octave(class,OctaveNumber::new(octave)).map_err(|_|error_theory::note_octave_overflow(n_gen,octave))?;
    note_for_lattice_json(note.point().nPer,note.point().nGen)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec2Dto {
    pub x: f64,
    pub y: f64,
}

impl From<geometry::Vec2> for Vec2Dto {
    fn from(value: geometry::Vec2) -> Self {
        Self {
            x: value.x,
            y: value.y,
        }
    }
}

impl From<Vec2Dto> for geometry::Vec2 {
    fn from(value: Vec2Dto) -> Self {
        Self::new(value.x, value.y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ButtonShapeKindDto {
    Whobawi,
    Hexagon,
    Circle,
}

impl From<geometry::ButtonShapeKind> for ButtonShapeKindDto {
    fn from(value: geometry::ButtonShapeKind) -> Self {
        match value {
            geometry::ButtonShapeKind::Whobawi => Self::Whobawi,
            geometry::ButtonShapeKind::Hexagon => Self::Hexagon,
            geometry::ButtonShapeKind::Circle => Self::Circle,
        }
    }
}

impl From<ButtonShapeKindDto> for geometry::ButtonShapeKind {
    fn from(value: ButtonShapeKindDto) -> Self {
        match value {
            ButtonShapeKindDto::Whobawi => Self::Whobawi,
            ButtonShapeKindDto::Hexagon => Self::Hexagon,
            ButtonShapeKindDto::Circle => Self::Circle,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ButtonShapeDto {
    pub kind: ButtonShapeKindDto,
    pub size: Vec2Dto,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ButtonFieldSpecDto {
    pub center_spacing: Vec2Dto,
    pub row_offset: f64,
    pub button_shape: ButtonShapeDto,
}

impl From<geometry::ButtonFieldSpec> for ButtonFieldSpecDto {
    fn from(value: geometry::ButtonFieldSpec) -> Self {
        Self {
            center_spacing: value.center_spacing.into(),
            row_offset: value.row_offset,
            button_shape: ButtonShapeDto {
                kind: value.button_shape.kind.into(),
                size: value.button_shape.size.into(),
            },
        }
    }
}

impl From<ButtonFieldSpecDto> for geometry::ButtonFieldSpec {
    fn from(value: ButtonFieldSpecDto) -> Self {
        Self::new(
            melo_wicki::WICKI_HAYDEN.layout(),
            value.center_spacing.into(),
            value.row_offset,
            geometry::ButtonShape::new(
                value.button_shape.kind.into(),
                value.button_shape.size.into(),
            ),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteLayoutPositionDto {
    pub row: i32,
    pub column: i32,
}

impl From<geometry::NoteLayoutPosition> for NoteLayoutPositionDto {
    fn from(value: geometry::NoteLayoutPosition) -> Self {
        Self {
            row: value.row,
            column: value.column,
        }
    }
}

impl From<NoteLayoutPositionDto> for geometry::NoteLayoutPosition {
    fn from(value: NoteLayoutPositionDto) -> Self {
        Self::new(value.row, value.column)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ButtonFieldProjectionDto {
    Layout,
    RegularPitch {
        period_cents: f64,
        generator_cents: f64,
    },
}

impl From<ButtonFieldProjectionDto> for geometry::ButtonFieldProjection {
    fn from(value: ButtonFieldProjectionDto) -> Self {
        match value {
            ButtonFieldProjectionDto::Layout => geometry::ButtonFieldProjection::Layout,
            ButtonFieldProjectionDto::RegularPitch {
                period_cents,
                generator_cents,
            } => geometry::ButtonFieldProjection::RegularPitch {
                period_cents,
                generator_cents,
            },
        }
    }
}

impl From<geometry::ButtonFieldProjection> for ButtonFieldProjectionDto {
    fn from(value: geometry::ButtonFieldProjection) -> Self {
        match value {
            geometry::ButtonFieldProjection::Layout => Self::Layout,
            geometry::ButtonFieldProjection::RegularPitch {
                period_cents,
                generator_cents,
            } => Self::RegularPitch {
                period_cents,
                generator_cents,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HexFieldRangeDto {
    pub min_row: i32,
    pub max_row: i32,
    pub min_column: i32,
    pub max_column: i32,
}

impl From<HexFieldRangeDto> for geometry::HexFieldRange {
    fn from(value: HexFieldRangeDto) -> Self {
        Self::new(
            value.min_row,
            value.max_row,
            value.min_column,
            value.max_column,
        )
    }
}

impl From<geometry::HexFieldRange> for HexFieldRangeDto {
    fn from(value: geometry::HexFieldRange) -> Self {
        Self {
            min_row: value.min_row,
            max_row: value.max_row,
            min_column: value.min_column,
            max_column: value.max_column,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HexFieldSpecDto {
    pub field: ButtonFieldSpecDto,
    pub projection: ButtonFieldProjectionDto,
    pub range: HexFieldRangeDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HexFieldBoundsDto {
    pub min: Vec2Dto,
    pub max: Vec2Dto,
}

impl From<geometry::HexFieldBounds> for HexFieldBoundsDto {
    fn from(value: geometry::HexFieldBounds) -> Self {
        Self {
            min: value.min.into(),
            max: value.max.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HexCellDto {
    pub lattice_point: LatticePointDto,
    pub layout_position: NoteLayoutPositionDto,
    pub center: Vec2Dto,
    pub vertices: [Vec2Dto; 6],
    pub bounds: HexFieldBoundsDto,
}

impl From<geometry::HexCellGeometry> for HexCellDto {
    fn from(value: geometry::HexCellGeometry) -> Self {
        Self {
            lattice_point: value.lattice_point.into(),
            layout_position: value.layout_position.into(),
            center: value.center.into(),
            vertices: value.vertices.map(Vec2Dto::from),
            bounds: value.bounds.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HexHitDto {
    pub lattice_point: LatticePointDto,
    pub layout_position: NoteLayoutPositionDto,
    pub center: Vec2Dto,
    pub point: Vec2Dto,
}

impl From<geometry::HexHitResult> for HexHitDto {
    fn from(value: geometry::HexHitResult) -> Self {
        Self {
            lattice_point: value.lattice_point.into(),
            layout_position: value.layout_position.into(),
            center: value.center.into(),
            point: value.point.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HexFieldPaneCellDto {
    pub lattice_point: LatticePointDto,
    pub layout_position: NoteLayoutPositionDto,
    pub center: Vec2Dto,
    pub vertices: [Vec2Dto; 6],
    pub bounds: HexFieldBoundsDto,
}

impl From<geometry::HexCellGeometry> for HexFieldPaneCellDto {
    fn from(value: geometry::HexCellGeometry) -> Self {
        Self {
            lattice_point: value.lattice_point.into(),
            layout_position: value.layout_position.into(),
            center: value.center.into(),
            vertices: value.vertices.map(Vec2Dto::from),
            bounds: value.bounds.into(),
        }
    }
}

impl From<HexFieldPaneCellDto> for geometry::HexCellGeometry {
    fn from(value: HexFieldPaneCellDto) -> Self {
        let vertices = value.vertices.map(geometry::Vec2::from);
        Self {
            lattice_point: value.lattice_point.into(),
            layout_position: value.layout_position.into(),
            center: value.center.into(),
            vertices,
            bounds: geometry::HexFieldBounds::from_vertices(vertices),
        }
    }
}

/// Validate the untrusted hex-field DTO the same way `hex_field_pane_layout`
/// already validates its own inputs: a negative/zero button size inverts (or
/// NaN-kills) the kernel's hex hit-test inequality, and a non-positive
/// `period_cents` divides to NaN geometry in the regular-pitch projection.
fn validate_hex_field_spec(spec: &HexFieldSpecDto) -> Result<(), ApiError> {
    positive_finite("field.button_shape.size.x", spec.field.button_shape.size.x)?;
    positive_finite("field.button_shape.size.y", spec.field.button_shape.size.y)?;
    if let ButtonFieldProjectionDto::RegularPitch {
        period_cents,
        generator_cents,
    } = spec.projection
    {
        positive_finite("projection.period_cents", period_cents)?;
        finite("projection.generator_cents", generator_cents)?;
    }
    // The kernel iterates the full row x column range into a Vec, and the
    // layout maps do i32 arithmetic on the endpoints: bound the extent (a
    // huge span is a multi-gigabyte scan) and the magnitude (a small span at
    // an extreme endpoint overflows the layout math) at this boundary.
    let rows = i64::from(spec.range.max_row) - i64::from(spec.range.min_row) + 1;
    let columns = i64::from(spec.range.max_column) - i64::from(spec.range.min_column) + 1;
    const EMPTY: &str = "range must have max_row >= min_row and max_column >= min_column";
    if rows < 1 {
        return Err(error::api_error!(LayoutHexFieldRangeRowsEmpty, EMPTY;
            min_row: spec.range.min_row, max_row: spec.range.max_row));
    }
    if columns < 1 {
        return Err(error::api_error!(LayoutHexFieldRangeColumnsEmpty, EMPTY;
            min_column: spec.range.min_column, max_column: spec.range.max_column));
    }
    let max_axis = geometry::HEX_FIELD_MAX_CELLS_PER_AXIS;
    let too_many = format!("range spans too many cells (rows {rows}, columns {columns}, limit {max_axis})");
    if rows > max_axis {
        return Err(error::api_error!(LayoutHexFieldRangeTooManyRows, too_many; value: rows, min: 1, max: max_axis));
    }
    if columns > max_axis {
        return Err(error::api_error!(LayoutHexFieldRangeTooManyColumns, too_many; value: columns, min: 1, max: max_axis));
    }
    for (name, value) in [
        ("range.min_row", spec.range.min_row),
        ("range.max_row", spec.range.max_row),
        ("range.min_column", spec.range.min_column),
        ("range.max_column", spec.range.max_column),
    ] {
        if value.unsigned_abs() > HEX_FIELD_MAX_POSITION_MAGNITUDE {
            return Err(layout_position_out_of_range(name, value));
        }
    }
    Ok(())
}

pub fn hex_field_cells(spec: HexFieldSpecDto) -> Result<Vec<HexCellDto>, ApiError> {
    ensure_supported_hex_shape(spec.field.button_shape.kind)?;
    validate_hex_field_spec(&spec)?;
    let field: geometry::ButtonFieldSpec = spec.field.into();
    let projection: geometry::ButtonFieldProjection = spec.projection.into();
    let range: geometry::HexFieldRange = spec.range.into();
    Ok(field
        .cells(projection, range)
        .into_iter()
        .map(HexCellDto::from)
        .collect())
}

pub fn hex_field_hit_test(
    spec: HexFieldSpecDto,
    x: f64,
    y: f64,
) -> Result<Option<HexHitDto>, ApiError> {
    ensure_supported_hex_shape(spec.field.button_shape.kind)?;
    validate_hex_field_spec(&spec)?;
    let field: geometry::ButtonFieldSpec = spec.field.into();
    let projection: geometry::ButtonFieldProjection = spec.projection.into();
    let range: geometry::HexFieldRange = spec.range.into();
    Ok(field
        .hit_test(projection, range, geometry::Vec2::new(x, y))
        .map(HexHitDto::from))
}

/// The lattice point at a row and column of the Wicki-Hayden note layout
/// (`melo_wicki::WICKI_HAYDEN`). Which key, button or cell an app puts at a
/// layout position is the app's choice; which note is there is the Kernel's.
pub fn wicki_layout_lattice_point(row: i32, column: i32) -> Result<LatticePointDto, ApiError> {
    for (name, value) in [("row", row), ("column", column)] {
        if value.unsigned_abs() > HEX_FIELD_MAX_POSITION_MAGNITUDE {
            return Err(layout_position_out_of_range(name, value));
        }
    }
    Ok(melo_wicki::WICKI_HAYDEN
        .lattice_point_for_position(geometry::NoteLayoutPosition::new(row, column))
        .into())
}

fn hex_field_spec_from_json(spec_json: &str) -> Result<HexFieldSpecDto, ApiError> {
    serde_json::from_str::<HexFieldSpecDto>(spec_json)
        .map_err(|e| error::json_unreadable(ApiErrorCode::LayoutHexFieldSpecUnreadable, &e, e.to_string()))
}

pub fn hex_field_cells_json(spec_json: &str) -> Result<String, ApiError> {
    let spec = hex_field_spec_from_json(spec_json)?;
    serde_json::to_string(&hex_field_cells(spec)?).map_err(error::json_reply_unwritable)
}

pub fn hex_field_hit_test_json(spec_json: &str, x: f64, y: f64) -> Result<String, ApiError> {
    let spec = hex_field_spec_from_json(spec_json)?;
    serde_json::to_string(&hex_field_hit_test(spec, x, y)?).map_err(error::json_reply_unwritable)
}

/// A row or column of the note layout beyond `HEX_FIELD_MAX_POSITION_MAGNITUDE`.
fn layout_position_out_of_range(name: &str, value: i32) -> ApiError {
    let limit = i64::from(HEX_FIELD_MAX_POSITION_MAGNITUDE);
    error::api_error!(LayoutLayoutPositionOutOfRange,
        format!("{name} magnitude {value} exceeds the supported layout extent");
        name: name, value: value, min: -limit, max: limit)
}

const HEX_FIELD_MAX_POSITION_MAGNITUDE: u32 = geometry::NOTE_LAYOUT_MAX_POSITION_MAGNITUDE;

fn ensure_supported_hex_shape(kind: ButtonShapeKindDto) -> Result<(), ApiError> {
    match kind {
        ButtonShapeKindDto::Hexagon => Ok(()),
        ButtonShapeKindDto::Whobawi => Err(error::api_error!(LayoutHexFieldShapeUnsupported,
            "WHOBAWI policy deferred; hex-field geometry requires ButtonShapeKindDto::Hexagon";
            shape: "Whobawi")),
        ButtonShapeKindDto::Circle => Err(error::api_error!(LayoutHexFieldShapeUnsupported,
            "circle geometry is unsupported by the hex-field geometry API"; shape: "Circle")),
    }
}

fn positive_finite(name: &str, value: f64) -> Result<f64, ApiError> {
    let message = || format!("{name} must be finite and greater than zero");
    if !value.is_finite() {
        Err(error::api_error!(LayoutHexFieldValueNotFinite, message(); path: name))
    } else if value <= 0.0 {
        Err(error::api_error!(LayoutHexFieldValueNotPositive, message(); path: name, value: value))
    } else {
        Ok(value)
    }
}

fn finite(name: &str, value: f64) -> Result<f64, ApiError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(error::api_error!(LayoutHexFieldValueNotFinite, format!("{name} must be finite"); path: name))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ToneDiamondDto {
    pub x: f32,
    pub y: f32,
}

impl From<ToneDiamondDto> for ToneDiamond {
    fn from(value: ToneDiamondDto) -> Self {
        Self::new(value.x, value.y)
    }
}

impl From<ToneDiamond> for ToneDiamondDto {
    fn from(value: ToneDiamond) -> Self {
        Self {
            x: value.x,
            y: value.y,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToneDiamondSettingDto {
    pub id: &'static str,
    pub point: ToneDiamondDto,
}

/// The named points of the canonical Tone Diamond: a stable code and the
/// Kernel's coordinates for each. The words an app shows for a point are the
/// app's (`KERN-003`).
pub fn tone_diamond_settings() -> [ToneDiamondSettingDto; 2] {
    [
        ToneDiamondSettingDto {
            id: "max-consonance",
            point: ToneDiamond::max_consonance().into(),
        },
        ToneDiamondSettingDto {
            id: "major-ji",
            point: ToneDiamond::major_ji().into(),
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dtf0JiSideDto {
    Top,
    Bottom,
}

impl From<Dtf0JiSide> for Dtf0JiSideDto {
    fn from(value: Dtf0JiSide) -> Self {
        match value {
            Dtf0JiSide::Top => Self::Top,
            Dtf0JiSide::Bottom => Self::Bottom,
        }
    }
}

/// The reply of note-on and note-off for a 2032 note: the note's DTf0
/// decode. `f0_hz` is the note's pitch without the Blue Axis bend, consistent
/// with the cents fields, and equals [`ModalEngine::note_frequency`] for the
/// note's lattice position `(j, k)`; the voice itself sounds with the bend.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Dtf0OutputDto {
    pub note: u16,
    pub j: i16,
    pub k: i16,
    pub lambda: f64,
    pub gamma: f64,
    pub gamma_effective: f64,
    pub ji_side: Option<Dtf0JiSideDto>,
    pub regular_cents: f64,
    pub ji_cents: Option<f64>,
    pub cents_total: f64,
    pub n_oct: f64,
    pub f0_hz: f64,
}

impl From<Dtf0Output> for Dtf0OutputDto {
    fn from(value: Dtf0Output) -> Self {
        Self {
            note: value.note,
            j: value.j,
            k: value.k,
            lambda: value.lambda,
            gamma: value.gamma,
            gamma_effective: value.gamma_effective,
            ji_side: value.ji_side.map(Into::into),
            regular_cents: value.regular_cents,
            ji_cents: value.ji_cents,
            cents_total: value.cents_total,
            n_oct: value.log2_ratio,
            f0_hz: value.f0_hz,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dtf0JkDto {
    pub j: i16,
    pub k: i16,
}

pub fn dtf0_jk_pair(note: u16) -> Option<Dtf0JkDto> {
    dtf0_jk_pair_2032(note).map(|(j, k)| Dtf0JkDto { j, k })
}

pub fn dtf0_note_for_period_generator(nPer: i16, nGen: i16) -> Option<u16> {
    dtf0_note_for_jk_2032(nPer, nGen)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeloSoundRightsDto {
    #[serde(rename = "SPDX-FileCopyrightText")]
    pub spdx_file_copyright_text: String,
    #[serde(rename = "SPDX-License-Identifier")]
    pub spdx_license_identifier: String,
}

impl MeloSoundRightsDto {
    fn from_kernel(value: &melo_sound::Rights) -> Self {
        Self {
            spdx_file_copyright_text: value.spdx_file_copyright_text.clone(),
            spdx_license_identifier: value.spdx_license_identifier.clone(),
        }
    }

    fn to_kernel(&self) -> melo_sound::Rights {
        melo_sound::Rights {
            spdx_file_copyright_text: self.spdx_file_copyright_text.clone(),
            spdx_license_identifier: self.spdx_license_identifier.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundMetaDto {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<MeloSoundRightsDto>,
    #[serde(default, flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundTuningDto {
    pub temperament: String,
    pub generator_cents: f32,
    pub period_cents: f32,
    pub prime_limit: i32,
    pub reference_tone: f32,
    pub tone_diamond: ToneDiamondDto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundPluckDto {
    pub position: f32,
    pub size: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundImpactDto {
    pub hardness: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundContinuousDto {
    pub fade: f32,
    pub pitch: f32,
    pub q: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundAdsrDto {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundExciterDto {
    #[serde(rename = "type")]
    pub type_name: String,
    pub type_id: f32,
    pub pluck: MeloSoundPluckDto,
    pub impact: MeloSoundImpactDto,
    pub continuous: MeloSoundContinuousDto,
    pub bow: MeloSoundAdsrDto,
    pub noise: MeloSoundAdsrDto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundResonatorDto {
    pub material: f32,
    pub brightness: f32,
    pub decay: f32,
    pub note_off_decay: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundBodyDto {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_index: Option<i32>,
    pub xfade: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundReverbDto {
    pub mix: f32,
    pub damping: f32,
    pub room_size: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundVibratoDto {
    pub amount: f32,
    pub attack: f32,
    pub speed: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundFxDto {
    pub reverb: MeloSoundReverbDto,
    pub vibrato: MeloSoundVibratoDto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundGlobalDto {
    pub volume: f32,
}

/// How a MeloPresto Sound implements Arousal (`melo_sound::ArousalExpression`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeloSoundArousalExpressionDto {
    pub negative_scale: f32,
    pub retained_energy: f32,
    pub richness_band_boost_max: f32,
    pub doppelganger_width_erb_fraction_max: f32,
    pub doppelganger_width_exponent: f32,
    pub doppelganger_pair_energy_max: f32,
    pub doppelganger_pair_energy_ceiling: f32,
    pub brightness_offset_max: f32,
    pub brightness_tilt_divisor: f32,
    pub brightness_tilt_exponent: f32,
    pub master_gain_db_max: f32,
    pub resonator_brightness_depth: f32,
    pub resonator_decay_depth: f32,
    pub host_shimmer_depth: f32,
    pub host_shimmer_rate_hz: f32,
    pub doppelganger_shimmer_depth: f32,
    pub doppelganger_shimmer_rate_hz: f32,
    pub doppelganger_jitter_depth: f32,
    pub doppelganger_jitter_rate_hz: f32,
}

impl MeloSoundArousalExpressionDto {
    fn from_kernel(value: &melo_sound::ArousalExpression) -> Self {
        Self {
            negative_scale: value.negative_scale,
            retained_energy: value.retained_energy,
            richness_band_boost_max: value.richness_band_boost_max,
            doppelganger_width_erb_fraction_max: value.doppelganger_width_erb_fraction_max,
            doppelganger_width_exponent: value.doppelganger_width_exponent,
            doppelganger_pair_energy_max: value.doppelganger_pair_energy_max,
            doppelganger_pair_energy_ceiling: value.doppelganger_pair_energy_ceiling,
            brightness_offset_max: value.brightness_offset_max,
            brightness_tilt_divisor: value.brightness_tilt_divisor,
            brightness_tilt_exponent: value.brightness_tilt_exponent,
            master_gain_db_max: value.master_gain_db_max,
            resonator_brightness_depth: value.resonator_brightness_depth,
            resonator_decay_depth: value.resonator_decay_depth,
            host_shimmer_depth: value.host_shimmer_depth,
            host_shimmer_rate_hz: value.host_shimmer_rate_hz,
            doppelganger_shimmer_depth: value.doppelganger_shimmer_depth,
            doppelganger_shimmer_rate_hz: value.doppelganger_shimmer_rate_hz,
            doppelganger_jitter_depth: value.doppelganger_jitter_depth,
            doppelganger_jitter_rate_hz: value.doppelganger_jitter_rate_hz,
        }
    }

    fn to_kernel(&self) -> melo_sound::ArousalExpression {
        melo_sound::ArousalExpression {
            negative_scale: self.negative_scale,
            retained_energy: self.retained_energy,
            richness_band_boost_max: self.richness_band_boost_max,
            doppelganger_width_erb_fraction_max: self.doppelganger_width_erb_fraction_max,
            doppelganger_width_exponent: self.doppelganger_width_exponent,
            doppelganger_pair_energy_max: self.doppelganger_pair_energy_max,
            doppelganger_pair_energy_ceiling: self.doppelganger_pair_energy_ceiling,
            brightness_offset_max: self.brightness_offset_max,
            brightness_tilt_divisor: self.brightness_tilt_divisor,
            brightness_tilt_exponent: self.brightness_tilt_exponent,
            master_gain_db_max: self.master_gain_db_max,
            resonator_brightness_depth: self.resonator_brightness_depth,
            resonator_decay_depth: self.resonator_decay_depth,
            host_shimmer_depth: self.host_shimmer_depth,
            host_shimmer_rate_hz: self.host_shimmer_rate_hz,
            doppelganger_shimmer_depth: self.doppelganger_shimmer_depth,
            doppelganger_shimmer_rate_hz: self.doppelganger_shimmer_rate_hz,
            doppelganger_jitter_depth: self.doppelganger_jitter_depth,
            doppelganger_jitter_rate_hz: self.doppelganger_jitter_rate_hz,
        }
    }
}

/// How a MeloPresto Sound implements the dynamics control.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeloSoundDynamicsExpressionDto {
    pub master_gain_depth: f32,
    pub volume_depth: f32,
    pub brightness_depth: f32,
    pub decay_depth: f32,
}

impl MeloSoundDynamicsExpressionDto {
    fn from_kernel(value: &melo_sound::DynamicsExpression) -> Self {
        Self {
            master_gain_depth: value.master_gain_depth,
            volume_depth: value.volume_depth,
            brightness_depth: value.brightness_depth,
            decay_depth: value.decay_depth,
        }
    }

    fn to_kernel(&self) -> melo_sound::DynamicsExpression {
        melo_sound::DynamicsExpression {
            master_gain_depth: self.master_gain_depth,
            volume_depth: self.volume_depth,
            brightness_depth: self.brightness_depth,
            decay_depth: self.decay_depth,
        }
    }
}

/// How a MeloPresto Sound implements vibrato or tremolo intensity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeloSoundPeriodicIntensityExpressionDto {
    pub depth_max: f32,
    pub rate_min_hz: f32,
    pub rate_max_hz: f32,
}

impl MeloSoundPeriodicIntensityExpressionDto {
    fn from_kernel(value: &melo_sound::PeriodicIntensityExpression) -> Self {
        Self {
            depth_max: value.depth_max,
            rate_min_hz: value.rate_min_hz,
            rate_max_hz: value.rate_max_hz,
        }
    }

    fn to_kernel(&self) -> melo_sound::PeriodicIntensityExpression {
        melo_sound::PeriodicIntensityExpression {
            depth_max: self.depth_max,
            rate_min_hz: self.rate_min_hz,
            rate_max_hz: self.rate_max_hz,
        }
    }
}

/// The numbers with which a MeloPresto Sound turns each expression control's
/// value into sound (`melo_sound::Expression`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeloSoundExpressionDto {
    pub arousal: MeloSoundArousalExpressionDto,
    pub dynamics: MeloSoundDynamicsExpressionDto,
    pub vibrato_intensity: MeloSoundPeriodicIntensityExpressionDto,
    pub tremolo_intensity: MeloSoundPeriodicIntensityExpressionDto,
}

impl MeloSoundExpressionDto {
    fn from_kernel(value: &melo_sound::Expression) -> Self {
        Self {
            arousal: MeloSoundArousalExpressionDto::from_kernel(&value.arousal),
            dynamics: MeloSoundDynamicsExpressionDto::from_kernel(&value.dynamics),
            vibrato_intensity: MeloSoundPeriodicIntensityExpressionDto::from_kernel(
                &value.vibrato_intensity,
            ),
            tremolo_intensity: MeloSoundPeriodicIntensityExpressionDto::from_kernel(
                &value.tremolo_intensity,
            ),
        }
    }

    fn to_kernel(&self) -> melo_sound::Expression {
        melo_sound::Expression {
            arousal: self.arousal.to_kernel(),
            dynamics: self.dynamics.to_kernel(),
            vibrato_intensity: self.vibrato_intensity.to_kernel(),
            tremolo_intensity: self.tremolo_intensity.to_kernel(),
        }
    }
}

/// Provisional Apache-facing MeloPresto Sound DTO.
///
/// This mirrors the current Kernel shape so browser and maker-facing clients can use
/// `melo-api` without depending on `melo-sound`. It is not a final public SDK contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundDto {
    #[serde(rename = "melosound_version")]
    pub melo_sound_version: String,
    pub meta: MeloSoundMetaDto,
    pub tuning: MeloSoundTuningDto,
    pub body: MeloSoundBodyDto,
    pub exciter: MeloSoundExciterDto,
    pub resonator: MeloSoundResonatorDto,
    pub fx: MeloSoundFxDto,
    pub global: MeloSoundGlobalDto,
    pub expression: MeloSoundExpressionDto,
}

impl MeloSoundDto {
    fn from_kernel(value: &MeloSound) -> Self {
        Self {
            melo_sound_version: value.melo_sound_version.clone(),
            meta: MeloSoundMetaDto {
                name: value.meta.name.clone(),
                source: value.meta.source.clone(),
                authors: value.meta.authors.clone(),
                rights: value
                    .meta
                    .rights
                    .as_ref()
                    .map(MeloSoundRightsDto::from_kernel),
                extra: value.meta.extra.clone(),
            },
            tuning: MeloSoundTuningDto {
                temperament: value.tuning.temperament.clone(),
                generator_cents: value.tuning.generator_cents,
                period_cents: value.tuning.period_cents,
                prime_limit: value.tuning.prime_limit,
                reference_tone: value.tuning.reference_tone,
                tone_diamond: value.tuning.tone_diamond.into(),
            },
            body: MeloSoundBodyDto {
                model: value.body.model.clone(),
                model_index: value.body.model_index,
                xfade: value.body.xfade,
            },
            exciter: MeloSoundExciterDto {
                type_name: value.exciter.type_name.clone(),
                type_id: value.exciter.type_id,
                pluck: MeloSoundPluckDto {
                    position: value.exciter.pluck.position,
                    size: value.exciter.pluck.size,
                },
                impact: MeloSoundImpactDto {
                    hardness: value.exciter.impact.hardness,
                },
                continuous: MeloSoundContinuousDto {
                    fade: value.exciter.continuous.fade,
                    pitch: value.exciter.continuous.pitch,
                    q: value.exciter.continuous.q,
                },
                bow: MeloSoundAdsrDto {
                    attack: value.exciter.bow.attack,
                    decay: value.exciter.bow.decay,
                    sustain: value.exciter.bow.sustain,
                    release: value.exciter.bow.release,
                },
                noise: MeloSoundAdsrDto {
                    attack: value.exciter.noise.attack,
                    decay: value.exciter.noise.decay,
                    sustain: value.exciter.noise.sustain,
                    release: value.exciter.noise.release,
                },
            },
            resonator: MeloSoundResonatorDto {
                material: value.resonator.material,
                brightness: value.resonator.brightness,
                decay: value.resonator.decay,
                note_off_decay: value.resonator.note_off_decay,
            },
            fx: MeloSoundFxDto {
                reverb: MeloSoundReverbDto {
                    mix: value.fx.reverb.mix,
                    damping: value.fx.reverb.damping,
                    room_size: value.fx.reverb.room_size,
                },
                vibrato: MeloSoundVibratoDto {
                    amount: value.fx.vibrato.amount,
                    attack: value.fx.vibrato.attack,
                    speed: value.fx.vibrato.speed,
                },
            },
            global: MeloSoundGlobalDto {
                volume: value.global.volume,
            },
            expression: MeloSoundExpressionDto::from_kernel(&value.expression),
        }
    }

    fn to_kernel(&self) -> MeloSound {
        MeloSound {
            melo_sound_version: self.melo_sound_version.clone(),
            meta: melo_sound::Meta {
                name: self.meta.name.clone(),
                source: self.meta.source.clone(),
                authors: self.meta.authors.clone(),
                rights: self.meta.rights.as_ref().map(MeloSoundRightsDto::to_kernel),
                extra: self.meta.extra.clone(),
            },
            tuning: melo_sound::Tuning {
                temperament: self.tuning.temperament.clone(),
                generator_cents: self.tuning.generator_cents,
                period_cents: self.tuning.period_cents,
                prime_limit: self.tuning.prime_limit,
                reference_tone: self.tuning.reference_tone,
                tone_diamond: self.tuning.tone_diamond.into(),
            },
            body: melo_sound::BodyRef {
                model: self.body.model.clone(),
                model_index: self.body.model_index,
                xfade: self.body.xfade,
            },
            exciter: melo_sound::Exciter {
                type_name: self.exciter.type_name.clone(),
                type_id: self.exciter.type_id,
                pluck: melo_sound::Pluck {
                    position: self.exciter.pluck.position,
                    size: self.exciter.pluck.size,
                },
                impact: melo_sound::Impact {
                    hardness: self.exciter.impact.hardness,
                },
                continuous: melo_sound::Continuous {
                    fade: self.exciter.continuous.fade,
                    pitch: self.exciter.continuous.pitch,
                    q: self.exciter.continuous.q,
                },
                bow: melo_sound::Adsr4 {
                    attack: self.exciter.bow.attack,
                    decay: self.exciter.bow.decay,
                    sustain: self.exciter.bow.sustain,
                    release: self.exciter.bow.release,
                },
                noise: melo_sound::Adsr4 {
                    attack: self.exciter.noise.attack,
                    decay: self.exciter.noise.decay,
                    sustain: self.exciter.noise.sustain,
                    release: self.exciter.noise.release,
                },
            },
            resonator: melo_sound::ResonatorParams {
                material: self.resonator.material,
                brightness: self.resonator.brightness,
                decay: self.resonator.decay,
                note_off_decay: self.resonator.note_off_decay,
            },
            fx: melo_sound::Fx {
                reverb: melo_sound::Reverb {
                    mix: self.fx.reverb.mix,
                    damping: self.fx.reverb.damping,
                    room_size: self.fx.reverb.room_size,
                },
                vibrato: melo_sound::Vibrato {
                    amount: self.fx.vibrato.amount,
                    attack: self.fx.vibrato.attack,
                    speed: self.fx.vibrato.speed,
                },
            },
            global: melo_sound::GlobalParams {
                volume: self.global.volume,
            },
            expression: self.expression.to_kernel(),
        }
    }
}

/// One fault of a MeloPresto Sound: the code text of its [`ApiErrorCode`],
/// the path of the refused value, the code's fields (which repeat `path`) and
/// the sentence for logs. A sound can have several faults, so validation
/// returns a list of these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiDiagnostic {
    pub code: String,
    pub path: String,
    pub fields: serde_json::Map<String, serde_json::Value>,
    pub message: String,
}

impl ApiDiagnostic {
    fn from_kernel(value: &melo_sound::MeloSoundDiagnostic) -> Self {
        let error = error_sound::diagnostic_error(value);
        Self {
            code: error.code_text().to_string(),
            path: value.path.clone(),
            fields: error
                .fields()
                .iter()
                .map(|(name, field)| ((*name).to_string(), field.clone()))
                .collect(),
            message: error.message().to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundCatalogEntry {
    pub name: String,
    pub file_name: String,
    pub source: Option<String>,
    pub authors: Vec<String>,
    pub rights: Option<MeloSoundRightsDto>,
    pub temperament: String,
    pub body_model: String,
}

impl MeloSoundCatalogEntry {
    fn from_kernel(file_name: String, sound: &MeloSound) -> Self {
        Self {
            name: sound.meta.name.clone(),
            file_name,
            source: sound.meta.source.clone(),
            authors: sound.meta.authors.clone(),
            rights: sound
                .meta
                .rights
                .as_ref()
                .map(MeloSoundRightsDto::from_kernel),
            temperament: sound.tuning.temperament.clone(),
            body_model: sound.body.model.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MeloSoundCatalog {
    entries: Vec<MeloSoundCatalogEntry>,
    sounds: Vec<MeloSoundDto>,
}

impl MeloSoundCatalog {
    pub fn from_json_sounds(named_sound_jsons: &[(&str, &str)]) -> Result<Self, ApiError> {
        let mut pairs = Vec::new();
        for (file_name, contents) in named_sound_jsons {
            let sound = melo_sound::read_melo_sound_str(contents)?;
            let entry = MeloSoundCatalogEntry::from_kernel((*file_name).to_string(), &sound);
            let dto = MeloSoundDto::from_kernel(&sound);
            pairs.push((entry, dto));
        }
        pairs.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        let (entries, sounds) = pairs.into_iter().unzip();
        Ok(Self { entries, sounds })
    }

    pub fn from_entries(entries: Vec<MeloSoundCatalogEntry>) -> Self {
        Self {
            entries,
            sounds: Vec::new(),
        }
    }

    pub fn entries(&self) -> &[MeloSoundCatalogEntry] {
        &self.entries
    }

    pub fn sounds(&self) -> &[MeloSoundDto] {
        &self.sounds
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&MeloSoundCatalogEntry> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    pub fn get_sound(&self, name: &str) -> Option<&MeloSoundDto> {
        self.entries
            .iter()
            .position(|entry| entry.name == name)
            .and_then(|i| self.sounds.get(i))
    }
}

pub fn read_melo_sound_json_str(contents: &str) -> Result<MeloSoundDto, ApiError> {
    melo_sound::read_melo_sound_str(contents)
        .map(|sound| MeloSoundDto::from_kernel(&sound))
        .map_err(ApiError::from)
}

pub fn write_melo_sound_json_string(sound: &MeloSoundDto) -> Result<String, ApiError> {
    Ok(melo_sound::melo_sound_to_string(&sound.to_kernel())?)
}

pub fn validate_melo_sound(sound: &MeloSoundDto) -> Result<(), Vec<ApiDiagnostic>> {
    melo_sound::validate_melo_sound(&sound.to_kernel())
        .map_err(|diagnostics| diagnostics.iter().map(ApiDiagnostic::from_kernel).collect())
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct LiveParamDescriptor {
    pub id: &'static str,
    #[serde(rename = "type")]
    pub value_type: &'static str,
    pub min: f32,
    pub max: f32,
    /// The value a new engine starts with, for a control that no MeloPresto
    /// Sound sets. A sound-owned parameter has no default: its value is the
    /// one the loaded sound states.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<f32>,
    /// The unit of the value (`percent`, `ratio`, `ms`, `Hz` or `cents`),
    /// absent where the value has no unit. Data only, never a sentence
    /// (`KERN-003`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<&'static str>,
    /// For a parameter that takes one of a few stated values: each value with
    /// its meaning, as data. Absent for every other parameter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<LiveParamValues>,
    pub typed_setter: Option<&'static str>,
    pub typed_getter: Option<&'static str>,
    pub liveness: &'static str,
}

/// The stated values of a live parameter that takes one of a few values.
/// Each is written as a list of objects: `value` is what the setter takes,
/// and the other field says what the value means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveParamValues {
    /// `tuning.prime_limit`: each code with the prime limit it stands for
    /// (`{"value": 0, "prime_limit": 5}`), read from
    /// `melo_sound::prime_limit_code`.
    PrimeLimits,
    /// `exciter.mode`: each exciter mode's name with its code
    /// (`{"value": "impact", "code": 0}`).
    ExciterModes,
}

impl Serialize for LiveParamValues {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = serializer.serialize_seq(None)?;
        match self {
            LiveParamValues::PrimeLimits => {
                let mut codes: Vec<(i32, u8)> = (0..=u8::MAX)
                    .filter_map(|limit| melo_sound::prime_limit_code(limit).map(|code| (code, limit)))
                    .collect();
                codes.sort_unstable();
                for (code, limit) in codes {
                    seq.serialize_element(&serde_json::json!({ "value": code, "prime_limit": limit }))?;
                }
            }
            LiveParamValues::ExciterModes => {
                for (code, name) in ["impact", "continuous", "mic"].into_iter().enumerate() {
                    seq.serialize_element(&serde_json::json!({ "value": name, "code": code }))?;
                }
            }
        }
        seq.end()
    }
}

const LIVE_PARAM_SCHEMA: &[LiveParamDescriptor] = &[
    LiveParamDescriptor {
        id: melo_sound::RESONATOR_BRIGHTNESS.id,
        value_type: "f32",
        min: melo_sound::RESONATOR_BRIGHTNESS.min,
        max: melo_sound::RESONATOR_BRIGHTNESS.max,
        default: melo_sound::RESONATOR_BRIGHTNESS.default,
        unit: None,
        values: None,
        typed_setter: Some("set_brightness"),
        typed_getter: Some("brightness"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_defaults::expression_controls::AROUSAL_CONTROL.id,
        value_type: "f32",
        min: melo_defaults::expression_controls::AROUSAL_CONTROL.min,
        max: melo_defaults::expression_controls::AROUSAL_CONTROL.max,
        default: Some(melo_defaults::expression_controls::AROUSAL_CONTROL.neutral),
        unit: None,
        values: None,
        typed_setter: Some("set_arousal"),
        typed_getter: Some("arousal"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_RICHNESS.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_RICHNESS.min,
        max: melo_sound::AROUSAL_RICHNESS.max,
        default: melo_sound::AROUSAL_RICHNESS.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_DOPPELGANGER.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_DOPPELGANGER.min,
        max: melo_sound::AROUSAL_DOPPELGANGER.max,
        default: melo_sound::AROUSAL_DOPPELGANGER.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_BRIGHTNESS_OFFSET.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_BRIGHTNESS_OFFSET.min,
        max: melo_sound::AROUSAL_BRIGHTNESS_OFFSET.max,
        default: melo_sound::AROUSAL_BRIGHTNESS_OFFSET.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_RESONATOR_BRIGHTNESS.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_RESONATOR_BRIGHTNESS.min,
        max: melo_sound::AROUSAL_RESONATOR_BRIGHTNESS.max,
        default: melo_sound::AROUSAL_RESONATOR_BRIGHTNESS.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_RESONATOR_DECAY.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_RESONATOR_DECAY.min,
        max: melo_sound::AROUSAL_RESONATOR_DECAY.max,
        default: melo_sound::AROUSAL_RESONATOR_DECAY.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_MASTER_GAIN.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_MASTER_GAIN.min,
        max: melo_sound::AROUSAL_MASTER_GAIN.max,
        default: melo_sound::AROUSAL_MASTER_GAIN.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_RETAINED_ENERGY.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_RETAINED_ENERGY.min,
        max: melo_sound::AROUSAL_RETAINED_ENERGY.max,
        // Each sound states its start value (`expression.arousal.retained_energy`).
        default: melo_sound::AROUSAL_RETAINED_ENERGY.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::BLUE_AXIS.id,
        value_type: "f32",
        min: melo_sound::BLUE_AXIS.min,
        max: melo_sound::BLUE_AXIS.max,
        default: melo_sound::BLUE_AXIS.default,
        unit: None,
        values: None,
        typed_setter: Some("set_blue_axis"),
        typed_getter: Some("blue_axis"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_HOST_SHIMMER_ACTIVITY.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_HOST_SHIMMER_ACTIVITY.min,
        max: melo_sound::AROUSAL_HOST_SHIMMER_ACTIVITY.max,
        default: melo_sound::AROUSAL_HOST_SHIMMER_ACTIVITY.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_DOP_SHIMMER_ACTIVITY.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_DOP_SHIMMER_ACTIVITY.min,
        max: melo_sound::AROUSAL_DOP_SHIMMER_ACTIVITY.max,
        default: melo_sound::AROUSAL_DOP_SHIMMER_ACTIVITY.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::AROUSAL_DOP_JITTER_ACTIVITY.id,
        value_type: "f32",
        min: melo_sound::AROUSAL_DOP_JITTER_ACTIVITY.min,
        max: melo_sound::AROUSAL_DOP_JITTER_ACTIVITY.max,
        default: melo_sound::AROUSAL_DOP_JITTER_ACTIVITY.default,
        unit: None,
        values: None,
        typed_setter: None,
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_defaults::expression_controls::DYNAMICS_CONTROL.id,
        value_type: "f32",
        min: melo_defaults::expression_controls::DYNAMICS_CONTROL.min,
        max: melo_defaults::expression_controls::DYNAMICS_CONTROL.max,
        default: Some(melo_defaults::expression_controls::DYNAMICS_CONTROL.neutral),
        unit: None,
        values: None,
        typed_setter: Some("set_dynamics_macro"),
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_defaults::expression_controls::VIBRATO_INTENSITY_CONTROL.id,
        value_type: "f32",
        min: melo_defaults::expression_controls::VIBRATO_INTENSITY_CONTROL.min,
        max: melo_defaults::expression_controls::VIBRATO_INTENSITY_CONTROL.max,
        default: Some(melo_defaults::expression_controls::VIBRATO_INTENSITY_CONTROL.neutral),
        unit: None,
        values: None,
        typed_setter: Some("set_motion_vibrato_intensity"),
        typed_getter: Some("motion_vibrato_intensity"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_defaults::expression_controls::TREMOLO_INTENSITY_CONTROL.id,
        value_type: "f32",
        min: melo_defaults::expression_controls::TREMOLO_INTENSITY_CONTROL.min,
        max: melo_defaults::expression_controls::TREMOLO_INTENSITY_CONTROL.max,
        default: Some(melo_defaults::expression_controls::TREMOLO_INTENSITY_CONTROL.neutral),
        unit: None,
        values: None,
        typed_setter: Some("set_tremolo_intensity"),
        typed_getter: Some("tremolo_intensity"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::RESONATOR_MATERIAL.id,
        value_type: "f32",
        min: melo_sound::RESONATOR_MATERIAL.min,
        max: melo_sound::RESONATOR_MATERIAL.max,
        default: melo_sound::RESONATOR_MATERIAL.default,
        unit: None,
        values: None,
        typed_setter: Some("set_material"),
        typed_getter: Some("material"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::RESONATOR_DECAY.id,
        value_type: "f32",
        min: melo_sound::RESONATOR_DECAY.min,
        max: melo_sound::RESONATOR_DECAY.max,
        default: melo_sound::RESONATOR_DECAY.default,
        unit: None,
        values: None,
        typed_setter: Some("set_decay"),
        typed_getter: Some("decay"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::RESONATOR_NOTE_OFF_DECAY.id,
        value_type: "f32",
        min: melo_sound::RESONATOR_NOTE_OFF_DECAY.min,
        max: melo_sound::RESONATOR_NOTE_OFF_DECAY.max,
        default: melo_sound::RESONATOR_NOTE_OFF_DECAY.default,
        unit: None,
        values: None,
        typed_setter: Some("set_note_off_decay"),
        typed_getter: Some("note_off_decay"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_PLUCK_POSITION.id,
        value_type: "f32",
        min: melo_sound::EXCITER_PLUCK_POSITION.min,
        max: melo_sound::EXCITER_PLUCK_POSITION.max,
        default: melo_sound::EXCITER_PLUCK_POSITION.default,
        unit: Some("percent"),
        values: None,
        typed_setter: Some("set_pluck_position"),
        typed_getter: Some("pluck_position"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_PLUCK_SIZE.id,
        value_type: "f32",
        min: melo_sound::EXCITER_PLUCK_SIZE.min,
        max: melo_sound::EXCITER_PLUCK_SIZE.max,
        default: melo_sound::EXCITER_PLUCK_SIZE.default,
        unit: Some("percent"),
        values: None,
        typed_setter: Some("set_pluck_size"),
        typed_getter: Some("pluck_size"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::BODY_XFADE.id,
        value_type: "f32",
        min: melo_sound::BODY_XFADE.min,
        max: melo_sound::BODY_XFADE.max,
        default: melo_sound::BODY_XFADE.default,
        unit: None,
        values: None,
        typed_setter: Some("set_body_xfade"),
        typed_getter: Some("body_xfade"),
        liveness: "global",
    },
    LiveParamDescriptor {
        id: "body.model",
        value_type: "string_enum",
        min: 0.0,
        max: 0.0,
        default: None,
        unit: None,
        values: None,
        typed_setter: Some("set_body_model"),
        typed_getter: Some("body_model"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::REVERB_MIX.id,
        value_type: "f32",
        min: melo_sound::REVERB_MIX.min,
        max: melo_sound::REVERB_MIX.max,
        default: melo_sound::REVERB_MIX.default,
        unit: Some("ratio"),
        values: None,
        typed_setter: Some("set_reverb_mix"),
        typed_getter: Some("reverb_mix"),
        liveness: "global",
    },
    LiveParamDescriptor {
        id: melo_sound::REVERB_ROOM_SIZE.id,
        value_type: "f32",
        min: melo_sound::REVERB_ROOM_SIZE.min,
        max: melo_sound::REVERB_ROOM_SIZE.max,
        default: melo_sound::REVERB_ROOM_SIZE.default,
        unit: Some("ratio"),
        values: None,
        typed_setter: Some("set_reverb_room_size"),
        typed_getter: Some("reverb_room_size"),
        liveness: "global",
    },
    LiveParamDescriptor {
        id: melo_sound::REVERB_DAMPING.id,
        value_type: "f32",
        min: melo_sound::REVERB_DAMPING.min,
        max: melo_sound::REVERB_DAMPING.max,
        default: melo_sound::REVERB_DAMPING.default,
        unit: Some("ratio"),
        values: None,
        typed_setter: Some("set_reverb_damping"),
        typed_getter: Some("reverb_damping"),
        liveness: "global",
    },
    LiveParamDescriptor {
        id: melo_sound::GLOBAL_VOLUME.id,
        value_type: "f32",
        min: melo_sound::GLOBAL_VOLUME.min,
        max: melo_sound::GLOBAL_VOLUME.max,
        default: melo_sound::GLOBAL_VOLUME.default,
        unit: Some("ratio"),
        values: None,
        typed_setter: Some("set_output_volume"),
        typed_getter: Some("output_volume"),
        liveness: "global",
    },
    LiveParamDescriptor {
        id: melo_sound::VIBRATO_AMOUNT.id,
        value_type: "f32",
        min: melo_sound::VIBRATO_AMOUNT.min,
        max: melo_sound::VIBRATO_AMOUNT.max,
        default: melo_sound::VIBRATO_AMOUNT.default,
        unit: None,
        values: None,
        typed_setter: Some("set_vibrato_amount"),
        typed_getter: Some("vibrato_amount"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::VIBRATO_ATTACK.id,
        value_type: "f32",
        min: melo_sound::VIBRATO_ATTACK.min,
        max: melo_sound::VIBRATO_ATTACK.max,
        default: melo_sound::VIBRATO_ATTACK.default,
        unit: Some("ms"),
        values: None,
        typed_setter: Some("set_vibrato_attack"),
        typed_getter: Some("vibrato_attack"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::VIBRATO_SPEED.id,
        value_type: "f32",
        min: melo_sound::VIBRATO_SPEED.min,
        max: melo_sound::VIBRATO_SPEED.max,
        default: melo_sound::VIBRATO_SPEED.default,
        unit: Some("Hz"),
        values: None,
        typed_setter: Some("set_vibrato_speed"),
        typed_getter: Some("vibrato_speed"),
        liveness: "global",
    },
    LiveParamDescriptor {
        id: melo_sound::TUNING_GENERATOR_CENTS.id,
        value_type: "f32",
        min: melo_sound::TUNING_GENERATOR_CENTS.min,
        max: melo_sound::TUNING_GENERATOR_CENTS.max,
        default: melo_sound::TUNING_GENERATOR_CENTS.default,
        unit: Some("cents"),
        values: None,
        typed_setter: Some("set_tuning_generator_cents"),
        typed_getter: Some("tuning_generator_cents"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::TUNING_PERIOD_CENTS.id,
        value_type: "f32",
        min: melo_sound::TUNING_PERIOD_CENTS.min,
        max: melo_sound::TUNING_PERIOD_CENTS.max,
        default: melo_sound::TUNING_PERIOD_CENTS.default,
        unit: Some("cents"),
        values: None,
        typed_setter: Some("set_tuning_period_cents"),
        typed_getter: Some("tuning_period_cents"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::TUNING_REFERENCE_TONE.id,
        value_type: "f32",
        min: melo_sound::TUNING_REFERENCE_TONE.min,
        max: melo_sound::TUNING_REFERENCE_TONE.max,
        default: melo_sound::TUNING_REFERENCE_TONE.default,
        unit: Some("Hz"),
        values: None,
        typed_setter: Some("set_tuning_reference_tone"),
        typed_getter: Some("tuning_reference_tone"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::TUNING_PRIME_LIMIT.id,
        value_type: "f32",
        min: melo_sound::TUNING_PRIME_LIMIT.min,
        max: melo_sound::TUNING_PRIME_LIMIT.max,
        default: melo_sound::TUNING_PRIME_LIMIT.default,
        unit: None,
        values: Some(LiveParamValues::PrimeLimits),
        typed_setter: Some("set_prime_limit"),
        typed_getter: Some("prime_limit"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::TONE_DIAMOND_X.id,
        value_type: "f32",
        min: melo_sound::TONE_DIAMOND_X.min,
        max: melo_sound::TONE_DIAMOND_X.max,
        default: melo_sound::TONE_DIAMOND_X.default,
        unit: None,
        values: None,
        typed_setter: Some("set_tone_diamond_x"),
        typed_getter: Some("tone_diamond_x"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::TONE_DIAMOND_Y.id,
        value_type: "f32",
        min: melo_sound::TONE_DIAMOND_Y.min,
        max: melo_sound::TONE_DIAMOND_Y.max,
        default: melo_sound::TONE_DIAMOND_Y.default,
        unit: None,
        values: None,
        typed_setter: Some("set_tone_diamond_y"),
        typed_getter: Some("tone_diamond_y"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: "tuning.snapshot",
        value_type: "composite",
        min: 0.0,
        max: 0.0,
        default: None,
        unit: None,
        values: None,
        typed_setter: Some("set_tuning_snapshot"),
        typed_getter: None,
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_MODE.id,
        value_type: "string_enum",
        min: melo_sound::EXCITER_MODE.min,
        max: melo_sound::EXCITER_MODE.max,
        default: melo_sound::EXCITER_MODE.default,
        unit: None,
        values: Some(LiveParamValues::ExciterModes),
        typed_setter: Some("set_exciter_mode"),
        typed_getter: Some("exciter_mode"),
        liveness: "future_note",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_IMPACT_HARDNESS.id,
        value_type: "f32",
        min: melo_sound::EXCITER_IMPACT_HARDNESS.min,
        max: melo_sound::EXCITER_IMPACT_HARDNESS.max,
        default: melo_sound::EXCITER_IMPACT_HARDNESS.default,
        unit: None,
        values: None,
        typed_setter: Some("set_impact_hardness"),
        typed_getter: Some("impact_hardness"),
        liveness: "future_note",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_CONTINUOUS_FADE.id,
        value_type: "f32",
        min: melo_sound::EXCITER_CONTINUOUS_FADE.min,
        max: melo_sound::EXCITER_CONTINUOUS_FADE.max,
        default: melo_sound::EXCITER_CONTINUOUS_FADE.default,
        unit: None,
        values: None,
        typed_setter: Some("set_continuous_fade"),
        typed_getter: Some("continuous_fade"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_CONTINUOUS_PITCH.id,
        value_type: "f32",
        min: melo_sound::EXCITER_CONTINUOUS_PITCH.min,
        max: melo_sound::EXCITER_CONTINUOUS_PITCH.max,
        default: melo_sound::EXCITER_CONTINUOUS_PITCH.default,
        unit: None,
        values: None,
        typed_setter: Some("set_continuous_pitch"),
        typed_getter: Some("continuous_pitch"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_CONTINUOUS_Q.id,
        value_type: "f32",
        min: melo_sound::EXCITER_CONTINUOUS_Q.min,
        max: melo_sound::EXCITER_CONTINUOUS_Q.max,
        default: melo_sound::EXCITER_CONTINUOUS_Q.default,
        unit: None,
        values: None,
        typed_setter: Some("set_continuous_q"),
        typed_getter: Some("continuous_q"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_MIC_GAIN.id,
        value_type: "f32",
        min: melo_sound::EXCITER_MIC_GAIN.min,
        max: melo_sound::EXCITER_MIC_GAIN.max,
        default: melo_sound::EXCITER_MIC_GAIN.default,
        unit: Some("ratio"),
        values: None,
        typed_setter: Some("set_mic_gain"),
        typed_getter: Some("mic_gain"),
        liveness: "performance",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_BOW_ATTACK_MS.id,
        value_type: "f32",
        min: melo_sound::EXCITER_BOW_ATTACK_MS.min,
        max: melo_sound::EXCITER_BOW_ATTACK_MS.max,
        default: melo_sound::EXCITER_BOW_ATTACK_MS.default,
        unit: Some("ms"),
        values: None,
        typed_setter: Some("set_bow_attack_ms"),
        typed_getter: Some("bow_attack_ms"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_BOW_DECAY_MS.id,
        value_type: "f32",
        min: melo_sound::EXCITER_BOW_DECAY_MS.min,
        max: melo_sound::EXCITER_BOW_DECAY_MS.max,
        default: melo_sound::EXCITER_BOW_DECAY_MS.default,
        unit: Some("ms"),
        values: None,
        typed_setter: Some("set_bow_decay_ms"),
        typed_getter: Some("bow_decay_ms"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_BOW_SUSTAIN.id,
        value_type: "f32",
        min: melo_sound::EXCITER_BOW_SUSTAIN.min,
        max: melo_sound::EXCITER_BOW_SUSTAIN.max,
        default: melo_sound::EXCITER_BOW_SUSTAIN.default,
        unit: None,
        values: None,
        typed_setter: Some("set_bow_sustain"),
        typed_getter: Some("bow_sustain"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_BOW_RELEASE_MS.id,
        value_type: "f32",
        min: melo_sound::EXCITER_BOW_RELEASE_MS.min,
        max: melo_sound::EXCITER_BOW_RELEASE_MS.max,
        default: melo_sound::EXCITER_BOW_RELEASE_MS.default,
        unit: Some("ms"),
        values: None,
        typed_setter: Some("set_bow_release_ms"),
        typed_getter: Some("bow_release_ms"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_NOISE_ATTACK_MS.id,
        value_type: "f32",
        min: melo_sound::EXCITER_NOISE_ATTACK_MS.min,
        max: melo_sound::EXCITER_NOISE_ATTACK_MS.max,
        default: melo_sound::EXCITER_NOISE_ATTACK_MS.default,
        unit: Some("ms"),
        values: None,
        typed_setter: Some("set_noise_attack_ms"),
        typed_getter: Some("noise_attack_ms"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_NOISE_DECAY_MS.id,
        value_type: "f32",
        min: melo_sound::EXCITER_NOISE_DECAY_MS.min,
        max: melo_sound::EXCITER_NOISE_DECAY_MS.max,
        default: melo_sound::EXCITER_NOISE_DECAY_MS.default,
        unit: Some("ms"),
        values: None,
        typed_setter: Some("set_noise_decay_ms"),
        typed_getter: Some("noise_decay_ms"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_NOISE_SUSTAIN.id,
        value_type: "f32",
        min: melo_sound::EXCITER_NOISE_SUSTAIN.min,
        max: melo_sound::EXCITER_NOISE_SUSTAIN.max,
        default: melo_sound::EXCITER_NOISE_SUSTAIN.default,
        unit: None,
        values: None,
        typed_setter: Some("set_noise_sustain"),
        typed_getter: Some("noise_sustain"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: melo_sound::EXCITER_NOISE_RELEASE_MS.id,
        value_type: "f32",
        min: melo_sound::EXCITER_NOISE_RELEASE_MS.min,
        max: melo_sound::EXCITER_NOISE_RELEASE_MS.max,
        default: melo_sound::EXCITER_NOISE_RELEASE_MS.default,
        unit: Some("ms"),
        values: None,
        typed_setter: Some("set_noise_release_ms"),
        typed_getter: Some("noise_release_ms"),
        liveness: "active_voice",
    },
    LiveParamDescriptor {
        id: "instrument.document",
        value_type: "document_apply",
        min: 0.0,
        max: 0.0,
        default: None,
        unit: None,
        values: None,
        typed_setter: Some("set_live_melo_sound_json"),
        typed_getter: None,
        liveness: "document_apply",
    },
];

pub fn live_param_schema_json() -> Result<String, ApiError> {
    serde_json::to_string(LIVE_PARAM_SCHEMA).map_err(error::json_reply_unwritable)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportEventKindDto {
    NoteStart,
    NoteEnd,
    Expression,
    Snapshot,
    Reset,
    Panic,
}

impl From<ExportEventKind> for ExportEventKindDto {
    fn from(value: ExportEventKind) -> Self {
        match value {
            ExportEventKind::NoteStart => Self::NoteStart,
            ExportEventKind::NoteEnd => Self::NoteEnd,
            ExportEventKind::Expression => Self::Expression,
            ExportEventKind::Snapshot => Self::Snapshot,
            ExportEventKind::Reset => Self::Reset,
            ExportEventKind::Panic => Self::Panic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SoundingPitchDto {
    pub frequency_hz: f64,
}

impl From<SoundingPitch> for SoundingPitchDto {
    fn from(value: SoundingPitch) -> Self {
        Self {
            frequency_hz: value.frequency_hz(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ExpressionSnapshotDto {
    pub arousal: f32,
    pub blue_axis: f32,
    pub motion_vibrato_intensity: f32,
    pub tremolo_intensity: f32,
}

impl From<ExpressionSnapshot> for ExpressionSnapshotDto {
    fn from(value: ExpressionSnapshot) -> Self {
        Self {
            arousal: value.arousal(),
            blue_axis: value.blue_axis(),
            motion_vibrato_intensity: value.motion_vibrato_intensity(),
            tremolo_intensity: value.tremolo_intensity(),
        }
    }
}

#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemperamentFingerprintDto {
    pub algorithm_version: u16,
    pub canonical_identity: String,
    pub sha256: [u8; 32],
}

impl From<&TemperamentFingerprint> for TemperamentFingerprintDto {
    fn from(value: &TemperamentFingerprint) -> Self {
        Self {
            algorithm_version: value.algorithm_version(),
            canonical_identity: value.canonical_identity().to_string(),
            sha256: *value.sha256(),
        }
    }
}

#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DtDefinitionDto {
    pub informative_name: String,
    pub prime_basis: [u8; 5],
    pub period_monzo: [i32; 5],
    pub generator_monzo: [i32; 5],
    pub comma_monzos: Vec<[i32; 5]>,
    pub subgroup_basis_monzos: Vec<[i32; 5]>,
    pub canonical_mapping: String,
    pub prime_limit: u8,
}

impl From<&DtDefinition> for DtDefinitionDto {
    fn from(value: &DtDefinition) -> Self {
        Self {
            informative_name: value.informative_name().to_string(),
            prime_basis: value.prime_basis(),
            period_monzo: value.period_monzo(),
            generator_monzo: value.generator_monzo(),
            comma_monzos: value.comma_monzos().to_vec(),
            subgroup_basis_monzos: value.subgroup_basis_monzos().to_vec(),
            canonical_mapping: value.canonical_mapping().to_string(),
            prime_limit: value.prime_limit(),
        }
    }
}

impl TryFrom<DtDefinitionDto> for DtDefinition {
    type Error = ApiError;

    fn try_from(value: DtDefinitionDto) -> Result<Self, Self::Error> {
        Self::new(
            value.informative_name,
            value.prime_basis,
            value.period_monzo,
            value.generator_monzo,
            value.comma_monzos,
            value.subgroup_basis_monzos,
            value.canonical_mapping,
            value.prime_limit,
        )
        .map_err(ApiError::from)
    }
}

#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DtTuningDto {
    pub period_cents: f64,
    pub generator_cents: f64,
    pub reference_tone_hz: f64,
    pub tone_diamond_x: f32,
    pub tone_diamond_y: f32,
}

impl From<DtTuning> for DtTuningDto {
    fn from(value: DtTuning) -> Self {
        Self {
            period_cents: value.period_cents(),
            generator_cents: value.generator_cents(),
            reference_tone_hz: value.reference_tone_hz(),
            tone_diamond_x: value.tone_diamond_x(),
            tone_diamond_y: value.tone_diamond_y(),
        }
    }
}

impl TryFrom<DtTuningDto> for DtTuning {
    type Error = ApiError;

    fn try_from(value: DtTuningDto) -> Result<Self, Self::Error> {
        Self::new(
            value.period_cents,
            value.generator_cents,
            value.reference_tone_hz,
            value.tone_diamond_x,
            value.tone_diamond_y,
        )
        .map_err(ApiError::from)
    }
}

#[cfg_attr(feature = "song-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DtSnapshotDto {
    pub schema_version: u16,
    pub revision: u64,
    pub definition: DtDefinitionDto,
    pub tuning: DtTuningDto,
    pub fingerprint: TemperamentFingerprintDto,
    pub effective_sequence: u64,
}

impl From<&DtSnapshot> for DtSnapshotDto {
    fn from(value: &DtSnapshot) -> Self {
        Self {
            schema_version: value.schema_version(),
            revision: value.revision(),
            definition: value.definition().into(),
            tuning: value.tuning().into(),
            fingerprint: value.fingerprint().into(),
            effective_sequence: value.effective_sequence(),
        }
    }
}

impl TryFrom<DtSnapshotDto> for DtSnapshot {
    type Error = ApiError;

    fn try_from(value: DtSnapshotDto) -> Result<Self, Self::Error> {
        let definition = DtDefinition::try_from(value.definition)?;
        if value.fingerprint.algorithm_version != definition.fingerprint().algorithm_version()
            || value.fingerprint.canonical_identity != definition.fingerprint().canonical_identity()
        {
            return Err(error::api_error!(
                RealtimeFingerprintIdentityMismatch,
                "transmitted fingerprint identity disagrees with the exact definition"
            ));
        }
        let tuning = DtTuning::try_from(value.tuning)?;
        DtSnapshot::from_received(
            value.schema_version,
            value.revision,
            definition,
            tuning,
            value.effective_sequence,
            value.fingerprint.sha256,
        )
        .map_err(ApiError::from)
    }
}

pub fn validate_realtime_snapshot(value: DtSnapshotDto) -> Result<DtSnapshotDto, ApiError> {
    let snapshot = DtSnapshot::try_from(value)?;
    Ok((&snapshot).into())
}

/// Preparation may retain binary64 tuning or use the engine's exact binary32
/// projection. It may not substitute another state, revision, or temperament.
/// The rule itself is `DtSnapshot::is_prepared_as` (`KERN-003`).
pub fn verify_prepared_realtime_snapshot(requested:&DtSnapshotDto,actual:&DtSnapshotDto)->Result<(), ApiError> {
    let requested=DtSnapshot::try_from(requested.clone())?;
    let actual=DtSnapshot::try_from(actual.clone())?;
    if !requested.is_prepared_as(&actual) {
        return Err(error::api_error!(RealtimePreparedSnapshotDiffers, "Prepared instrument differs from the requested musical state"));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ExportEventDto {
    pub sequence: u64,
    pub kind: ExportEventKindDto,
    pub voice_token: Option<u64>,
    pub lattice: Option<LatticePointDto>,
    pub sounding_pitch: Option<SoundingPitchDto>,
    pub strength: Option<f32>,
    pub expression: Option<ExpressionSnapshotDto>,
    pub snapshot_revision: u64,
}

impl From<&ExportEvent> for ExportEventDto {
    fn from(value: &ExportEvent) -> Self {
        Self {
            sequence: value.sequence(),
            kind: value.kind().into(),
            voice_token: value.voice_id().map(|voice| voice.token().get()),
            lattice: value.lattice().map(|point| LatticePointDto {
                nPer: point.n_per(),
                nGen: point.n_gen(),
            }),
            sounding_pitch: value.sounding_pitch().map(Into::into),
            strength: value.strength(),
            expression: value.expression().map(Into::into),
            snapshot_revision: value.snapshot_revision(),
        }
    }
}

/// The codes of the real-time export, MIDI and OSC refusals are given in
/// `error_realtime.rs`.
mod error_realtime;

/// The voice of a note start, refused before anything starts: a voice token
/// of zero, or a strength outside [`melo_realtime_export::NOTE_STRENGTHS`].
/// [`ModalEngine::realtime_note_on_2032`] and [`note_start_event`] both check
/// here, so they refuse the same starts with the same codes (`KERN-019`).
fn note_start_voice(voice_token: u64, strength: f32) -> Result<VoiceId, ApiError> {
    let voice_id =
        VoiceId::new(voice_token).ok_or_else(|| error::api_error!(RealtimeVoiceTokenZero, "voice token must be nonzero"))?;
    if !strength.is_finite() || !melo_realtime_export::NOTE_STRENGTHS.contains(&strength) {
        return Err(export_domain_error(ExportDomainError::new(
            melo_realtime_export::DomainReason::note_strength_out_of_range(strength),
        )));
    }
    Ok(voice_id)
}

/// The record of a note starting at `frequency_hz`, refused when the
/// frequency is not a sounding pitch. Shared by
/// [`ModalEngine::realtime_note_on_2032`] and [`note_start_event`].
fn note_start_record(
    sequence: u64,
    voice_id: VoiceId,
    lattice: ExportLatticePoint,
    frequency_hz: f64,
    strength: f32,
    expression: ExpressionSnapshot,
    snapshot_revision: u64,
) -> Result<ExportEventDto, ApiError> {
    let sounding_pitch = SoundingPitch::from_frequency_hz(frequency_hz).map_err(export_domain_error)?;
    let event = ExportEvent::note_start(
        sequence,
        voice_id,
        lattice,
        sounding_pitch,
        strength,
        expression,
        snapshot_revision,
    )
    .map_err(export_domain_error)?;
    Ok((&event).into())
}

fn export_domain_error(error: ExportDomainError) -> ApiError {
    ApiError::from(error)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputModeName {
    NativeMidi2,
    LegacyMidi2,
    LegacyMidi1Mpe,
    LegacyMidi1Mts,
    LegacyMidi1Basic,
    NativeOsc,
    LegacyOscMapped,
    /// A hosted VST3 plug-in that follows the tuning note expression.
    Vst3TuningExpression,
    /// A hosted VST3 plug-in that reads the note-on `tuning` field.
    Vst3NoteOnTuning,
    /// A hosted CLAP plug-in that follows the CLAP tuning note expression.
    ClapTuningExpression,
    /// A hosted plug-in that reads MTS-ESP (ODDSound's shared tuning table)
    /// with a table per MIDI channel, while the host is the MTS-ESP master.
    MtsEspMaster,
    Unavailable,
}

/// The three lists of the sound-library text, each file's text unchanged,
/// in the order the text lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundLibraryTextDto {
    pub temperaments: Vec<String>,
    pub bodies: Vec<String>,
    /// `(file name, file text)` per MeloPresto Sound.
    pub sounds: Vec<(String, String)>,
}

/// Read the sound-library text an app hands the Kernel (the Kernel opens no
/// files): `{"temperaments": [file text, ...], "bodies": [file text, ...],
/// "sounds": [{"file_name": name, "text": file text}, ...]}`. Returns the
/// three lists, each file's text unchanged.
pub fn read_sound_library_text(text: &str) -> Result<SoundLibraryTextDto, ApiError> {
    let library = melo_sound::read_sound_library_text(text)?;
    Ok(SoundLibraryTextDto {
        temperaments: library.temperaments,
        bodies: library.bodies,
        sounds: library.sounds,
    })
}

pub struct ModalEngine {
    inner: KernelModalEngine,
}

impl ModalEngine {
    /// Build the Kernel's sound-production component from the sound-library
    /// text (see [`read_sound_library_text`]).
    pub fn from_library_text(text: &str) -> Result<Self, ApiError> {
        let library = melo_sound::read_sound_library_text(text)?;
        let temperaments = library
            .temperaments
            .iter()
            .map(|contents| read_temperament_str(contents))
            .collect::<Result<Vec<_>, _>>()?;
        let bodies = library
            .bodies
            .iter()
            .map(|contents| read_body_str(contents))
            .collect::<Result<Vec<_>, _>>()?;

        let mut sounds = Vec::new();
        for (_, contents) in &library.sounds {
            let sound = melo_sound::read_melo_sound_str(contents)?;
            sounds.push(sound);
        }

        let inner = KernelModalEngine::from_parts(temperaments, bodies, sounds)?;
        Ok(Self { inner })
    }

    pub fn set_sample_rate(&mut self, sr: f32) -> Result<(), ApiError> {
        self.inner.set_sample_rate(sr).map_err(ApiError::from)
    }

    pub fn set_master(&mut self, gain: f32) -> Result<(), ApiError> {
        self.inner.set_master(gain).map_err(ApiError::from)
    }

    pub fn instruments(&self) -> &[String] {
        self.inner.instruments()
    }

    pub fn current_instrument(&self) -> &str {
        self.inner.current_instrument()
    }

    pub fn set_instrument(&mut self, name: &str) -> Result<(), ApiError> {
        self.inner.set_instrument(name).map_err(ApiError::from)
    }

    pub fn set_live_melo_sound_json(&mut self, json: &str) -> Result<(), ApiError> {
        self.inner
            .set_live_melo_sound_json(json)
            .map_err(ApiError::from)
    }

    pub fn body_model(&self) -> Result<String, ApiError> {
        self.inner.body_model().map_err(ApiError::from)
    }

    pub fn set_body_model(&mut self, value: &str) -> Result<(), ApiError> {
        self.inner.set_body_model(value).map_err(ApiError::from)
    }

    pub fn apply_prepared_numeric_tuning(&mut self, prepared: &DtTuning) -> Result<(), ApiError> {
        self.inner.apply_prepared_numeric_tuning(prepared).map_err(ApiError::from)
    }

    pub fn set_tuning_snapshot(
        &mut self,
        temperament: &str,
        generator_cents: f32,
        period_cents: f32,
        reference_tone: f32,
        prime_limit: f32,
        tone_diamond_x: f32,
        tone_diamond_y: f32,
    ) -> Result<(), ApiError> {
        self.inner
            .set_tuning_snapshot(
                temperament,
                generator_cents,
                period_cents,
                reference_tone,
                prime_limit,
                tone_diamond_x,
                tone_diamond_y,
            )
            .map_err(ApiError::from)
    }

    pub fn brightness(&self) -> Result<f32, ApiError> {
        self.inner.brightness().map_err(ApiError::from)
    }

    pub fn set_brightness(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_brightness(value).map_err(ApiError::from)
    }

    pub fn arousal(&self) -> Result<f32, ApiError> {
        self.inner.arousal().map_err(ApiError::from)
    }

    pub fn set_arousal(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_arousal(value).map_err(ApiError::from)
    }

    pub fn material(&self) -> Result<f32, ApiError> {
        self.inner.material().map_err(ApiError::from)
    }

    pub fn set_material(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_material(value).map_err(ApiError::from)
    }

    pub fn decay(&self) -> Result<f32, ApiError> {
        self.inner.decay().map_err(ApiError::from)
    }

    pub fn set_decay(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_decay(value).map_err(ApiError::from)
    }

    pub fn note_off_decay(&self) -> Result<f32, ApiError> {
        self.inner.note_off_decay().map_err(ApiError::from)
    }

    pub fn set_note_off_decay(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_note_off_decay(value)
            .map_err(ApiError::from)
    }

    pub fn pluck_position(&self) -> Result<f32, ApiError> {
        self.inner.pluck_position().map_err(ApiError::from)
    }

    pub fn set_pluck_position(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_pluck_position(value)
            .map_err(ApiError::from)
    }

    pub fn pluck_size(&self) -> Result<f32, ApiError> {
        self.inner.pluck_size().map_err(ApiError::from)
    }

    pub fn set_pluck_size(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_pluck_size(value).map_err(ApiError::from)
    }

    pub fn exciter_mode(&self) -> Result<String, ApiError> {
        self.inner.exciter_mode().map_err(ApiError::from)
    }

    pub fn set_exciter_mode(&mut self, value: &str) -> Result<(), ApiError> {
        self.inner
            .set_exciter_mode(value)
            .map_err(ApiError::from)
    }

    pub fn impact_hardness(&self) -> Result<f32, ApiError> {
        self.inner.impact_hardness().map_err(ApiError::from)
    }

    pub fn set_impact_hardness(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_impact_hardness(value)
            .map_err(ApiError::from)
    }

    pub fn continuous_fade(&self) -> Result<f32, ApiError> {
        self.inner.continuous_fade().map_err(ApiError::from)
    }

    pub fn set_continuous_fade(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_continuous_fade(value)
            .map_err(ApiError::from)
    }

    pub fn continuous_pitch(&self) -> Result<f32, ApiError> {
        self.inner.continuous_pitch().map_err(ApiError::from)
    }

    pub fn set_continuous_pitch(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_continuous_pitch(value)
            .map_err(ApiError::from)
    }

    pub fn continuous_q(&self) -> Result<f32, ApiError> {
        self.inner.continuous_q().map_err(ApiError::from)
    }

    pub fn set_continuous_q(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_continuous_q(value)
            .map_err(ApiError::from)
    }

    pub fn bow_attack_ms(&self) -> Result<f32, ApiError> {
        self.inner.bow_attack_ms().map_err(ApiError::from)
    }

    pub fn set_bow_attack_ms(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_bow_attack_ms(value)
            .map_err(ApiError::from)
    }

    pub fn bow_decay_ms(&self) -> Result<f32, ApiError> {
        self.inner.bow_decay_ms().map_err(ApiError::from)
    }

    pub fn set_bow_decay_ms(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_bow_decay_ms(value)
            .map_err(ApiError::from)
    }

    pub fn bow_sustain(&self) -> Result<f32, ApiError> {
        self.inner.bow_sustain().map_err(ApiError::from)
    }

    pub fn set_bow_sustain(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_bow_sustain(value).map_err(ApiError::from)
    }

    pub fn bow_release_ms(&self) -> Result<f32, ApiError> {
        self.inner.bow_release_ms().map_err(ApiError::from)
    }

    pub fn set_bow_release_ms(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_bow_release_ms(value)
            .map_err(ApiError::from)
    }

    pub fn noise_attack_ms(&self) -> Result<f32, ApiError> {
        self.inner.noise_attack_ms().map_err(ApiError::from)
    }

    pub fn set_noise_attack_ms(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_noise_attack_ms(value)
            .map_err(ApiError::from)
    }

    pub fn noise_decay_ms(&self) -> Result<f32, ApiError> {
        self.inner.noise_decay_ms().map_err(ApiError::from)
    }

    pub fn set_noise_decay_ms(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_noise_decay_ms(value)
            .map_err(ApiError::from)
    }

    pub fn noise_sustain(&self) -> Result<f32, ApiError> {
        self.inner.noise_sustain().map_err(ApiError::from)
    }

    pub fn set_noise_sustain(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_noise_sustain(value)
            .map_err(ApiError::from)
    }

    pub fn noise_release_ms(&self) -> Result<f32, ApiError> {
        self.inner.noise_release_ms().map_err(ApiError::from)
    }

    pub fn set_noise_release_ms(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_noise_release_ms(value)
            .map_err(ApiError::from)
    }

    pub fn mic_gain(&self) -> Result<f32, ApiError> {
        self.inner.mic_gain().map_err(ApiError::from)
    }

    pub fn set_mic_gain(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_mic_gain(value).map_err(ApiError::from)
    }

    pub fn body_xfade(&self) -> Result<f32, ApiError> {
        self.inner.body_xfade().map_err(ApiError::from)
    }

    pub fn set_body_xfade(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_body_xfade(value).map_err(ApiError::from)
    }

    pub fn reverb_mix(&self) -> Result<f32, ApiError> {
        self.inner.reverb_mix().map_err(ApiError::from)
    }

    pub fn set_reverb_mix(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_reverb_mix(value).map_err(ApiError::from)
    }

    pub fn reverb_room_size(&self) -> Result<f32, ApiError> {
        self.inner.reverb_room_size().map_err(ApiError::from)
    }

    pub fn set_reverb_room_size(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_reverb_room_size(value)
            .map_err(ApiError::from)
    }

    pub fn reverb_damping(&self) -> Result<f32, ApiError> {
        self.inner.reverb_damping().map_err(ApiError::from)
    }

    pub fn set_reverb_damping(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_reverb_damping(value)
            .map_err(ApiError::from)
    }

    pub fn output_volume(&self) -> Result<f32, ApiError> {
        self.inner.output_volume().map_err(ApiError::from)
    }

    pub fn set_output_volume(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_output_volume(value)
            .map_err(ApiError::from)
    }

    pub fn set_dynamics_macro(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_dynamics_macro(value)
            .map_err(ApiError::from)
    }

    /// The current Blue Axis position `t` (dimensionless axis-units in
    /// [-1, +1]; 0 = the tempered rest).
    pub fn blue_axis(&self) -> Result<f32, ApiError> {
        self.inner.blue_axis().map_err(ApiError::from)
    }

    /// Move the Blue Axis — the one scalar control that bends the three blue
    /// notes (Me, Te, Fi) through their per-note tuning functions while every
    /// other note class stands still. Delegates the tuning interpretation to
    /// the kernel (`API-007`).
    pub fn set_blue_axis(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_blue_axis(value).map_err(ApiError::from)
    }

    /// The Blue Axis deviation, in cents, for generator class `nGen` at the
    /// current axis position (0.0 for every non-blue class and at the
    /// centre). Kernel-owned (`API-007`); a readout/oracle helper.
    pub fn blue_axis_delta_cents(&self, nGen: i8) -> f64 {
        self.inner.blue_axis_delta_cents(nGen)
    }

    pub fn vibrato_amount(&self) -> Result<f32, ApiError> {
        self.inner.vibrato_amount().map_err(ApiError::from)
    }

    pub fn set_vibrato_amount(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_vibrato_amount(value)
            .map_err(ApiError::from)
    }

    pub fn vibrato_attack(&self) -> Result<f32, ApiError> {
        self.inner.vibrato_attack().map_err(ApiError::from)
    }

    pub fn set_vibrato_attack(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_vibrato_attack(value)
            .map_err(ApiError::from)
    }

    pub fn vibrato_speed(&self) -> Result<f32, ApiError> {
        self.inner.vibrato_speed().map_err(ApiError::from)
    }

    pub fn set_vibrato_speed(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_vibrato_speed(value)
            .map_err(ApiError::from)
    }

    pub fn set_motion_vibrato_intensity(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_motion_vibrato_intensity(value)
            .map_err(ApiError::from)
    }

    pub fn motion_vibrato_intensity(&self) -> Result<f32, ApiError> {
        Ok(self.inner.motion_vibrato_intensity())
    }

    pub fn set_tremolo_intensity(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_tremolo_intensity(value)
            .map_err(ApiError::from)
    }

    pub fn tremolo_intensity(&self) -> Result<f32, ApiError> {
        Ok(self.inner.tremolo_intensity())
    }

    pub fn tuning_generator_cents(&self) -> Result<f32, ApiError> {
        self.inner
            .tuning_generator_cents()
            .map_err(ApiError::from)
    }

    pub fn set_tuning_generator_cents(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_tuning_generator_cents(value)
            .map_err(ApiError::from)
    }

    pub fn tuning_period_cents(&self) -> Result<f32, ApiError> {
        self.inner.tuning_period_cents().map_err(ApiError::from)
    }

    pub fn set_tuning_period_cents(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_tuning_period_cents(value)
            .map_err(ApiError::from)
    }

    pub fn tuning_reference_tone(&self) -> Result<f32, ApiError> {
        self.inner
            .tuning_reference_tone()
            .map_err(ApiError::from)
    }

    pub fn set_tuning_reference_tone(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_tuning_reference_tone(value)
            .map_err(ApiError::from)
    }

    pub fn transpose_reference_by_lattice_interval(
        &mut self,
        delta_nPer: i32,
        delta_nGen: i32,
    ) -> Result<f32, ApiError> {
        let next = self
            .inner
            .transpose_reference_by_lattice_interval(delta_nPer, delta_nGen)
            .map_err(ApiError::from)?;
        Ok(next)
    }

    pub fn prime_limit(&self) -> Result<f32, ApiError> {
        self.inner.prime_limit().map_err(ApiError::from)
    }

    pub fn set_prime_limit(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner.set_prime_limit(value).map_err(ApiError::from)
    }

    pub fn tone_diamond_x(&self) -> Result<f32, ApiError> {
        self.inner.tone_diamond_x().map_err(ApiError::from)
    }

    pub fn set_tone_diamond_x(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_tone_diamond_x(value)
            .map_err(ApiError::from)
    }

    pub fn tone_diamond_y(&self) -> Result<f32, ApiError> {
        self.inner.tone_diamond_y().map_err(ApiError::from)
    }

    pub fn set_tone_diamond_y(&mut self, value: f32) -> Result<(), ApiError> {
        self.inner
            .set_tone_diamond_y(value)
            .map_err(ApiError::from)
    }

    /// Set the Tone Diamond point with both coordinates together
    /// (`melo_sound::ModalEngine::set_tone_diamond`). A point outside the
    /// diamond is refused with `sound.value.out_of_range`, whose `min` and
    /// `max` are the diamond's `x` range at the stated `y` and whose message
    /// names both coordinates; nothing changes.
    pub fn set_tone_diamond(&mut self, x: f32, y: f32) -> Result<(), ApiError> {
        self.inner.set_tone_diamond(x, y).map_err(ApiError::from)
    }

    /// Set a number parameter by the identifier of its row in the
    /// live-parameter table (`melo_sound::ModalEngine::set_param_f32`).
    pub fn set_param_f32(&mut self, id: &str, value: f32) -> Result<(), ApiError> {
        self.inner.set_param_f32(id, value).map_err(ApiError::from)
    }

    /// A number parameter's value by the identifier of its row in the
    /// live-parameter table (`melo_sound::ModalEngine::param_f32`).
    pub fn get_param_f32(&self, id: &str) -> Result<f32, ApiError> {
        self.inner.param_f32(id).map_err(ApiError::from)
    }

    pub fn param_schema_json(&self) -> Result<String, ApiError> {
        live_param_schema_json()
    }

    pub fn voice_capacity(&self) -> usize {
        self.inner.voice_capacity()
    }

    pub fn active_voice_count(&self) -> usize {
        self.inner.active_voice_count()
    }

    /// The held 2032 note whose voice the next note-on will take, if any
    /// (`melo_sound::ModalEngine::held_note_2032_taken_by_next_note_on`).
    pub fn held_note_2032_taken_by_next_note_on(&self) -> Option<u16> {
        self.inner.held_note_2032_taken_by_next_note_on()
    }

    pub fn temperament_count(&self) -> usize {
        self.inner.temperament_count()
    }

    /// The pitch, as a frequency in Hz, of the note at lattice position
    /// `(nPer, nGen)` under the component's current tuning. A Blue Axis bend
    /// is a transitory effect and is not included. It starts and releases
    /// nothing (`melo_sound::ModalEngine::note_frequency`). It equals the
    /// `f0_hz` of the note-on and note-off replies for that note. A
    /// position the component cannot start is refused with
    /// `tuning.lattice.out_of_range`, and a component with no sound with
    /// `sound.instrument.none_loaded`, as note-on is.
    pub fn note_frequency(&self, nPer: i32, nGen: i32) -> Result<f64, ApiError> {
        self.inner.note_frequency(nPer, nGen).map_err(ApiError::from)
    }

    pub fn note_on_2032_auto(&mut self, note: u16, velocity: f32) -> Result<Dtf0OutputDto, ApiError> {
        self.inner
            .note_on_2032(note, velocity)
            .map(Into::into)
            .map_err(ApiError::from)
    }

    fn realtime_expression_domain(&self) -> Result<ExpressionSnapshot, ApiError> {
        let arousal = self.inner.arousal().map_err(ApiError::from)?;
        let blue_axis = self.inner.blue_axis().map_err(ApiError::from)?;
        let motion_vibrato_intensity = self.inner.motion_vibrato_intensity();
        let tremolo_intensity = self.inner.tremolo_intensity();
        ExpressionSnapshot::new(
            arousal,
            blue_axis,
            motion_vibrato_intensity,
            tremolo_intensity,
        )
        .map_err(export_domain_error)
    }

    pub fn realtime_expression_snapshot(&self) -> Result<ExpressionSnapshotDto, ApiError> {
        self.realtime_expression_domain().map(Into::into)
    }

    pub fn realtime_tuning_snapshot(&self) -> Result<DtTuningDto, ApiError> {
        let period_cents = self
            .inner
            .tuning_period_cents()
            .map_err(ApiError::from)?;
        let generator_cents = self
            .inner
            .tuning_generator_cents()
            .map_err(ApiError::from)?;
        let reference_tone_hz = self
            .inner
            .tuning_reference_tone()
            .map_err(ApiError::from)?;
        let tone_diamond_x = self.inner.tone_diamond_x().map_err(ApiError::from)?;
        let tone_diamond_y = self.inner.tone_diamond_y().map_err(ApiError::from)?;
        DtTuning::new(
            f64::from(period_cents),
            f64::from(generator_cents),
            f64::from(reference_tone_hz),
            tone_diamond_x,
            tone_diamond_y,
        )
        .map(Into::into)
        .map_err(|error| export_domain_error(error.into()))
    }

    pub fn realtime_note_on_2032(
        &mut self,
        note: u16,
        velocity: f32,
        sequence: u64,
        voice_token: u64,
        snapshot_revision: u64,
    ) -> Result<ExportEventDto, ApiError> {
        let voice_id = note_start_voice(voice_token, velocity)?;
        let expression = self.realtime_expression_domain()?;
        let output = self
            .inner
            .note_on_2032_with_sounding_pitch(note, velocity)
            .map_err(ApiError::from)?;
        note_start_record(
            sequence,
            voice_id,
            ExportLatticePoint::new(output.trace.j as i32, output.trace.k as i32),
            output.f0_hz,
            velocity,
            expression,
            snapshot_revision,
        )
    }

    pub fn realtime_note_off_2032(
        &mut self,
        note: u16,
        sequence: u64,
        voice_token: u64,
        snapshot_revision: u64,
    ) -> Result<ExportEventDto, ApiError> {
        let voice_id =
            VoiceId::new(voice_token).ok_or_else(|| error::api_error!(RealtimeVoiceTokenZero, "voice token must be nonzero"))?;
        self.inner.note_off_2032(note).map_err(ApiError::from)?;
        let event = ExportEvent::note_end(sequence, voice_id, snapshot_revision);
        Ok((&event).into())
    }

    pub fn note_off_2032_auto(&mut self, note: u16) -> Result<Dtf0OutputDto, ApiError> {
        self.inner
            .note_off_2032(note)
            .map(Into::into)
            .map_err(ApiError::from)
    }

    pub fn all_off(&mut self) {
        self.inner.all_off();
    }

    pub fn render_stereo(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.inner.render(left, right);
    }

    pub fn render_stereo_with_input(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        self.inner.render_with_input(input, left, right);
    }

    // --- host-addressable opaque voices ---
    //
    // Thin projection of the kernel's host-voice surface (`API-002`): the
    // caller supplies a 32-bit voice identifier of its own choosing
    // and the kernel owns identity, lattice metadata, pitch
    // composition and the deterministic steal disposition. Every call is
    // allocation-free after construction (kernel receipt:
    // `melo-sound/tests/host_voices.rs`).

    /// Start host voice `id` at the host's exact `base_hz` with optional
    /// lattice identity; see [`HostVoiceStartDto`] / [`HostVoiceErrorDto`].
    pub fn host_voice_start(
        &mut self,
        id: u32,
        base_hz: f32,
        velocity: f32,
        lattice: Option<HostVoiceLatticeDto>,
    ) -> Result<HostVoiceStartDto, HostVoiceErrorDto> {
        self.inner
            .host_voice_start(id, base_hz, velocity, lattice.map(Into::into))
            .map(Into::into)
            .map_err(Into::into)
    }

    /// Release (note off) host voice `id`; its tail keeps sounding.
    pub fn host_voice_release(&mut self, id: u32) -> Result<(), HostVoiceErrorDto> {
        self.inner.host_voice_release(id).map_err(Into::into)
    }

    /// Per-note tuning expression for host voice `id` (absolute cents),
    /// retuning the held voice in place without restriking.
    pub fn host_voice_set_expression_cents(
        &mut self,
        id: u32,
        cents: f32,
    ) -> Result<(), HostVoiceErrorDto> {
        self.inner
            .host_voice_set_expression_cents(id, cents)
            .map_err(Into::into)
    }

    /// Attach or replace the lattice identity of host voice `id`.
    pub fn host_voice_set_lattice(
        &mut self,
        id: u32,
        lattice: HostVoiceLatticeDto,
    ) -> Result<(), HostVoiceErrorDto> {
        self.inner
            .host_voice_set_lattice(id, lattice.into())
            .map_err(Into::into)
    }

    /// Query host voice `id` (held or releasing).
    pub fn host_voice(&self, id: u32) -> Option<HostVoiceInfoDto> {
        self.inner.host_voice(id).map(|v| HostVoiceInfoDto {
            id: v.id,
            base_hz: v.base_hz,
            sounding_hz: v.sounding_hz,
            lattice: v.lattice.map(Into::into),
            expression_cents: v.expression_cents,
            releasing: v.releasing,
            age: v.age,
        })
    }

    /// Number of host voices currently reserved (held or releasing).
    pub fn host_voice_count(&self) -> usize {
        self.inner.host_voice_count()
    }

    /// Release every host voice (tails keep sounding).
    pub fn host_voices_release_all(&mut self) {
        self.inner.host_voices_release_all();
    }

    /// Hard reset: drop every voice immediately (panic / reset path).
    pub fn all_voices_reset(&mut self) {
        self.inner.all_voices_reset();
    }

    /// A self-contained copy of this engine's instrument catalog for callers
    /// that prepare instrument switches off the audio thread (plug-ins):
    /// take it once before the audio thread owns the engine, then
    /// [`InstrumentCatalog::prepare`] on any thread and
    /// [`Self::adopt_prepared_instrument`] on the audio thread.
    pub fn instrument_catalog(&self) -> InstrumentCatalog {
        let (sounds, bodies) = self.inner.catalog();
        InstrumentCatalog {
            sounds,
            bodies: bodies.into_iter().map(|b| (b.name.clone(), b)).collect(),
        }
    }

    /// Adopt an instrument prepared off the audio thread (allocation-free:
    /// swaps the prepared MeloPresto Sound in and the previous live sound out into
    /// `prepared`, which the caller drops off the audio thread). Mirrors
    /// [`Self::set_instrument`]'s resets; held voices keep sounding.
    /// Refuses, changing nothing, a prepared sound that names a temperament
    /// (`sound.temperament.unknown`) or a body (`sound.body.unknown`) this
    /// component's library lacks; only a refusal asks for memory.
    pub fn adopt_prepared_instrument(&mut self, prepared: &mut PreparedInstrument) -> Result<(), ApiError> {
        self.inner
            .adopt_prepared_instrument(&mut prepared.inner)
            .map_err(ApiError::from)
    }
}

/// An owned copy of the instrument catalog (sounds + bodies) that prepares
/// instrument switches off the audio thread. `Send + Sync`; allocation-
/// bearing by design (never used on the audio thread).
pub struct InstrumentCatalog {
    sounds: Vec<MeloSound>,
    bodies: HashMap<String, melo_sound::Body>,
}

impl InstrumentCatalog {
    /// Instrument names in the engine's `instruments()` order.
    pub fn names(&self) -> Vec<String> {
        self.sounds.iter().map(|s| s.meta.name.clone()).collect()
    }

    /// Number of instruments.
    pub fn len(&self) -> usize {
        self.sounds.len()
    }

    /// True when the catalog holds no instrument.
    pub fn is_empty(&self) -> bool {
        self.sounds.is_empty()
    }

    /// The temperament name of the instrument called `name` (a Kernel fact
    /// projected from the MeloPresto Sound's `tuning.temperament`).
    pub fn temperament(&self, name: &str) -> Option<&str> {
        self.sounds
            .iter()
            .find(|s| s.meta.name == name)
            .map(|s| s.tuning.temperament.as_str())
    }

    /// Tone Diamond point stored by the named MeloPresto Sound. Adoption surfaces
    /// use this Kernel-owned value when migrating host state that predates
    /// explicit Tone Diamond parameters (API-001, API-002).
    pub fn tone_diamond(&self, name: &str) -> Option<ToneDiamondDto> {
        self.sounds
            .iter()
            .find(|s| s.meta.name == name)
            .map(|s| s.tuning.tone_diamond.into())
    }

    /// Keep only the instruments whose `tuning.temperament` is `temperament`
    /// (ASCII case-insensitive), in their order. A caller that offers the
    /// instruments of one temperament gets them from the catalog this way,
    /// without reading any sound's temperament itself.
    pub fn retain_temperament(&mut self, temperament: &str) {
        self.sounds
            .retain(|s| s.tuning.temperament.eq_ignore_ascii_case(temperament));
    }

    /// Prepare the instrument called `name` (allocates; any non-audio
    /// thread). `None` when the catalog has no instrument of that name; a
    /// refusal (`sound.body.unknown`) when the catalog lacks the body the
    /// sound names.
    pub fn prepare(&self, name: &str) -> Option<Result<PreparedInstrument, ApiError>> {
        let sound = self.sounds.iter().find(|s| s.meta.name == name)?;
        Some(self.prepare_sound(sound))
    }

    /// Prepare the instrument at `index` in `names()` order, as
    /// [`Self::prepare`].
    pub fn prepare_index(&self, index: usize) -> Option<Result<PreparedInstrument, ApiError>> {
        Some(self.prepare_sound(self.sounds.get(index)?))
    }

    fn prepare_sound(&self, sound: &MeloSound) -> Result<PreparedInstrument, ApiError> {
        let body = self.bodies.get(&sound.body.model);
        Ok(PreparedInstrument {
            inner: melo_sound::prepare_instrument(sound, body)?,
        })
    }
}

/// An instrument switch prepared off the audio thread (see
/// [`InstrumentCatalog::prepare`] and [`ModalEngine::adopt_prepared_instrument`]).
pub struct PreparedInstrument {
    inner: melo_sound::PreparedInstrument,
}

impl PreparedInstrument {
    /// The prepared instrument's name (after adoption: the previous sound's).
    pub fn name(&self) -> &str {
        self.inner.name()
    }
}

// ---------------------------------------------------------------------------
// Host-voice DTOs (API-owned mirrors of the kernel's host-voice surface;
// no kernel type appears in a public signature — API-004).
// ---------------------------------------------------------------------------

/// A host voice's lattice identity `(nPer, nGen)`, Re = `(0, 0)` — the
/// MeloPresto Staff / `note_sounding_pitch` convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostVoiceLatticeDto {
    pub nPer: i32,
    pub nGen: i32,
}

impl From<HostVoiceLatticeDto> for KernelHostVoiceLattice {
    fn from(l: HostVoiceLatticeDto) -> Self {
        Self {
            n_per: l.nPer,
            n_gen: l.nGen,
        }
    }
}

impl From<KernelHostVoiceLattice> for HostVoiceLatticeDto {
    fn from(l: KernelHostVoiceLattice) -> Self {
        Self {
            nPer: l.n_per,
            nGen: l.n_gen,
        }
    }
}

/// How a host voice found room: a free slot, or a deterministic steal (an
/// already-releasing voice first, else the oldest); the payload is the
/// stolen host voice's id when the stolen voice was a host voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostVoiceStartDto {
    Started,
    StoleReleasing(Option<u32>),
    StoleOldest(Option<u32>),
}

impl From<KernelHostVoiceStart> for HostVoiceStartDto {
    fn from(v: KernelHostVoiceStart) -> Self {
        match v {
            KernelHostVoiceStart::Started => Self::Started,
            KernelHostVoiceStart::StoleReleasing(id) => Self::StoleReleasing(id),
            KernelHostVoiceStart::StoleOldest(id) => Self::StoleOldest(id),
        }
    }
}

/// Why a host-voice operation was refused (plain values; no allocation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostVoiceErrorDto {
    NoInstrument,
    DuplicateActive(u32),
    NotFound(u32),
    InvalidFrequency,
    InvalidVelocity,
    InvalidCents,
    LatticeOutOfScope,
}

impl From<KernelHostVoiceError> for HostVoiceErrorDto {
    fn from(e: KernelHostVoiceError) -> Self {
        match e {
            KernelHostVoiceError::NoInstrument => Self::NoInstrument,
            KernelHostVoiceError::DuplicateActive(id) => Self::DuplicateActive(id),
            KernelHostVoiceError::NotFound(id) => Self::NotFound(id),
            KernelHostVoiceError::InvalidFrequency => Self::InvalidFrequency,
            KernelHostVoiceError::InvalidVelocity => Self::InvalidVelocity,
            KernelHostVoiceError::InvalidCents => Self::InvalidCents,
            KernelHostVoiceError::LatticeOutOfScope => Self::LatticeOutOfScope,
        }
    }
}

/// A snapshot of one host voice.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct HostVoiceInfoDto {
    pub id: u32,
    pub base_hz: f32,
    pub sounding_hz: f32,
    pub lattice: Option<HostVoiceLatticeDto>,
    pub expression_cents: f32,
    pub releasing: bool,
    pub age: u64,
}

pub fn melo_staff_note_retuning_cents(from_json: &str, to_json: &str, n_per: i32, n_gen: i32) -> Result<f64, ApiError> {
    let from = melo_staff_parse_state(from_json)?;
    melo_staff_parse_state(to_json)?.note_retuning_cents(&from, n_per, n_gen, crate::native_tuning::syntonic_ji_map()?).map_err(melo_staff_error)
}

// ---------------------------------------------------------------------------
// MeloPresto Staff v1 — serialization front door over the `melo-staff` Kernel owner.
//
// JSON-in/JSON-out like the other `_json` seams (`API-002`: call the Kernel,
// never duplicate it), so no Kernel type appears in a public signature and
// bindings (`melo-uniffi`, `melo-wasm`) transport plain strings. The payload
// schema is the Kernel's own serde form of `MeloStaffStateV2`,
// `GeneratorTuningTrajectoryV1`, and their derived outputs.
// ---------------------------------------------------------------------------

struct ParsedStaffState {
    state: melo_staff::MeloStaffStateV2,
    request: melo_staff::StaffRequestV3,
}

impl std::ops::Deref for ParsedStaffState {
    type Target = melo_staff::MeloStaffStateV2;
    fn deref(&self) -> &Self::Target { &self.state }
}

impl std::ops::DerefMut for ParsedStaffState {
    fn deref_mut(&mut self) -> &mut Self::Target { &mut self.state }
}

impl ParsedStaffState {
    /// The staff request that states the edited state: the parsed request
    /// with the state's configuration. The Reference Pitch is not part of the
    /// configuration, so an edit that changed it is refused.
    fn edited_request(&self) -> Result<melo_staff::StaffRequestV3, ApiError> {
        let original = self.request.resolve().map_err(melo_staff_error)?;
        if original.reference != self.state.reference {
            return Err(api_error!(StaffReferenceNotAssignable,
                "An effective reference cannot be assigned. Edit the canonical initial reference or a relative key event."));
        }
        let mut request = self.request.clone();
        request.replace_configuration(&self.state).map_err(melo_staff_error)?;
        Ok(request)
    }
}

mod error_staff;
use crate::error::{api_error, json_reply_unwritable};

fn melo_staff_parse_state(state_json: &str) -> Result<ParsedStaffState, ApiError> {
    let request: melo_staff::StaffRequestV3 = error_staff::read_staff_json(
        state_json,
        ApiErrorCode::StaffRequestUnreadable,
        "A staff request needs a spelled initial reference and its relative key changes: ",
    )?;
    let state = request.resolve().map_err(melo_staff_error)?;
    Ok(ParsedStaffState { state, request })
}

fn melo_staff_error(error: melo_staff::MeloStaffError) -> ApiError {
    ApiError::from(error)
}

/// Validate a disposable canonical staff request against the Kernel authorities.
pub fn melo_staff_state_v1_validate_json(state_json: &str) -> Result<(), ApiError> {
    melo_staff_parse_state(state_json)?
        .validate()
        .map_err(melo_staff_error)
}

/// Derived tuning-responsive staff lines (Do-relative), as JSON.
pub fn melo_staff_state_v1_staff_lines_json(state_json: &str) -> Result<String, ApiError> {
    let lines = melo_staff_parse_state(state_json)?
        .staff_lines()
        .map_err(melo_staff_error)?;
    to_json(&lines)
}

/// The canonical staff glyphs as data: each glyph's outline in numbers on
/// the 1000-unit design grid, its fill and pen width, its anchor and its
/// height in design units and in staff cents; and the staff-scale metrics.
/// The reply holds no drawing markup and no sentence.
pub fn melo_staff_glyph_rendering_v1_json() -> Result<String, ApiError> {
    to_json(&serde_json::json!({
        "schema":"melo.glyph-rendering.v1",
        "glyphs":melo_staff::glyphs::rendering_glyphs(),
        "dot_height_cents":melo_staff::glyphs::SCALE_DOT_HEIGHT_CENTS,
        "do_pen_cents":melo_staff::glyphs::do_line_pen_cents(),
        "sharp_ring_shift_cents":melo_staff::glyphs::tonic_ring_shift_cents(true,false),
        "flat_ring_shift_cents":melo_staff::glyphs::tonic_ring_shift_cents(false,true)
    }))
}

/// Derived scale-dot stacks (complete members, front order ascending
/// `|nGen|`), as JSON.
pub fn melo_staff_state_v1_scale_dots_json(state_json: &str) -> Result<String, ApiError> {
    let stacks = melo_staff_parse_state(state_json)?
        .scale_dots()
        .map_err(melo_staff_error)?;
    to_json(&stacks)
}

/// Derived Do-relative placement of one note, as JSON.
pub fn melo_staff_state_v1_note_placement_json(
    state_json: &str,
    nPer: i32,
    nGen: i32,
) -> Result<String, ApiError> {
    let placement = melo_staff_parse_state(state_json)?
        .note_placement(nPer, nGen)
        .map_err(melo_staff_error)?;
    to_json(&placement)
}

/// Kernel-owned standard-MusicXML fallback pitch for one note, as JSON,
/// including whether the Re0-to-D4 anchor was inferred.
pub fn melo_staff_state_v1_fallback_pitch_json(
    state_json: &str,
    nPer: i32,
    nGen: i32,
) -> Result<String, ApiError> {
    let fallback = melo_staff_parse_state(state_json)?
        .standard_fallback_pitch(nPer, nGen)
        .map_err(melo_staff_error)?;
    to_json(&fallback)
}

/// Semantic notehead class for a generator coordinate, as the serialized
/// class token (e.g. `"triangle-vertex-up"`).
pub fn melo_staff_state_v1_notehead_class(nGen: i32) -> Result<String, ApiError> {
    let class = melo_staff::notehead_class_for_nGen(nGen).map_err(melo_staff_error)?;
    let token = to_json(&class)?;
    Ok(token.trim_matches('"').to_string())
}


/// Estimate tonic ambit for a twelve-equal melody given chromatic key numbers.
pub fn key_number_tonic_ambit_json(keys: &[i32], tonic_key: i32) -> Result<String, ApiError> {
    to_json(&melo_staff::key_number_tonic_ambit(keys, tonic_key).map_err(melo_staff_error)?)
}

/// Estimate the melody's tonic ambit for a work or section. A tonic-centered
/// melody reaches substantially to both sides of a tonic, possibly unevenly.
/// Every other melody is tonic-bounded. Neither category restricts its span.
pub fn melo_staff_state_v1_tonic_ambit_json(
    state_json: &str,
    melody_json: &str,
) -> Result<String, ApiError> {
    let melody: melo_staff::MelodyV1 = serde_json::from_str(melody_json)
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffMelodyUnreadable, "invalid MeloPresto Staff melody: ", &error))?;
    let extent = melo_staff_parse_state(state_json)?
        .tonic_ambit(&melody)
        .map_err(melo_staff_error)?;
    to_json(&extent)
}

/// Derive one songwide tonic-ambit token from chronological tonal spans.
pub fn melo_staff_songwide_tonic_ambit_v1_json(spans_json: &str) -> Result<String, ApiError> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SpanInput {
        state: serde_json::Value,
        duration: u64,
        melody: melo_staff::MelodyV1,
    }
    let inputs: Vec<SpanInput> = serde_json::from_str(spans_json)
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffMelodySpansUnreadable, "invalid melody spans: ", &error))?;
    let spans = inputs.into_iter().map(|input| Ok(melo_staff::MelodySpanV1 {
        state: melo_staff_parse_state(&input.state.to_string())?.state,
        duration: input.duration, melody: input.melody,
    })).collect::<Result<Vec<_>, ApiError>>()?;
    to_json(&melo_staff::songwide_tonic_ambit(&spans).map_err(melo_staff_error)?)
}

/// Full note names for actual scale-dot occurrences in a closed displayed
/// span (cents above extent.lower, including the caller's ink allowance).
/// Every member carries nPer/nGen, canonical class name, and localized full
/// label. Consumers must not repeat this response across further octaves.
pub fn melo_staff_state_v1_scale_dot_labels_json(
    state_json: &str, pack_id: &str, lower_cents: f64, upper_cents: f64,
) -> Result<String, ApiError> {
    melo_notation_labels::builtin_pack(pack_id)?;
    let stacks = melo_staff_parse_state(state_json)?
        .scale_dot_occurrences(lower_cents, upper_cents)
        .map_err(melo_staff_error)?;
    let mut labeled = Vec::new();
    for stack in stacks {
        let mut members = Vec::new();
        for note in stack.members {
            let name = canonical_note_class_name(note.nGen)?;
            let label = note_name_display_label(note.nPer, note.nGen, pack_id)?;
            members.push(serde_json::json!({ "nPer": note.nPer, "nGen": note.nGen, "name": name, "label": label }));
        }
        labeled.push(serde_json::json!({ "cents": stack.cents, "members": members }));
    }
    to_json(&labeled)
}

/// The staff's valid generator range in cents — the diatonic Valid
/// Tuning Range the Kernel gates staff behavior by. A tuning control
/// derives its bounds from this and never hardcodes them.
pub fn melo_staff_generator_range_v1_json() -> String {
    let (min, max) = melo_staff::DIATONIC_GENERATOR_RANGE_V1;
    format!(r#"{{"min_cents":{min},"max_cents":{max}}}"#)
}

/// The staff's three tuning numbers from the validated state: generator and
/// period widths in cents, and the Reference Pitch frequency in hertz. A
/// tuning label, any width-derived drawing, and any codec that carries the
/// tuning read these through the Kernel; a caller's own parse of the state
/// JSON is not a musical fact (`API-002`).
pub fn melo_staff_state_v1_staff_metrics_json(state_json: &str) -> Result<String, ApiError> {
    let state = melo_staff_parse_state(state_json)?;
    state.validate().map_err(melo_staff_error)?;
    Ok(format!(
        r#"{{"generator_cents":{},"period_cents":{},"reference_frequency_hz":{}}}"#,
        state.generator_cents,
        state.period_cents,
        state.reference_frequency_hz()
    ))
}

/// The nearest realizable lattice pitch to a target cents height, with
/// tie-break per the owner rulings; carries the compatibility pitch.
pub fn melo_staff_state_v1_nearest_pitch_json(
    state_json: &str,
    target_cents: f64,
    current_json: &str,
    notehead_json: &str,
) -> Result<String, ApiError> {
    let current: Option<melo_staff::MelodyNoteV1> =
        if current_json.trim().is_empty() || current_json.trim() == "null" {
            None
        } else {
            Some(
                serde_json::from_str(current_json)
                    .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffCurrentNoteUnreadable, "invalid current note: ", &error))?,
            )
        };
    let notehead: Option<melo_staff::NoteheadClassV1> = serde_json::from_str(notehead_json)
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffNoteheadClassUnreadable, "invalid notehead class: ", &error))?;
    let hit = melo_staff_parse_state(state_json)?
        .nearest_lattice_pitch_with_notehead(target_cents, current, notehead)
        .map_err(melo_staff_error)?;
    to_json(&hit)
}

/// The Kernel-owned staff frame for a melody and its DECLARED
/// tonic-ambit token (derived at authoring, saved, consumed here), as
/// JSON — whole and partial stave segments per the owner's
/// partial-staves ruling.
pub fn melo_staff_state_v1_frame_json(
    state_json: &str,
    melody_json: &str,
    declared_extent_token: &str,
) -> Result<String, ApiError> {
    let melody: melo_staff::MelodyV1 = serde_json::from_str(melody_json)
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffMelodyUnreadable, "invalid MeloPresto Staff melody: ", &error))?;
    let extent: melo_staff::TonicAmbitV1 =
        serde_json::from_str(&format!("\"{declared_extent_token}\""))
            .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffTonicAmbitTokenUnreadable, "invalid tonic-ambit token: ", &error))?;
    let frame = melo_staff_parse_state(state_json)?
        .frame_for_melody(&melody, extent)
        .map_err(melo_staff_error)?;
    to_json(&frame)
}

/// Derive an unbanded frame through the additive `FrameOptionsV1` contract.
/// `ratio_extent` opts into a deliberately trimmed frame whose endpoints are
/// fixed canonical ratio-lines; absent preserves the established
/// melody-derived frame byte for byte.
pub fn melo_staff_state_v1_frame_with_options_json(
    state_json: &str,
    melody_json: &str,
    declared_extent_token: &str,
    options_json: &str,
) -> Result<String, ApiError> {
    let melody: melo_staff::MelodyV1 = serde_json::from_str(melody_json)
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffMelodyUnreadable, "invalid MeloPresto Staff melody: ", &error))?;
    let extent: melo_staff::TonicAmbitV1 =
        serde_json::from_str(&format!("\"{declared_extent_token}\""))
            .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffTonicAmbitTokenUnreadable, "invalid tonic-ambit token: ", &error))?;
    let options: melo_staff::FrameOptionsV1 = serde_json::from_str(options_json)
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffFrameOptionsUnreadable, "invalid MeloPresto Staff frame options: ", &error))?;
    let state = melo_staff_parse_state(state_json)?;
    let frame = state
        .frame_for_melody_with_options(&melody, extent, &options)
        .map_err(melo_staff_error)?;
    to_json(&frame)
}

/// Align section coverage on the Kernel's anchored Do-line: the Do row keeps one vertical position across sections while its pitch follows each state (API-002).
pub fn melo_staff_align_section_frames_json(
    state_json: &str,
    sections_json: &str,
    preserve_gaps: bool,
) -> Result<String, ApiError> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct SectionInput {
        state: serde_json::Value,
        segments: Vec<melo_staff::StaveSegmentV1>,
    }
    let inputs: Vec<SectionInput> = serde_json::from_str(sections_json)
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffSectionFramesUnreadable, "invalid section frames: ", &error))?;
    let sections = inputs.into_iter().map(|input| Ok(melo_staff::FrameAlignmentSectionV1 {
        state: melo_staff_parse_state(&input.state.to_string())?.state,
        segments: input.segments,
    })).collect::<Result<Vec<_>, ApiError>>()?;
    let aligned = melo_staff_parse_state(state_json)?
        .align_section_frames(&sections, preserve_gaps)
        .map_err(melo_staff_error)?;
    to_json(&aligned)
}

/// Milestone 8 (octave-band elision): the Kernel-owned BANDED frame for a
/// melody and its declared tonic-ambit token, as JSON — ordered bands,
/// each with segments, bounds, period indices, and its own current-key
/// label, plus the omitted-period count. `options_json` is a
/// `FrameOptionsV1` object (`{"elide_empty_periods":true,
/// "min_band_periods":1}`; a missing field takes its default). With
/// `elide_empty_periods` false the single band is exactly the unbanded
/// frame; the unbanded op (`melo_staff_state_v1_frame_json`) is untouched.
/// Milestone 8: validate a `FrameOptionsV1` JSON object without deriving
/// anything (the bridge checks the option shape even on the unbanded path,
/// so a malformed request never silently degrades to today's frame).
pub fn melo_staff_frame_options_v1_validate_json(options_json: &str) -> Result<(), ApiError> {
    serde_json::from_str::<melo_staff::FrameOptionsV1>(options_json)
        .map(|_| ())
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffFrameOptionsUnreadable, "invalid MeloPresto Staff frame options: ", &error))
}

pub fn melo_staff_state_v1_frame_bands_json(
    state_json: &str,
    melody_json: &str,
    declared_extent_token: &str,
    options_json: &str,
) -> Result<String, ApiError> {
    let melody: melo_staff::MelodyV1 = serde_json::from_str(melody_json)
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffMelodyUnreadable, "invalid MeloPresto Staff melody: ", &error))?;
    let extent: melo_staff::TonicAmbitV1 =
        serde_json::from_str(&format!("\"{declared_extent_token}\""))
            .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffTonicAmbitTokenUnreadable, "invalid tonic-ambit token: ", &error))?;
    let options: melo_staff::FrameOptionsV1 = serde_json::from_str(options_json)
        .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffFrameOptionsUnreadable, "invalid MeloPresto Staff frame options: ", &error))?;
    let bands = melo_staff_parse_state(state_json)?
        .frame_for_melody_banded(&melody, extent, options)
        .map_err(melo_staff_error)?;
    to_json(&bands)
}

/// Milestone 5: the change-arrow connector glyph's construction parameters
/// (Kernel-owned; a renderer draws the shaft between the model's endpoints
/// and this head at the `to` end, never with its own constants).
pub fn melo_staff_connector_glyph_v1_json() -> Result<String, ApiError> {
    use melo_staff::glyphs::ConnectorGlyphId;
    let head = ConnectorGlyphId::ChangeArrowHead;
    let value = serde_json::json!({
        "schema": "melo.connector-glyph.v1",
        "slug": head.slug(),
        "pen_cents": head.pen_cents(),
        "head_height_cents": head.head_height_cents(),
        "head_half_width_cents": head.head_half_width_cents(),
    });
    to_json(&value)
}

/// The explicit initial reference for a newly authored composition: the
/// universal default `melo_defaults::NEW_STAFF_REFERENCE_PITCH`, Re0 = D4.
pub fn melo_staff_default_reference_timeline_v1_json() -> Result<String, ApiError> {
    let pitch = melo_defaults::NEW_STAFF_REFERENCE_PITCH;
    to_json(&melo_staff::ReferenceTimeline::new(
        melo_staff::SpelledPitch::new(pitch.step, pitch.alter, pitch.octave).map_err(melo_staff_error)?,
    ))
}

/// A conventional pitch name read from JSON: JSON that is not a pitch name's
/// three fields is `staff.spelled_pitch.unreadable`; fields that name no pitch
/// are refused for their own reason, with the field `path` empty.
fn spelled_pitch_from_json(text: &str) -> Result<melo_staff::SpelledPitch, ApiError> {
    error_staff::read_staff_json(text, ApiErrorCode::StaffSpelledPitchUnreadable, "")
}

/// The lattice displacement from one conventional pitch name to another.
///
/// A conventional pitch name is a letter, an alteration and an octave, such as
/// B♭4, written `{"step":"B","alter":-1,"octave":4}`: the shape of the
/// `initial` that `melo_staff_default_reference_timeline_v1_json` writes and of
/// the `new_staff_reference_pitch` in `universal_defaults_json`. The reply is
/// `{"nPer":…,"nGen":…}`, the whole periods and generators from `from` to `to`:
/// C4 to G4 is `{"nPer":0,"nGen":1}`; C4 to D4 is `{"nPer":-1,"nGen":2}`.
/// No playability limit applies (no key-number range, no note-class range); a
/// name is refused only when it is not a pitch name (a letter A to G, at most
/// a double alteration, an octave whose pitch has a finite frequency).
pub fn spelled_pitch_displacement_json(from_pitch_json: &str, to_pitch_json: &str) -> Result<String, ApiError> {
    let from = spelled_pitch_from_json(from_pitch_json)?;
    let to = spelled_pitch_from_json(to_pitch_json)?;
    to_json(&from.displacement_to(to).map_err(melo_staff_error)?)
}

/// The conventional pitch name at a lattice displacement from another.
///
/// `from_pitch_json` is a conventional pitch name in the shape that
/// `spelled_pitch_displacement_json` reads; `n_per` and `n_gen` are the whole
/// periods and generators to go from it. The reply is the pitch name there,
/// `{"step":…,"alter":…,"octave":…}`: zero periods and one generator from C4 is
/// G4. No playability limit applies; the displacement is refused only when no
/// pitch name spells its end (more than a double alteration, or an octave
/// whose pitch has no finite frequency).
pub fn spelled_pitch_at_displacement_json(from_pitch_json: &str, n_per: i32, n_gen: i32) -> Result<String, ApiError> {
    let from = spelled_pitch_from_json(from_pitch_json)?;
    let (period, generator) = from.lattice_from_a4();
    to_json(&melo_staff::SpelledPitch::from_lattice_from_a4((period + i64::from(n_per), generator + i64::from(n_gen)))
        .map_err(melo_staff_error)?)
}

/// Reference-free default for a newly authored empty staff. The composition
/// must supply its own canonical root before requesting engraving or playback.
pub fn melo_staff_default_configuration_v3_json() -> Result<String, ApiError> {
    let mut configuration = melo_staff::StaffConfigurationV3::standard_diatonic(0).map_err(melo_staff_error)?;
    let tonic_ambit: melo_staff::TonicAmbitV1 =
        serde_json::from_str(&format!("\"{}\"", melo_defaults::NEW_STAFF_TONIC_AMBIT))
            .map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffTonicAmbitTokenUnreadable, "invalid tonic-ambit token: ", &error))?;
    configuration.tonic_ambit = Some(tonic_ambit);
    to_json(&configuration)
}

/// Validate canonical persistence inputs and assemble a disposable request.
pub fn melo_staff_request_v3_json(configurations_json: &str, timeline_json: &str, at_json: &str) -> Result<String, ApiError> {
    let configurations: Vec<melo_staff::StaffConfigurationAt> = error_staff::read_staff_json(configurations_json, ApiErrorCode::StaffConfigurationsUnreadable, "")?;
    let timeline: melo_staff::ReferenceTimeline = error_staff::read_staff_json(timeline_json, ApiErrorCode::StaffReferenceTimelineUnreadable, "")?;
    let at: melo_staff::ScoreTime = error_staff::read_staff_json(at_json, ApiErrorCode::StaffScoreTimeUnreadable, "")?;
    to_json(&melo_staff::StaffRequestV3::from_timeline(&configurations, timeline, at).map_err(melo_staff_error)?)
}

/// Assemble exact-time continuous tuning through the same canonical request.
pub fn melo_staff_request_at_v3_json(state_json: &str, curves_json: &str, at_json: &str) -> Result<String, ApiError> {
    let mut request: melo_staff::StaffRequestV3 = error_staff::read_staff_json(state_json, ApiErrorCode::StaffRequestUnreadable, "")?;
    request.resolve().map_err(melo_staff_error)?;
    request.at = error_staff::read_staff_json(at_json, ApiErrorCode::StaffScoreTimeUnreadable, "")?;
    let curves: Vec<melo_staff::ContinuousTuningSegment> = error_staff::read_staff_json(curves_json, ApiErrorCode::StaffTuningCurvesUnreadable, "")?;
    to_json(&request.with_trajectories(curves).map_err(melo_staff_error)?)
}

/// Assemble exact-time continuous tuning through the same canonical request.
pub fn melo_staff_request_with_trajectories_v3_json(configurations_json: &str, timeline_json: &str, curves_json: &str, at_json: &str) -> Result<String, ApiError> {
    let request: melo_staff::StaffRequestV3 = serde_json::from_str(&melo_staff_request_v3_json(configurations_json, timeline_json, at_json)?).map_err(json_reply_unwritable)?;
    let curves: Vec<melo_staff::ContinuousTuningSegment> = error_staff::read_staff_json(curves_json, ApiErrorCode::StaffTuningCurvesUnreadable, "")?;
    to_json(&request.with_trajectories(curves).map_err(melo_staff_error)?)
}

/// Whether two disposable staff requests are the same request. Both inputs
/// are typed and resolved; whitespace and object order are not musical
/// differences. A request that cannot be read or resolved is an error. What a
/// caller does when the two differ (refuse to save, rebuild, warn) and the
/// sentence a person reads are the caller's (`KERN-003`, `KERN-012`).
pub fn melo_staff_same_context_v3(request_json: &str, expected_json: &str) -> Result<bool, ApiError> {
    let request: melo_staff::StaffRequestV3 = error_staff::read_staff_json(request_json, ApiErrorCode::StaffRequestUnreadable, "")?;
    let expected: melo_staff::StaffRequestV3 = error_staff::read_staff_json(expected_json, ApiErrorCode::StaffRequestUnreadable, "")?;
    request.resolve().map_err(melo_staff_error)?;
    expected.resolve().map_err(melo_staff_error)?;
    Ok(request == expected)
}

/// Strip all disposable context before persisting a staff configuration.
/// A state that carries a reference is refused.
pub fn melo_staff_stored_configuration_v3_json(configuration_json: &str) -> Result<String, ApiError> {
    let configuration: melo_staff::StaffConfigurationV3 = serde_json::from_str(configuration_json)
        .map_err(|error| {
            error_staff::staff_json_unreadable(
                ApiErrorCode::StaffConfigurationUnreadable,
                "A native staff must store a reference-free melostaff-v3 configuration, not a disposable request or absolute reference: ",
                &error,
            )
        })?;
    configuration.validate().map_err(melo_staff_error)?;
    to_json(&configuration)
}

/// Extract a stored configuration from a validated disposable request. A
/// stored configuration alone is read by
/// [`melo_staff_stored_configuration_v3_json`].
pub fn melo_staff_configuration_v3_json(request_json: &str) -> Result<String, ApiError> {
    let request: melo_staff::StaffRequestV3 = error_staff::read_staff_json(request_json, ApiErrorCode::StaffRequestUnreadable, "")?;
    request.resolve().map_err(melo_staff_error)?;
    to_json(&request.configuration)
}

/// Prepare the separate relative modulation operation at an exact score time.
/// A zero vector removes that event. Absolute destination fields are rejected.
/// A key change has no default interval: where `expression` is left out and no
/// key change exists at that time, the reply's `expression` and `interval` are
/// null and nothing is prepared. The reply's change indicator is labelled in
/// the note-label pack `pack_id`.
pub fn melo_staff_relative_key_editor_v3_json(
    source_json: &str,
    destination_json: &str,
    at_json: &str,
    expression: Option<&str>,
    pack_id: &str,
) -> Result<String, ApiError> {
    melo_notation_labels::builtin_pack(pack_id)?;
    let mut source: melo_staff::StaffRequestV3 = error_staff::read_staff_json(source_json, ApiErrorCode::StaffRequestUnreadable, "")?;
    let mut destination: melo_staff::StaffRequestV3 = error_staff::read_staff_json(destination_json, ApiErrorCode::StaffRequestUnreadable, "")?;
    let at: melo_staff::ScoreTime = error_staff::read_staff_json(at_json, ApiErrorCode::StaffScoreTimeUnreadable, "")?;
    if source.at >= at {
        return Err(api_error!(StaffKeyChangeNoPrecedingPosition,
            "A relative key change needs a preceding musical position. Edit the staff-header pitch to revise the initial key."));
    }
    destination.at = at;
    source.validate_indicator_destination(&destination).map_err(melo_staff_error)?;
    source.resolve().map_err(melo_staff_error)?;
    destination.resolve().map_err(melo_staff_error)?;
    let existing = destination.reference_timeline.events().iter().find(|event| event.at() == at).map(|event| event.interval());
    let stated = match expression {
        Some(text) => Some(melo_staff::parse_relative_interval(text).map_err(melo_staff_error)?),
        None => existing,
    };
    let Some(interval) = stated else {
        return to_json(&serde_json::json!({
            "schema": "melo.relative-key-editor.v1",
            "expression": null,
            "interval": null,
            "exists": false,
        }));
    };
    let timeline = destination.edited_relative_key(at, interval).map_err(melo_staff_error)?;
    source.reference_timeline = timeline.clone();
    destination.reference_timeline = timeline.clone();
    let source_json = to_json(&source)?;
    let destination_json = to_json(&destination)?;
    let indicator: serde_json::Value = serde_json::from_str(&melo_staff_change_indicator_v1_json(&source_json, &destination_json, pack_id)?).map_err(json_reply_unwritable)?;
    to_json(&serde_json::json!({
        "schema": "melo.relative-key-editor.v1",
        "expression": melo_staff::relative_interval_text(interval),
        "interval": interval,
        "exists": existing.is_some(),
        "reference_timeline": timeline,
        "source_state": source_json,
        "destination_state": destination_json,
        "indicator": indicator,
    }))
}

/// Prepare a relative event from an already validated structural interval.
pub fn melo_staff_relative_key_edit_v3_json(
    request_json: &str,
    at_json: &str,
    interval_json: &str,
) -> Result<String, ApiError> {
    let request: melo_staff::StaffRequestV3 = error_staff::read_staff_json(request_json, ApiErrorCode::StaffRequestUnreadable, "")?;
    let at: melo_staff::ScoreTime = error_staff::read_staff_json(at_json, ApiErrorCode::StaffScoreTimeUnreadable, "")?;
    let interval: melo_staff::LatticeDeltaV1 = serde_json::from_str(interval_json).map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffIntervalVectorUnreadable, "", &error))?;
    let timeline = request.edited_relative_key(at, interval).map_err(melo_staff_error)?;
    to_json(&timeline)
}

/// Milestone 5: the change-indicator model between an old and a new state,
/// as JSON — the Kernel's `ChangeIndicatorV1` (`melo.change-indicator.v1`)
/// with a `label` in the note-label pack `pack_id` on every point (dot
/// members, tonic indicators, arrow endpoints); an unknown pack is refused.
/// `terrain` is painted verbatim.
pub fn melo_staff_change_indicator_v1_json(
    old_state_json: &str,
    new_state_json: &str,
    pack_id: &str,
) -> Result<String, ApiError> {
    melo_notation_labels::builtin_pack(pack_id)?;
    let old = melo_staff_parse_state(old_state_json)?;
    let new = melo_staff_parse_state(new_state_json)?;
    old.request.validate_indicator_destination(&new.request).map_err(melo_staff_error)?;
    let model = old.change_indicator(&new).map_err(melo_staff_error)?;
    let mut value = serde_json::to_value(&model).map_err(json_reply_unwritable)?;
    if let Some(key) = &model.key_change {
        if !(MIN_NGEN..=MAX_NGEN).contains(&key.new_dot.n_gen) {
            let do_label = melo_notation_labels::display_label(CanonicalNoteClassName::Do, pack_id)?;
            let label = format!("{do_label} + ({})", melo_staff::relative_interval_text(key.delta));
            label_interval_endpoint(&mut value, key.new_dot.n_gen, &label);
        }
    }
    label_points(&mut value, pack_id)?;
    to_json(&value)
}

/// An endpoint outside the named classes keeps its full lattice identity and
/// uses the existing interval expression, never a fabricated solfa name.
fn label_interval_endpoint(value: &mut serde_json::Value, endpoint: i32, label: &str) {
    match value {
        serde_json::Value::Object(map) => {
            if map.contains_key("ordinate") && map.get("nGen").and_then(|v| v.as_i64()) == Some(i64::from(endpoint)) {
                map.insert("label".into(), serde_json::Value::String(label.into()));
                map.insert("notehead_token".into(), serde_json::Value::String("conventional".into()));
            }
            for child in map.values_mut() { label_interval_endpoint(child, endpoint, label); }
        }
        serde_json::Value::Array(items) => {
            for child in items { label_interval_endpoint(child, endpoint, label); }
        }
        _ => {}
    }
}

/// Label note positions in the note-label pack `pack_id`. An interval's
/// generator count is a displacement, not a note class, so interval deltas
/// remain unlabelled.
fn label_points(value: &mut serde_json::Value, pack_id: &str) -> Result<(), ApiError> {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(n_gen) = map.get("nGen").and_then(|v| v.as_i64()) {
                if !map.contains_key("label") {
                    let label = note_class_display_label(n_gen as i32, pack_id)?;
                    map.insert("label".to_string(), serde_json::Value::String(label));
                }
            }
            for (field, child) in map.iter_mut() {
                if field != "delta" {
                    label_points(child, pack_id)?;
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                label_points(item, pack_id)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// The Kernel-owned coherent render model for a state, as JSON — class
/// landmarks, VTR-gated JI lines, and tonic position in one snapshot.
pub fn melo_staff_state_v1_render_model_json(state_json: &str) -> Result<String, ApiError> {
    let model = melo_staff_parse_state(state_json)?
        .render_model()
        .map_err(melo_staff_error)?;
    to_json(&model)
}

/// The Kernel-owned Just Intonation staff-line scaffold with VTR-gated
/// visibility for the state's generator, as JSON.
pub fn melo_staff_state_v1_ji_lines_json(state_json: &str) -> Result<String, ApiError> {
    let lines = melo_staff_parse_state(state_json)?
        .ji_lines()
        .map_err(melo_staff_error)?;
    to_json(&lines)
}

/// The Kernel-owned tonic-indicator position: cents above Do for the
/// state's mode-selected (movable) tonic.
pub fn melo_staff_state_v1_tonic_cents_above_do(state_json: &str) -> Result<f64, ApiError> {
    melo_staff_parse_state(state_json)?
        .tonic_cents_above_do()
        .map_err(melo_staff_error)
}

/// Return the Do and current-tonic origins in cents above the stored extent's
/// lower endpoint. Renderers use these offsets to repeat Do-relative terrain
/// inside a staff whose frame may begin on any pitch class.
pub fn melo_staff_state_v1_periodic_origins_json(state_json: &str) -> Result<String, ApiError> {
    let state = melo_staff_parse_state(state_json)?;
    let do_cents = state
        .do_cents_above_extent_lower()
        .map_err(melo_staff_error)?;
    let tonic_cents = state
        .tonic_cents_above_extent_lower()
        .map_err(melo_staff_error)?;
    Ok(format!(
        r#"{{"do_cents_above_extent_lower":{do_cents},"tonic_cents_above_extent_lower":{tonic_cents}}}"#
    ))
}

/// The staff's current-key label as JSON (owner spec 2026-08-17): the
/// tonic's sounding pitch name and conventional octave, e.g. `{"label":"C4",...}`,
/// spelled from the lattice relative to the pinned (or default) Re0.
pub fn melo_staff_state_v1_tonic_pitch_label_json(state_json: &str) -> Result<String, ApiError> {
    let label = melo_staff_parse_state(state_json)?
        .tonic_pitch_label()
        .map_err(melo_staff_error)?;
    to_json(&label)
}

/// The Reference Pitch of a resolved staff state, as the timeline's initial
/// pitch name and the whole periods and generators that the key changes up to
/// the state's time have added to it, e.g.
/// `{"initial":{"step":"D","alter":0,"octave":4},"displacement":{"nPer":-1,"nGen":2}}`.
/// The core states it (`ReferenceProjection::structural_identity`); the
/// displacement is not folded, so equal sound never hides a key-change path.
pub fn melo_staff_state_v1_reference_identity_json(state_json: &str) -> Result<String, ApiError> {
    let (initial, displacement) = melo_staff_parse_state(state_json)?.reference.structural_identity();
    to_json(&serde_json::json!({"initial": initial, "displacement": displacement}))
}

/// Milestone 8 findings (owner 2026-08-18: octave numbers correct always
/// and everywhere): the current-key label for the tonic instance in frame
/// period `period_index` (period k = [k·period, (k+1)·period) cents above
/// the extent's lower endpoint), so a `[PitchN]:` drawn on any row names THAT
/// row's octave. Period 0 is exactly `melo_staff_state_v1_tonic_pitch_label_json`.
pub fn melo_staff_state_v1_tonic_pitch_label_in_period_json(
    state_json: &str,
    period_index: i32,
) -> Result<String, ApiError> {
    let label = melo_staff_parse_state(state_json)?
        .tonic_pitch_label_in_period(period_index)
        .map_err(melo_staff_error)?;
    to_json(&label)
}

/// A note's Kernel-owned staff-frame position: cents above the state's
/// lower extent endpoint. Renderers consume this directly and never compose
/// ordinate/register arithmetic themselves.
pub fn melo_staff_state_v1_note_cents_above_extent_lower(
    state_json: &str,
    nPer: i32,
    nGen: i32,
) -> Result<f64, ApiError> {
    melo_staff_parse_state(state_json)?
        .note_cents_above_extent_lower(nPer, nGen)
        .map_err(melo_staff_error)
}

/// Return the complete state with its extent widened to include one lattice
/// note. The Kernel performs the comparison and is the only extent authority.
pub fn melo_staff_state_v1_widen_extent_json(
    state_json: &str,
    nPer: i32,
    nGen: i32,
) -> Result<String, ApiError> {
    let mut state = melo_staff_parse_state(state_json)?;
    state.extent = state
        .widen_extent(state.extent, melo_staff::LatticePositionV1 { nPer, nGen })
        .map_err(melo_staff_error)?;
    to_json(&state.edited_request()?)
}

/// Return the complete state with its extent fitted exactly to the supplied
/// notes. An empty list leaves the state unchanged so callers can explicitly
/// request the singer-range default instead.
pub fn melo_staff_state_v1_fit_extent_json(
    state_json: &str,
    melody_json: &str,
) -> Result<String, ApiError> {
    let mut state = melo_staff_parse_state(state_json)?;
    let melody: melo_staff::MelodyV1 =
        serde_json::from_str(melody_json).map_err(|error| error_staff::staff_json_unreadable(ApiErrorCode::StaffMelodyUnreadable, "", &error))?;
    let notes: Vec<melo_staff::LatticePositionV1> = melody
        .notes
        .iter()
        .map(|note| melo_staff::LatticePositionV1 {
            nPer: note.nPer,
            nGen: note.nGen,
        })
        .collect();
    if let Some(extent) = state
        .fit_extent_to_notes(&notes)
        .map_err(melo_staff_error)?
    {
        state.extent = extent;
    }
    to_json(&state.edited_request()?)
}

/// Return the complete state with an empty-staff centre anchor derived from a
/// Part's declared sounding range and SATB role.
pub fn melo_staff_state_v1_default_vocal_extent_json(
    state_json: &str,
    low_key: i32,
    high_key: i32,
    role: &str,
) -> Result<String, ApiError> {
    let mut state = melo_staff_parse_state(state_json)?;
    let role = match role {
        "soprano" => melo_staff::VocalPartRoleV1::Soprano,
        "alto" => melo_staff::VocalPartRoleV1::Alto,
        "tenor" => melo_staff::VocalPartRoleV1::Tenor,
        "bass" => melo_staff::VocalPartRoleV1::Bass,
        other => return Err(api_error!(StaffVocalRoleUnknown, format!("unknown vocal role {other:?}"); text: other)),
    };
    state.extent = state
        .default_extent_for_vocal_range(low_key, high_key, role)
        .map_err(melo_staff_error)?;
    to_json(&state.edited_request()?)
}

/// Retune a state while retaining and reordering its exact lattice endpoints.
pub fn melo_staff_state_v1_retune_generator_json(
    state_json: &str,
    generator_cents: f64,
) -> Result<String, ApiError> {
    let mut state = melo_staff_parse_state(state_json)?;
    state.request.retune(generator_cents).map_err(melo_staff_error)?;
    state.state = state.request.resolve().map_err(melo_staff_error)?;
    to_json(&state.edited_request()?)
}

/// Return a non-vocal instrument's empty-staff lattice centre anchor.
/// `range` is the instrument's (low, high) conventional key numbers (A4 is
/// 69); with no range the centre is Re0.
pub fn melo_staff_state_v1_default_instrument_extent_json(
    state_json: &str,
    range: Option<(i32, i32)>,
) -> Result<String, ApiError> {
    let mut state = melo_staff_parse_state(state_json)?;
    state.extent = state
        .default_extent_for_instrument_range(range)
        .map_err(melo_staff_error)?;
    to_json(&state.edited_request()?)
}

/// A note's sounding pitch as JSON (`melo.note-sounding-pitch.v2`:
/// frequency_hz, the conventional key number key_number and its
/// cents_offset, the conventional spelling, reference_key_number,
/// reference_frequency_hz and anchor). The key number has no lower or upper
/// limit.
pub fn melo_staff_state_v1_note_sounding_pitch_json(
    state_json: &str,
    nPer: i32,
    nGen: i32,
) -> Result<String, ApiError> {
    let pitch = melo_staff_parse_state(state_json)?
        .note_sounding_pitch(nPer, nGen, crate::native_tuning::syntonic_ji_map()?)
        .map_err(melo_staff_error)?;
    to_json(&pitch)
}

/// Convert an inherited notation interval into a structural note transposition.
pub fn melo_staff_state_v1_transpose_note_json(
    state_json: &str,
    n_per: i32,
    n_gen: i32,
    steps: i32,
    keys: i32,
) -> Result<String, ApiError> {
    let pitch = melo_staff_parse_state(state_json)?
        .transpose_note(n_per, n_gen, steps, keys, crate::native_tuning::syntonic_ji_map()?)
        .map_err(melo_staff_error)?;
    to_json(&pitch)
}

/// Every note under the state whose sounding pitch has the conventional key
/// number `key`, each with its sounding pitch.
pub fn melo_staff_key_number_pitch_candidates_json(state_json: &str, key: i32) -> Result<String, ApiError> {
    let candidates = melo_staff_parse_state(state_json)?.key_number_pitch_candidates(key, crate::native_tuning::syntonic_ji_map()?).map_err(melo_staff_error)?;
    to_json(&candidates)
}

/// State-aware conventional entry with its complete coherent projection.
pub fn melo_staff_state_v1_note_from_standard_pitch_json(
    state_json: &str,
    step: char,
    alter: i32,
    octave: i32,
) -> Result<String, ApiError> {
    let projection = melo_staff_parse_state(state_json)?
        .note_from_standard_pitch(step, alter, octave, crate::native_tuning::syntonic_ji_map()?)
        .map_err(melo_staff_error)?;
    to_json(&projection)
}

/// Preserve a note's structural identity while expressing an observation in
/// the governing harmony's reference frame. Neither state is changed.
pub fn melo_staff_reframe_note_json(
    source_json: &str,
    target_json: &str,
    n_per: i32,
    n_gen: i32,
) -> Result<String, ApiError> {
    let source = melo_staff_parse_state(source_json)?;
    let target = melo_staff_parse_state(target_json)?;
    let projection = target.reframe_note(&source, n_per, n_gen, crate::native_tuning::syntonic_ji_map()?).map_err(melo_staff_error)?;
    to_json(&projection)
}

/// Exact full-tie continuation under a new effective state.
pub fn melo_staff_state_v1_note_continuation_json(
    state_json: &str,
    frequency_hz: f64,
) -> Result<String, ApiError> {
    let projection = melo_staff_parse_state(state_json)?
        .note_continuation_for_frequency(frequency_hz, crate::native_tuning::syntonic_ji_map()?)
        .map_err(melo_staff_error)?;
    to_json(&projection)
}

/// Compare only reference semantics through the Kernel; complete state
/// validation still applies and an invalid state is an error (API-002).
pub fn melo_staff_same_reference(state_json: &str, other_state_json: &str) -> Result<bool, ApiError> {
    let state = melo_staff_parse_state(state_json)?;
    let other = melo_staff_parse_state(other_state_json)?;
    state.same_reference(&other).map_err(melo_staff_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dt_tuning::{PLUCK_POSITION_MAX_PERCENT, PLUCK_POSITION_MIN_PERCENT};
    /// The three lists as the sound-library text the Kernel reads.
    fn library_text(temperaments: &[&str], bodies: &[&str], sounds: &[&str]) -> String {
        let sounds = sounds
            .iter()
            .enumerate()
            .map(|(i, text)| serde_json::json!({"file_name": format!("{i}.melosound"), "text": text}))
            .collect::<Vec<_>>();
        serde_json::json!({"temperaments": temperaments, "bodies": bodies, "sounds": sounds}).to_string()
    }


    #[test]
    fn an_edit_that_assigns_the_reference_pitch_is_refused_with_a_code() {
        let c = melo_staff_parse_state(&diatonic_import_state_json("C".into(), 0, 4, 0).unwrap()).unwrap();
        let mut edited = melo_staff_parse_state(&diatonic_import_state_json("E".into(), 0, 4, 0).unwrap()).unwrap();
        assert!(edited.edited_request().is_ok());
        edited.state.reference = c.state.reference;
        let error = edited.edited_request().unwrap_err();
        assert_eq!(error.code_text(), "staff.reference.not_assignable");
        assert_eq!(
            error.message(),
            "An effective reference cannot be assigned. Edit the canonical initial reference or a relative key event."
        );
    }

    /// Reads `<lib_dir>/sounds/*.melosound` in file-name order and builds the catalog from the text.
    fn catalog_from_dir(lib_dir: &str) -> MeloSoundCatalog {
        let dir = std::path::Path::new(lib_dir).join("sounds");
        let mut paths: Vec<_> = std::fs::read_dir(&dir)
            .expect("read sounds dir")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("melosound"))
            .collect();
        paths.sort();
        let named: Vec<(String, String)> = paths
            .iter()
            .map(|p| {
                (
                    p.file_name().and_then(|n| n.to_str()).expect("file name").to_string(),
                    std::fs::read_to_string(p).expect("read sound file"),
                )
            })
            .collect();
        let refs: Vec<(&str, &str)> = named.iter().map(|(n, t)| (n.as_str(), t.as_str())).collect();
        MeloSoundCatalog::from_json_sounds(&refs).expect("bundled MeloPresto Sound catalog")
    }

    fn read_sources(dir: &str, suffix: &str) -> Vec<String> {
        let mut paths = std::fs::read_dir(dir)
            .expect("read source dir")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(suffix))
            })
            .collect::<Vec<_>>();
        paths.sort();
        paths
            .iter()
            .map(|path| std::fs::read_to_string(path).expect("read source file"))
            .collect()
    }

    /// A small hexagonal field for these tests.
    fn default_hex_field_spec() -> HexFieldSpecDto {
        HexFieldSpecDto {
            field: ButtonFieldSpecDto {
                center_spacing: Vec2Dto {
                    x: 100.0,
                    y: 86.60254037844386,
                },
                row_offset: 50.0,
                button_shape: ButtonShapeDto {
                    kind: ButtonShapeKindDto::Hexagon,
                    size: Vec2Dto {
                        x: 100.0,
                        y: 86.60254037844386,
                    },
                },
            },
            projection: ButtonFieldProjectionDto::Layout,
            range: HexFieldRangeDto {
                min_row: 1,
                max_row: 4,
                min_column: 0,
                max_column: 10,
            },
        }
    }

    #[test]
    fn the_vst3_transport_carries_exactly_the_kernel_note_classes() {
        // The VST3 codec holds its own wire ranges and depends on no Kernel
        // crate. This is where the two are held together.
        assert_eq!(melo_vst3::MIN_NGEN_TRANSPORT, melo_note_class::MIN_NGEN);
        assert_eq!(melo_vst3::MAX_NGEN_TRANSPORT, melo_note_class::MAX_NGEN);
        let bounds = melo_vst3::lattice_note_expression_bounds();
        assert_eq!(bounds.nGen_step_count(), 34);
        assert_eq!(bounds.nPer_step_count(), 127);
    }

    #[test]
    fn the_layout_states_the_note_at_each_row_and_column() {
        // The anchors `melo-wicki` pins: Re0 at row 2, column 5, with the
        // stack of fifths running up and to the right.
        for ((row, column), (n_per, n_gen)) in [
            ((1, 4), (0, -1)),
            ((2, 5), (0, 0)),
            ((3, 5), (0, 1)),
            ((4, 6), (0, 2)),
        ] {
            assert_eq!(
                wicki_layout_lattice_point(row, column).expect("layout position"),
                LatticePointDto {
                    nPer: n_per,
                    nGen: n_gen
                }
            );
        }
        // One column to the right is a major second: two fifths up, an octave down.
        assert_eq!(
            wicki_layout_lattice_point(2, 6).expect("layout position"),
            LatticePointDto { nPer: -1, nGen: 2 }
        );
        assert!(wicki_layout_lattice_point(i32::MAX, 0).is_err());
        assert!(wicki_layout_lattice_point(0, i32::MIN).is_err());
    }

    #[test]
    fn hex_field_rejects_degenerate_ranges() {
        // A small-extent range at extreme magnitude overflows the layout
        // map's i32 arithmetic (debug panic, silently wrong lattice points in
        // release); a huge-extent range is a multi-gigabyte allocation loop.
        // Both must be rejected at the DTO boundary.
        let mut extreme_magnitude = default_hex_field_spec();
        extreme_magnitude.range = HexFieldRangeDto {
            min_row: 0,
            max_row: 0,
            min_column: 1_100_000_000,
            max_column: 1_100_000_005,
        };
        assert!(
            hex_field_cells(extreme_magnitude).is_err(),
            "extreme range magnitudes must be rejected"
        );

        let mut huge_extent = default_hex_field_spec();
        huge_extent.range = HexFieldRangeDto {
            min_row: 0,
            max_row: 50_000,
            min_column: 0,
            max_column: 50_000,
        };
        assert!(
            hex_field_hit_test(huge_extent, 0.0, 0.0).is_err(),
            "huge range extents must be rejected, not scanned"
        );

        let mut inverted = default_hex_field_spec();
        inverted.range = HexFieldRangeDto {
            min_row: 4,
            max_row: 1,
            min_column: 0,
            max_column: 10,
        };
        assert!(
            hex_field_cells(inverted).is_err(),
            "inverted ranges must be rejected"
        );
    }

    #[test]
    fn hex_field_dtos_route_through_kernel_geometry() {
        let spec = default_hex_field_spec();
        let cells = hex_field_cells(spec).expect("hex cells");
        assert_eq!(cells.len(), 44);
        let home = cells
            .iter()
            .find(|cell| cell.lattice_point == LatticePointDto { nPer: 0, nGen: 0 })
            .expect("home cell");
        assert_eq!(
            home.layout_position,
            NoteLayoutPositionDto { row: 2, column: 5 }
        );

        let hit = hex_field_hit_test(spec, home.center.x, home.center.y)
            .expect("hit test")
            .expect("home hit");
        assert_eq!(hit.lattice_point, LatticePointDto { nPer: 0, nGen: 0 });
    }

    #[test]
    fn regular_pitch_projection_dto_preserves_period_and_generator() {
        let projection = ButtonFieldProjectionDto::RegularPitch {
            period_cents: 600.0,
            generator_cents: 350.0,
        };
        let kernel: geometry::ButtonFieldProjection = projection.into();
        assert_eq!(ButtonFieldProjectionDto::from(kernel), projection);
    }

    #[test]
    fn hex_field_json_helpers_are_binding_friendly() {
        let spec = default_hex_field_spec();
        let spec_json = serde_json::to_string(&spec).expect("spec json");
        let cells_json = hex_field_cells_json(&spec_json).expect("cells json");
        let cells = serde_json::from_str::<Vec<HexCellDto>>(&cells_json).expect("cells dto");
        assert!(cells
            .iter()
            .any(|cell| cell.lattice_point == LatticePointDto { nPer: 0, nGen: 0 }));

        let home = cells
            .iter()
            .find(|cell| cell.lattice_point == LatticePointDto { nPer: 0, nGen: 0 })
            .expect("home cell");
        let hit_json =
            hex_field_hit_test_json(&spec_json, home.center.x, home.center.y).expect("hit json");
        let hit = serde_json::from_str::<Option<HexHitDto>>(&hit_json)
            .expect("optional hit dto")
            .expect("hit");
        assert_eq!(hit.lattice_point, LatticePointDto { nPer: 0, nGen: 0 });
    }

    #[test]
    fn canonical_names_and_pack_labels_match_sdk_contract() {
        assert_eq!(canonical_note_class_name(-17).unwrap(), "Fu");
        assert_eq!(canonical_note_class_name(10).unwrap(), "Ty");
        assert_eq!(canonical_note_class_name(17).unwrap(), "Tw");
        assert_eq!(
            note_class_display_label(0, "melo-canonical-solfa").unwrap(),
            "Re"
        );
        assert_eq!(note_class_display_label(0, "western-letter").unwrap(), "D");
        assert!(note_class_display_label(18, "melo-canonical-solfa").is_err());
        assert!(note_class_display_label(0, "missing").is_err());
        assert_eq!(
            note_name_display_label(0, 0, "melo-canonical-solfa").unwrap(),
            "Re\u{2080}"
        );
        assert_eq!(
            note_name_display_label(1, -2, "melo-canonical-solfa").unwrap(),
            "Do\u{2080}"
        );
        assert_eq!(
            note_name_display_label(0, -3, "melo-canonical-solfa").unwrap(),
            "Fa\u{208B}\u{2082}"
        );
        assert_eq!(
            note_name_display_label(0, 0, "western-letter").unwrap(),
            "D\u{2080}"
        );
        assert!(note_name_display_label(0, 18, "melo-canonical-solfa").is_err());
        assert!(note_name_display_label(0, 0, "missing").is_err());
        assert_eq!(octave_number_subscript_text(-12), "\u{208B}\u{2081}\u{2082}");
        assert_eq!(octave_number_display_text(-12), "\u{2212}12");
        assert_eq!(octave_number_display_text(3), "3");
        assert!(note_label_pack_ids().contains(&"melo-canonical-solfa".to_string()));
    }

    #[test]
    fn octave_helpers_match_lattice_contract() {
        for nGen in MIN_NGEN..=MAX_NGEN {
            for nPer in -3..=3 {
                assert_eq!(octave_number(nPer, nGen), Ok(nPer + octave_offset(nGen)));
            }
        }
    }

    #[test]
    fn octave_number_survives_extreme_coordinates() {
        // Raw wasm/mobile callers can pass any i32; extreme coordinates must
        // surface as an error, never a wrap or panic (adversarial review
        // 2026-08-25, octave-overflow family).
        assert!(octave_number(0, i32::MAX).is_err());
        assert!(octave_number(i32::MIN, -2).is_err());
    }

    #[test]
    fn octave_offset_is_total_over_i32() {
        // The mathematical offset fits i32 for every i32 nGen, so the pure
        // helper stays infallible over the full input range.
        let expected = (700 * i64::from(i32::MIN) + 200).div_euclid(1200);
        assert_eq!(i64::from(octave_offset(i32::MIN)), expected);
    }

    #[test]
    fn named_tone_diamond_settings_are_kernel_owned() {
        let settings = tone_diamond_settings();
        assert_eq!(settings[0].id, "max-consonance");
        assert_eq!(settings[0].point, ToneDiamondDto { x: 100.0, y: 0.0 });
        assert_eq!(settings[1].id, "major-ji");
        assert_eq!(settings[1].point, ToneDiamondDto { x: 50.0, y: 100.0 });
    }

    #[test]
    fn exposes_2032_jk_pairs_without_fixture_data() {
        let pair = dtf0_jk_pair(0).expect("2032 note 0 should exist");
        assert_eq!(pair, Dtf0JkDto { j: -4, k: -2 });
        assert_eq!(dtf0_note_for_period_generator(-1, 0), Some(50));
        assert_eq!(dtf0_note_for_period_generator(pair.j, pair.k), Some(0));
        assert_eq!(dtf0_note_for_period_generator(99, 99), None);
    }

    #[test]
    fn melo_sound_catalog_lists_bundled_2032_sounds_with_rights() {
        let lib_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../Sounds/library");
        let catalog = catalog_from_dir(lib_dir);
        assert_eq!(catalog.len(), 30);
        assert_eq!(catalog.sounds().len(), 30);

        let mellow = catalog
            .get("Call me Mellow Cello")
            .expect("Mellow Cello entry");
        assert_eq!(mellow.file_name, "call-me-mellow-cello.melosound");
        assert_eq!(
            mellow.source.as_deref(),
            Some("Dynamic Tonality 2032 factory preset")
        );
        assert_eq!(mellow.authors, ["Andrew Milne", "Anthony Prechtl"]);

        for entry in catalog.entries() {
            if entry.source.as_deref() == Some("Dynamic Tonality 2032 factory preset") {
                let rights = entry.rights.as_ref().expect("2032 MeloPresto Sound rights");
                assert_eq!(rights.spdx_file_copyright_text, "Milne & Prechtl LLC");
                assert_eq!(rights.spdx_license_identifier, "CC-BY-4.0");
            }
        }

        let mellow_sound = catalog
            .get_sound("Call me Mellow Cello")
            .expect("Mellow Cello sound DTO");
        assert_eq!(mellow_sound.meta.name, "Call me Mellow Cello");
        assert_eq!(
            mellow_sound
                .meta
                .rights
                .as_ref()
                .expect("sound DTO rights")
                .spdx_license_identifier,
            "CC-BY-4.0"
        );
        assert_eq!(mellow_sound.expression.tremolo_intensity.depth_max, 0.75);
    }

    #[test]
    fn melo_sound_api_import_export_matches_kernel_normalization() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../Sounds/library/sounds/harpsichord.melosound"
        );
        let source = std::fs::read_to_string(path).expect("Harpsichord source");

        let api_dto = read_melo_sound_json_str(&source).expect("API read");
        let api_json = write_melo_sound_json_string(&api_dto).expect("API write");

        let kernel_sound = melo_sound::read_melo_sound_str(&source).expect("Kernel read");
        let kernel_json = melo_sound::melo_sound_to_string(&kernel_sound).expect("Kernel write");

        assert_eq!(api_json, kernel_json);
    }

    #[test]
    fn melo_sound_dto_roundtrip_preserves_metadata_rights_and_expression() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../Sounds/library/sounds/harpsichord.melosound"
        );
        let dto = read_melo_sound_json_str(&std::fs::read_to_string(path).expect("read sound"))
            .expect("API load");
        let encoded = serde_json::to_value(&dto).expect("API serialization");
        assert_eq!(encoded["melosound_version"], dto.melo_sound_version);
        assert!(encoded.get("melo_sound_version").is_none());
        let reparsed =
            read_melo_sound_json_str(&write_melo_sound_json_string(&dto).expect("API write"))
                .expect("API reread");

        assert_eq!(reparsed.meta.name, dto.meta.name);
        assert_eq!(reparsed.meta.source, dto.meta.source);
        assert_eq!(reparsed.meta.authors, dto.meta.authors);
        assert_eq!(reparsed.meta.rights, dto.meta.rights);
        assert_eq!(reparsed.expression, dto.expression);
        assert_eq!(reparsed.tuning.temperament, dto.tuning.temperament);
        assert_eq!(reparsed.body.model, dto.body.model);
    }

    #[test]
    fn melo_sound_api_validation_reflects_kernel_diagnostics() {
        let mut dto = catalog_from_dir(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../Sounds/library"
        ))
        .get_sound("Harpsichord")
        .expect("Harpsichord")
        .clone();

        validate_melo_sound(&dto).expect("valid Harpsichord");
        dto.meta.name.clear();
        let diagnostics = validate_melo_sound(&dto).expect_err("invalid DTO");
        assert!(diagnostics
            .iter()
            .any(|d| d.code == "sound.value.missing" && d.path == "meta.name"));
    }

    #[test]
    fn modal_engine_loads_from_api_json_library_and_renders() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperament_sources = read_sources(
            &format!("{root}Sounds/library/temperaments"),
            ".temperament.json",
        );
        let body_sources = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sound_sources =
            read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        let temperament_refs = temperament_sources
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let body_refs = body_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let sound_refs = sound_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let mut engine = ModalEngine::from_library_text(&library_text(&temperament_refs, &body_refs, &sound_refs))
            .expect("API JSON library engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        let out = engine.note_on_2032_auto(50, 0.9).expect("note on");
        assert!(out.f0_hz.is_finite());
        assert!(engine.active_voice_count() > 0);

        let mut left = vec![0.0; 512];
        let mut right = vec![0.0; 512];
        engine.render_stereo(&mut left, &mut right);
        assert!(left
            .iter()
            .chain(right.iter())
            .any(|sample| sample.abs() > 0.000_001));

        engine.note_off_2032_auto(50).expect("note off");
    }

    #[test]
    fn tone_diamond_point_outside_the_diamond_is_refused_with_its_x_range() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperaments = read_sources(&format!("{root}Sounds/library/temperaments"), ".temperament.json");
        let bodies = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sounds = read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        fn refs(v: &[String]) -> Vec<&str> {
            v.iter().map(String::as_str).collect()
        }
        let mut engine = ModalEngine::from_library_text(&library_text(&refs(&temperaments), &refs(&bodies), &refs(&sounds)))
            .expect("engine");
        engine.set_instrument("Harpsichord").expect("known instrument");
        engine.set_tone_diamond(50.0, 90.0).expect("inside the diamond");
        let refused = engine.set_tone_diamond_x(10.0).expect_err("outside the diamond");
        assert_eq!(refused.code().text(), "sound.value.out_of_range");
        assert_eq!(
            serde_json::from_str::<Value>(&refused.to_json()).expect("refusal JSON"),
            serde_json::json!({
                "code": "sound.value.out_of_range",
                "fields": {"path": "tuning.tone_diamond.x", "value": 10.0, "min": 45.0, "max": 55.0},
                "message": "Tone Diamond point (10, 90) is outside the diamond: at y 90, x must be within 45..=55"
            })
        );
        assert_eq!((engine.tone_diamond_x().unwrap(), engine.tone_diamond_y().unwrap()), (50.0, 90.0));
    }

    #[test]
    fn note_frequency_is_the_pitch_the_note_on_replies_state_without_the_bend() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperaments = read_sources(&format!("{root}Sounds/library/temperaments"), ".temperament.json");
        let bodies = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sounds = read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        fn refs(v: &[String]) -> Vec<&str> {
            v.iter().map(String::as_str).collect()
        }
        let mut engine = ModalEngine::from_library_text(&library_text(&refs(&temperaments), &refs(&bodies), &refs(&sounds)))
            .expect("engine");
        // Generator, period, Reference Pitch, Tone Diamond point and Blue Axis
        // position; `None` keeps the sound's own tuning.
        let grid: [Option<(f32, f32, f32, f32, f32, f32)>; 3] = [
            None,
            Some((702.0, 1205.0, 440.0, 50.0, 60.0, 1.0)),
            Some((700.0, 1200.0, 293.6648, 60.0, -80.0, -0.5)),
        ];
        let instruments = engine.instruments().to_vec();
        let mut sequence = 0u64;
        let (mut plain, mut bent) = (0usize, 0usize);
        for instrument in &instruments {
            engine.set_instrument(instrument).expect("instrument");
            for tuning in &grid {
                if let Some((generator, period, reference, x, y, blue)) = *tuning {
                    engine.set_tuning_generator_cents(generator).expect("generator");
                    engine.set_tuning_period_cents(period).expect("period");
                    engine.set_tuning_reference_tone(reference).expect("Reference Pitch");
                    engine.set_tone_diamond(x, y).expect("Tone Diamond point");
                    engine.set_blue_axis(blue).expect("Blue Axis");
                }
                for note in (0u16..1152).step_by(7) {
                    let at = dtf0_jk_pair(note).expect("table note");
                    let asked = engine
                        .note_frequency(i32::from(at.j), i32::from(at.k))
                        .expect("startable position");
                    // The note-on and note-off replies state the same pitch,
                    // the Blue Axis bend left out.
                    let reply = engine.note_on_2032_auto(note, 0.8).expect("note on");
                    let released = engine.note_off_2032_auto(note).expect("note off");
                    assert_eq!(asked.to_bits(), reply.f0_hz.to_bits(), "{instrument} note {note} on");
                    assert_eq!(asked.to_bits(), released.f0_hz.to_bits(), "{instrument} note {note} off");
                    // The real-time export event carries the frequency the
                    // voice sounds at, which the Blue Axis bends for Me, Te
                    // and Fi away from its centre.
                    sequence += 1;
                    let event = engine
                        .realtime_note_on_2032(note, 0.8, sequence, sequence, 0)
                        .expect("real-time note on");
                    let started = event.sounding_pitch.expect("sounding pitch").frequency_hz;
                    engine.all_off();
                    if engine.blue_axis_delta_cents(at.k as i8) == 0.0 {
                        assert_eq!(asked.to_bits(), started.to_bits(), "{instrument} note {note}");
                        plain += 1;
                    } else {
                        assert_ne!(asked, started, "{instrument} note {note} sounds bent");
                        let position = engine.blue_axis().expect("Blue Axis");
                        engine.set_blue_axis(0.0).expect("Blue Axis centre");
                        let at_centre = engine
                            .note_frequency(i32::from(at.j), i32::from(at.k))
                            .expect("startable position");
                        engine.set_blue_axis(position).expect("Blue Axis");
                        assert_eq!(asked.to_bits(), at_centre.to_bits(), "{instrument} note {note} at the centre");
                        bent += 1;
                    }
                }
            }
        }
        assert!(plain > 1000 && bent > 0, "{plain} unbent, {bent} bent");

        // A position the component cannot start, and a component with no sound.
        let refused = engine.note_frequency(0, 18).expect_err("no 2032 note");
        assert_eq!(
            serde_json::from_str::<Value>(&refused.to_json()).expect("refusal JSON")["fields"],
            serde_json::json!({"name": "n_gen", "value": 18, "min": -18, "max": 17})
        );
        assert_eq!(refused.code().text(), "tuning.lattice.out_of_range");
        let mut silent = ModalEngine::from_library_text(&library_text(&refs(&temperaments), &refs(&bodies), &[]))
            .expect("engine with no sound");
        let asked = silent.note_frequency(0, 0).expect_err("no sound");
        let started = silent.note_on_2032_auto(dtf0_note_for_period_generator(0, 0).unwrap(), 0.8).expect_err("no sound");
        assert_eq!(asked.code(), started.code());
        assert_eq!(asked.code().text(), "sound.instrument.none_loaded");
    }

    #[test]
    fn kernel_owned_dtf0_maps_make_tone_diamond_y_change_api_pitch() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperament_sources = read_sources(
            &format!("{root}Sounds/library/temperaments"),
            ".temperament.json",
        );
        let body_sources = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sound_sources =
            read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        let temperament_refs = temperament_sources
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let body_refs = body_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let sound_refs = sound_sources.iter().map(String::as_str).collect::<Vec<_>>();

        let mut engine = ModalEngine::from_library_text(&library_text(&temperament_refs, &body_refs, &sound_refs))
            .expect("API JSON library engine with kernel-owned DTf0 maps");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
        let regular = engine.note_on_2032_auto(69, 0.9).expect("regular note");
        engine.all_off();
        engine.set_tone_diamond(50.0, 100.0).expect("JI DTf0 path");
        let ji = engine.note_on_2032_auto(69, 0.9).expect("JI note");

        assert_eq!(regular.ji_cents, None);
        assert!(ji.ji_cents.is_some());
        assert!(
            (regular.f0_hz - ji.f0_hz).abs() > 0.01,
            "Tone Diamond Y should change DTf0 pitch through kernel-owned JI maps"
        );
    }

    #[test]
    fn live_param_units_are_data_and_stated_values_are_listed() {
        let rows: Vec<Value> =
            serde_json::from_str(&live_param_schema_json().expect("schema json")).expect("rows");
        for row in &rows {
            if let Some(unit) = row.get("unit") {
                let unit = unit.as_str().expect("a unit is text");
                assert!(
                    ["percent", "ratio", "ms", "Hz", "cents"].contains(&unit),
                    "row {} has unit {unit:?}, which is not a plain unit",
                    row["id"]
                );
            }
        }
        let row = |id: &str| rows.iter().find(|row| row["id"] == id).expect("row").clone();
        assert_eq!(
            row("tuning.prime_limit")["values"],
            serde_json::json!([
                {"value": 0, "prime_limit": 5},
                {"value": 1, "prime_limit": 7},
                {"value": 2, "prime_limit": 11}
            ])
        );
        assert_eq!(
            row("exciter.mode")["values"],
            serde_json::json!([
                {"value": "impact", "code": 0},
                {"value": "continuous", "code": 1},
                {"value": "mic", "code": 2}
            ])
        );
    }

    #[test]
    fn live_param_schema_lists_typed_hot_path() {
        let json = live_param_schema_json().expect("schema json");
        assert!(json.contains("\"resonator.brightness\""));
        assert!(json.contains("\"set_brightness\""));
        assert!(json.contains("\"expression_axis.arousal\""));
        assert!(json.contains("\"set_arousal\""));
        assert!(json.contains("\"expression_axis.arousal.richness\""));
        assert!(json.contains("\"expression_axis.arousal.master_gain\""));
        assert!(json.contains("\"expression_axis.arousal.retained_energy\""));
        assert!(json.contains("\"expression_axis.arousal.host_shimmer_activity\""));
        assert!(json.contains("\"expression_axis.arousal.dop_shimmer_activity\""));
        assert!(json.contains("\"expression_axis.arousal.dop_jitter_activity\""));
        assert!(json.contains("\"tuning.prime_limit\""));
        assert!(json.contains("\"set_prime_limit\""));
        assert!(json.contains("\"tuning.tone_diamond.x\""));
        assert!(json.contains("\"tuning.snapshot\""));
        assert!(json.contains("\"set_tuning_snapshot\""));
        assert!(json.contains("\"body.model\""));
        assert!(json.contains("\"string_enum\""));
        assert!(json.contains("\"exciter.mic_gain\""));
        assert!(json.contains("\"performance\""));
        assert!(json.contains("\"instrument.document\""));
        assert!(json.contains("\"document_apply\""));
    }

    #[test]
    fn expression_controls_have_rows_with_their_definitions() {
        use melo_defaults::expression_controls::{
            AROUSAL_CONTROL, DYNAMICS_CONTROL, TREMOLO_INTENSITY_CONTROL, VIBRATO_INTENSITY_CONTROL,
        };
        for (control, setter) in [
            (AROUSAL_CONTROL, "set_arousal"),
            (DYNAMICS_CONTROL, "set_dynamics_macro"),
            (VIBRATO_INTENSITY_CONTROL, "set_motion_vibrato_intensity"),
            (TREMOLO_INTENSITY_CONTROL, "set_tremolo_intensity"),
        ] {
            let row = LIVE_PARAM_SCHEMA
                .iter()
                .find(|row| row.id == control.id)
                .unwrap_or_else(|| panic!("the live-parameter table has no row {}", control.id));
            assert_eq!((row.min, row.max), (control.min, control.max), "range of {}", control.id);
            assert_eq!(row.default, Some(control.neutral), "neutral value of {}", control.id);
            assert_eq!(row.typed_setter, Some(setter), "setter of {}", control.id);
        }
    }

    #[test]
    fn schema_defaults_of_engine_owned_controls_equal_a_new_engine() {
        // No MeloPresto Sound sets these controls, so the value a new engine
        // starts with is the authority and the schema must report that value.
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperament_sources = read_sources(
            &format!("{root}Sounds/library/temperaments"),
            ".temperament.json",
        );
        let body_sources = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sound_sources =
            read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        let temperament_refs = temperament_sources
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let body_refs = body_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let sound_refs = sound_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let engine = ModalEngine::from_library_text(&library_text(&temperament_refs, &body_refs, &sound_refs))
            .expect("API JSON library engine");
        // The retained-energy component starts where the loaded sound says.
        let is_engine_owned = |id: &str| {
            (id.starts_with("expression_axis.arousal")
                && id != "expression_axis.arousal.retained_energy")
                || id == "blue.axis"
                || id == "exciter.mic_gain"
                || id.starts_with("motion.")
        };
        let mut checked = 0;
        for row in LIVE_PARAM_SCHEMA {
            if row.id == melo_defaults::expression_controls::DYNAMICS_CONTROL.id {
                // The dynamics control has a setter and no getter; a new
                // engine starts at the control's neutral value.
                assert_eq!(row.default, Some(melo_defaults::expression_controls::DYNAMICS_CONTROL.neutral));
                checked += 1;
            } else if is_engine_owned(row.id) {
                assert_eq!(
                    row.default,
                    Some(engine.get_param_f32(row.id).expect("engine-owned control")),
                    "schema default for {}",
                    row.id
                );
                checked += 1;
            } else {
                // A sound-owned parameter has no default: the loaded sound
                // states its value.
                assert_eq!(row.default, None, "schema default for {}", row.id);
            }
        }
        assert_eq!(checked, 15);
    }

    #[test]
    fn pluck_position_schema_matches_kernel_constants() {
        let entry = LIVE_PARAM_SCHEMA
            .iter()
            .find(|e| e.id == "exciter.pluck_position")
            .expect("exciter.pluck_position must be in LIVE_PARAM_SCHEMA");
        assert!(
            (entry.min - PLUCK_POSITION_MIN_PERCENT).abs() < 1.0e-6,
            "schema min must equal kernel constant"
        );
        assert!(
            (entry.max - PLUCK_POSITION_MAX_PERCENT).abs() < 1.0e-6,
            "schema max must equal kernel constant"
        );
    }

    #[test]
    fn typed_and_generic_live_setters_agree() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperament_sources = read_sources(
            &format!("{root}Sounds/library/temperaments"),
            ".temperament.json",
        );
        let body_sources = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sound_sources =
            read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        let temperament_refs = temperament_sources
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let body_refs = body_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let sound_refs = sound_sources.iter().map(String::as_str).collect::<Vec<_>>();

        let mut typed = ModalEngine::from_library_text(&library_text(&temperament_refs, &body_refs, &sound_refs))
            .expect("typed engine");
        let mut generic =
            ModalEngine::from_library_text(&library_text(&temperament_refs, &body_refs, &sound_refs))
                .expect("generic engine");
        typed
            .set_instrument("Harpsichord")
            .expect("known instrument");
        generic
            .set_instrument("Harpsichord")
            .expect("known instrument");

        typed.set_brightness(111.0).expect("typed brightness");
        generic
            .set_param_f32("resonator.brightness", 111.0)
            .expect("generic brightness");

        assert_eq!(typed.brightness().unwrap(), generic.brightness().unwrap());
        assert_eq!(
            generic.get_param_f32("resonator.brightness").unwrap(),
            111.0
        );
        typed.set_arousal(0.75).expect("typed arousal");
        generic
            .set_param_f32("expression_axis.arousal", 0.75)
            .expect("generic arousal");
        assert_eq!(typed.arousal().unwrap(), generic.arousal().unwrap());
        assert_eq!(
            generic.get_param_f32("expression_axis.arousal").unwrap(),
            0.75
        );
        typed.set_prime_limit(0.0).expect("typed prime limit");
        generic
            .set_param_f32("tuning.prime_limit", 0.0)
            .expect("generic prime limit");
        assert_eq!(typed.prime_limit().unwrap(), generic.prime_limit().unwrap());
        assert_eq!(generic.get_param_f32("tuning.prime_limit").unwrap(), 0.0);
        typed
            .set_reverb_damping(0.91)
            .expect("typed reverb damping");
        generic
            .set_param_f32("fx.reverb.damping", 0.91)
            .expect("generic reverb damping");
        assert_eq!(
            typed.reverb_damping().unwrap(),
            generic.get_param_f32("fx.reverb.damping").unwrap()
        );
        // One spelling per parameter: the identifier of its row in the
        // live-parameter table.
        for alias in [
            "effects.reverb_mix",
            "effects.reverb_room_size",
            "effects.reverb_damping",
            "output.volume",
            "resonator.pluck_position",
            "resonator.pluck_size",
            "vibrato.attack_ms",
            "vibrato.speed_hz",
        ] {
            let refused = generic.set_param_f32(alias, 0.5).expect_err("not an identifier");
            assert_eq!(refused.code().text(), "sound.parameter.unknown", "{alias}");
            let refused = generic.get_param_f32(alias).expect_err("not an identifier");
            assert_eq!(refused.code().text(), "sound.parameter.unknown", "{alias}");
        }
        // Every f32 row of the table names a parameter the generic setter takes.
        for row in LIVE_PARAM_SCHEMA.iter().filter(|row| row.value_type == "f32") {
            if let Err(error) = generic.set_param_f32(row.id, row.min) {
                assert_ne!(error.code().text(), "sound.parameter.unknown", "{}", row.id);
            }
        }
        assert!(generic.set_param_f32("tuning.prime_limit", 1.5).is_err());
        assert!(generic.set_param_f32("body.model", 0.0).is_err());
        assert!(generic.set_param_f32("exciter.mode", 0.0).is_err());
    }

    #[test]
    fn arousal_typed_and_generic_live_setters_agree() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperament_sources = read_sources(
            &format!("{root}Sounds/library/temperaments"),
            ".temperament.json",
        );
        let body_sources = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sound_sources =
            read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        let temperament_refs = temperament_sources
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let body_refs = body_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let sound_refs = sound_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let mut engine = ModalEngine::from_library_text(&library_text(&temperament_refs, &body_refs, &sound_refs))
            .expect("engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");

        engine.set_arousal(0.5).expect("typed arousal");
        assert_eq!(engine.arousal().unwrap(), 0.5);
        engine
            .set_param_f32("expression_axis.arousal", -0.5)
            .expect("generic arousal");
        assert_eq!(
            engine.get_param_f32("expression_axis.arousal").unwrap(),
            -0.5
        );
        engine
            .set_param_f32("expression_axis.arousal.richness", 0.25)
            .expect("generic arousal richness component");
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal.richness")
                .unwrap(),
            0.25
        );
        let before = engine
            .get_param_f32("expression_axis.arousal.master_gain")
            .unwrap();
        let refused = engine
            .set_param_f32("expression_axis.arousal.master_gain", 1.5)
            .expect_err("an arousal component outside its range is refused");
        assert_eq!(refused.code(), ApiErrorCode::SoundValueOutOfRange);
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal.master_gain")
                .unwrap(),
            before
        );
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal.retained_energy")
                .unwrap(),
            -0.65
        );
        engine
            .set_param_f32("expression_axis.arousal.retained_energy", -0.25)
            .expect("retained energy inside its range");
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal.retained_energy")
                .unwrap(),
            -0.25
        );
        let before = engine
            .get_param_f32("expression_axis.arousal.host_shimmer_activity")
            .unwrap();
        let refused = engine
            .set_param_f32("expression_axis.arousal.host_shimmer_activity", 1.5)
            .expect_err("host shimmer activity outside its range is refused");
        assert_eq!(refused.code(), ApiErrorCode::SoundValueOutOfRange);
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal.host_shimmer_activity")
                .unwrap(),
            before
        );
        let before = engine
            .get_param_f32("expression_axis.arousal.dop_shimmer_activity")
            .unwrap();
        let refused = engine
            .set_param_f32("expression_axis.arousal.dop_shimmer_activity", -0.25)
            .expect_err("dop shimmer activity outside its range is refused");
        assert_eq!(refused.code(), ApiErrorCode::SoundValueOutOfRange);
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal.dop_shimmer_activity")
                .unwrap(),
            before
        );
        engine
            .set_param_f32("expression_axis.arousal.dop_jitter_activity", 0.75)
            .expect("dop jitter activity generic set");
        assert_eq!(
            engine
                .get_param_f32("expression_axis.arousal.dop_jitter_activity")
                .unwrap(),
            0.75
        );
        assert!(engine
            .set_param_f32("expression_axis.arousal", f32::NAN)
            .is_err());
    }

    #[test]
    fn blue_axis_typed_and_generic_live_setters_agree() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperament_sources = read_sources(
            &format!("{root}Sounds/library/temperaments"),
            ".temperament.json",
        );
        let body_sources = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sound_sources =
            read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        let temperament_refs = temperament_sources
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let body_refs = body_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let sound_refs = sound_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let mut engine = ModalEngine::from_library_text(&library_text(&temperament_refs, &body_refs, &sound_refs))
            .expect("engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");

        assert_eq!(engine.get_param_f32("blue.axis").unwrap(), 0.0, "default");
        engine.set_blue_axis(0.153).expect("typed blue axis");
        assert_eq!(engine.blue_axis().unwrap(), 0.153);
        assert_eq!(engine.get_param_f32("blue.axis").unwrap(), 0.153);
        engine
            .set_param_f32("blue.axis", -0.474)
            .expect("generic blue axis");
        assert_eq!(engine.blue_axis().unwrap(), -0.474);
        let refused = engine
            .set_param_f32("blue.axis", 5.0)
            .expect_err("a Blue Axis position outside its range is refused");
        assert_eq!(refused.code(), ApiErrorCode::SoundValueOutOfRange);
        assert_eq!(engine.get_param_f32("blue.axis").unwrap(), -0.474);
        assert!(engine.set_param_f32("blue.axis", f32::NAN).is_err());

        let schema = engine.param_schema_json().expect("schema");
        assert!(schema.contains("\"blue.axis\""), "schema lists blue.axis");

        // At the Near Right position each of the three Blue Notes is bent by
        // its own amount: Me (nGen -5), Te (nGen -4) and Fi (nGen +4).
        engine.set_blue_axis(0.153).expect("Near Right");
        assert!((f64::from(engine.blue_axis().unwrap()) - 0.153).abs() < 1e-6);
        assert!((engine.blue_axis_delta_cents(-5) - 15.641).abs() < 1e-3);
        assert!((engine.blue_axis_delta_cents(-4) - 17.596).abs() < 1e-3);
        assert!((engine.blue_axis_delta_cents(4) + 17.488).abs() < 1e-3);
    }

    #[test]
    fn dtf0_note_off_survives_live_tuning_edit_through_api() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperament_sources = read_sources(
            &format!("{root}Sounds/library/temperaments"),
            ".temperament.json",
        );
        let body_sources = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sound_sources =
            read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        let temperament_refs = temperament_sources
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let body_refs = body_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let sound_refs = sound_sources.iter().map(String::as_str).collect::<Vec<_>>();

        let mut engine = ModalEngine::from_library_text(&library_text(&temperament_refs, &body_refs, &sound_refs))
            .expect("engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine.set_tone_diamond_y(0.0).expect("regular DTf0 path");
        engine
            .set_note_off_decay(100.0)
            .expect("fast release for test");

        engine.note_on_2032_auto(50, 0.9).expect("note on");
        assert!(engine.active_voice_count() > 0);
        engine
            .set_tuning_generator_cents(710.0)
            .expect("live tuning edit");
        engine.note_off_2032_auto(50).expect("note off");

        let mut left = vec![0.0; 96_000];
        let mut right = vec![0.0; 96_000];
        engine.render_stereo(&mut left, &mut right);

        assert_eq!(engine.active_voice_count(), 0);
    }

    #[test]
    fn modal_engine_transposes_reference_by_lattice_interval() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../");
        let temperament_sources = read_sources(
            &format!("{root}Sounds/library/temperaments"),
            ".temperament.json",
        );
        let body_sources = read_sources(&format!("{root}Sounds/library/bodies"), ".body.json");
        let sound_sources =
            read_sources(&format!("{root}Sounds/library/sounds"), ".melosound");
        let temperament_refs = temperament_sources
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let body_refs = body_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let sound_refs = sound_sources.iter().map(String::as_str).collect::<Vec<_>>();
        let mut engine = ModalEngine::from_library_text(&library_text(&temperament_refs, &body_refs, &sound_refs))
            .expect("engine");
        engine
            .set_instrument("Harpsichord")
            .expect("known instrument");
        engine
            .set_tuning_snapshot("syntonic", 700.0, 1200.0, 293.66, 2.0, 0.0, 0.0)
            .expect("syntonic tuning snapshot");

        let octave = engine
            .transpose_reference_by_lattice_interval(1, 0)
            .expect("octave transpose");
        assert!((octave - 587.32).abs() < 0.02);
        engine
            .set_tuning_reference_tone(293.66)
            .expect("reset reference");
        let major_second = engine
            .transpose_reference_by_lattice_interval(-1, 2)
            .expect("major second transpose");
        let expected = 293.66 * 2.0f32.powf(200.0 / 1200.0);
        assert!((major_second - expected).abs() < 0.02);
    }
}

// ============================================================================
// MeloPresto Theory wrappers — intervals, notes, scales, chords.
//
// Stable maker-facing DTOs + conversions over the `melo-intervals` /
// `melo-note` / `melo-scale` / `melo-chord` kernel crates (API-002: this layer
// calls the kernel, never duplicates it). Rich values cross the boundary as
// JSON strings, matching the geometry/DTf0 convention already used above.
// ============================================================================

/// A syntonic interval: its lattice vector, plus the MeloPresto label when it is a
/// named interval (e.g. `"M3"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntervalDto {
    pub nPer: i32,
    pub nGen: i32,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub name: Option<String>,
}

impl From<Interval> for IntervalDto {
    fn from(iv: Interval) -> Self {
        let v = iv.vector();
        Self {
            nPer: v.nPer,
            nGen: v.nGen,
            name: iv.label().map(|s| s.to_string()),
        }
    }
}

impl From<IntervalDto> for Interval {
    fn from(dto: IntervalDto) -> Self {
        // The vector is the interval; the name is a derived label (Theory.md
        // 1.1), so an inconsistent `name` never overrides `nPer`/`nGen`.
        Interval::raw(LatticeVec::new(dto.nPer, dto.nGen))
    }
}

/// A fully-placed note: a validated `(nPer, nGen)` lattice point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteDto {
    pub nPer: i32,
    pub nGen: i32,
}

impl From<Note> for NoteDto {
    fn from(note: Note) -> Self {
        let p = note.point();
        Self {
            nPer: p.nPer,
            nGen: p.nGen,
        }
    }
}

/// A scale: its interval cycle plus an optional catalog name. (Reconstructing a
/// scale from a DTO drops the name — names are catalog labels, not data.)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaleDto {
    pub cycle: Vec<IntervalDto>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub name: Option<String>,
}

impl From<&Scale> for ScaleDto {
    fn from(scale: &Scale) -> Self {
        Self {
            cycle: scale
                .cycle()
                .iter()
                .copied()
                .map(IntervalDto::from)
                .collect(),
            name: scale.name().map(|s| s.to_string()),
        }
    }
}

fn triad_quality_from_str(s: &str) -> Result<TriadQuality, ApiError> {
    match s.trim().to_ascii_lowercase().as_str() {
        "major" | "maj" => Ok(TriadQuality::Major),
        "minor" | "min" => Ok(TriadQuality::Minor),
        "diminished" | "dim" => Ok(TriadQuality::Diminished),
        "augmented" | "aug" => Ok(TriadQuality::Augmented),
        other => Err(error::api_error!(TheoryTriadQualityUnknown, format!("unknown triad quality: {other}"); text: other)),
    }
}

// --- intervals -------------------------------------------------------------

/// JSON array of every named MeloPresto interval (`P1`, `m2`, `M2`, … `P8`, plus the
/// augmented/diminished set).
pub fn interval_names_json() -> String {
    let list: Vec<IntervalDto> = ALL_INTERVAL_NAMES
        .iter()
        .map(|n| Interval::named(*n).into())
        .collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
}

/// Look up an interval by MeloPresto label (e.g. `"M3"`). Errors if unknown.
pub fn interval_for_label_json(label: &str) -> Result<String, ApiError> {
    let iv = Interval::from_label(label).ok_or_else(|| {
        error::api_error!(TheoryIntervalLabelUnknown, format!("unknown interval label: {label}"); text: label)
    })?;
    serde_json::to_string(&IntervalDto::from(iv)).map_err(error::json_reply_unwritable)
}

/// The interval at a lattice vector, naming it when the vector is a recognized
/// interval.
pub fn interval_for_vector_json(nPer: i32, nGen: i32) -> String {
    let vector = LatticeVec::new(nPer, nGen);
    let dto = IntervalDto {
        nPer,
        nGen,
        name: IntervalName::from_vector(vector).map(|n| n.label().to_string()),
    };
    serde_json::to_string(&dto).unwrap_or_else(|_| "{}".to_string())
}

// --- notes -----------------------------------------------------------------

/// Validate and describe a note at a lattice point. Errors if out of scope.
pub fn note_for_lattice_json(nPer: i32, nGen: i32) -> Result<String, ApiError> {
    let note = Note::from_lattice(nPer, nGen).map_err(ApiError::from)?;
    serde_json::to_string(&NoteDto::from(note)).map_err(error::json_reply_unwritable)
}

/// Transpose a note by a lattice vector. Errors if either end is out of scope.
pub fn note_transpose_json(
    nPer: i32,
    nGen: i32,
    by_nPer: i32,
    by_nGen: i32,
) -> Result<String, ApiError> {
    let note = Note::from_lattice(nPer, nGen).map_err(ApiError::from)?;
    let moved = note
        .transpose(LatticeVec::new(by_nPer, by_nGen))
        .map_err(ApiError::from)?;
    serde_json::to_string(&NoteDto::from(moved)).map_err(error::json_reply_unwritable)
}

// --- scales ----------------------------------------------------------------

fn scale_to_json(scale: &Scale) -> String {
    serde_json::to_string(&ScaleDto::from(scale)).unwrap_or_else(|_| "{}".to_string())
}

pub fn scale_diatonic_json() -> String {
    scale_to_json(&Scale::diatonic())
}
pub fn scale_major_pentatonic_json() -> String {
    scale_to_json(&Scale::major_pentatonic())
}
pub fn scale_harmonic_minor_json() -> String {
    scale_to_json(&Scale::harmonic_minor())
}
pub fn scale_blues_hexatonic_json() -> String {
    scale_to_json(&Scale::blues_hexatonic())
}

/// Build a scale from a JSON array of interval labels (e.g. `["M2","M2","m2",…]`).
pub fn scale_from_interval_labels_json(labels_json: &str) -> Result<String, ApiError> {
    let labels: Vec<String> = serde_json::from_str(labels_json)
        .map_err(|e| error::json_unreadable(ApiErrorCode::TheoryIntervalLabelsJsonUnreadable, &e, e.to_string()))?;
    let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
    let scale = Scale::from_interval_labels(&refs, None).map_err(ApiError::from)?;
    Ok(scale_to_json(&scale))
}


// --- interval-stacks -------------------------------------------------------

/// A named triad's interval-stack as a JSON array of interval names, lowest
/// first (`["M3","m3"]` for `"major"`). An interval-stack has no starting
/// note. `quality` is `"major"`, `"minor"`, `"diminished"` or `"augmented"`.
pub fn interval_stack_triad_json(quality: &str) -> Result<String, ApiError> {
    let stack = IntervalStack::triad(triad_quality_from_str(quality)?);
    let names: Vec<&str> = stack
        .intervals()
        .iter()
        .map(|interval| interval.label().expect("a triad's thirds are named intervals"))
        .collect();
    to_json(&names)
}

/// The notes an interval-stack gives when it is applied to the starting note
/// (`start_nPer`, `start_nGen`): `stack_json` is a JSON array of interval
/// names, lowest first (for example `["M3","m3"]`); the reply is a JSON array
/// of notes, the starting note first and then each interval stacked on the
/// note before it.
pub fn interval_stack_notes_json(stack_json: &str, start_nPer: i32, start_nGen: i32) -> Result<String, ApiError> {
    let labels: Vec<String> = serde_json::from_str(stack_json)
        .map_err(|e| error::json_unreadable(ApiErrorCode::TheoryIntervalStackJsonUnreadable, &e, e.to_string()))?;
    let intervals = labels
        .iter()
        .map(|label| {
            Interval::from_label(label).ok_or_else(|| {
                error::api_error!(TheoryIntervalLabelUnknown, format!("unknown interval label: {label}"); text: label)
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    let start = Note::from_lattice(start_nPer, start_nGen).map_err(ApiError::from)?;
    let notes: Vec<NoteDto> = IntervalStack::new(intervals)
        .apply(start)
        .map_err(ApiError::from)?
        .into_iter()
        .map(NoteDto::from)
        .collect();
    to_json(&notes)
}

#[cfg(test)]
mod theory_tests {
    use super::*;

    #[test]
    fn interval_dto_round_trips_named_and_raw() {
        let m3: IntervalDto = Interval::from_label("M3").unwrap().into();
        assert_eq!(m3.name.as_deref(), Some("M3"));
        assert_eq!(
            Interval::from(m3.clone()),
            Interval::from_label("M3").unwrap()
        );

        let raw = IntervalDto {
            nPer: 5,
            nGen: -9,
            name: None,
        };
        let back: IntervalDto = Interval::from(raw.clone()).into();
        assert_eq!(back.nPer, 5);
        assert_eq!(back.nGen, -9);
    }

    #[test]
    fn interval_dto_vector_is_authoritative_over_stale_name() {
        let stale = IntervalDto {
            nPer: 5,
            nGen: -9,
            name: Some("M3".to_string()),
        };
        assert_eq!(
            Interval::from(stale).vector(),
            LatticeVec::new(5, -9),
            "the vector is the interval; the name is a label (Theory.md 1.1)"
        );
    }

    #[test]
    fn note_dto_round_trips_and_rejects_out_of_scope() {
        let json = note_for_lattice_json(0, 0).expect("origin is in scope");
        let dto: NoteDto = serde_json::from_str(&json).unwrap();
        assert_eq!(dto, NoteDto { nPer: 0, nGen: 0 });
        assert!(note_for_lattice_json(10_000, 10_000).is_err());
    }

    #[test]
    fn diatonic_scale_has_seven_steps() {
        let dto: ScaleDto = serde_json::from_str(&scale_diatonic_json()).unwrap();
        assert_eq!(dto.cycle.len(), 7);
        assert_eq!(dto.name.as_deref(), Some("diatonic"));
    }

    #[test]
    fn major_triad_has_three_notes() {
        let stack_json = interval_stack_triad_json("major").unwrap();
        assert_eq!(stack_json, r#"["M3","m3"]"#);
        let notes_json = interval_stack_notes_json(&stack_json, 1, -2).unwrap();
        let notes: Vec<NoteDto> = serde_json::from_str(&notes_json).unwrap();
        assert_eq!(notes, [NoteDto { nPer: 1, nGen: -2 }, NoteDto { nPer: -1, nGen: 2 }, NoteDto { nPer: 1, nGen: -1 }]);
        assert!(interval_stack_triad_json("bogus").is_err());
    }

    #[test]
    fn diminished_unison_is_listed_and_resolves_in_both_directions() {
        let expected = serde_json::json!({"name": "d1", "nPer": 4, "nGen": -7});
        let names: Vec<serde_json::Value> = serde_json::from_str(&interval_names_json()).unwrap();
        assert_eq!(names.get(80), Some(&expected));
        for json in [interval_for_label_json("d1").unwrap(), interval_for_vector_json(4, -7)] {
            assert_eq!(serde_json::from_str::<serde_json::Value>(&json).unwrap(), expected);
        }
    }

    #[test]
    fn interval_names_json_lists_the_full_set() {
        let list: Vec<IntervalDto> = serde_json::from_str(&interval_names_json()).unwrap();
        assert_eq!(list.len(), ALL_INTERVAL_NAMES.len());
        assert!(list.iter().any(|i| i.name.as_deref() == Some("P8")));
    }

    fn melo_staff_state_v1_reference_json() -> String {
        let configuration=melo_staff_default_configuration_v3_json().unwrap();
        let root=melo_staff_default_reference_timeline_v1_json().unwrap();
        melo_staff_request_v3_json(&format!(r#"[{{"at":{{"numerator":0,"denominator":1}},"configuration":{configuration}}}]"#),&root,r#"{"numerator":0,"denominator":1}"#).unwrap()
    }

    #[test]
    fn melo_staff_state_v1_validates_and_projects_through_json_seam() {
        let state = melo_staff_state_v1_reference_json();
        melo_staff_state_v1_validate_json(&state).unwrap();
        let lines: serde_json::Value =
            serde_json::from_str(&melo_staff_state_v1_staff_lines_json(&state).unwrap()).unwrap();
        assert_eq!(lines.as_array().unwrap().len(), 12);
        assert_eq!(lines[0]["ordinate"], 0.0);
        let dots: serde_json::Value =
            serde_json::from_str(&melo_staff_state_v1_scale_dots_json(&state).unwrap()).unwrap();
        assert_eq!(dots.as_array().unwrap().len(), 7);
    }

    #[test]
    fn melo_staff_state_v1_rejects_invalid_states_through_json_seam() {
        let bad_period = melo_staff_state_v1_reference_json().replace("1200.0", "1201.0");
        assert!(melo_staff_state_v1_validate_json(&bad_period).is_err());
        let mut two_references:serde_json::Value=serde_json::from_str(&melo_staff_state_v1_reference_json()).unwrap();
        two_references["reference"]=serde_json::json!({"frequency-hz":{"hertz":293.665}});
        assert!(melo_staff_state_v1_validate_json(&two_references.to_string()).is_err());
        assert!(melo_staff_state_v1_validate_json("not json").is_err());
    }

    #[test]
    fn melo_staff_state_v1_fallback_and_noteheads_come_from_the_kernel() {
        let state = melo_staff_state_v1_reference_json();
        let fallback: serde_json::Value =
            serde_json::from_str(&melo_staff_state_v1_fallback_pitch_json(&state, 0, 0).unwrap())
                .unwrap();
        assert_eq!(fallback["step"], "D");
        assert_eq!(fallback["alter"], 0);
        assert_eq!(fallback["octave"], 4);
        assert_eq!(fallback["anchor"], "explicit-reference");
        assert!(melo_staff_state_v1_fallback_pitch_json(&state, 0, 18).is_err());
        // Raw callers can pass any i32 register; extreme values must surface
        // as errors through the JSON seam, never wrap or panic (adversarial
        // review 2026-08-25, key-number sibling of the octave-overflow family).
        assert!(melo_staff_state_v1_fallback_pitch_json(&state, i32::MAX, 0).is_err());
        assert!(melo_staff_state_v1_fallback_pitch_json(&state, i32::MIN, 0).is_err());
        assert!(melo_staff_state_v1_tonic_pitch_label_in_period_json(&state, i32::MAX).is_err());
        assert!(melo_staff_state_v1_tonic_pitch_label_in_period_json(&state, i32::MIN).is_err());
        assert_eq!(
            melo_staff_state_v1_notehead_class(0).unwrap(),
            "conventional"
        );
        assert_eq!(
            melo_staff_state_v1_notehead_class(4).unwrap(),
            "triangle-vertex-up"
        );
        assert!(melo_staff_state_v1_notehead_class(18).is_err());
    }

    const MELO_STAFF_TEST_STATE: &str = r#"{"schema":"melostaff-request-v3","configuration":{
        "scale": ["M2","m2","M2","M2","M2","m2","M2"],
        "collection_rotation": 0, "mode_rotation": 0,
        "generator_cents": 700.0, "period_cents": 1200.0,
        "embedding": {"large_steps": 5, "small_steps": 2},
        "extent":{"lower":{"nPer":1,"nGen":-2},"upper":{"nPer":2,"nGen":-2}},"schema":"melostaff-v3"},"reference_timeline":{"schema":"melostaff-reference-v1","initial":{"step":"D","alter":0,"octave":4},"events":[]},"at":{"numerator":0,"denominator":1},"initial_generator_cents":700.0,"initial_period_cents":1200.0,"tunings":[]}"#;

    #[test]
    fn melo_staff_tonic_ambit_and_entry_seams_round_trip() {
        // Bounded walk Do(0,-2)..Do(1,-2), then the plagal wander.
        let bounded =
            r#"{"notes":[{"nPer":0,"nGen":-2},{"nPer":-1,"nGen":0},{"nPer":1,"nGen":-2}]}"#;
        let analysis: serde_json::Value = serde_json::from_str(
            &melo_staff_state_v1_tonic_ambit_json(MELO_STAFF_TEST_STATE, bounded).unwrap(),
        )
        .unwrap();
        assert_eq!(analysis, "tonic-bounded");
        let plagal =
            r#"{"notes":[{"nPer":-1,"nGen":-1},{"nPer":0,"nGen":-2},{"nPer":-1,"nGen":0}]}"#;
        let analysis: serde_json::Value = serde_json::from_str(
            &melo_staff_state_v1_tonic_ambit_json(MELO_STAFF_TEST_STATE, plagal).unwrap(),
        )
        .unwrap();
        assert_eq!(analysis, "tonic-centered");

        // Entry conversion matches the pinned fixture identities.
        let note: serde_json::Value = serde_json::from_str(
            &melo_staff_state_v1_note_from_standard_pitch_json(MELO_STAFF_TEST_STATE, 'C', 0, 4)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            (note["nPer"].as_i64(), note["nGen"].as_i64()),
            (Some(1), Some(-2))
        );
        assert!(melo_staff_state_v1_note_from_standard_pitch_json(
            MELO_STAFF_TEST_STATE,
            'H',
            0,
            4
        )
        .is_err());
        // Raw callers can pass any i32 octave; extreme values must surface as
        // errors through the JSON seam, never wrap or panic (adversarial
        // review 2026-08-25, conventional-entry cousin of the key-number
        // overflow family).
        assert!(melo_staff_state_v1_note_from_standard_pitch_json(
            MELO_STAFF_TEST_STATE,
            'C',
            0,
            i32::MAX
        )
        .is_err());
        assert!(melo_staff_state_v1_note_from_standard_pitch_json(
            MELO_STAFF_TEST_STATE,
            'C',
            0,
            i32::MIN
        )
        .is_err());
    }


}

mod stated_state;
pub use stated_state::{
    blue_axis_bend_cents, note_frequency, note_partials, note_start_event, transposed_reference_pitch, NoteFrequencyDto, NotePartialDto, NotePartialsStorage,
    PartialShapingDto, TemperamentData,
};

mod native_tuning;
mod error_sound;
pub use native_tuning::{
    captured_realtime_snapshot, create_realtime_snapshot, prepare_modal_realtime_snapshot, syntonic_realtime_snapshot,
};

mod midi_ci_session;
pub use midi_ci_session::{MidiCiResult, NativeMidiCi};
