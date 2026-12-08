#![allow(non_snake_case)]
//! `melo-staff` — the canonical MeloPresto Staff version-1 semantic model.
//!
//! Composes the existing Kernel authorities — `melo-note-class` (35-class
//! vocabulary, accidental bands), `melo-scale` (interval cycles, Re-centered
//! placement), `melo-octave` (syntonic octave numbering), and `dt-geometry`
//! (finite MOS lane embeddings, projected lines, collision grouping) — into
//! one versioned staff state plus its derived engraving semantics. It owns no
//! duplicate arithmetic: lane projection stays in `dt-geometry`, note-class
//! naming stays in `melo-note-class` (`ARCH-001`, `NAM-005`).
//!
//! Everything here is renderer-neutral (`ARCH-004`): ordinates are normalized
//! period fractions relative to Do, never screen coordinates. Do is the
//! tuning-invariant vertical origin; the Do-relative frame is applied as a
//! translation over the generic geometry, never by moving its origin.

pub mod glyphs;

mod ambit;
use ambit::estimate_balance;

mod reference;
mod state_v3;
mod request_v3;
mod continuous_tuning;
mod tone_diamond;
mod error;
pub use error::{AnalysisError, ExtentError, MeloStaffError, ReferenceError, TrajectoryError};
pub use continuous_tuning::ContinuousTuningSegment;
pub use tone_diamond::ToneDiamondPointV1;
pub use reference::{parse_relative_interval, relative_interval_text, CheckAfterReading, ReferenceProjection, ReferenceTimeline, RelativeKeyEvent, ScoreTime, SpelledPitch, TuningAt};
pub use state_v3::StaffConfigurationV3;
pub use request_v3::{StaffConfigurationAt, StaffRequestV3};

use dt_geometry::IsotoneLaneDefinition;
use dt_lattice::LatticePoint;
use melo_note_class::{AccidentalKind, NoteClass};
use melo_octave::octave_number;
use melo_scale::Scale;
use serde::{Deserialize, Serialize};

/// Letters of the stack of fifths in chain order; Fa sits at the F origin.
/// The alterations a conventional spelling writes: a double flat to a
/// double sharp.
const SPELLED_ALTERATIONS: std::ops::RangeInclusive<i32> = -2..=2;

const FIFTH_CHAIN_LETTERS: [char; 7] = ['F', 'C', 'G', 'D', 'A', 'E', 'B'];

/// Contract identifier carried by serialized state and conformance vectors.
pub const MELO_STAFF_CONTRACT_VERSION: &str = "melostaff-request-v3";

/// The diatonic staff's valid generator range in cents — Blackwood's
/// "range of recognizable diatonic tunings" as generalized in
/// Milne-Sethares-Plamondon 2007: the Farey-derived MOS interval
/// alpha*p/q < beta < alpha*r/s with p/q, r/s adjacent in the Farey
/// sequence of order c-1. For the diatonic scale (c = 7): 4/7 and 3/5,
/// i.e. exactly 1200*4/7 (~685.714, the 7-TET endpoint) to 1200*3/5
/// (720, the 5-TET endpoint), both exclusive (owner ruling 2026-08-15:
/// Farey-exact values, never a rounded approximation). The Kernel-owned
/// fact every tuning control's bounds derive from; VTR gating uses the
/// same interval.
pub const DIATONIC_GENERATOR_RANGE_V1: (f64, f64) = (1200.0 * 4.0 / 7.0, 1200.0 * 3.0 / 5.0);

/// Version-1 fixed period. `dt-geometry` stays fully generic; the 1200-cent
/// constraint is a MeloPresto Staff v1 policy enforced here, not in geometry.
pub const PERIOD_CENTS_V1: f64 = 1200.0;
/// Owner correction 2026-09-08: an empty default's window edge that lies
/// within this many cents of a visible ratio line counts as on that line, so
/// tempering (So at 700 cents against its 702-cent line, Re at 200 against
/// 204, La at 900 against 884) never pushes the staff a whole row past the
/// ratio line the range puts it on. Above the largest 5-limit discrepancy
/// at a 700-cent generator (16 cents) and under half the smallest gap
/// between visible lines (Ti to Do, 112 cents), so it can never skip a line.
pub const EMPTY_EDGE_SNAP_CENTS_V1: f64 = 25.0;

/// Numeric tolerance for the v1 period constraint and for trajectory
/// continuity at shared segment endpoints, in cents.
pub const CENTS_TOLERANCE_V1: f64 = 1e-6;

/// Coincidence epsilon used when grouping projected staff lines, as a
/// normalized period fraction (the `dt-geometry` `coincidence_epsilon`).
pub const COINCIDENCE_EPSILON_V1: f64 = 1e-9;

/// The generator coordinate of Do in the 35-class vocabulary.
const DO_NGEN: i32 = -2;

/// Canonical fixed Just Intonation ratio-line scaffold between adjacent
/// Do-lines: ratio, numerator, denominator, prime limit, and syntonic mapping
/// in generators above Do. The bounding Do-line is represented separately as
/// `1/1` because it is the 2-limit period boundary rather than an interior
/// scaffold line.
const RATIO_LINE_TABLE_V1: [(&str, f64, f64, u8, i32); 12] = [
    ("9/8", 9.0, 8.0, 3, 2),
    ("4/3", 4.0, 3.0, 3, -1),
    ("3/2", 3.0, 2.0, 3, 1),
    ("5/4", 5.0, 4.0, 5, 4),
    ("5/3", 5.0, 3.0, 5, 3),
    ("15/8", 15.0, 8.0, 5, 5),
    ("7/6", 7.0, 6.0, 7, 9),
    ("7/5", 7.0, 5.0, 7, 6),
    ("7/4", 7.0, 4.0, 7, 10),
    ("11/9", 11.0, 9.0, 11, -15),
    ("11/8", 11.0, 8.0, 11, -13),
    ("11/6", 11.0, 6.0, 11, -14),
];

fn canonical_ratio_line_cents(ratio: &str) -> Option<f64> {
    if ratio == "1/1" {
        return Some(0.0);
    }
    RATIO_LINE_TABLE_V1
        .iter()
        .find(|entry| entry.0 == ratio)
        .map(|entry| PERIOD_CENTS_V1 * (entry.1 / entry.2).log2())
}

/// Finite Moment-of-Symmetry embedding selection, validated through
/// `dt_geometry::IsotoneLaneDefinition::mos_embedding`.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MosEmbeddingV1 {
    pub large_steps: u16,
    pub small_steps: u16,
}

impl MosEmbeddingV1 {
    fn definition(self) -> Result<IsotoneLaneDefinition, MeloStaffError> {
        IsotoneLaneDefinition::mos_embedding(self.large_steps, self.small_steps).map_err(|error| {
            MeloStaffError::Embedding(error)
        })
    }
}

/// One position in the unbounded MeloPresto pitch lattice.
#[allow(non_snake_case)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LatticePositionV1 {
    pub nPer: i32,
    pub nGen: i32,
}

/// Finite displayed extent, expressed by its inclusive lower and upper
/// lattice positions. Neither endpoint is required to be Do.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffExtentV1 {
    pub lower: LatticePositionV1,
    pub upper: LatticePositionV1,
}

/// One fixed ratio-line endpoint of a displayed staff. `period` counts from
/// the first Do-line at or above the state's lattice-extent lower endpoint;
/// `ratio` is `1/1` or one member of the canonical N-limit scaffold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RatioLineBoundaryV1 {
    pub period: i32,
    pub ratio: String,
}

/// Inclusive lower and upper fixed ratio-lines of a deliberately trimmed
/// displayed staff. This is presentation geometry, distinct from the state's
/// lattice extent, which remains the written-note coverage authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RatioLineExtentV1 {
    pub lower: RatioLineBoundaryV1,
    pub upper: RatioLineBoundaryV1,
}

/// A vocal part's role in Kernel-owned default extent derivation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VocalPartRoleV1 {
    Soprano,
    Alto,
    Tenor,
    Bass,
}

/// Disposable resolved staff state; persist StaffConfigurationV3 and ReferenceTimeline.
///
/// ```compile_fail
/// fn cannot_store(state: &melo_staff::MeloStaffStateV2) {
///     serde_json::to_string(state).unwrap();
/// }
/// ```
/// ```compile_fail
/// fn cannot_load(text: &str) {
///     let _: melo_staff::MeloStaffStateV2 = serde_json::from_str(text).unwrap();
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct MeloStaffStateV2 {
    /// The defining ordered interval cycle (MeloPresto convention: the defining
    /// cycle starts on Re), as `melo-intervals` labels, e.g. `"M2"`.
    /// The cycle itself is the authority; memberships are derived.
    pub scale: Vec<String>,
    /// Rotation placing the scale collection within the 35-note vocabulary
    /// (the Parallel Minor Notes at -3, the Parallel Major Notes at +3, and
    /// every other translated placement). Zero is the Re0-Centered placement.
    pub collection_rotation: i32,
    /// Starting position within the placed scale's interval cycle — the
    /// mode/tonic relationship. Distinct from `collection_rotation`.
    pub mode_rotation: u32,
    /// Regular-tuning generator size in cents; must be finite.
    pub generator_cents: f64,
    /// Period in cents; constrained to exactly 1200 for version 1.
    pub period_cents: f64,
    /// Finite MOS embedding selection.
    pub embedding: MosEmbeddingV1,
    /// Finite displayed extent with explicit lattice endpoints.
    pub extent: StaffExtentV1,
    /// The DECLARED tonic-ambit analysis (owner Q4 rider: derived at
    /// authoring and saved; `None` means not yet declared — an absence,
    /// not a third analysis state). First-class on the V2 contract,
    /// superseding the Milestone-1 side DTO.
    /// The song-wide tonic ambit repeated in per-staff carriers for transport.
    /// It has one spelling and no alias, so that it has one authority.
    pub tonic_ambit: Option<TonicAmbitV1>,
    /// The Tone Diamond point in effect at this state's time; `None` means no
    /// point is stated, and notes sound at the regular temperament's pitches.
    pub tone_diamond: Option<ToneDiamondPointV1>,
    /// Disposable projection of the composition’s spelled reference and relative history.
    pub reference: ReferenceProjection,
}

/// One lane identity on a staff line (a `dt-geometry` lane, re-expressed
/// without exposing geometry types in this crate's public surface).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffLaneV1 {
    pub nGen: i32,
    /// True when the lane belongs to the scale span of the MOS embedding,
    /// false when it belongs to the surrounding embedding span.
    pub scale_role: bool,
}

/// One visible staff line: a Do-relative normalized ordinate in `[0, 1)`
/// carrying every coincident lane identity in deterministic order
/// (ascending `|nGen|`, ties by ascending `nGen`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaffLineV1 {
    pub ordinate: f64,
    pub lanes: Vec<StaffLaneV1>,
}

/// A note's derived vertical placement: Do-relative normalized ordinate plus
/// the Do-bounded register the note falls in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NotePlacementV1 {
    pub ordinate: f64,
    pub register: i32,
}

/// One scale-dot stack: coincident dots share an ordinate and are ordered
/// front-to-back by ascending `|nGen|` (ties by ascending `nGen`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaleDotStackV1 {
    pub ordinate: f64,
    /// Complete member list, front first (ascending `|nGen|`).
    pub front_to_back: Vec<i32>,
}

/// Actual scale-dot occurrences in a requested displayed span. Unlike periodic
/// class stacks, every member identifies one particular note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaleDotOccurrenceV1 {
    pub cents: f64,
    pub members: Vec<LatticePositionV1>,
}

/// Semantic notehead classes. The renderer maps these to drawn shapes; the
/// Kernel never serializes drawing coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoteheadClassV1 {
    /// Natural set: no MeloPresto glyph — renderers use their platform-default
    /// notehead (owner ruling 2026-08-13). JiMS defines head shapes only
    /// for the non-natural sets.
    Conventional,
    /// Sharp set: triangle, vertex up.
    TriangleVertexUp,
    /// Flat set: triangle, vertex down.
    TriangleVertexDown,
    /// Double-sharp set: square, vertex up.
    SquareVertexUp,
    /// Double-flat set: square, edge up.
    SquareEdgeUp,
}

/// Whether the standard-MusicXML fallback pitch was anchored by an explicit
/// reference or by the inferred Re0-to-D4 compatibility convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FallbackAnchorV1 {
    ExplicitReference,
    InferredRe0D4,
}

/// Kernel-derived ordinary MusicXML pitch projection. Transport layers carry
/// this result; they never compute it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FallbackPitchV1 {
    /// MusicXML step letter `A`..`G`.
    pub step: char,
    /// MusicXML alter in `-2..=2`, derived from the accidental band.
    pub alter: i32,
    /// MusicXML octave number (Re0 anchors to D4 when inferred).
    pub octave: i32,
    pub anchor: FallbackAnchorV1,
}

/// One normalized cubic-Bezier control point: `time` in `[0, 1]` across the
/// segment, `value_cents` finite.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ControlPointV1 {
    pub time: f64,
    pub value_cents: f64,
}

/// Segment interpolation: linear, or cubic Bezier with exactly two
/// intermediate control points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InterpolationV1 {
    Linear,
    CubicBezier { controls: [ControlPointV1; 2] },
}

/// One score-time segment of a printed tuning trajectory, in MusicXML
/// divisions. Duration must be positive; values must be finite.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrajectorySegmentV1 {
    pub start_divisions: i64,
    pub duration_divisions: i64,
    pub start_cents: f64,
    pub end_cents: f64,
    pub interpolation: InterpolationV1,
}

/// A printed continuous-tuning trajectory: ordered, gapless, non-overlapping
/// segments whose shared endpoints agree within [`CENTS_TOLERANCE_V1`].
/// Temperament identity is deliberately not representable here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratorTuningTrajectoryV1 {
    pub segments: Vec<TrajectorySegmentV1>,
}

/// Deterministic collision-group order: ascending `|nGen|`, ties by
/// ascending `nGen` — the settled "lower `|nGen|` closer to the front" rule.
fn front_order_key(nGen: i32) -> (i64, i32) {
    (i64::from(nGen).abs(), nGen)
}

/// Snap-and-wrap a raw period count into `(floor_periods, ordinate)` with the
/// same coincidence handling `dt-geometry` applies to its own lines.
fn wrap_ordinate(raw_periods: f64) -> (i32, f64) {
    let mut lower = raw_periods.floor();
    let mut ordinate = raw_periods - lower;
    if ordinate <= COINCIDENCE_EPSILON_V1 {
        ordinate = 0.0;
    } else if 1.0 - ordinate <= COINCIDENCE_EPSILON_V1 {
        lower += 1.0;
        ordinate = 0.0;
    }
    (lower as i32, ordinate)
}

