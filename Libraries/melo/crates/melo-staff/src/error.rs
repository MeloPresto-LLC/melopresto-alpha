// SPDX-License-Identifier: MPL-2.0
//! Why `melo-staff` refuses a request. Each reason is a typed value that
//! carries the numbers and text that differ from case to case; `Display`
//! writes the sentence for logs. `melo-api` gives each reason its code
//! (`KERN-003`).

use crate::{ScoreTime, SpelledPitch};
use dt_geometry::IsotoneLaneError;
use dt_tuning::DtTuningError;
use melo_scale::ScaleError;
use std::fmt;

/// Validation and derivation failures for the v1 model.
#[derive(Debug, Clone, PartialEq)]
pub enum MeloStaffError {
    /// The defining interval cycle failed `melo-scale` validation.
    Scale(ScaleError),
    /// `generator_cents` was not finite.
    NonFiniteGenerator,
    /// `period_cents` differed from the v1 1200-cent constraint.
    PeriodNot1200 { period_cents: f64 },
    /// The MOS embedding, or its projection at the state's tuning, was
    /// rejected by `dt-geometry`.
    Embedding(IsotoneLaneError),
    /// The two lattice positions of an extent were invalid or inverted.
    Extent(ExtentError),
    /// The reference, a pitch name, an interval or a score time was refused.
    Reference(ReferenceError),
    /// A note-class coordinate fell outside the 35-class vocabulary.
    OutOfScope { nGen: i32 },
    /// The note's `nPer` places its Do register or its 12-TET interop key
    /// number outside `i32` range.
    OctaveOverflow { nPer: i32 },
    /// A conventional pitch denotes more than one MeloPresto identity under the
    /// effective state.
    AmbiguousReverse { matches: Vec<(i32, i32)> },
    /// No MeloPresto identity under the effective state can continue an established
    /// frequency exactly.
    ImpossibleContinuation { frequency_hz: f64 },
    /// A trajectory or a tuning curve failed structural validation.
    Trajectory(TrajectoryError),
    /// A melody analysis, spelling or frame input violated its contract
    /// (for example an empty melody).
    Analysis(AnalysisError),
    /// `dt_tuning::DtTuning` refused the state's tuning: for a stated Tone
    /// Diamond point, a point outside its ranges or outside the diamond.
    Tuning(DtTuningError),
    /// A value of a document read from JSON was refused after reading
    /// (`crate::CheckAfterReading`): `path` names where it sits in the
    /// document (empty for the document itself), and `error` is the reason.
    InDocument { path: String, error: Box<MeloStaffError> },
}

/// Why an extent was refused.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtentError {
    /// Displayed span endpoints must be finite, ordered and representable.
    DisplaySpanInvalid { lower: f64, upper: f64 },
    /// The extent's lower endpoint is above its upper endpoint.
    LowerAboveUpper,
    /// A declared instrument range's low key is above its high key.
    InstrumentRangeInverted { low_key: i32, high_key: i32 },
    /// The declared range's centre names no note of the catalogue.
    RangeCentreUnnamed,
}

/// Why a reference, a pitch name, an interval or a score time was refused.
#[derive(Debug, Clone, PartialEq)]
pub enum ReferenceError {
    /// The text is not an interval expression.
    IntervalUnreadable { text: String },
    /// The pitch letter is not A to G, or the alteration is more than double.
    PitchSpelling { step: char, alter: i32 },
    /// The pitch name's octave gives no finite positive frequency.
    PitchOctaveNoFrequency { octave: i32 },
    /// A coordinate (`name` is `n_per` or `n_gen`) of the displacement between
    /// two pitch names leaves the 32-bit lattice coordinate range.
    PitchDisplacementOutOfRange { name: &'static str, value: i64 },
    /// The alteration of a spelled lattice point leaves the 32-bit range.
    SpelledAlterationOutOfRange { value: i64 },
    /// The octave of a spelled lattice point leaves the 32-bit range.
    SpelledOctaveOutOfRange { value: i64 },
    /// The tuning a key change is applied under is not finite with a positive
    /// period.
    CurrentTuningInvalid { generator_cents: f64, period_cents: f64 },
    /// A coordinate (`name` is `n_per` or `n_gen`) of a sum or difference of
    /// key-change intervals leaves the 32-bit lattice coordinate range.
    RelativeIntervalOutOfRange { name: &'static str, value: i64 },
    /// The key changes lead to a Reference Pitch with no finite positive
    /// frequency.
    RelativeFrequencyNoFrequency { frequency_hz: f64 },
    /// A score time is outside the curve interval it is measured in.
    ScoreTimeOutsideCurve { at: ScoreTime, start: ScoreTime, end: ScoreTime },
    /// The sum of two exact score times does not fit.
    ScoreTimeOverflow,
    /// A score time has a negative numerator or a zero denominator.
    ScoreTimeInvalid { numerator: i64, denominator: u64 },
    /// A key change is not after the previous one (or after the start).
    KeyChangesNotIncreasing { at: ScoreTime },
    /// A key change has the zero interval.
    KeyChangeZero { at: ScoreTime },
    /// A key change was asked for at score time zero.
    KeyChangeAtStart,
    /// The initial tuning is not finite with a positive period.
    InitialTuningInvalid { generator_cents: f64, period_cents: f64 },
    /// A tuning change is not after the previous one.
    TuningChangesNotIncreasing { at: ScoreTime },
    /// A tuning change is not finite with a positive period.
    TuningChangeInvalid { at: ScoreTime, generator_cents: f64, period_cents: f64 },
    /// The resolved Reference Pitch has no finite positive frequency.
    ResolvedReferenceNoFrequency { frequency_hz: f64 },
    /// The two states of a key-change comparison start from different initial
    /// references.
    KeyChangeTimelinesDiffer,
    /// The key-change target's generator coordinate leaves the 32-bit range.
    KeyChangeTargetOutOfRange { value: i64 },
    /// A tonic and mode need an initial Re0 spelling no pitch name has.
    TonicReSpellingOutOfRange { tonic: SpelledPitch, mode_rotation: u32, cause: Box<MeloStaffError> },
    /// A staff has no configuration.
    ConfigurationsEmpty,
    /// The first staff configuration is not at score time zero.
    FirstConfigurationNotAtZero { at: ScoreTime },
    /// A staff configuration is not after the previous one.
    ConfigurationsNotIncreasing { index: usize, at: ScoreTime },
    /// A change indicator was asked for between boundaries that are not
    /// adjacent boundaries of one timeline.
    IndicatorBoundariesNotAdjacent,
    /// The staff configuration's tuning is not the timeline's tuning at its
    /// score time.
    ConfigurationDisagreesWithTuning { at: ScoreTime },
}

/// Why a generator-tuning trajectory or a tuning curve was refused.
#[derive(Debug, Clone, PartialEq)]
pub enum TrajectoryError {
    /// A tuning curve does not end after it starts.
    CurveDurationNotPositive { start: ScoreTime, end: ScoreTime },
    /// Tuning curve `index` overlaps the one before it or comes before it.
    CurvesOverlap { index: usize },
    /// Tuning curve `index` does not start at the tuning that governs its start.
    CurveStartsOffTuning { index: usize },
    /// A discrete tuning at `at` inside tuning curve `index` is not on the curve.
    DiscreteTuningContradictsCurve { index: usize, at: ScoreTime },
    /// The trajectory has no segment.
    NoSegments,
    /// Segment `index` has a duration that is not positive.
    SegmentDurationNotPositive { index: usize, duration: i64 },
    /// Segment `index` has a start or end that is not a finite number of cents.
    SegmentCentsNotFinite { index: usize },
    /// Control point `control` of segment `index` is not normalized.
    ControlNotNormalized { index: usize, control: usize },
    /// Segment `index + 1` does not start where segment `index` ends.
    SegmentsNotContiguous { index: usize, expected: i64, found: i64 },
    /// Segments `index` and `index + 1` do not meet at the same cents.
    CentsDiscontinuity { index: usize },
    /// A score time in divisions is outside the trajectory.
    TimeOutsideSpan { divisions: f64 },
    /// The whole-work tuning was retuned while explicit tuning curves exist.
    RetuneWithCurves,
}

/// Why a melody analysis, a spelling, a frame or a projection was refused.
#[derive(Debug, Clone, PartialEq)]
pub enum AnalysisError {
    /// A coordinate of a transposed note leaves the 32-bit range.
    TranspositionOutOfRange { value: i64 },
    /// A ratio-line extent names a ratio that is not a canonical ratio-line.
    RatioNotCanonical { ratio: String },
    /// A ratio-line extent's upper line is not above its lower line.
    RatioExtentNotPositive { lower_cents: f64, upper_cents: f64 },
    /// A melody note lies outside the ratio-line extent.
    NoteOutsideRatioExtent { n_per: i32, n_gen: i32, cents: f64, lower_cents: f64, upper_cents: f64 },
    /// Extra coverage lies outside the ratio-line extent.
    CoverageOutsideRatioExtent { cents: f64, lower_cents: f64, upper_cents: f64 },
    /// Extra coverage `index` is not a finite number of cents.
    ExtraCentsNotFinite { index: usize },
    /// `min_band_periods` is zero.
    MinBandPeriodsTooSmall { value: u32 },
    /// A tonic-ambit analysis was asked for an empty melody.
    TonicAmbitMelodyEmpty,
    /// A lattice identity needs more than a double alteration to be spelled.
    IdentityAlterationOutOfRange { n_per: i32, n_gen: i32, alter: i64 },
    /// A conventional key number has no conventional spelling.
    KeyNumberUnspellable { key_number: i32 },
    /// A conventional key number's spelling needs more than a double alteration.
    KeyNumberAlterationOutOfRange { key_number: i32, alter: i64 },
    /// The state's Reference Pitch frequency is not a positive finite number.
    ReferenceFrequencyNotPositive { frequency_hz: f64 },
    /// A note's sounding frequency is not a positive finite number.
    SoundingFrequencyNotPositive { frequency_hz: f64 },
    /// The period coordinate of a spelled note leaves the 32-bit range.
    SpelledNotePeriodOutOfRange { value: i64 },
    /// The generator coordinate of a spelled note leaves the 32-bit range.
    SpelledNoteClassOutOfRange { value: i64 },
    /// A coordinate of a reframed note leaves the 32-bit range.
    ReframedNoteOutOfRange { value: i64 },
    /// The tonic's spelling needs more than a double alteration.
    TonicAlterationOutOfRange { alter: i64, min: i64, max: i64 },
    /// A section's frame segment is not a finite interval with its upper end
    /// above its lower end.
    SectionFrameIntervalInvalid { lower_cents: f64, upper_cents: f64 },
    /// Frame alignment was asked for with no visible coverage.
    FrameAlignmentCoverageEmpty,
    /// A songwide tonic-ambit analysis was given no span.
    SongwideSpansEmpty,
    /// Span `index` of a songwide tonic-ambit analysis has zero duration.
    SongwideSpanDurationZero { index: usize },
    /// No span of a songwide tonic-ambit analysis has a melody note.
    SongwideMelodyEmpty,
    /// The mode-change arrow ties between up and down; the Kernel does not
    /// invent a tie-break.
    ModeChangeArrowTie,
    /// A mode rotation is outside 0 to 6.
    ModeRotationOutOfRange { mode_rotation: u32, min: u32, max: u32 },
}

impl fmt::Display for MeloStaffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MeloStaffError::Scale(error) => match error {
                ScaleError::Empty => f.write_str("The scale has no steps."),
                ScaleError::DegenerateStep { index } => write!(f, "Scale step {index} is a unison."),
                ScaleError::DoesNotClose { sum } => {
                    write!(f, "The scale's steps add up to ({}, {}), not one period.", sum.nPer, sum.nGen)
                }
                ScaleError::UnknownInterval { label } => write!(f, "The scale names an unknown interval {label:?}."),
                ScaleError::OutOfScope { nGen } => out_of_scope(f, *nGen),
            },
            MeloStaffError::NonFiniteGenerator => f.write_str("The generator is not a finite number of cents."),
            MeloStaffError::PeriodNot1200 { period_cents } => {
                write!(f, "The period must be 1200 cents, not {period_cents}.")
            }
            MeloStaffError::Embedding(error) => f.write_str(match error {
                IsotoneLaneError::ZeroScaleStepCount { .. } => {
                    "The MOS embedding needs at least one large and one small step."
                }
                IsotoneLaneError::NonCoprimeScaleStepCounts { .. } => {
                    "The MOS embedding's large and small step counts must have no common factor."
                }
                IsotoneLaneError::InvalidPeriod { .. } => "The period is not a finite positive number of cents.",
                IsotoneLaneError::InvalidGenerator { .. } => "The generator is not a finite number of cents.",
                IsotoneLaneError::InvalidCoincidenceEpsilon { .. } => {
                    "The coincidence tolerance is not a finite nonnegative number of cents."
                }
            }),
            MeloStaffError::Extent(error) => error.fmt(f),
            MeloStaffError::Reference(error) => error.fmt(f),
            MeloStaffError::OutOfScope { nGen } => out_of_scope(f, *nGen),
            MeloStaffError::OctaveOverflow { nPer } => {
                write!(f, "nPer = {nPer} places the note's register outside the supported range.")
            }
            MeloStaffError::AmbiguousReverse { matches } => write!(
                f,
                "The conventional pitch names {} MeloPresto notes under this state, not one.",
                matches.len()
            ),
            MeloStaffError::ImpossibleContinuation { frequency_hz } => {
                write!(f, "No MeloPresto note under this state continues {frequency_hz} Hz exactly.")
            }
            MeloStaffError::Trajectory(error) => error.fmt(f),
            MeloStaffError::Analysis(error) => error.fmt(f),
            MeloStaffError::Tuning(error) => error.fmt(f),
            MeloStaffError::InDocument { error, .. } => error.fmt(f),
        }
    }
}