impl MeloStaffStateV2 {
    fn translated_pitch(
        &self,
        n_per: i32,
        n_gen: i32,
        periods: i64,
        generators: i64,
        ji_map: &dt_tuning::Dtf0JiMap,
    ) -> Result<NoteSoundingPitchV1, MeloStaffError> {
        let position = |value: i64| {
            i32::try_from(value).map_err(|_| MeloStaffError::Analysis(AnalysisError::TranspositionOutOfRange { value }))
        };
        self.note_sounding_pitch(
            position(i64::from(n_per) + periods)?,
            position(i64::from(n_gen) + generators)?,
            ji_map,
        )
    }

    /// Traditional notation boundary: invert the octave/fifth basis
    /// (7,12)/(4,7) from signed diatonic steps and chromatic keys. Apply the
    /// resulting structural interval in the actual tuning, never 12-TET cents.
    pub fn transpose_note(
        &self,
        n_per: i32,
        n_gen: i32,
        steps: i32,
        keys: i32,
        ji_map: &dt_tuning::Dtf0JiMap,
    ) -> Result<NoteSoundingPitchV1, MeloStaffError> {
        self.note_sounding_pitch(n_per, n_gen, ji_map)?;
        self.translated_pitch(
            n_per,
            n_gen,
            7 * i64::from(steps) - 4 * i64::from(keys),
            7 * i64::from(keys) - 12 * i64::from(steps),
            ji_map,
        )
    }

    /// Validate every field against its owning authority: the scale cycle
    /// through `melo-scale`, the embedding through `dt-geometry`, the period
    /// against the v1 constraint, the reference against its range rules.
    pub fn validate(&self) -> Result<(), MeloStaffError> {
        self.validated_scale()?;
        if !self.generator_cents.is_finite() {
            return Err(MeloStaffError::NonFiniteGenerator);
        }
        if !self.period_cents.is_finite()
            || (self.period_cents - PERIOD_CENTS_V1).abs() > CENTS_TOLERANCE_V1
        {
            return Err(MeloStaffError::PeriodNot1200 {
                period_cents: self.period_cents,
            });
        }
        self.embedding.definition()?;
        self.validate_lattice_position(self.extent.lower)?;
        self.validate_lattice_position(self.extent.upper)?;
        if self.lattice_cents(self.extent.lower) > self.lattice_cents(self.extent.upper) {
            return Err(MeloStaffError::Extent(ExtentError::LowerAboveUpper));
        }
        let frequency = self.reference.frequency_hz();
        if !(frequency.is_finite() && frequency > 0.0) {
            return Err(MeloStaffError::Reference(ReferenceError::ResolvedReferenceNoFrequency { frequency_hz: frequency }));
        }
        // A stated point is checked by `DtTuning`'s own rule, not a copy of it.
        if self.tone_diamond.is_some() {
            self.dt_tuning()?;
        }
        Ok(())
    }

    /// This state's current tuning as the sound side holds it: the period,
    /// the generator, Re0's frequency and the Tone Diamond point (the neutral
    /// point when none is stated).
    pub fn dt_tuning(&self) -> Result<dt_tuning::DtTuning, MeloStaffError> {
        tone_diamond::staff_tuning(
            self.period_cents,
            self.generator_cents,
            self.reference_frequency_hz(),
            self.tone_diamond,
        )
    }

    /// The one frequency calculation (owner ruling 2026-11-14): the note at
    /// `(nPer, nGen)` under this state's tuning and the temperament's
    /// just-intonation pitches `ji_map`, by `dt_tuning::lattice_frequency`,
    /// the function sound production uses.
    fn lattice_frequency(
        &self,
        nPer: i32,
        nGen: i32,
        ji_map: &dt_tuning::Dtf0JiMap,
    ) -> Result<dt_tuning::LatticeFrequency, MeloStaffError> {
        let tuning = self.dt_tuning()?;
        let k = i16::try_from(nGen).map_err(|_| MeloStaffError::OutOfScope { nGen })?;
        let Ok(j) = i16::try_from(nPer) else {
            // More periods from Re0 than the lattice holds: the note is
            // above or below every finite frequency.
            let frequency_hz = if nPer > 0 { f64::INFINITY } else { 0.0 };
            return Err(MeloStaffError::Analysis(AnalysisError::SoundingFrequencyNotPositive { frequency_hz }));
        };
        Ok(dt_tuning::lattice_frequency(j, k, &tuning, ji_map))
    }

    fn validate_lattice_position(&self, position: LatticePositionV1) -> Result<(), MeloStaffError> {
        NoteClass::from_nGen(position.nGen)
            .map(|_| ())
            .map_err(|error| MeloStaffError::OutOfScope { nGen: error.nGen })
    }

    fn lattice_cents(&self, position: LatticePositionV1) -> f64 {
        f64::from(position.nPer) * self.period_cents
            + f64::from(position.nGen) * self.generator_cents
    }

    fn validated_scale(&self) -> Result<Scale, MeloStaffError> {
        let labels: Vec<&str> = self.scale.iter().map(String::as_str).collect();
        Scale::from_interval_labels(&labels, None).map_err(MeloStaffError::Scale)
    }

    /// Derived staff lines for this state: the finite MOS embedding projected
    /// at `generator_cents` by `dt-geometry`, then translated so Do sits at
    /// ordinate zero. Coincident identities stay grouped; every member is
    /// retained; members are ordered by the settled front-order key.
    pub fn staff_lines(&self) -> Result<Vec<StaffLineV1>, MeloStaffError> {
        self.validate()?;
        let definition = self.embedding.definition()?;
        let projected = definition
            .lines_in_period(
                self.period_cents,
                self.generator_cents,
                COINCIDENCE_EPSILON_V1,
            )
            .map_err(MeloStaffError::Embedding)?;

        // The generic projection anchors ordinate zero at the lane frame's
        // own origin. Translate to the Do-relative frame: Do's ordinate in
        // that frame is subtracted from every line, wrapping within the
        // period. This is a translation over the generic geometry, not a
        // change of its origin.
        let ratio = self.generator_cents / self.period_cents;
        let (_, do_ordinate) = wrap_ordinate(f64::from(DO_NGEN) * ratio);

        let mut lines: Vec<StaffLineV1> = projected
            .into_iter()
            .map(|line| {
                let mut shifted = line.normalized_ordinate - do_ordinate;
                if shifted < 0.0 {
                    shifted += 1.0;
                }
                if shifted <= COINCIDENCE_EPSILON_V1 || 1.0 - shifted <= COINCIDENCE_EPSILON_V1 {
                    shifted = 0.0;
                }
                let mut lanes: Vec<StaffLaneV1> = line
                    .lanes
                    .into_iter()
                    .map(|lane| StaffLaneV1 {
                        nGen: lane.lattice_point.nGen,
                        scale_role: lane.role == dt_geometry::IsotoneLaneRole::Scale,
                    })
                    .collect();
                lanes.sort_by_key(|lane| front_order_key(lane.nGen));
                StaffLineV1 {
                    ordinate: shifted,
                    lanes,
                }
            })
            .collect();
        lines.sort_by(|left, right| left.ordinate.total_cmp(&right.ordinate));
        Ok(lines)
    }

    /// Derived Do-relative placement of a note at lattice point
    /// `(nPer, nGen)`: its normalized ordinate above the nearest Do at or
    /// below it, and the octave register of that bounding Do.
    pub fn note_placement(&self, nPer: i32, nGen: i32) -> Result<NotePlacementV1, MeloStaffError> {
        self.validate()?;
        NoteClass::from_nGen(nGen)
            .map_err(|error| MeloStaffError::OutOfScope { nGen: error.nGen })?;
        let ratio = self.generator_cents / self.period_cents;
        let raw = f64::from(nGen - DO_NGEN) * ratio;
        let (lower, ordinate) = wrap_ordinate(raw);
        // The bounding Do one period below Do-register r sits at lattice
        // point (r + 1, DO_NGEN): octave_number(r + 1, -2) == r.
        let register = octave_number(LatticePoint::new(nPer, DO_NGEN))
            .map_err(|_| MeloStaffError::OctaveOverflow { nPer })?
            .as_i32()
            .checked_add(lower)
            .ok_or(MeloStaffError::OctaveOverflow { nPer })?;
        Ok(NotePlacementV1 { ordinate, register })
    }

    /// The placed collection's members in staff order: ascending
    /// Do-relative ordinate, ties broken by the settled front-order key.
    /// This is the vertical order the scale dots occupy in one register.
    fn members_in_staff_order(&self) -> Result<Vec<(f64, i32)>, MeloStaffError> {
        let members = self.placed_collection()?;
        let ratio = self.generator_cents / self.period_cents;
        let mut placed: Vec<(f64, i32)> = members
            .into_iter()
            .map(|nGen| {
                let (_, ordinate) = wrap_ordinate(f64::from(nGen - DO_NGEN) * ratio);
                (ordinate, nGen)
            })
            .collect();
        placed.sort_by(|left, right| {
            left.0
                .total_cmp(&right.0)
                .then_with(|| front_order_key(left.1).cmp(&front_order_key(right.1)))
        });
        Ok(placed)
    }

    /// The current tonic member: `mode_rotation` steps up the placed
    /// collection in staff order. The tonic indicator marks the mode's
    /// tonic — Do-mode puts it on Do, Re-mode on Re, La-mode on La (owner
    /// ruling 2026-08-13: JiMS is movable-tonic; a tonic fixed at Do would
    /// make the indicator redundant). Index 0 is the member on or nearest
    /// above the lower Do boundary, so the default state (mode_rotation 0,
    /// White collection) is Do-mode. In the parallel-minor case
    /// (collection_rotation shifted, mode_rotation unchanged) the tonic
    /// stays over Do while the dots rotate behind it — the Parallel Minor
    /// Notes invariant falls out of the derivation rather than being pinned.
    pub fn tonic_member(&self) -> Result<(f64, i32), MeloStaffError> {
        // Owner finding 2026-08-16: the tonic is an IDENTITY, not a cents
        // rank. Counting `mode_rotation` members up the CURRENT-tuning
        // staff order slips at the range edges — at exactly 720 cents Ti
        // wraps onto Do and sorts before Re, so La-mode's index 5 landed
        // on So. The positional-from-Do rule stays (it is what makes the
        // Parallel Minor Notes invariant fall out), but the ORDER is
        // taken at the canonical 12-TET generator, strictly inside the
        // range where the diatonic degree order is unambiguous; the
        // member's ordinate is then reported at the current generator.
        self.validate()?;
        let order = self.members_in_degree_order()?;
        let index = (self.mode_rotation as usize) % order.len();
        let n_gen = order[index];
        let ratio = self.generator_cents / self.period_cents;
        let (_, ordinate) = wrap_ordinate(f64::from(n_gen - DO_NGEN) * ratio);
        Ok((ordinate, n_gen))
    }

    /// The tonic indicator's Do-relative ordinate: its member's placement.
    pub fn tonic_ordinate(&self) -> Result<f64, MeloStaffError> {
        Ok(self.tonic_member()?.0)
    }

    /// The tonic indicator's position in cents above Do — Kernel-owned for
    /// every mode (movable tonic, owner ruling 2026-08-13): Do-mode is 0,
    /// La-mode is La's ordinate, never a renderer-side index guess.
    pub fn tonic_cents_above_do(&self) -> Result<f64, MeloStaffError> {
        Ok(self.tonic_ordinate()? * self.period_cents)
    }

    fn class_cents_above_extent_lower(&self, nGen: i32) -> Result<f64, MeloStaffError> {
        self.validate_lattice_position(LatticePositionV1 { nPer: 0, nGen })?;
        let lower_cents = self.lattice_cents(self.extent.lower);
        // The class identity is already known. Translate its periodic row
        // into this frame; do not select a different lattice note by pitch.
        let mut cents =
            (f64::from(nGen) * self.generator_cents - lower_cents).rem_euclid(self.period_cents);
        if cents >= self.period_cents - CENTS_TOLERANCE_V1 {
            cents = 0.0;
        }
        Ok(cents)
    }

    /// The first Do instance at or above the stored extent's lower endpoint,
    /// expressed in the frame coordinates consumed by renderers.
    pub fn do_cents_above_extent_lower(&self) -> Result<f64, MeloStaffError> {
        self.validate()?;
        self.class_cents_above_extent_lower(DO_NGEN)
    }

    /// The first current-tonic instance at or above the stored extent's lower
    /// endpoint, expressed in the frame coordinates consumed by renderers.
    pub fn tonic_cents_above_extent_lower(&self) -> Result<f64, MeloStaffError> {
        self.validate()?;
        let (_, tonic_nGen) = self.tonic_member()?;
        self.class_cents_above_extent_lower(tonic_nGen)
    }

    /// The Just Intonation staff-line scaffold with Valid Tuning Range
    /// (VTR) gating — owner rulings 1a/2a, 2026-08-14. Every line is a
    /// tuning-independent ratio fact drawn at its exact just cents; the
    /// `visible` flag applies the order-consistency criterion of Milne,
    /// Sethares & Plamondon, "Tuning continua and keyboard layouts" §3:
    /// a 7- or 11-limit line shows only while its syntonic mapping
    /// (primes 7 -> +10 and 11 -> -13 generators, Example 2.5) stays
    /// order-distinct from the 13-place chromatic gamut around the
    /// current generator, within the diatonic VTR of 686-720 cents.
    /// Lines of limit 5 and below always show. At exactly 700 cents the
    /// twelve-note chain closes and every extended mapping conflates
    /// with a simpler degree, so the whole Blue Axis hides at 12-TET.
    pub fn ji_lines(&self) -> Result<Vec<JiLineV1>, MeloStaffError> {
        self.validate()?;
        const DIATONIC_VTR: (f64, f64) = DIATONIC_GENERATOR_RANGE_V1;
        let generator = self.generator_cents;
        let mut lines = Vec::with_capacity(RATIO_LINE_TABLE_V1.len());
        for (ratio, numerator, denominator, limit, mapping) in RATIO_LINE_TABLE_V1 {
            let cents = 1200.0 * (numerator / denominator).log2();
            let visible = if limit <= 5 {
                true
            } else {
                // Exact-tuning point: the generator at which the mapping
                // renders the ratio exactly. Octave aliases can place
                // several candidates in the search window; prefer the one
                // inside the diatonic VTR (Milestone-2 fix: the previous
                // first-hit selection could pick an alias outside it,
                // inverting the bracket and silently hiding every
                // 11-limit line).
                let mut exact = f64::NAN;
                for k in -30..=30 {
                    let candidate = (cents + 1200.0 * f64::from(k)) / f64::from(mapping);
                    if (600.0..800.0).contains(&candidate) {
                        let in_vtr = candidate > DIATONIC_VTR.0 && candidate < DIATONIC_VTR.1;
                        if exact.is_nan() || in_vtr {
                            exact = candidate;
                        }
                        if in_vtr {
                            break;
                        }
                    }
                }
                if exact.is_nan() {
                    false
                } else {
                    // Order-consistency bounds: generators where the
                    // mapping's tempered value collides with a chromatic
                    // gamut degree (13 staff places, -6..=6 generators).
                    let mut lower = DIATONIC_VTR.0;
                    let mut upper = DIATONIC_VTR.1;
                    for c in -6..=6 {
                        if c == mapping {
                            continue;
                        }
                        let difference = mapping - c;
                        for k in -40..=40 {
                            let crossing = 1200.0 * f64::from(k) / f64::from(difference);
                            if crossing > 600.0 && crossing < 800.0 {
                                if crossing < exact && crossing > lower {
                                    lower = crossing;
                                } else if crossing > exact && crossing < upper {
                                    upper = crossing;
                                }
                            }
                        }
                    }
                    generator > lower && generator < upper
                }
            };
            lines.push(JiLineV1 {
                ratio: ratio.to_string(),
                cents,
                limit,
                mapping_generators: mapping,
                visible,
            });
        }
        Ok(lines)
    }