fn out_of_scope(f: &mut fmt::Formatter<'_>, n_gen: i32) -> fmt::Result {
    write!(
        f,
        "nGen = {n_gen} is outside MeloPresto scope [{}, +{}]",
        melo_note_class::MIN_NGEN,
        melo_note_class::MAX_NGEN
    )
}

impl std::error::Error for MeloStaffError {}

impl fmt::Display for ExtentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExtentError::DisplaySpanInvalid { lower, upper } => write!(f, "invalid displayed staff span: {lower} to {upper} cents"),
            ExtentError::LowerAboveUpper => f.write_str("extent lower endpoint must not be above its upper endpoint"),
            ExtentError::InstrumentRangeInverted { low_key, high_key } => {
                write!(f, "invalid declared instrument range {low_key}..{high_key}")
            }
            ExtentError::RangeCentreUnnamed => f.write_str("declared range centre has no catalogue lattice identity"),
        }
    }
}

impl fmt::Display for ReferenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ReferenceError as E;
        match self {
            E::IntervalUnreadable { .. } => f.write_str(
                "Enter an interval such as M6, -M6, or P8 + M6. Use integer multipliers for other intervals.",
            ),
            E::PitchSpelling { .. } => f.write_str("Use a pitch letter A–G with at most a double accidental."),
            E::PitchOctaveNoFrequency { .. } => {
                f.write_str("The pitch octave is outside the finite positive frequency range. Middle C = C4.")
            }
            E::PitchDisplacementOutOfRange { .. } => {
                f.write_str("The displacement between these pitch names exceeds the lattice coordinate range.")
            }
            E::SpelledAlterationOutOfRange { .. } => {
                f.write_str("Pitch spelling is outside the supported accidental range.")
            }
            E::SpelledOctaveOutOfRange { .. } => f.write_str("Pitch octave is outside the supported range."),
            E::CurrentTuningInvalid { .. } => f.write_str("The current tuning must be finite with a positive period."),
            E::RelativeIntervalOutOfRange { .. } => {
                f.write_str("Relative interval exceeds the lattice coordinate range.")
            }
            E::RelativeFrequencyNoFrequency { .. } => {
                f.write_str("Relative change exceeds the finite positive frequency range.")
            }
            E::ScoreTimeOutsideCurve { .. } => f.write_str("Score time is outside the positive curve interval."),
            E::ScoreTimeOverflow => f.write_str("Exact score time overflow."),
            E::ScoreTimeInvalid { .. } => {
                f.write_str("Score time needs a nonnegative numerator and positive denominator.")
            }
            E::KeyChangesNotIncreasing { .. } => f.write_str(
                "Relative key changes must follow the initial reference at strictly increasing exact times.",
            ),
            E::KeyChangeZero { .. } => f.write_str("A zero interval is not a key change; remove the event instead."),
            E::KeyChangeAtStart => f.write_str("Edit the initial tonic pitch to change the starting key."),
            E::InitialTuningInvalid { .. } => f.write_str("Invalid initial tuning."),
            E::TuningChangesNotIncreasing { .. } | E::TuningChangeInvalid { .. } => {
                f.write_str("Tuning changes must be valid and strictly ordered after the initial tuning.")
            }
            E::ResolvedReferenceNoFrequency { .. } => {
                f.write_str("Resolved reference must have a finite positive frequency.")
            }
            E::KeyChangeTimelinesDiffer => {
                f.write_str("A key-change comparison must use one initial reference timeline.")
            }
            E::KeyChangeTargetOutOfRange { .. } => {
                f.write_str("Key-change target exceeds the lattice coordinate range.")
            }
            E::TonicReSpellingOutOfRange { cause, .. } => write!(
                f,
                "This tonic and mode require an initial Re0 spelling outside the supported range: {cause}"
            ),
            E::ConfigurationsEmpty => f.write_str("A staff needs an initial configuration."),
            E::FirstConfigurationNotAtZero { .. } => {
                f.write_str("The initial staff configuration must be at score time zero.")
            }
            E::ConfigurationsNotIncreasing { .. } => {
                f.write_str("Staff configurations must have strictly increasing exact times.")
            }
            E::IndicatorBoundariesNotAdjacent => f.write_str(
                "A change indicator must compare adjacent boundaries of the same canonical reference and tuning timeline.",
            ),
            E::ConfigurationDisagreesWithTuning { .. } => {
                f.write_str("The staff configuration disagrees with the tuning at this exact score time.")
            }
        }
    }
}

impl fmt::Display for TrajectoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use TrajectoryError as E;
        match self {
            E::CurveDurationNotPositive { .. } => f.write_str("A tuning curve needs a positive exact duration."),
            E::CurvesOverlap { .. } => f.write_str("Tuning curves overlap or are not ordered."),
            E::CurveStartsOffTuning { .. } => {
                f.write_str("A tuning curve does not begin at the selected governing tuning.")
            }
            E::DiscreteTuningContradictsCurve { .. } => {
                f.write_str("A discrete tuning contradicts the continuous curve.")
            }
            E::NoSegments => f.write_str("a trajectory needs at least one segment"),
            E::SegmentDurationNotPositive { index, duration } => {
                write!(f, "segment {index}: duration {duration} is not positive")
            }
            E::SegmentCentsNotFinite { index } => write!(f, "segment {index}: non-finite cents"),
            E::ControlNotNormalized { index, control } => {
                write!(f, "segment {index}: control {control} is not normalized")
            }
            E::SegmentsNotContiguous { index, expected, found } => write!(
                f,
                "segments {index} and {}: expected the next start at {expected}, found {found}",
                index + 1
            ),
            E::CentsDiscontinuity { index } => write!(
                f,
                "segments {index} and {}: cents discontinuity at the shared endpoint",
                index + 1
            ),
            E::TimeOutsideSpan { divisions } => write!(f, "score time {divisions} is outside the trajectory span"),
            E::RetuneWithCurves => {
                f.write_str("Revise the explicit tuning curves when changing the whole-work tuning.")
            }
        }
    }
}