    /// The nearest realizable lattice pitch to a target height in cents
    /// above the stored extent lower (owner rulings 2026-08-14: a drag quantizes to
    /// an actual note of the current tuning — there is no location
    /// grid). At an exact midpoint the current identity is retained when
    /// it is among the tied candidates; otherwise the established
    /// front-order rule (ascending shape complexity) decides.
    pub fn nearest_lattice_pitch(
        &self,
        target_cents: f64,
        current: Option<MelodyNoteV1>,
    ) -> Result<LatticePitchHitV1, MeloStaffError> {
        self.nearest_lattice_pitch_with_notehead(target_cents, current, None)
    }

    /// Shape-first pointer entry: the requested notehead class limits the
    /// eligible pitches while the Kernel still owns quantization (ARCH-004).
    pub fn nearest_lattice_pitch_with_notehead(
        &self,
        target_cents: f64,
        current: Option<MelodyNoteV1>,
        notehead: Option<NoteheadClassV1>,
    ) -> Result<LatticePitchHitV1, MeloStaffError> {
        self.validate()?;
        const TIE_EPSILON: f64 = 1e-9;
        let ratio = self.generator_cents / self.period_cents;
        let mut best: Vec<(i32, i32, f64)> = Vec::new(); // (nPer, nGen, cents)
        let mut best_distance = f64::INFINITY;
        for nGen in -17..=17 {
            if notehead.is_some_and(|shape| notehead_class_for_nGen(nGen).ok() != Some(shape)) {
                continue;
            }
            let (_, ordinate) = wrap_ordinate(f64::from(nGen - DO_NGEN) * ratio);
            let class_cents = ordinate * self.period_cents;
            let base = self.note_cents_above_extent_lower(0, nGen)?;
            let _ = class_cents;
            let period_index = ((target_cents - base) / self.period_cents).round();
            for delta in [-1.0, 0.0, 1.0] {
                let candidate_cents = base + (period_index + delta) * self.period_cents;
                let nPer = (period_index + delta) as i32;
                let distance = (candidate_cents - target_cents).abs();
                if distance < best_distance - TIE_EPSILON {
                    best_distance = distance;
                    best = vec![(nPer, nGen, candidate_cents)];
                } else if (distance - best_distance).abs() <= TIE_EPSILON {
                    if !best
                        .iter()
                        .any(|(_, g, c)| *g == nGen && (c - candidate_cents).abs() < 1e-6)
                    {
                        best.push((nPer, nGen, candidate_cents));
                    }
                }
            }
        }
        let chosen = if let Some(current_note) = current.filter(|note| {
            notehead.is_none_or(|shape| notehead_class_for_nGen(note.nGen).ok() == Some(shape))
        }) {
            let current_cents =
                self.note_cents_above_extent_lower(current_note.nPer, current_note.nGen)?;
            if (current_cents - target_cents).abs() <= best_distance + TIE_EPSILON {
                Some((current_note.nPer, current_note.nGen, current_cents))
            } else {
                None
            }
        } else {
            None
        };
        let (nPer, nGen, cents) = chosen.unwrap_or_else(|| {
            let mut ties = best.clone();
            ties.sort_by_key(|(_, g, _)| front_order_key(*g));
            ties[0]
        });
        Ok(LatticePitchHitV1 {
            nPer,
            nGen,
            cents_above_extent_lower: cents,
            compatibility_pitch: self.standard_fallback_pitch(nPer, nGen)?,
        })
    }

    /// Owner correction 2026-09-08 (NAM-001), reaffirmed 2026-09-15 (1a):
    /// start with at least half P8 centred on written pitch extremes, or on
    /// an empty staff's range-centre anchor, then expand each edge to the
    /// nearest currently visible ratio-line; an empty tonic-bounded staff's
    /// tonic row bounds it when that row is the nearest line to the window's
    /// lower edge, or when no performer range was declared at all.
    /// Current lattice projections determine coverage; fixed ratios determine
    /// the final cuts. Segmenting crescents at Do preserves those outer bounds.
    pub fn frame_for_melody(
        &self,
        melody: &MelodyV1,
        declared_extent: TonicAmbitV1,
    ) -> Result<MeloStaffFrameV2, MeloStaffError> {
        self.frame_for_melody_covering(melody, declared_extent, &[])
    }

    /// Include explicit change-indicator coverage in the same centred bounds.
    /// Retained note extents preserve the existing grow-only editing lifecycle;
    /// load-time fitting supplies the current written extremes.
    pub fn frame_for_melody_covering(
        &self,
        melody: &MelodyV1,
        declared_extent: TonicAmbitV1,
        extra_cents: &[f64],
    ) -> Result<MeloStaffFrameV2, MeloStaffError> {
        self.automatic_frame(melody, declared_extent, extra_cents, false)
    }

    fn tonic_ratio_cents_above_do(&self) -> Result<Option<f64>, MeloStaffError> {
        let (_, tonic_n_gen) = self.tonic_member()?;
        Ok(if tonic_n_gen == DO_NGEN {
            Some(0.0)
        } else {
            RATIO_LINE_TABLE_V1
                .iter()
                .find(|entry| entry.4 == tonic_n_gen - DO_NGEN)
                .and_then(|entry| canonical_ratio_line_cents(entry.0))
        })
    }

    fn automatic_frame(
        &self,
        melody: &MelodyV1,
        declared_extent: TonicAmbitV1,
        extra_cents: &[f64],
        retain_written_extent: bool,
    ) -> Result<MeloStaffFrameV2, MeloStaffError> {
        self.validate()?;
        if let Some(index) = extra_cents.iter().position(|cents| !cents.is_finite()) {
            return Err(MeloStaffError::Analysis(AnalysisError::ExtraCentsNotFinite { index }));
        }
        let period = self.period_cents;
        let do_cents = self.do_cents_above_extent_lower()?;
        let stored_upper =
            self.note_cents_above_extent_lower(self.extent.upper.nPer, self.extent.upper.nGen)?;
        let (mut lowest, mut highest) = if melody.notes.is_empty() && !retain_written_extent {
            // Empty native defaults carry a single lattice centre. For older
            // saved defaults, retain their centre without retaining their height.
            (stored_upper / 2.0, stored_upper / 2.0)
        } else {
            // The first note replaces the empty default; subsequent edits widen
            // this retained written extent until load-time fitting runs again.
            (0.0, stored_upper)
        };
        for note in &melody.notes {
            let cents = self.note_cents_above_extent_lower(note.nPer, note.nGen)?;
            lowest = lowest.min(cents);
            highest = highest.max(cents);
        }
        for cents in extra_cents {
            lowest = lowest.min(*cents);
            highest = highest.max(*cents);
        }
        let centre = (lowest + highest) / 2.0;
        let half_span = (highest - lowest).max(period / 2.0) / 2.0;
        let mut lower_minimum = centre - half_span;
        let mut upper_minimum = centre + half_span;
        // Ratio lines are fixed relative to Do. Retuning can change both the
        // coverage interval and which extended ratios are visible; resolve the
        // two outward neighbours afresh without altering the stored extent.
        // Do supplies a boundary even when no interior ratio is eligible.
        let ratios = self.ji_lines()?;
        let visible_offsets: Vec<f64> = std::iter::once(0.0)
            .chain(
                ratios
                    .iter()
                    .filter(|line| line.visible)
                    .map(|line| line.cents),
            )
            .collect();
        // Owner rulings 2026-09-08 and 2026-09-15 on empty defaults. An
        // empty staff is centred on its declared range and each edge is
        // expanded outward to the nearest visible ratio line (2026-09-15,
        // option 1a), like every other automatic frame. The 2026-09-08
        // correction ("a tonic-bounded empty staff starts on its tonic
        // ratio, So 3/2 and Re 9/8") arose because the tempered tonic sits a
        // few cents off its just ratio line, which pushed the edge a whole
        // row past the line: a window edge within EMPTY_EDGE_SNAP_CENTS_V1
        // of a ratio line therefore counts as ON that line, at either edge,
        // instead of expanding to the next one. A staff with no declared
        // performer range at all (the Re0 sentinel of
        // default_extent_for_instrument_range) has no range to centre on and
        // starts on its tonic row when tonic-bounded. Written extents keep
        // their grow-only coverage contract; explicit ratio extents bypass
        // automatic framing altogether.
        let empty_default = melody.notes.is_empty() && !retain_written_extent;
        let snap = if empty_default {
            EMPTY_EDGE_SNAP_CENTS_V1
        } else {
            1e-7
        };
        let mut tonic_cut = None;
        let range_less = self.extent.lower == self.extent.upper
            && self.extent.lower == (LatticePositionV1 { nPer: 0, nGen: 0 });
        if empty_default && range_less && declared_extent == TonicAmbitV1::TonicBounded {
            if let Some(offset) = self.tonic_ratio_cents_above_do()? {
                let origin = do_cents + offset;
                let mut lower = origin + ((lower_minimum - origin) / period).round() * period;
                // A change indicator can require the preceding tonic period.
                for cents in extra_cents {
                    if *cents < lower - 1e-7 {
                        lower -= ((lower - cents) / period).ceil() * period;
                    }
                }
                lower_minimum = lower;
                // No range to centre on: half a period above the tonic row,
                // plus whatever a change indicator needs.
                upper_minimum = extra_cents
                    .iter()
                    .copied()
                    .fold(lower + period / 2.0, f64::max);
                tonic_cut = Some(lower);
            }
        }
        let mut lower_cut = f64::NEG_INFINITY;
        let mut upper_cut = f64::INFINITY;
        for offset in visible_offsets.iter().copied() {
            let origin = do_cents + offset;
            let below = origin + ((lower_minimum - origin + snap) / period).floor() * period;
            let above = origin + ((upper_minimum - origin - snap) / period).ceil() * period;
            lower_cut = lower_cut.max(below);
            upper_cut = upper_cut.min(above);
        }

        if let Some(tonic) = tonic_cut {
            lower_cut = tonic;
        }
        let first = ((lower_cut - do_cents) / period).floor() as i64;
        let last = (((upper_cut - do_cents) / period).ceil() as i64 - 1).max(first);
        let mut segments = Vec::new();
        for p in first..=last {
            let floor_cents = do_cents + period * p as f64;
            let ceil_cents = floor_cents + period;
            let lower = lower_cut.max(floor_cents);
            let upper = upper_cut.min(ceil_cents);
            let whole = (lower - floor_cents).abs() < 1e-9 && (upper - ceil_cents).abs() < 1e-9;
            segments.push(StaveSegmentV1 {
                lower_cents: lower,
                upper_cents: upper,
                whole,
            });
        }
        Ok(MeloStaffFrameV2 {
            schema: "melo.frame.v2".into(),
            extent_lower: self.extent.lower,
            tonic_ambit: declared_extent,
            segments,
        })
    }

    /// Apply transient frame policy without storing a second note extent.
    /// A notation program keeps the written extent during an edit session,
    /// including an empty system or deletion of every note, and fits again
    /// when it loads a score.
    pub fn frame_for_melody_with_options(
        &self,
        melody: &MelodyV1,
        declared_extent: TonicAmbitV1,
        options: &FrameOptionsV1,
    ) -> Result<MeloStaffFrameV2, MeloStaffError> {
        if let Some(ratio_extent) = &options.ratio_extent {
            self.frame_for_melody_ratio_extent(
                melody,
                declared_extent,
                &options.extra_cents,
                ratio_extent,
            )
        } else {
            self.automatic_frame(
                melody,
                declared_extent,
                &options.extra_cents,
                options.retain_written_extent,
            )
        }
    }

    fn ratio_line_boundary_cents(
        &self,
        boundary: &RatioLineBoundaryV1,
    ) -> Result<f64, MeloStaffError> {
        let ratio_cents = canonical_ratio_line_cents(&boundary.ratio).ok_or_else(|| {
            MeloStaffError::Analysis(AnalysisError::RatioNotCanonical { ratio: boundary.ratio.clone() })
        })?;
        Ok(self.do_cents_above_extent_lower()?
            + f64::from(boundary.period) * self.period_cents
            + ratio_cents)
    }

    /// Derive a frame whose visible bounds are the supplied fixed ratio-lines.
    /// This opt-in policy supports deliberately trimmed staves without using
    /// moving lattice-note positions as cuts. The lattice extent remains the
    /// written-note coverage authority; ratio-line endpoints remain fixed as
    /// tuning moves noteheads and scale dots against the scaffold.
    pub fn frame_for_melody_ratio_extent(
        &self,
        melody: &MelodyV1,
        declared_extent: TonicAmbitV1,
        extra_cents: &[f64],
        ratio_extent: &RatioLineExtentV1,
    ) -> Result<MeloStaffFrameV2, MeloStaffError> {
        const EPS: f64 = 1e-6;
        const NOTEHEAD_HALF_CENTS: f64 = 50.0;
        self.validate()?;
        let lower_cents = self.ratio_line_boundary_cents(&ratio_extent.lower)?;
        let upper_cents = self.ratio_line_boundary_cents(&ratio_extent.upper)?;
        if upper_cents <= lower_cents + EPS {
            return Err(MeloStaffError::Analysis(AnalysisError::RatioExtentNotPositive { lower_cents, upper_cents }));
        }
        let note_inside = |cents: f64| {
            cents.is_finite()
                && cents >= lower_cents - NOTEHEAD_HALF_CENTS - EPS
                && cents <= upper_cents + NOTEHEAD_HALF_CENTS + EPS
        };
        for note in &melody.notes {
            let cents = self.note_cents_above_extent_lower(note.nPer, note.nGen)?;
            if !note_inside(cents) {
                return Err(MeloStaffError::Analysis(AnalysisError::NoteOutsideRatioExtent {
                    n_per: note.nPer,
                    n_gen: note.nGen,
                    cents,
                    lower_cents,
                    upper_cents,
                }));
            }
        }
        for cents in extra_cents {
            if !cents.is_finite() || *cents < lower_cents - EPS || *cents > upper_cents + EPS {
                return Err(MeloStaffError::Analysis(AnalysisError::CoverageOutsideRatioExtent {
                    cents: *cents,
                    lower_cents,
                    upper_cents,
                }));
            }
        }

        let period = self.period_cents;
        let do_cents = self.do_cents_above_extent_lower()?;
        let first = ((lower_cents - do_cents) / period).floor() as i64;
        let last = (((upper_cents - do_cents) / period).ceil() as i64 - 1).max(first);
        let mut segments = Vec::new();
        for p in first..=last {
            let floor_cents = do_cents + period * p as f64;
            let ceil_cents = floor_cents + period;
            let lower = lower_cents.max(floor_cents);
            let upper = upper_cents.min(ceil_cents);
            if upper > lower + EPS {
                let whole = (lower - floor_cents).abs() < EPS && (upper - ceil_cents).abs() < EPS;
                segments.push(StaveSegmentV1 {
                    lower_cents: lower,
                    upper_cents: upper,
                    whole,
                });
            }
        }
        Ok(MeloStaffFrameV2 {
            schema: "melo.frame.v2".into(),
            extent_lower: self.extent.lower,
            tonic_ambit: declared_extent,
            segments,
        })
    }

    /// Milestone 8 (octave-band elision, owner-approved plan 2026-08-18):
    /// the frame for a melody as ORDERED BANDS, bottom to top. The frame
    /// itself is exactly [`Self::frame_for_melody`] — outer bounds, partial
    /// cuts and half-period minimum all reused, with no
    /// duplicated constants; with `elide_empty_periods` false the result is
    /// that frame wrapped as one band. With it true, every INTERIOR run of
    /// frame periods that holds no note (a note exactly on a shared Do line
    /// occupies both neighbours) is omitted, except periods needed to keep
    /// some band at least `min_band_periods` whole periods tall (a short
    /// outer band absorbs its interior neighbour(s), so a band never falls
    /// below the owner's non-empty half-period minimum). Gap edges are therefore
    /// always whole-period boundaries; the outer edges are untouched. Each
    /// band carries its segments, bounds, period indices, and the label for
    /// its lowest tonic row (the octave numbers are the only printed trace
    /// of elided periods); `omitted_period_count` is the Kernel-authoritative
    /// count for any screen-only indicator. A notation program slices the
    /// melody per system and draws; it never decides which periods survive.
    pub fn frame_for_melody_banded(
        &self,
        melody: &MelodyV1,
        declared_extent: TonicAmbitV1,
        options: FrameOptionsV1,
    ) -> Result<MeloStaffFrameBandsV1, MeloStaffError> {
        const EPS: f64 = 1e-6;
        if options.min_band_periods < 1 {
            return Err(MeloStaffError::Analysis(AnalysisError::MinBandPeriodsTooSmall { value: options.min_band_periods }));
        }
        let frame = self.frame_for_melody_with_options(melody, declared_extent, &options)?;
        let period = self.period_cents;
        let do_cents = self.do_cents_above_extent_lower()?;
        // Frame periods, first..=last, one segment each (frame_for_melody
        // emits exactly one segment per period, bottom to top).
        let period_index_of = |segment: &StaveSegmentV1| -> i32 {
            ((segment.lower_cents - do_cents + EPS) / period).floor() as i32
        };
        let first = frame.segments.first().map(period_index_of).unwrap_or(0);
        let count = frame.segments.len();
        // Occupancy per frame period: closed intervals with tolerance, so a
        // note exactly on a Do line counts for the periods on both sides.
        let mut occupied = vec![false; count];
        if options.elide_empty_periods {
            let mark = |cents: f64, occupied: &mut Vec<bool>| {
                for (index, segment) in frame.segments.iter().enumerate() {
                    if cents >= segment.lower_cents - EPS && cents <= segment.upper_cents + EPS {
                        occupied[index] = true;
                    }
                }
            };
            for note in &melody.notes {
                let cents = self.note_cents_above_extent_lower(note.nPer, note.nGen)?;
                mark(cents, &mut occupied);
            }
            for cents in &options.extra_cents {
                mark(*cents, &mut occupied);
            }
            // Only interior runs are elidable: the outer segments always
            // stay (they carry the melody's edges by construction).
            if count > 0 {
                occupied[0] = true;
                occupied[count - 1] = true;
            }
            // Keep every band at least min_band_periods periods tall by
            // absorbing interior neighbours: the bottom band grows upward,
            // the top band downward, an interior band upward first (never
            // needed at min 1 — interior bands are whole periods). Iterate
            // to a fixed point; each pass retains at least one more period
            // or stops.
            let min_span = f64::from(options.min_band_periods) * period - EPS;
            loop {
                let bands = runs(&occupied);
                let mut grew = false;
                for (start, end) in bands {
                    let span = frame.segments[end].upper_cents - frame.segments[start].lower_cents;
                    if span >= min_span {
                        continue;
                    }
                    if end + 1 < count && !occupied[end + 1] {
                        occupied[end + 1] = true;
                        grew = true;
                    } else if start > 0 && !occupied[start - 1] {
                        occupied[start - 1] = true;
                        grew = true;
                    }
                }
                if !grew {
                    break;
                }
            }
        } else {
            occupied.iter_mut().for_each(|slot| *slot = true);
        }
        let tonic_origin = self.tonic_cents_above_extent_lower()?;
        let mut bands = Vec::new();
        for (start, end) in runs(&occupied) {
            let segments: Vec<StaveSegmentV1> = frame.segments[start..=end].to_vec();
            let lower_cents = segments.first().unwrap().lower_cents;
            let upper_cents = segments.last().unwrap().upper_cents;
            let lowest_period_index = first + start as i32;
            let highest_period_index = first + end as i32;
            // The band's lowest DRAWN tonic row: the lowest period whose
            // tonic instance lies inside the band (a partial bottom cut may
            // sit above the lowest period's tonic row).
            // Label periods are relative to the first tonic above extent.lower,
            // not to the first Do. Those origins differ across modes.
            let mut label_period_index =
                ((lower_cents - tonic_origin - EPS) / period).ceil() as i32;
            if let Some(offset) = self.tonic_ratio_cents_above_do()? {
                let ratio_period = (lower_cents - do_cents - offset) / period;
                if (ratio_period - ratio_period.round()).abs() < EPS {
                    // The tonic's ratio bounds this band. Its tuned dot can
                    // lie just below that line; keep the same tonic instance
                    // instead of silently labelling the next octave.
                    label_period_index = ((lower_cents - tonic_origin) / period).round() as i32;
                }
            }
            let tonic_label = self.tonic_pitch_label_in_period(label_period_index)?;
            bands.push(FrameBandV1 {
                segments,
                lower_cents,
                upper_cents,
                lowest_period_index,
                highest_period_index,
                label_period_index,
                tonic_label,
            });
        }
        let omitted_period_count = occupied.iter().filter(|slot| !**slot).count() as u32;
        Ok(MeloStaffFrameBandsV1 {
            schema: "melo.frame-bands.v1".into(),
            extent_lower: frame.extent_lower,
            tonic_ambit: frame.tonic_ambit,
            options,
            bands,
            omitted_period_count,
        })
    }

    /// The coherent render model for this state — see
    /// [`MeloStaffRenderModelV1`]. One call, one snapshot, no drift.
    pub fn render_model(&self) -> Result<MeloStaffRenderModelV1, MeloStaffError> {
        self.validate()?;
        let ratio = self.generator_cents / self.period_cents;
        let mut class_cents = Vec::with_capacity(35);
        for nGen in -17..=17 {
            let (_, ordinate) = wrap_ordinate(f64::from(nGen - DO_NGEN) * ratio);
            class_cents.push(ClassCentsV1 {
                nGen,
                cents_above_do: ordinate * self.period_cents,
            });
        }
        Ok(MeloStaffRenderModelV1 {
            schema: "melo.render-model.v1".into(),
            generator_cents: self.generator_cents,
            period_cents: self.period_cents,
            class_cents,
            ji_lines: self.ji_lines()?,
            tonic_cents_above_do: self.tonic_cents_above_do()?,
        })
    }

    /// Retune without changing any lattice identity. The same two retained
    /// endpoint notes may exchange their vertical order at a homotonic tuning;
    /// sort those endpoints before validating the new state (NAM-001).
    pub fn retune_generator(&self, generator_cents: f64) -> Result<Self, MeloStaffError> {
        self.validate()?;
        let mut new = self.clone();
        new.generator_cents = generator_cents;
        if new.lattice_cents(new.extent.lower) > new.lattice_cents(new.extent.upper) {
            std::mem::swap(&mut new.extent.lower, &mut new.extent.upper);
        }
        new.validate()?;
        Ok(new)
    }

    /// Widen an extent just enough to include `note`. This operation never
    /// contracts either endpoint.
    pub fn widen_extent(
        &self,
        extent: StaffExtentV1,
        note: LatticePositionV1,
    ) -> Result<StaffExtentV1, MeloStaffError> {
        self.validate()?;
        self.validate_lattice_position(note)?;
        self.validate_lattice_position(extent.lower)?;
        self.validate_lattice_position(extent.upper)?;
        let mut widened = extent;
        if self.lattice_cents(note) < self.lattice_cents(widened.lower) {
            widened.lower = note;
        }
        if self.lattice_cents(note) > self.lattice_cents(widened.upper) {
            widened.upper = note;
        }
        Ok(widened)
    }

    /// Derive the smallest extent containing all supplied notes. An empty
    /// note set has no derived extent.
    pub fn fit_extent_to_notes(
        &self,
        notes: &[LatticePositionV1],
    ) -> Result<Option<StaffExtentV1>, MeloStaffError> {
        self.validate()?;
        let Some(first) = notes.first().copied() else {
            return Ok(None);
        };
        self.validate_lattice_position(first)?;
        let mut lower = first;
        let mut upper = first;
        for note in notes.iter().copied().skip(1) {
            self.validate_lattice_position(note)?;
            if self.lattice_cents(note) < self.lattice_cents(lower) {
                lower = note;
            }
            if self.lattice_cents(note) > self.lattice_cents(upper) {
                upper = note;
            }
        }
        Ok(Some(StaffExtentV1 { lower, upper }))
    }

    /// Empty vocal defaults carry only the range-centre lattice anchor.
    /// Geometry adds half P8 around it; there is no written extent yet.
    /// The range is given as conventional key numbers (A4 is 69).
    pub fn default_extent_for_vocal_range(
        &self,
        low_key: i32,
        high_key: i32,
        role: VocalPartRoleV1,
    ) -> Result<StaffExtentV1, MeloStaffError> {
        let rounded_up = matches!(role, VocalPartRoleV1::Tenor);
        self.default_range_centre(low_key, high_key, rounded_up)
    }

    /// Non-vocal instruments use the same range-centre rule and lattice
    /// projection as singers, with the lower choice for an equidistant centre.
    /// `range` is the instrument's (low, high) conventional key numbers; with
    /// no range stated there is no performer centre, and Re0, the lattice
    /// origin, is the centre (owner clarification 2026-09-06, NAM-001).
    pub fn default_extent_for_instrument_range(
        &self,
        range: Option<(i32, i32)>,
    ) -> Result<StaffExtentV1, MeloStaffError> {
        let Some((low_key, high_key)) = range else {
            self.validate()?;
            let centre = LatticePositionV1 { nPer: 0, nGen: 0 };
            return Ok(StaffExtentV1 {
                lower: centre,
                upper: centre,
            });
        };
        self.default_range_centre(low_key, high_key, false)
    }

    fn default_range_centre(
        &self,
        low_key: i32,
        high_key: i32,
        rounded_up: bool,
    ) -> Result<StaffExtentV1, MeloStaffError> {
        self.validate()?;
        if low_key > high_key {
            return Err(MeloStaffError::Extent(ExtentError::InstrumentRangeInverted { low_key, high_key }));
        }
        let target_key = (i64::from(low_key) + i64::from(high_key) + i64::from(rounded_up)).div_euclid(2);
        // A range's key numbers name a centre in the nominal Re0 = D4
        // convention. Decode that name through the exact interchange mapping.
        // Neither current tuning nor the score's key selects a different note:
        // Moveable Do preserves this centre's lattice identity.
        let mut catalogue = self.clone();
        catalogue.reference = ReferenceProjection::new(SpelledPitch::new_staff_default()?);
        let mut classes: Vec<i32> = (-17..=17).collect();
        classes.sort_by_key(|g| front_order_key(*g));
        for nGen in classes {
            for nPer in -12..=12 {
                if let Ok(pitch) = catalogue.standard_fallback_pitch(nPer, nGen) {
                    if conventional_key_number(pitch.step, pitch.alter, pitch.octave) == Some(target_key)
                    {
                        let centre = LatticePositionV1 { nPer, nGen };
                        return Ok(StaffExtentV1 {
                            lower: centre,
                            upper: centre,
                        });
                    }
                }
            }
        }
        Err(MeloStaffError::Extent(ExtentError::RangeCentreUnnamed))
    }

    /// A note's position in cents above this staff's explicit lower extent
    /// endpoint. Renderers consume this Kernel-owned projection directly.
    pub fn note_cents_above_extent_lower(
        &self,
        nPer: i32,
        nGen: i32,
    ) -> Result<f64, MeloStaffError> {
        let note = LatticePositionV1 { nPer, nGen };
        self.validate_lattice_position(note)?;
        Ok(self.lattice_cents(note) - self.lattice_cents(self.extent.lower))
    }

    /// Estimate the designated melody's tonic ambit for a work or section.
    /// The authored result is independent of the notes a staff must display.
    pub fn tonic_ambit(&self, melody: &MelodyV1) -> Result<TonicAmbitV1, MeloStaffError> {
        self.validate()?;
        if melody.notes.is_empty() {
            return Err(MeloStaffError::Analysis(AnalysisError::TonicAmbitMelodyEmpty));
        }
        let mut pitches = Vec::with_capacity(melody.notes.len());
        for note in &melody.notes {
            NoteClass::from_nGen(note.nGen)
                .map_err(|error| MeloStaffError::OutOfScope { nGen: error.nGen })?;
            pitches.push(f64::from(note.nPer) * self.period_cents
                + f64::from(note.nGen) * self.generator_cents);
        }
        self.estimate_tonic_ambit(&pitches)
    }

    fn estimate_tonic_ambit(&self, pitches: &[f64]) -> Result<TonicAmbitV1, MeloStaffError> {
        let (_, tonic_nGen) = self.tonic_member()?;
        let phase = f64::from(tonic_nGen) * self.generator_cents;
        Ok(estimate_balance(pitches, phase, self.period_cents))
    }