impl fmt::Display for AnalysisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use AnalysisError as E;
        match self {
            E::TranspositionOutOfRange { .. } => f.write_str("Note transposition exceeds the supported lattice"),
            E::RatioNotCanonical { ratio } => write!(f, "ratio-line extent uses non-canonical ratio {ratio}"),
            E::RatioExtentNotPositive { .. } => f.write_str("ratio-line extent must have positive height"),
            E::NoteOutsideRatioExtent { n_per, n_gen, cents, lower_cents, upper_cents } => write!(
                f,
                "note ({n_per},{n_gen}) at {cents} cents is outside ratio-line extent [{lower_cents},{upper_cents}]"
            ),
            E::CoverageOutsideRatioExtent { cents, lower_cents, upper_cents } => write!(
                f,
                "extra coverage at {cents} cents is outside ratio-line extent [{lower_cents},{upper_cents}]"
            ),
            E::ExtraCentsNotFinite { .. } => f.write_str("extra_cents must be finite"),
            E::MinBandPeriodsTooSmall { .. } => f.write_str("min_band_periods must be at least 1"),
            E::TonicAmbitMelodyEmpty => f.write_str("a tonic-ambit analysis needs at least one note"),
            E::IdentityAlterationOutOfRange { n_per, n_gen, alter } => write!(
                f,
                "identity ({n_per}, {n_gen}) needs alteration {alter}; outside the conventional spelling vocabulary"
            ),
            E::KeyNumberUnspellable { key_number } => write!(f, "key number {key_number} has no conventional spelling"),
            E::KeyNumberAlterationOutOfRange { key_number, alter } => write!(
                f,
                "key number {key_number} needs alteration {alter}; outside the conventional spelling vocabulary"
            ),
            E::ReferenceFrequencyNotPositive { frequency_hz } => {
                write!(f, "reference frequency {frequency_hz} is not a positive finite number")
            }
            E::SoundingFrequencyNotPositive { frequency_hz } => {
                write!(f, "sounding frequency {frequency_hz} is not a positive finite number")
            }
            E::SpelledNotePeriodOutOfRange { .. } => f.write_str("Spelled note period exceeds the supported range"),
            E::SpelledNoteClassOutOfRange { .. } => f.write_str("Spelled note class exceeds the supported range"),
            E::ReframedNoteOutOfRange { .. } => f.write_str("Reframed note exceeds the supported lattice range"),
            E::TonicAlterationOutOfRange { alter, .. } => write!(
                f,
                "tonic spelling needs {alter} accidentals; outside the notation vocabulary"
            ),
            E::SectionFrameIntervalInvalid { .. } => f.write_str("invalid section frame interval"),
            E::FrameAlignmentCoverageEmpty => f.write_str("frame alignment needs visible coverage"),
            E::SongwideSpansEmpty | E::SongwideSpanDurationZero { .. } | E::SongwideMelodyEmpty => {
                f.write_str("songwide ambit needs positive spans and at least one melody note")
            }
            E::ModeChangeArrowTie => f.write_str(
                "owner ruling required: exact fewest-diatonic-degree tie for the mode-change arrow \
                 (even-member collection); the Kernel does not invent a tie-break",
            ),
            E::ModeRotationOutOfRange { mode_rotation, min, max } => {
                write!(f, "mode rotation {mode_rotation} is outside {min}..={max}")
            }
        }
    }
}