    /// The scale's note-class memberships under `collection_rotation`: the
    /// Re-centered placement from `melo-scale`, shifted whole by the
    /// collection rotation. Memberships must stay inside the 35-class scope.
    fn placed_collection(&self) -> Result<Vec<i32>, MeloStaffError> {
        let scale = self.validated_scale()?;
        let centered =
            scale
                .note_classes_centered_on_re()
                .map_err(MeloStaffError::Scale)?;
        centered
            .into_iter()
            .map(|class| {
                let shifted = class.nGen() + self.collection_rotation;
                NoteClass::from_nGen(shifted)
                    .map(|placed| placed.nGen())
                    .map_err(|error| MeloStaffError::OutOfScope { nGen: error.nGen })
            })
            .collect()
    }

    /// Derived scale-dot stacks for one shown staff: the placed collection
    /// projected Do-relative, colliding dots grouped, front order ascending
    /// `|nGen|`, every member retained. The same stacks repeat on every
    /// shown staff.
    pub fn scale_dots(&self) -> Result<Vec<ScaleDotStackV1>, MeloStaffError> {
        self.validate()?;
        let placed = self.members_in_staff_order()?;

        let mut stacks: Vec<ScaleDotStackV1> = Vec::new();
        for (ordinate, nGen) in placed {
            if let Some(stack) = stacks.last_mut() {
                if (ordinate - stack.ordinate).abs() <= COINCIDENCE_EPSILON_V1 {
                    stack.front_to_back.push(nGen);
                    continue;
                }
            }
            stacks.push(ScaleDotStackV1 {
                ordinate,
                front_to_back: vec![nGen],
            });
        }
        for stack in &mut stacks {
            stack
                .front_to_back
                .sort_by_key(|nGen| front_order_key(*nGen));
        }
        Ok(stacks)
    }

    /// All scale notes whose centres lie in the closed displayed span, in
    /// cents above extent.lower. Callers include their glyph ink allowance.
    /// Identity is the lattice point, never a register inferred from the
    /// tuned ordinate: Ti0 and Do1 remain different at their 5-edo unison.
    pub fn scale_dot_occurrences(&self, lower: f64, upper: f64) -> Result<Vec<ScaleDotOccurrenceV1>, MeloStaffError> {
        self.validate()?;
        if !lower.is_finite() || !upper.is_finite() || lower > upper {
            return Err(MeloStaffError::Extent(ExtentError::DisplaySpanInvalid { lower, upper }));
        }
        let mut notes = Vec::new();
        for nGen in self.placed_collection()? {
            let base = self.note_cents_above_extent_lower(0, nGen)?;
            let first = ((lower - base - CENTS_TOLERANCE_V1) / self.period_cents).ceil();
            let last = ((upper - base + CENTS_TOLERANCE_V1) / self.period_cents).floor();
            if first < f64::from(i32::MIN) || last > f64::from(i32::MAX) {
                return Err(MeloStaffError::Extent(ExtentError::DisplaySpanInvalid { lower, upper }));
            }
            for nPer in (first as i32)..=(last as i32) {
                let note = LatticePositionV1 { nPer, nGen };
                let cents = self.note_cents_above_extent_lower(nPer, nGen)?;
                notes.push((cents, note));
            }
        }
        notes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut stacks: Vec<ScaleDotOccurrenceV1> = Vec::new();
        for (cents, note) in notes {
            if let Some(stack) = stacks.last_mut() {
                if (stack.cents - cents).abs() <= COINCIDENCE_EPSILON_V1 * self.period_cents {
                    stack.members.push(note);
                    continue;
                }
            }
            stacks.push(ScaleDotOccurrenceV1 { cents, members: vec![note] });
        }
        for stack in &mut stacks {
            stack.members.sort_by_key(|note| (front_order_key(note.nGen), note.nPer));
        }
        Ok(stacks)
    }

    /// The placed scale's interval cycle after `mode_rotation`, as labels.
    /// Varying `mode_rotation` never moves the scale dots; varying
    /// `collection_rotation` never changes this cycle.
    pub fn mode_cycle(&self) -> Result<Vec<String>, MeloStaffError> {
        self.validated_scale()?;
        let len = self.scale.len();
        let rotation = (self.mode_rotation as usize) % len;
        let mut cycle = self.scale[rotation..].to_vec();
        cycle.extend_from_slice(&self.scale[..rotation]);
        Ok(cycle)
    }

    /// Kernel-owned standard-MusicXML fallback pitch for a note, declaring
    /// whether the anchor was explicit or the inferred Re0-to-D4 convention.
    /// Letters follow the stack of fifths from Re = D; alters follow the
    /// accidental bands; octaves compose `melo-octave` numbering with the
    /// Re0-to-D4 anchor (MeloPresto octave 0 = MusicXML octave 4).
    pub fn standard_fallback_pitch(
        &self,
        nPer: i32,
        nGen: i32,
    ) -> Result<FallbackPitchV1, MeloStaffError> {
        self.validate()?;
        NoteClass::from_nGen(nGen)
            .map_err(|error| MeloStaffError::OutOfScope { nGen: error.nGen })?;
        let chain_index = self.reference_chain_index() + i64::from(nGen) + 3;
        let alter = chain_index.div_euclid(7);
        if !(-2..=2).contains(&alter) {
            return Err(MeloStaffError::Analysis(AnalysisError::IdentityAlterationOutOfRange {
                n_per: nPer,
                n_gen: nGen,
                alter,
            }));
        }
        // 12-TET interop arithmetic, widened to i64 so an extreme register
        // surfaces as an error instead of wrapping or panicking (the
        // key-number sibling of the octave-overflow family, adversarial
        // review 2026-08-25). The domain gate is the key number itself;
        // intermediates may leave i32.
        let key_number =
            i64::from(self.reference_key_number()) + 12 * i64::from(nPer) + 7 * i64::from(nGen);
        if i32::try_from(key_number).is_err() {
            return Err(MeloStaffError::OctaveOverflow { nPer });
        }
        let octave = ((key_number - i64::from(alter)).div_euclid(12) - 1) as i32;
        Ok(FallbackPitchV1 {
            step: FIFTH_CHAIN_LETTERS[chain_index.rem_euclid(7) as usize],
            alter: alter as i32,
            octave,
            anchor: self.fallback_anchor(),
        })
    }
}

/// The staff's current-key label — the tonic's sounding pitch name and
/// conventional octave (owner spec 2026-08-17: "[PitchN]:" left of the tonic
/// indicator, C4 = key number 60). Spelled from the lattice relative to the pinned
/// Re0 (owner decision 2a); an unpinned staff uses the Kernel default
/// Re0 = 62 (owner decision 3) and reports the anchor as inferred.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TonicPitchLabelV1 {
    pub schema: String,
    /// e.g. "C4", "E♭3", "F♯4" — letter, musical accidental symbol, octave.
    pub label: String,
    /// The conventional key number (`KERN-022`), derived from Re0 and the
    /// current tuning. It has no lower or upper limit.
    pub key_number: i32,
    pub step: char,
    pub alter: i32,
    pub octave: i32,
    pub anchor: FallbackAnchorV1,
    /// The tonic's lattice identity that the label names.
    pub nPer: i32,
    pub nGen: i32,
}

/// A note's sounding pitch: its frequency, and its conventional key number
/// and offset in cents (`KERN-022`: the twelve-equal key nearest the
/// sounding pitch, with A4 as 69, and the offset in cents).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteSoundingPitchV1 {
    pub schema: String,
    pub nPer: i32,
    pub nGen: i32,
    /// Sounding frequency in hertz.
    pub frequency_hz: f64,
    /// The twelve-equal key nearest the sounding pitch, with A4 as 69. It has
    /// no lower or upper limit.
    pub key_number: i32,
    /// The sounding pitch's offset in cents from `key_number`, in [-50, 50).
    pub cents_offset: f64,
    /// Conventional spelling of `key_number`.
    pub step: char,
    pub alter: i32,
    pub octave: i32,
    /// Re0's key number after reference resolution (62 when unpinned).
    pub reference_key_number: i32,
    /// Re0's frequency in hertz after reference resolution.
    pub reference_frequency_hz: f64,
    /// Explicit (pinned) reference or the inferred Re0-to-D4 default.
    pub anchor: FallbackAnchorV1,
}

impl MeloStaffStateV2 {
    fn fallback_anchor(&self) -> FallbackAnchorV1 { FallbackAnchorV1::ExplicitReference }

    fn reference_chain_index(&self) -> i64 {
        self.reference.initial().lattice_from_a4().1 + 1 + i64::from(self.reference.displacement().n_gen)
    }

    fn conventional_spelling(
        &self,
        nGen: i32,
        key_number: i32,
    ) -> Result<(char, i32, i32), MeloStaffError> {
        const NATURAL_PITCH_CLASSES: [i32; 7] = [5, 0, 7, 2, 9, 4, 11];
        let ideal = self.reference_chain_index() + i64::from(nGen) + 3;
        let pitch_class = key_number.rem_euclid(12);
        let chain_index = (-36i32..=36)
            .filter(|candidate| {
                let letter_index = candidate.rem_euclid(7) as usize;
                let alter = candidate.div_euclid(7);
                // This spelling belongs only to the conventional key number.
                // Preserve the canonical reference and note coordinates while
                // choosing the closest conventional spelling.
                (-2..=2).contains(&alter)
                    && (NATURAL_PITCH_CLASSES[letter_index] + alter).rem_euclid(12) == pitch_class
            })
            .min_by_key(|candidate| ((i64::from(*candidate) - ideal).abs(), candidate.abs()))
            .ok_or(MeloStaffError::Analysis(AnalysisError::KeyNumberUnspellable { key_number }))?;
        let letter_index = chain_index.rem_euclid(7) as usize;
        let alter = chain_index.div_euclid(7);
        if !(-2..=2).contains(&alter) {
            return Err(MeloStaffError::Analysis(AnalysisError::KeyNumberAlterationOutOfRange { key_number, alter: i64::from(alter) }));
        }
        let natural_key = i64::from(key_number) - i64::from(alter);
        Ok((
            FIFTH_CHAIN_LETTERS[letter_index],
            alter,
            (natural_key.div_euclid(12) - 1) as i32,
        ))
    }

    /// The conventional key number of the resolved spelled reference; never stored.
    pub fn reference_key_number(&self) -> i32 {
        (69.0 + 12.0 * (self.reference_frequency_hz() / melo_defaults::CONCERT_PITCH_A4_HZ).log2()).round() as i32
    }

    /// Derived sounding frequency of the canonical reference timeline.
    pub fn reference_frequency_hz(&self) -> f64 { self.reference.frequency_hz() }

    /// The conventional key number and offset in cents (`KERN-022`), shared
    /// by display labels and sounding pitches. It has no lower or upper limit.
    /// `cents_above_re0` is the note's pitch above Re0: its sounding pitch for
    /// playback, its lattice position for a label.
    fn conventional_key_projection(
        &self,
        cents_above_re0: f64,
        n_per: i32,
    ) -> Result<(i32, f64), MeloStaffError> {
        let reference_key = 69.0 + 12.0 * (self.reference_frequency_hz() / melo_defaults::CONCERT_PITCH_A4_HZ).log2();
        let key_continuous = reference_key + cents_above_re0 / 100.0;
        let key = key_continuous.round();
        if !key.is_finite() || key < f64::from(i32::MIN) || key > f64::from(i32::MAX) {
            return Err(MeloStaffError::OctaveOverflow { nPer: n_per });
        }
        Ok((key as i32, (key_continuous - key) * 100.0))
    }

    /// Milestone 7 (playback): a note's SOUNDING pitch from its lattice
    /// identity and this state's tuning + reference (owner rulings
    /// 2026-08-17: the reference is a Kernel fact per staff/section; an
    /// unpinned staff uses the Kernel default Re0 = 62). Frequency =
    /// Sounding pitch change of the same structural note between two states.
    /// The difference includes each state's independently resolved reference.
    pub fn note_retuning_cents(
        &self,
        from: &Self,
        n_per: i32,
        n_gen: i32,
        ji_map: &dt_tuning::Dtf0JiMap,
    ) -> Result<f64, MeloStaffError> {
        let before = from.note_sounding_pitch(n_per, n_gen, ji_map)?.frequency_hz;
        let after = self.note_sounding_pitch(n_per, n_gen, ji_map)?.frequency_hz;
        Ok(1200.0 * (after / before).log2())
    }

    /// The frequency of `dt_tuning::lattice_frequency` for this state's
    /// tuning and the temperament's just-intonation pitches `ji_map`: with no
    /// Tone Diamond point stated, or `y = 0`, Re0's frequency ×
    /// 2^((nPer·period + nGen·generator)/1200). The conventional key number is
    /// the nearest twelve-equal key (an exact half key rounds upward, so the
    /// offset is −50, never +50), plus the offset in cents; it has no lower or
    /// upper limit.
    pub fn note_sounding_pitch(
        &self,
        nPer: i32,
        nGen: i32,
        ji_map: &dt_tuning::Dtf0JiMap,
    ) -> Result<NoteSoundingPitchV1, MeloStaffError> {
        self.validate()?;
        NoteClass::from_nGen(nGen)
            .map_err(|error| MeloStaffError::OutOfScope { nGen: error.nGen })?;
        let reference_key_number = self.reference_key_number();
        let reference_frequency_hz = self.reference_frequency_hz();
        if !(reference_frequency_hz.is_finite() && reference_frequency_hz > 0.0) {
            return Err(MeloStaffError::Analysis(AnalysisError::ReferenceFrequencyNotPositive {
                frequency_hz: reference_frequency_hz,
            }));
        }
        let pitch = self.lattice_frequency(nPer, nGen, ji_map)?;
        let frequency_hz = pitch.f0_hz;
        if !(frequency_hz.is_finite() && frequency_hz > 0.0) {
            return Err(MeloStaffError::Analysis(AnalysisError::SoundingFrequencyNotPositive { frequency_hz }));
        }
        let (key_number, cents_offset) = self.conventional_key_projection(pitch.cents_total, nPer)?;
        let (step, alter, octave) = self.conventional_spelling(nGen, key_number)?;
        let anchor = self.fallback_anchor();
        Ok(NoteSoundingPitchV1 {
            schema: "melo.note-sounding-pitch.v2".into(),
            nPer,
            nGen,
            frequency_hz,
            key_number,
            cents_offset,
            step,
            alter,
            octave,
            reference_key_number,
            reference_frequency_hz,
            anchor,
        })
    }

    /// Every note whose sounding pitch has the conventional key number `key`.
    /// A key number carries no spelling; callers must retain that ambiguity.
    pub fn key_number_pitch_candidates(
        &self,
        key: i32,
        ji_map: &dt_tuning::Dtf0JiMap,
    ) -> Result<Vec<NoteSoundingPitchV1>, MeloStaffError> {
        self.validate()?;
        let target_cents =
            100.0 * f64::from(key - 69) + 1200.0 * (melo_defaults::CONCERT_PITCH_A4_HZ / self.reference_frequency_hz()).log2();
        let mut matches = Vec::new();
        for n_gen in -17..=17 {
            // The note class's pitch in Re0's period; each period adds one
            // period to it.
            let class_cents = self.lattice_frequency(0, n_gen, ji_map)?.cents_total;
            let period = ((target_cents - class_cents) / self.period_cents).round();
            if !period.is_finite()
                || period < f64::from(i32::MIN) + 1.0
                || period > f64::from(i32::MAX) - 1.0
            {
                continue;
            }
            // Validated staff periods are 1200 cents. Neighbouring periods also
            // cover floating-point error at the half-key rounding boundary.
            for n_per in (period as i32 - 1)..=(period as i32 + 1) {
                if let Ok(projection) = self.note_sounding_pitch(n_per, n_gen, ji_map) {
                    if projection.key_number == key {
                        matches.push(projection);
                    }
                }
            }
        }
        Ok(matches)
    }

    /// Convert conventional entry at this state's score position into its
    /// unique MeloPresto identity and return the same coherent forward projection.
    pub fn note_from_standard_pitch(
        &self,
        step: char,
        alter: i32,
        octave: i32,
        ji_map: &dt_tuning::Dtf0JiMap,
    ) -> Result<NoteSoundingPitchV1, MeloStaffError> {
        self.validate()?;
        let reference = self.reference;
        {
            // A written spelling identifies a structural lattice point even
            // when several points coincide in the active tuning. Conventional
            // compatibility labels must not be reverse-mapped into authority.
            let target = SpelledPitch::new(step, alter, octave)?;
            let (target_period, target_generator) = target.lattice_from_a4();
            let (initial_period, initial_generator) = reference.initial().lattice_from_a4();
            let displacement = reference.displacement();
            let n_per = i32::try_from(target_period - initial_period - i64::from(displacement.n_per))
                .map_err(|_| MeloStaffError::Analysis(AnalysisError::SpelledNotePeriodOutOfRange {
                    value: target_period - initial_period - i64::from(displacement.n_per),
                }))?;
            let n_gen = i32::try_from(target_generator - initial_generator - i64::from(displacement.n_gen))
                .map_err(|_| MeloStaffError::Analysis(AnalysisError::SpelledNoteClassOutOfRange {
                    value: target_generator - initial_generator - i64::from(displacement.n_gen),
                }))?;
            return self.note_sounding_pitch(n_per, n_gen, ji_map);
        }

    }

    /// Express a note's exact structural identity in another analytical frame.
    /// This preserves the unbounded path even when tuning makes distinct
    /// lattice points coincide. It does not edit the sounding note's onset.
    pub fn reframe_note(
        &self,
        source: &Self,
        n_per: i32,
        n_gen: i32,
        ji_map: &dt_tuning::Dtf0JiMap,
    ) -> Result<NoteSoundingPitchV1, MeloStaffError> {
        source.note_sounding_pitch(n_per, n_gen, ji_map)?;
        self.validate()?;
        let (source_pitch, source_delta) = source.reference.structural_identity();
        let (target_pitch, target_delta) = self.reference.structural_identity();
        let (source_p, source_g) = source_pitch.lattice_from_a4();
        let (target_p, target_g) = target_pitch.lattice_from_a4();
        let checked = |value: i64| {
            i32::try_from(value).map_err(|_| MeloStaffError::Analysis(AnalysisError::ReframedNoteOutOfRange { value }))
        };
        self.note_sounding_pitch(
            checked(i64::from(n_per) + source_p + i64::from(source_delta.n_per)
                - target_p - i64::from(target_delta.n_per))?,
            checked(i64::from(n_gen) + source_g + i64::from(source_delta.n_gen)
                - target_g - i64::from(target_delta.n_gen))?,
            ji_map,
        )
    }

    /// Find the unique identity under this state whose exact frequency equals
    /// an already-sounding full-tie frequency.
    pub fn note_continuation_for_frequency(
        &self,
        frequency_hz: f64,
        ji_map: &dt_tuning::Dtf0JiMap,
    ) -> Result<NoteSoundingPitchV1, MeloStaffError> {
        self.validate()?;
        if !(frequency_hz.is_finite() && frequency_hz > 0.0) {
            return Err(MeloStaffError::ImpossibleContinuation { frequency_hz });
        }
        let target_cents = 1200.0 * (frequency_hz / self.reference_frequency_hz()).log2();
        let mut matches = Vec::new();
        for nGen in -17..=17 {
            // The note class's pitch in Re0's period; each period adds one
            // period to it.
            let class_cents = self.lattice_frequency(0, nGen, ji_map)?.cents_total;
            let period = (target_cents - class_cents) / self.period_cents;
            let nPer = period.round();
            if (period - nPer).abs() > 1e-10 {
                continue;
            }
            let projection = self.note_sounding_pitch(nPer as i32, nGen, ji_map)?;
            let error_cents = 1200.0 * (projection.frequency_hz / frequency_hz).log2();
            if error_cents.abs() <= 1e-8 {
                matches.push(projection);
            }
        }
        let collection = self.placed_collection()?;
        let mut collection_matches: Vec<_> = matches
            .iter()
            .filter(|projection| collection.contains(&projection.nGen))
            .cloned()
            .collect();
        if collection_matches.len() == 1 {
            return Ok(collection_matches.remove(0));
        }
        match matches.len() {
            1 => Ok(matches.remove(0)),
            0 => Err(MeloStaffError::ImpossibleContinuation { frequency_hz }),
            _ => Err(MeloStaffError::AmbiguousReverse {
                matches: matches
                    .into_iter()
                    .map(|projection| (projection.nPer, projection.nGen))
                    .collect(),
            }),
        }
    }

    /// The current-key label for this state (see [`TonicPitchLabelV1`]):
    /// the first tonic instance at or above the extent's lower endpoint.
    pub fn tonic_pitch_label(&self) -> Result<TonicPitchLabelV1, MeloStaffError> {
        self.tonic_pitch_label_in_period(0)
    }

    /// The current-key label for the tonic instance `period_index` P8s
    /// from the first tonic at or above the extent's lower endpoint.
    /// Period 0 is exactly
    /// [`Self::tonic_pitch_label`]; a band's `[PitchN]:` names the tonic
    /// row of the band's own lowest period, so distinct bands print
    /// distinct octave numbers — the only printed trace of elided periods.
    pub fn tonic_pitch_label_in_period(
        &self,
        period_index: i32,
    ) -> Result<TonicPitchLabelV1, MeloStaffError> {
        self.validate()?;
        let (_, n_gen) = self.tonic_member()?;
        // The class identity is fixed; solve directly for its first
        // periodic instance at or above the extent's lower endpoint. A
        // bounded register search would reject valid high-register scores.
        let first_period = ((self.lattice_cents(self.extent.lower)
            - f64::from(n_gen) * self.generator_cents
            - CENTS_TOLERANCE_V1)
            / self.period_cents)
            .ceil();
        if !first_period.is_finite()
            || first_period < f64::from(i32::MIN)
            || first_period > f64::from(i32::MAX)
        {
            return Err(MeloStaffError::OctaveOverflow {
                nPer: self.extent.lower.nPer,
            });
        }
        let n_per = first_period as i32;
        // One period step changes only nPer; the band's index uses this
        // first tonic as its origin rather than the first Do.
        let n_per = n_per
            .checked_add(period_index)
            .ok_or(MeloStaffError::OctaveOverflow { nPer: period_index })?;
        // Reject register-index overflow before the frequency projection;
        // the twelve keyboard keys per register belong only to this external
        // conventional-pitch label seam, never to lattice geometry.
        n_per
            .checked_mul(12)
            .ok_or(MeloStaffError::OctaveOverflow { nPer: n_per })?;
        // A label names the note's lattice position; the Tone Diamond pull
        // does not rename a note.
        let position = LatticePositionV1 { nPer: n_per, nGen: n_gen };
        let (key_number, _) = self.conventional_key_projection(self.lattice_cents(position), n_per)?;
        let (step, alter, octave) = self.conventional_spelling(n_gen, key_number)?;
        let accidental = match alter {
            0 => "",
            1 => "♯",
            2 => "𝄪",
            -1 => "♭",
            -2 => "𝄫",
            _ => {
                return Err(MeloStaffError::Analysis(AnalysisError::TonicAlterationOutOfRange {
                    alter: i64::from(alter),
                    min: i64::from(*SPELLED_ALTERATIONS.start()),
                    max: i64::from(*SPELLED_ALTERATIONS.end()),
                }));
            }
        };
        let anchor = self.fallback_anchor();
        Ok(TonicPitchLabelV1 {
            schema: "melo.tonic-pitch-label.v1".into(),
            label: format!("{step}{accidental}{octave}"),
            key_number,
            step,
            alter,
            octave,
            anchor,
            nPer: n_per,
            nGen: n_gen,
        })
    }
}

/// The conventional key number (`KERN-022`, A4 is 69) of a conventional
/// spelling; none for a letter outside A to G. Widened to i64 so an extreme
/// octave cannot wrap. MeloPresto identity recovery remains state-aware in
/// [`MeloStaffStateV2::note_from_standard_pitch`].
fn conventional_key_number(step: char, alter: i32, octave: i32) -> Option<i64> {
    let natural = match step {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    Some((i64::from(octave) + 1) * 12 + natural + i64::from(alter))
}

/// Semantic notehead class for a note class, derived from the settled
/// accidental bands of `melo-note-class`. Sides-minus-two expresses distance
/// from the natural set; the upper contour distinguishes sharp from flat.
pub fn notehead_class(note_class: NoteClass) -> NoteheadClassV1 {
    match note_class.accidental_kind() {
        AccidentalKind::Natural => NoteheadClassV1::Conventional,
        AccidentalKind::Sharp => NoteheadClassV1::TriangleVertexUp,
        AccidentalKind::Flat => NoteheadClassV1::TriangleVertexDown,
        AccidentalKind::DoubleSharp => NoteheadClassV1::SquareVertexUp,
        AccidentalKind::DoubleFlat => NoteheadClassV1::SquareEdgeUp,
    }
}

/// Convenience: notehead class straight from a generator coordinate,
/// rejecting out-of-scope coordinates.
pub fn notehead_class_for_nGen(nGen: i32) -> Result<NoteheadClassV1, MeloStaffError> {
    NoteClass::from_nGen(nGen)
        .map(notehead_class)
        .map_err(|error| MeloStaffError::OutOfScope { nGen: error.nGen })
}

/// One stave segment of a derived frame: a whole 1200-cent stave or a
/// partial stave cut just beyond the outermost note it supports (the
/// owner's partial-staves ruling, 2026-08-14 — JiMS has no ledger
/// lines). Cents are relative to the frame origin (the extent's lower
/// Do). For a partial bottom segment the clef slice sits at
/// `lower_cents`; for a partial top segment, at `upper_cents`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StaveSegmentV1 {
    pub lower_cents: f64,
    pub upper_cents: f64,
    pub whole: bool,
}

/// The derived staff frame: contiguous stave segments, bottom to top,
/// shaped by the melody's ambitus and its tonic-ambit analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloStaffFrameV2 {
    /// Envelope identity: `melo.frame.v2`.
    pub schema: String,
    pub extent_lower: LatticePositionV1,
    pub tonic_ambit: TonicAmbitV1,
    pub segments: Vec<StaveSegmentV1>,
}

fn default_min_band_periods() -> u32 {
    1
}

/// Options for the frame operation. Each field may be left out; a field left
/// out takes its value from [`FrameOptionsV1::default`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameOptionsV1 {
    /// Omit interior frame periods that hold no note of the melody.
    #[serde(default)]
    pub elide_empty_periods: bool,
    /// Every band keeps at least this many whole periods (>= 1; the owner's
    /// one-period minimum, 2026-08-17).
    #[serde(default = "default_min_band_periods")]
    pub min_band_periods: u32,
    /// Cents (relative to the extent's lower endpoint) the frame must also
    /// cover — owner rule 2026-08-19 (7b): a change indicator no Do-line
    /// keeps on the staff extends the staff. Empty by default; covered
    /// periods count as occupied for elision.
    #[serde(default)]
    pub extra_cents: Vec<f64>,
    /// The caller states that the extent's bounds were written by a person.
    /// When the melody slice is empty, the frame then keeps them: it covers
    /// the extent from its lower to its upper endpoint, as it does when the
    /// melody has notes, instead of starting from the extent's centre and
    /// applying the edge rules of an empty default. When the melody has
    /// notes the option changes nothing. The staff state does not store it.
    #[serde(default)]
    pub retain_written_extent: bool,
    /// Use fixed ratio-lines as the exact visible staff extent. The lattice
    /// extent remains note-coverage data; the default preserves automatic
    /// melody-derived framing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio_extent: Option<RatioLineExtentV1>,
}

impl Default for FrameOptionsV1 {
    fn default() -> Self {
        Self {
            elide_empty_periods: false,
            min_band_periods: default_min_band_periods(),
            extra_cents: Vec::new(),
            retain_written_extent: false,
            ratio_extent: None,
        }
    }
}

/// One band of a banded frame: a contiguous run of surviving frame
/// periods with its own segments (whole/partial exactly as in the
/// unbanded frame), bounds, period indices (period k = [k·P, (k+1)·P)
/// cents above the extent's lower endpoint), and the current-key label for its
/// lowest drawn tonic row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameBandV1 {
    pub segments: Vec<StaveSegmentV1>,
    pub lower_cents: f64,
    pub upper_cents: f64,
    pub lowest_period_index: i32,
    pub highest_period_index: i32,
    /// The period whose tonic instance is the band's lowest tonic row —
    /// where the band's `[PitchN]:` label sits.
    pub label_period_index: i32,
    pub tonic_label: TonicPitchLabelV1,
}

/// The banded frame (Milestone 8): ordered bands, bottom to top, plus the
/// Kernel-authoritative count of omitted periods.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloStaffFrameBandsV1 {
    /// Envelope identity: `melo.frame-bands.v1`.
    pub schema: String,
    pub extent_lower: LatticePositionV1,
    pub tonic_ambit: TonicAmbitV1,
    pub options: FrameOptionsV1,
    pub bands: Vec<FrameBandV1>,
    pub omitted_period_count: u32,
}

/// A section's already-derived visible coverage, still in its own extent coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameAlignmentSectionV1 {
    pub state: MeloStaffStateV2,
    pub segments: Vec<StaveSegmentV1>,
}

/// Shared coverage expressed in the requesting state's coordinates (ARCH-001, ARCH-004).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlignedFrameV1 {
    pub bands: Vec<FrameBandV1>,
    pub omitted_period_count: u32,
}

impl MeloStaffStateV2 {
    /// Keep Do0 fixed across key/mode/scale sections. Stored extent endpoints are
    /// coverage, never new vertical origins. Merge in Do-relative periods, then
    /// return the same coverage in each caller's own extent coordinates. A gap
    /// survives only when every section omits it; no note or state is changed.
    pub fn align_section_frames(
        &self,
        sections: &[FrameAlignmentSectionV1],
        preserve_gaps: bool,
    ) -> Result<AlignedFrameV1, MeloStaffError> {
        self.validate()?;
        const EPS: f64 = 1e-9;
        // Owner ruling 2026-09-12: the Do row keeps its vertical position and
        // the pitch on it is fixed by the key change alone (Do0 to Do0, the Do
        // a major second below each state's reference pitch). No section is
        // ever moved by a period to make the staff shorter; that would depict
        // a different key change.
        let mut ranges = Vec::new();
        for section in sections {
            section.state.validate()?;
            let origin = section.state.note_cents_above_extent_lower(1, DO_NGEN)?;
            for segment in &section.segments {
                if !segment.lower_cents.is_finite()
                    || !segment.upper_cents.is_finite()
                    || segment.upper_cents <= segment.lower_cents
                {
                    return Err(MeloStaffError::Analysis(AnalysisError::SectionFrameIntervalInvalid {
                        lower_cents: segment.lower_cents,
                        upper_cents: segment.upper_cents,
                    }));
                }
                ranges.push((
                    (segment.lower_cents - origin) / section.state.period_cents,
                    (segment.upper_cents - origin) / section.state.period_cents,
                ));
            }
        }
        if ranges.is_empty() {
            return Err(MeloStaffError::Analysis(AnalysisError::FrameAlignmentCoverageEmpty));
        }
        ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for (low, high) in ranges {
            if let Some(last) = merged.last_mut() {
                if !preserve_gaps || low <= last.1 + EPS {
                    last.1 = last.1.max(high);
                    continue;
                }
            }
            merged.push((low, high));
        }
        let origin = self.note_cents_above_extent_lower(1, DO_NGEN)?;
        let periodic_do = self.do_cents_above_extent_lower()?;
        let tonic = self.tonic_cents_above_extent_lower()?;
        let period = self.period_cents;
        let mut bands = Vec::new();
        let mut omitted = 0;
        let mut previous_high: Option<f64> = None;
        for (low, high) in merged {
            if let Some(previous) = previous_high {
                omitted += ((low + EPS).floor() - (previous - EPS).ceil()).max(0.0) as u32;
            }
            previous_high = Some(high);
            let first = (low + EPS).floor() as i32;
            let last = (high - EPS).ceil() as i32 - 1;
            let mut segments = Vec::new();
            for k in first..=last.max(first) {
                let lo = low.max(f64::from(k));
                let hi = high.min(f64::from(k + 1));
                segments.push(StaveSegmentV1 {
                    lower_cents: origin + lo * period,
                    upper_cents: origin + hi * period,
                    whole: (lo - f64::from(k)).abs() <= EPS && (hi - f64::from(k + 1)).abs() <= EPS,
                });
            }
            let lower_cents = origin + low * period;
            let upper_cents = origin + high * period;
            let label_period_index = ((lower_cents - tonic) / period - EPS).ceil() as i32;
            bands.push(FrameBandV1 {
                segments,
                lower_cents,
                upper_cents,
                lowest_period_index: ((lower_cents - periodic_do) / period + EPS).floor() as i32,
                highest_period_index: ((upper_cents - periodic_do) / period - EPS).ceil() as i32
                    - 1,
                label_period_index,
                tonic_label: self.tonic_pitch_label_in_period(label_period_index)?,
            });
        }
        Ok(AlignedFrameV1 {
            bands,
            omitted_period_count: omitted,
        })
    }
}

/// Maximal runs of `true` in `flags`, as inclusive (start, end) index pairs.
fn runs(flags: &[bool]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (index, flag) in flags.iter().enumerate() {
        match (flag, start) {
            (true, None) => start = Some(index),
            (false, Some(begin)) => {
                out.push((begin, index - 1));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(begin) = start {
        out.push((begin, flags.len() - 1));
    }
    out
}

/// A drag-quantization hit: the nearest realizable lattice pitch by
/// cents, with the Kernel-derived compatibility pitch so no renderer
/// re-derives stock pitch fields (Milestone 2 Phase 3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LatticePitchHitV1 {
    pub nPer: i32,
    pub nGen: i32,
    pub cents_above_extent_lower: f64,
    pub compatibility_pitch: FallbackPitchV1,
}

/// One melody note by lattice identity, the same coordinates
/// [`MeloStaffStateV2::note_placement`] consumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MelodyNoteV1 {
    pub nPer: i32,
    pub nGen: i32,
}

/// A monophonic melody as an ordered list of lattice identities — the
/// input to the tonic-ambit analysis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MelodyV1 {
    pub notes: Vec<MelodyNoteV1>,
}

/// A chronological tonal span of the designated melody. Durations use one
/// common positive score-time unit; rests still contribute to tonal duration.
#[derive(Debug, Clone, PartialEq)]
pub struct MelodySpanV1 {
    pub state: MeloStaffStateV2,
    pub duration: u64,
    pub melody: MelodyV1,
}

/// Classify the whole melody against its longest-lived tonal state, combining
/// returning spans and breaking duration ties by first occurrence. This is the
/// songwide contract used by the preanalyzed SATB converter. Display extents
/// and previously saved classifications do not affect tonal identity.
pub fn songwide_tonic_ambit(spans: &[MelodySpanV1]) -> Result<TonicAmbitV1, MeloStaffError> {
    if spans.is_empty() {
        return Err(MeloStaffError::Analysis(AnalysisError::SongwideSpansEmpty));
    }
    let mut identities = Vec::new();
    for (index, span) in spans.iter().enumerate() {
        span.state.validate()?;
        if span.duration == 0 {
            return Err(MeloStaffError::Analysis(AnalysisError::SongwideSpanDurationZero { index }));
        }
        let mut identity = span.state.clone();
        identity.extent = spans[0].state.extent;
        identity.tonic_ambit = None;
        identities.push(identity);
    }
    let mut primary = 0;
    let mut longest = 0u128;
    for (index, identity) in identities.iter().enumerate() {
        let duration: u128 = spans
            .iter()
            .zip(&identities)
            .filter(|(_, candidate)| *candidate == identity)
            .map(|(span, _)| u128::from(span.duration))
            .sum();
        if duration > longest {
            primary = index;
            longest = duration;
        }
    }
    let authority = &spans[primary].state;
    let mut pitches = Vec::new();
    for span in spans {
        let shift = 1200.0
            * (span.state.reference_frequency_hz() / authority.reference_frequency_hz()).log2();
        for note in &span.melody.notes {
            NoteClass::from_nGen(note.nGen)
                .map_err(|error| MeloStaffError::OutOfScope { nGen: error.nGen })?;
            let cents = f64::from(note.nPer) * span.state.period_cents
                + f64::from(note.nGen) * span.state.generator_cents
                + shift;
            pitches.push(cents);
        }
    }
    if pitches.is_empty() {
        return Err(MeloStaffError::Analysis(AnalysisError::SongwideMelodyEmpty));
    }
    authority.estimate_tonic_ambit(&pitches)
}

/// Estimate ambit for chromatic key numbers in twelve equal divisions.
/// The tonic key can be in any register and need never be sounded.
pub fn key_number_tonic_ambit(keys: &[i32], tonic_key: i32) -> Result<TonicAmbitV1, MeloStaffError> {
    if keys.is_empty() {
        return Err(MeloStaffError::Analysis(AnalysisError::TonicAmbitMelodyEmpty));
    }
    let pitches: Vec<_> = keys.iter().map(|&key| f64::from(key) * 100.0).collect();
    Ok(estimate_balance(&pitches, f64::from(tonic_key) * 100.0, 1200.0))
}

/// How a melody ranges relative to its tonic. The balance may be quite uneven.
/// Neither category requires a particular span or limits the displayed pitches.
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TonicAmbitV1 {
    /// Every melody that is not tonic-centered. It often lies mainly between successive tonics and may extend beyond them.
    #[serde(rename = "tonic-bounded")]
    TonicBounded,
    /// The melody reaches well below and above a tonic in roughly comparable measure. The tonic need not be the midpoint.
    #[serde(rename = "tonic-centered")]
    TonicCentered,
}

/// One Just Intonation staff line: a tuning-independent ratio fact with
/// its VTR-gated visibility for the state's current generator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JiLineV1 {
    pub ratio: String,
    pub cents: f64,
    pub limit: u8,
    pub mapping_generators: i32,
    pub visible: bool,
}

/// One note-class landmark of the render model: the identity is fixed
/// across all tunings; only the cents value moves (owner ruling
/// 2026-08-14 — the 35 classes are the tuning-invariant vocabulary).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClassCentsV1 {
    pub nGen: i32,
    pub cents_above_do: f64,
}

/// The coherent per-state render model (Milestone 2, Phase 1): every
/// geometry fact a renderer needs in ONE response — class landmarks, the
/// VTR-gated JI lines, and the tonic position — so separately-timed
/// queries can never drift apart after an edit. The staff is a
/// continuous cents axis: nothing here is, or implies, a location count.
/// Phase 2 extends this with frame data; extend, don't replace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeloStaffRenderModelV1 {
    /// Envelope identity: `melo.render-model.v1`.
    pub schema: String,
    pub generator_cents: f64,
    pub period_cents: f64,
    /// All 35 named note-classes with their current cents above Do.
    pub class_cents: Vec<ClassCentsV1>,
    pub ji_lines: Vec<JiLineV1>,
    pub tonic_cents_above_do: f64,
}

impl GeneratorTuningTrajectoryV1 {
    /// Structural validation: at least one segment; positive durations;
    /// finite values; ordered, gapless, non-overlapping starts; shared
    /// endpoints agreeing within [`CENTS_TOLERANCE_V1`]; cubic controls
    /// normalized. Exactly two control points is already structural in the
    /// type and its serialized form.
    pub fn validate(&self) -> Result<(), MeloStaffError> {
        let trajectory_error = MeloStaffError::Trajectory;
        if self.segments.is_empty() {
            return Err(trajectory_error(TrajectoryError::NoSegments));
        }
        for (index, segment) in self.segments.iter().enumerate() {
            if segment.duration_divisions <= 0 {
                return Err(trajectory_error(TrajectoryError::SegmentDurationNotPositive {
                    index,
                    duration: segment.duration_divisions,
                }));
            }
            if !segment.start_cents.is_finite() || !segment.end_cents.is_finite() {
                return Err(trajectory_error(TrajectoryError::SegmentCentsNotFinite { index }));
            }
            if let InterpolationV1::CubicBezier { controls } = segment.interpolation {
                for (control_index, control) in controls.iter().enumerate() {
                    if !control.time.is_finite()
                        || !(0.0..=1.0).contains(&control.time)
                        || !control.value_cents.is_finite()
                    {
                        return Err(trajectory_error(TrajectoryError::ControlNotNormalized {
                            index,
                            control: control_index,
                        }));
                    }
                }
            }
        }
        for (index, pair) in self.segments.windows(2).enumerate() {
            let end = pair[0].start_divisions + pair[0].duration_divisions;
            if pair[1].start_divisions != end {
                return Err(trajectory_error(TrajectoryError::SegmentsNotContiguous {
                    index,
                    expected: end,
                    found: pair[1].start_divisions,
                }));
            }
            if (pair[1].start_cents - pair[0].end_cents).abs() > CENTS_TOLERANCE_V1 {
                return Err(trajectory_error(TrajectoryError::CentsDiscontinuity { index }));
            }
        }
        Ok(())
    }

    /// Evaluate generator cents at a score time in divisions. The time must
    /// fall inside the trajectory's covered span.
    pub fn generator_cents_at(&self, divisions: f64) -> Result<f64, MeloStaffError> {
        self.validate()?;
        let segment = self
            .segments
            .iter()
            .find(|segment| {
                let start = segment.start_divisions as f64;
                let end = (segment.start_divisions + segment.duration_divisions) as f64;
                (start..=end).contains(&divisions)
            })
            .ok_or(MeloStaffError::Trajectory(TrajectoryError::TimeOutsideSpan { divisions }))?;
        let u = (divisions - segment.start_divisions as f64) / segment.duration_divisions as f64;
        if u <= 0.0 {
            return Ok(segment.start_cents);
        }
        if u >= 1.0 {
            return Ok(segment.end_cents);
        }
        match segment.interpolation {
            InterpolationV1::Linear => {
                Ok(segment.start_cents + (segment.end_cents - segment.start_cents) * u)
            }
            InterpolationV1::CubicBezier { controls } => {
                // Standard easing-curve evaluation: solve the monotone time
                // polynomial for the Bezier parameter, then read the value
                // polynomial. Control times in [0, 1] keep time monotone.
                let bezier = |a: f64, b: f64, c: f64, d: f64, s: f64| -> f64 {
                    let inverse = 1.0 - s;
                    inverse * inverse * inverse * a
                        + 3.0 * inverse * inverse * s * b
                        + 3.0 * inverse * s * s * c
                        + s * s * s * d
                };
                let mut low = 0.0f64;
                let mut high = 1.0f64;
                for _ in 0..128 {
                    let mid = 0.5 * (low + high);
                    if bezier(0.0, controls[0].time, controls[1].time, 1.0, mid) < u {
                        low = mid;
                    } else {
                        high = mid;
                    }
                }
                let s = 0.5 * (low + high);
                Ok(bezier(
                    segment.start_cents,
                    controls[0].value_cents,
                    controls[1].value_cents,
                    segment.end_cents,
                    s,
                ))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Milestone 5 — change indicators (owner notation rulings 2026-08-16).
//
// The Kernel derives the COMPLETE change-indicator model from an old and a
// new `MeloStaffStateV2`: which kinds of change occurred (key / mode /
// scale), the atomic details, and the final ready-to-paint `terrain` —
// dot stacks, tonic indicators, and arrows with direction and precedence
// already resolved. Renderers paint the terrain verbatim; they never diff
// states, classify, pick endpoints, choose directions, or apply the
// key-arrow-trumps rule. Labels are added by `melo-api` (canonical solfa).
// ---------------------------------------------------------------------------

/// The kinds of change an indicator can carry, in the model's fixed order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Key,
    Mode,
    Scale,
}

/// Arrow direction as drawn: up = toward higher cents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArrowDirection {
    Up,
    Down,
    /// A nonzero structural interval that coincides acoustically in this tuning.
    /// Its identities remain visible; no directional arrow is drawn.
    Stationary,
}

/// A note-class placement inside the indicator terrain: its identity, its
/// Do-relative ordinate in periods `[0, 1)` at the NEW state's tuning, and
/// the period the glyph is drawn in (0 = the period the enclosure sits in;
/// +1 = one period up, e.g. the upper Do-line for a downward arrow).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct IndicatorPointV1 {
    #[serde(rename = "nGen")]
    pub n_gen: i32,
    pub ordinate: f64,
    pub period_offset: i32,
}

/// A stack of dots at one ordinate (collision groups share a stack).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndicatorStackV1 {
    pub ordinate: f64,
    pub period_offset: i32,
    /// Front first (ascending `|nGen|`), like `ScaleDotStackV1`.
    pub members: Vec<IndicatorPointV1>,
}

/// A lattice delta `(nPer, nGen)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
pub struct LatticeDeltaV1 {
    #[serde(rename = "nPer")]
    pub n_per: i32,
    #[serde(rename = "nGen")]
    pub n_gen: i32,
}

/// Atomic mode change: the tonic moved from one member to another (no true
/// directionality — the arrow direction is the fewest-diatonic-degrees
/// legibility rule).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModeChangeV1 {
    pub old_tonic: IndicatorPointV1,
    pub new_tonic: IndicatorPointV1,
}

/// Atomic key change: the reference pitch on Re0 shifted so that the pitch
/// formerly on Do0 is now on `XxN`; `delta` = `XxN - Do0` as a lattice
/// vector, `direction` = the true direction of that interval.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyChangeV1 {
    pub delta: LatticeDeltaV1,
    pub direction: ArrowDirection,
    pub old_dot: IndicatorPointV1,
    pub new_dot: IndicatorPointV1,
}

/// Atomic scale change: the member set changed (interval cycle or
/// collection rotation, e.g. the Parallel Minor Notes); the tonic is
/// shown on its (possibly unchanged) member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScaleChangeV1 {
    pub new_stack: Vec<IndicatorStackV1>,
    pub tonic: IndicatorPointV1,
    /// The two states' own collection rotations (MusicXML V3 change events,
    /// 2026-08-16): transported facts populated by the Kernel from each
    /// state, so no XML-layer reader ever diffs states to recover them.
    #[serde(default)]
    pub old_collection_rotation: i32,
    #[serde(default)]
    pub new_collection_rotation: i32,
}

/// One arrow to paint. `trumps` names the atomic arrow this one replaced
/// (owner rule: the key arrow trumps the mode arrow on shared endpoints).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndicatorArrowV1 {
    pub kind: ChangeKind,
    pub from: IndicatorPointV1,
    pub to: IndicatorPointV1,
    pub direction: ArrowDirection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trumps: Option<ChangeKind>,
}

/// The fully merged, ready-to-paint terrain.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct IndicatorTerrainV1 {
    pub dot_stacks: Vec<IndicatorStackV1>,
    pub tonic_indicators: Vec<IndicatorPointV1>,
    pub arrows: Vec<IndicatorArrowV1>,
}

/// The change-indicator model, `melo.change-indicator.v1`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeIndicatorV1 {
    pub schema: String,
    pub kinds: Vec<ChangeKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_change: Option<ModeChangeV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_change: Option<KeyChangeV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_change: Option<ScaleChangeV1>,
    pub terrain: IndicatorTerrainV1,
}

impl MeloStaffStateV2 {
    /// Do-relative ordinate in periods for a note class at THIS state's
    /// generator.
    fn class_ordinate(&self, n_gen: i32) -> f64 {
        let ratio = self.generator_cents / self.period_cents;
        wrap_ordinate((f64::from(n_gen) - f64::from(DO_NGEN)) * ratio).1
    }

    /// The placed collection in canonical degree order (the tuning-invariant
    /// order used by `tonic_member`).
    fn members_in_degree_order(&self) -> Result<Vec<i32>, MeloStaffError> {
        let members = self.placed_collection()?;
        let canonical_ratio = 700.0 / PERIOD_CENTS_V1;
        let mut by_degree: Vec<(f64, i32)> = members
            .into_iter()
            .map(|nGen| {
                let (_, ordinate) = wrap_ordinate(f64::from(nGen - DO_NGEN) * canonical_ratio);
                (ordinate, nGen)
            })
            .collect();
        by_degree.sort_by(|left, right| {
            left.0
                .total_cmp(&right.0)
                .then_with(|| front_order_key(left.1).cmp(&front_order_key(right.1)))
        });
        Ok(by_degree.into_iter().map(|(_, n)| n).collect())
    }

    /// Compare the resolved initial spelling and structural displacement.
    pub fn same_reference(&self, other: &Self) -> Result<bool, MeloStaffError> {
        self.validate()?;
        other.validate()?;
        Ok(self.reference == other.reference)
    }

    /// Place an arrow's endpoints within the enclosure's period: the NEW
    /// endpoint sits at period 0; the OLD endpoint takes the Do-line (or
    /// period) that makes the arrow point the required way — a downward
    /// arrow from Do starts on the UPPER Do-line (offset +1). Shifts larger
    /// than a period put the new endpoint in a farther period.
    fn place_arrow(
        &self,
        old_n_gen: i32,
        new_n_gen: i32,
        direction: ArrowDirection,
        extra_periods: i32,
    ) -> (IndicatorPointV1, IndicatorPointV1) {
        let o_old = self.class_ordinate(old_n_gen);
        let o_new = self.class_ordinate(new_n_gen);
        let (from_off, to_off) = if extra_periods != 0 {
            (0, extra_periods)
        } else {
            match direction {
                // Owner Do-line rule: when the arrow must cross the period
                // boundary the DO endpoint moves to the other Do-line — for
                // an upward arrow the NEW endpoint goes one period up (La ->
                // Do reaches the upper Do-line); for a downward arrow the OLD
                // endpoint goes one period up (Do on the upper line, down).
                ArrowDirection::Up => {
                    if o_old < o_new {
                        (0, 0)
                    } else {
                        (0, 1)
                    }
                }
                ArrowDirection::Down => {
                    if o_old > o_new {
                        (0, 0)
                    } else {
                        (1, 0)
                    }
                }
                ArrowDirection::Stationary => (0, 0),
            }
        };
        (
            IndicatorPointV1 {
                n_gen: old_n_gen,
                ordinate: o_old,
                period_offset: from_off,
            },
            IndicatorPointV1 {
                n_gen: new_n_gen,
                ordinate: o_new,
                period_offset: to_off,
            },
        )
    }

    /// The change-indicator model between `self` (old) and `new`.
    pub fn change_indicator(
        &self,
        new: &MeloStaffStateV2,
    ) -> Result<ChangeIndicatorV1, MeloStaffError> {
        self.validate()?;
        new.validate()?;

        // --- classification -------------------------------------------------
        let (_, old_tonic) = self.tonic_member()?;
        let (_, new_tonic) = new.tonic_member()?;
        let mode_changed = old_tonic != new_tonic;

        let mut old_set = self.placed_collection()?;
        let mut new_set = new.placed_collection()?;
        old_set.sort_unstable();
        new_set.sort_unstable();
        let scale_changed = old_set != new_set;

        if self.reference.initial() != new.reference.initial() {
            return Err(MeloStaffError::Reference(ReferenceError::KeyChangeTimelinesDiffer));
        }
        let before = self.reference.displacement();
        let after = new.reference.displacement();
        let difference = |name: &'static str, after: i32, before: i32| {
            after.checked_sub(before).ok_or(MeloStaffError::Reference(ReferenceError::RelativeIntervalOutOfRange {
                name,
                value: i64::from(after) - i64::from(before),
            }))
        };
        let n_per = difference("n_per", after.n_per, before.n_per)?;
        let n_gen = difference("n_gen", after.n_gen, before.n_gen)?;
        let authored = LatticeDeltaV1 { n_per, n_gen };
        let key_changed = n_per != 0 || n_gen != 0;

        let mut kinds = Vec::new();
        if key_changed {
            kinds.push(ChangeKind::Key);
        }
        if mode_changed {
            kinds.push(ChangeKind::Mode);
        }
        if scale_changed {
            kinds.push(ChangeKind::Scale);
        }

        let mut model = ChangeIndicatorV1 {
            schema: "melo.change-indicator.v2".into(),
            kinds,
            mode_change: None,
            key_change: None,
            scale_change: None,
            terrain: IndicatorTerrainV1::default(),
        };
        if model.kinds.is_empty() {
            return Ok(model);
        }

        // --- atomic: mode ---------------------------------------------------
        let mut mode_arrow: Option<IndicatorArrowV1> = None;
        if mode_changed {
            let order = new.members_in_degree_order()?;
            let n = order.len() as i32;
            let idx = |g: i32| order.iter().position(|m| *m == g).map(|i| i as i32);
            let (i, j) = match (idx(old_tonic), idx(new_tonic)) {
                (Some(i), Some(j)) => (i, j),
                _ => {
                    // The old tonic is not a member of the new collection
                    // (mode + scale change): measure degrees in the new
                    // canonical order by nearest ordinate rank.
                    let rank = |g: i32| {
                        let o = new.class_ordinate(g);
                        order
                            .iter()
                            .filter(|m| new.class_ordinate(**m) < o - 1e-9)
                            .count() as i32
                    };
                    (rank(old_tonic), idx(new_tonic).unwrap_or(0))
                }
            };
            let up = (j - i).rem_euclid(n);
            let down = (i - j).rem_euclid(n);
            let direction = if up < down {
                ArrowDirection::Up
            } else if down < up {
                ArrowDirection::Down
            } else {
                return Err(MeloStaffError::Analysis(AnalysisError::ModeChangeArrowTie));
            };
            let (from, to) = new.place_arrow(old_tonic, new_tonic, direction, 0);
            model.mode_change = Some(ModeChangeV1 {
                old_tonic: from,
                new_tonic: to,
            });
            mode_arrow = Some(IndicatorArrowV1 {
                kind: ChangeKind::Mode,
                from,
                to,
                direction,
                trumps: None,
            });
        }

        // --- atomic: key ----------------------------------------------------
        let mut key_arrow: Option<IndicatorArrowV1> = None;
        if key_changed {
            let delta = authored;
            let source = self;
            let xx = DO_NGEN.checked_add(delta.n_gen).ok_or(MeloStaffError::Reference(ReferenceError::KeyChangeTargetOutOfRange {
                value: i64::from(DO_NGEN) + i64::from(delta.n_gen),
            }))?;
            let lattice_cents = f64::from(delta.n_gen) * source.generator_cents
                + f64::from(delta.n_per) * source.period_cents;
            let direction = if lattice_cents.abs() <= CENTS_TOLERANCE_V1 {
                ArrowDirection::Stationary
            } else if lattice_cents >= 0.0 {
                ArrowDirection::Up
            } else {
                ArrowDirection::Down
            };
            // Whole periods beyond the enclosure's period, if any.
            let periods = (lattice_cents / source.period_cents).floor() as i32;
            let extra = match direction {
                ArrowDirection::Up => periods, // 0 within the period
                // Symmetric with Up: drawn cents equal the true lattice
                // interval only when whole periods pass through unchanged;
                // single-period Down (periods == -1) stays on the
                // Do-line-comparison path in place_arrow.
                ArrowDirection::Down => {
                    if periods <= -2 {
                        periods
                    } else {
                        0
                    }
                }
                ArrowDirection::Stationary => 0,
            };
            let (from, to) = source.place_arrow(DO_NGEN, xx, direction, extra);
            model.key_change = Some(KeyChangeV1 {
                delta,
                direction,
                old_dot: from,
                new_dot: to,
            });
            key_arrow = (direction != ArrowDirection::Stationary).then_some(IndicatorArrowV1 {
                kind: ChangeKind::Key,
                from,
                to,
                direction,
                trumps: None,
            });
        }

        // --- atomic: scale --------------------------------------------------
        if scale_changed {
            let stacks = new
                .scale_dots()?
                .into_iter()
                .map(|s| IndicatorStackV1 {
                    ordinate: s.ordinate,
                    period_offset: 0,
                    members: s
                        .front_to_back
                        .iter()
                        .map(|g| IndicatorPointV1 {
                            n_gen: *g,
                            ordinate: s.ordinate,
                            period_offset: 0,
                        })
                        .collect(),
                })
                .collect();
            let tonic = IndicatorPointV1 {
                n_gen: new_tonic,
                ordinate: new.class_ordinate(new_tonic),
                period_offset: 0,
            };
            model.scale_change = Some(ScaleChangeV1 {
                new_stack: stacks,
                tonic,
                old_collection_rotation: self.collection_rotation,
                new_collection_rotation: new.collection_rotation,
            });
        }

        // --- terrain merge ---------------------------------------------------
        let mut terrain = IndicatorTerrainV1::default();
        if let Some(sc) = &model.scale_change {
            terrain.dot_stacks = sc.new_stack.clone();
        }
        let ensure_dot = |stacks: &mut Vec<IndicatorStackV1>, p: IndicatorPointV1| {
            let row = stacks.iter_mut().find(|s| {
                s.period_offset == p.period_offset
                    && (s.ordinate - p.ordinate).abs() <= COINCIDENCE_EPSILON_V1
            });
            if let Some(row) = row {
                if !row.members.iter().any(|member| member.n_gen == p.n_gen) {
                    row.members.push(p);
                    row.members.sort_by_key(|member| front_order_key(member.n_gen));
                }
            } else {
                stacks.push(IndicatorStackV1 {
                    ordinate: p.ordinate,
                    period_offset: p.period_offset,
                    members: vec![p],
                });
            }
        };
        if let Some(kc) = &model.key_change {
            ensure_dot(&mut terrain.dot_stacks, kc.old_dot);
            ensure_dot(&mut terrain.dot_stacks, kc.new_dot);
        }
        // Arrows and tonic indicators, with the key-trumps rule.
        let mut trumped_mode = false;
        if let (Some(k), Some(m)) = (&key_arrow, &mode_arrow) {
            let same_endpoints = (k.from.n_gen == m.from.n_gen && k.to.n_gen == m.to.n_gen)
                || (k.from.n_gen == m.to.n_gen && k.to.n_gen == m.from.n_gen);
            if same_endpoints {
                trumped_mode = true;
            }
        }
        if let Some(mut k) = key_arrow {
            if trumped_mode {
                k.trumps = Some(ChangeKind::Mode);
            }
            terrain.arrows.push(k);
        }
        if let Some(m) = mode_arrow.clone() {
            if !trumped_mode {
                terrain.arrows.push(m);
            }
        }
        if let Some(mc) = &model.mode_change {
            if trumped_mode {
                // Indicators wrap the key arrow's endpoint dots.
                let k = &terrain.arrows[0];
                let (a, b) = if k.from.n_gen == mc.old_tonic.n_gen {
                    (k.from, k.to)
                } else {
                    (k.to, k.from)
                };
                terrain.tonic_indicators.push(a);
                terrain.tonic_indicators.push(b);
            } else {
                terrain.tonic_indicators.push(mc.old_tonic);
                terrain.tonic_indicators.push(mc.new_tonic);
            }
        } else if let Some(sc) = &model.scale_change {
            terrain.tonic_indicators.push(sc.tonic);
        }
        // Order dot stacks by drawn height (period, then ordinate).
        terrain.dot_stacks.sort_by(|a, b| {
            (a.period_offset, a.ordinate)
                .partial_cmp(&(b.period_offset, b.ordinate))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        model.terrain = terrain;
        Ok(model)
    }
}
