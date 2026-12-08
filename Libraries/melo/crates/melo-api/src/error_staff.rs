// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The code of every `melo-staff` refusal (`KERN-003`). Each typed reason of
//! [`melo_staff::MeloStaffError`] maps to exactly one [`ApiErrorCode`]
//! through an exhaustive `match`; the message is the reason's `Display`
//! sentence. A reason found in a document after reading it
//! (`MeloStaffError::InDocument`) takes the reason's code with the field
//! `path` saying where the value sits.

use crate::error::{api_error, ApiError, ApiErrorCode};
use melo_staff::{AnalysisError, CheckAfterReading, ExtentError, MeloStaffError, ReferenceError, TrajectoryError};

const I32_MIN: i64 = i32::MIN as i64;
const I32_MAX: i64 = i32::MAX as i64;

impl From<MeloStaffError> for ApiError {
    fn from(error: MeloStaffError) -> Self {
        staff_error(error, None)
    }
}

/// `path` is where the refused value sits in the document read, or `None`
/// when no document held it.
fn staff_error(error: MeloStaffError, path: Option<String>) -> ApiError {
    use melo_scale::ScaleError;
    let message = error.to_string();
    match error {
        MeloStaffError::Scale(reason) => match reason {
            ScaleError::Empty => api_error!(TheoryScaleEmpty, message),
            ScaleError::DegenerateStep { index } => api_error!(TheoryScaleStepUnison, message; index: index),
            ScaleError::DoesNotClose { sum } => {
                api_error!(TheoryScaleNotClosed, message; n_per: sum.nPer, n_gen: sum.nGen)
            }
            ScaleError::UnknownInterval { label } => api_error!(TheoryIntervalLabelUnknown, message; text: label),
            ScaleError::OutOfScope { nGen } => out_of_scope(nGen, message),
        },
        MeloStaffError::NonFiniteGenerator => api_error!(StaffGeneratorNotFinite, message),
        MeloStaffError::PeriodNot1200 { period_cents } => {
            api_error!(StaffPeriodNot1200, message; value: period_cents)
        }
        MeloStaffError::Embedding(reason) => crate::error_theory::isotone_lane_error(reason, message),
        MeloStaffError::Extent(reason) => extent(reason, message),
        MeloStaffError::Reference(reason) => reference(reason, message, path),
        MeloStaffError::OutOfScope { nGen } => out_of_scope(nGen, message),
        MeloStaffError::OctaveOverflow { nPer } => api_error!(StaffRegisterOutOfRange, message; n_per: nPer),
        MeloStaffError::AmbiguousReverse { matches } => {
            let matches: Vec<[i32; 2]> = matches.into_iter().map(|(n_per, n_gen)| [n_per, n_gen]).collect();
            api_error!(StaffConventionalPitchAmbiguous, message; matches: matches)
        }
        MeloStaffError::ImpossibleContinuation { frequency_hz } => {
            api_error!(StaffContinuationImpossible, message; frequency_hz: frequency_hz)
        }
        MeloStaffError::Trajectory(reason) => trajectory(reason, message),
        MeloStaffError::Analysis(reason) => analysis(reason, message),
        MeloStaffError::Tuning(reason) => ApiError::from(reason),
        MeloStaffError::InDocument { path, error } => staff_error(*error, Some(path)),
    }
}

/// Reads a `melo-staff` document from JSON in two steps. JSON that is not
/// the document's shape (not JSON, a missing or unknown field, a wrong type)
/// is `code`, with the parser's position and message after `prefix`; a
/// well-shaped document holding a value the Kernel refuses gets that value's
/// own code, with the field `path` saying where it sits.
pub(crate) fn read_staff_json<T: serde::de::DeserializeOwned + CheckAfterReading>(
    text: &str,
    code: ApiErrorCode,
    prefix: &str,
) -> Result<T, ApiError> {
    let value: T = serde_json::from_str(text).map_err(|error| staff_json_unreadable(code, prefix, &error))?;
    value.check_after_reading("").map_err(ApiError::from)
}

fn out_of_scope(n_gen: i32, message: String) -> ApiError {
    api_error!(TheoryNoteClassOutOfScope, message;
        value: n_gen, min: melo_note_class::MIN_NGEN, max: melo_note_class::MAX_NGEN)
}

fn extent(reason: ExtentError, message: String) -> ApiError {
    match reason {
        ExtentError::DisplaySpanInvalid { lower, upper } => api_error!(StaffDisplaySpanInvalid, message; lower: lower, upper: upper),
        ExtentError::LowerAboveUpper => api_error!(StaffExtentLowerAboveUpper, message),
        ExtentError::InstrumentRangeInverted { low_key, high_key } => {
            api_error!(StaffInstrumentRangeInverted, message; low_key: low_key, high_key: high_key)
        }
        ExtentError::RangeCentreUnnamed => api_error!(StaffInstrumentRangeCentreUnnamed, message),
    }
}

fn reference(reason: ReferenceError, message: String, path: Option<String>) -> ApiError {
    use ReferenceError as E;
    match reason {
        E::IntervalUnreadable { text } => api_error!(StaffIntervalUnreadable, message; text: text),
        E::PitchSpelling { step, alter } => {
            api_error!(StaffPitchNameSpellingOutOfRange, message; step: step.to_string(), alter: alter, path: path)
        }
        E::PitchOctaveNoFrequency { octave } => {
            api_error!(StaffPitchNameOctaveNoFrequency, message; octave: octave, path: path)
        }
        E::PitchDisplacementOutOfRange { name, value } => api_error!(StaffPitchDisplacementOutOfRange, message;
            name: name, value: value, min: I32_MIN, max: I32_MAX),
        E::SpelledAlterationOutOfRange { value } => {
            api_error!(StaffPitchNameAlterationOverflow, message; value: value, min: I32_MIN, max: I32_MAX)
        }
        E::SpelledOctaveOutOfRange { value } => {
            api_error!(StaffPitchNameOctaveOverflow, message; value: value, min: I32_MIN, max: I32_MAX)
        }
        E::CurrentTuningInvalid { generator_cents, period_cents } => api_error!(StaffCurrentTuningInvalid, message;
            generator_cents: generator_cents, period_cents: period_cents),
        E::RelativeIntervalOutOfRange { name, value } => api_error!(StaffRelativeIntervalOutOfRange, message;
            name: name, value: value, min: I32_MIN, max: I32_MAX),
        E::RelativeFrequencyNoFrequency { frequency_hz } => {
            api_error!(StaffRelativeChangeNoFrequency, message; frequency_hz: frequency_hz)
        }
        E::ScoreTimeOutsideCurve { at, start, end } => {
            api_error!(StaffScoreTimeOutsideCurve, message; at: at, start: start, end: end)
        }
        E::ScoreTimeOverflow => api_error!(StaffScoreTimeOverflow, message),
        E::ScoreTimeInvalid { numerator, denominator } => {
            api_error!(StaffScoreTimeInvalid, message; numerator: numerator, denominator: denominator, path: path)
        }
        E::KeyChangesNotIncreasing { at } => api_error!(StaffKeyChangeNotIncreasing, message; at: at, path: path),
        E::KeyChangeZero { at } => api_error!(StaffKeyChangeZeroInterval, message; at: at, path: path),
        E::KeyChangeAtStart => api_error!(StaffKeyChangeAtStart, message),
        E::InitialTuningInvalid { generator_cents, period_cents } => api_error!(StaffInitialTuningInvalid, message;
            generator_cents: generator_cents, period_cents: period_cents),
        E::TuningChangesNotIncreasing { at } => api_error!(StaffTuningChangeNotIncreasing, message; at: at),
        E::TuningChangeInvalid { at, generator_cents, period_cents } => api_error!(StaffTuningChangeInvalid, message;
            at: at, generator_cents: generator_cents, period_cents: period_cents),
        E::ResolvedReferenceNoFrequency { frequency_hz } => {
            api_error!(StaffReferenceNoFrequency, message; frequency_hz: frequency_hz)
        }
        E::KeyChangeTimelinesDiffer => api_error!(StaffKeyChangeTimelinesDiffer, message),
        E::KeyChangeTargetOutOfRange { value } => {
            api_error!(StaffKeyChangeTargetOutOfRange, message; value: value, min: I32_MIN, max: I32_MAX)
        }
        E::TonicReSpellingOutOfRange { tonic, mode_rotation, .. } => api_error!(StaffTonicReSpellingOutOfRange, message;
            tonic: tonic.to_string(), mode_rotation: mode_rotation),
        E::ConfigurationsEmpty => api_error!(StaffConfigurationsEmpty, message),
        E::FirstConfigurationNotAtZero { at } => api_error!(StaffConfigurationsFirstNotAtZero, message; at: at),
        E::ConfigurationsNotIncreasing { index, at } => {
            api_error!(StaffConfigurationsNotIncreasing, message; index: index, at: at)
        }
        E::IndicatorBoundariesNotAdjacent => api_error!(StaffChangeIndicatorBoundariesNotAdjacent, message),
        E::ConfigurationDisagreesWithTuning { at } => {
            api_error!(StaffConfigurationDisagreesWithTuning, message; at: at)
        }
    }
}

fn trajectory(reason: TrajectoryError, message: String) -> ApiError {
    use TrajectoryError as E;
    match reason {
        E::CurveDurationNotPositive { start, end } => {
            api_error!(StaffTuningCurveDurationNotPositive, message; start: start, end: end)
        }
        E::CurvesOverlap { index } => api_error!(StaffTuningCurveOverlap, message; index: index),
        E::CurveStartsOffTuning { index } => api_error!(StaffTuningCurveStartOffTuning, message; index: index),
        E::DiscreteTuningContradictsCurve { index, at } => {
            api_error!(StaffTuningCurveContradicted, message; index: index, at: at)
        }
        E::NoSegments => api_error!(StaffTrajectoryEmpty, message),
        E::SegmentDurationNotPositive { index, duration } => {
            api_error!(StaffTrajectorySegmentDurationNotPositive, message; index: index, value: duration)
        }
        E::SegmentCentsNotFinite { index } => api_error!(StaffTrajectorySegmentCentsNotFinite, message; index: index),
        E::ControlNotNormalized { index, control } => {
            api_error!(StaffTrajectorySegmentControlNotNormalized, message; index: index, control: control)
        }
        E::SegmentsNotContiguous { index, expected, found } => api_error!(StaffTrajectorySegmentNotContiguous, message;
            index: index, expected: expected, found: found),
        E::CentsDiscontinuity { index } => api_error!(StaffTrajectorySegmentCentsDiscontinuous, message; index: index),
        E::TimeOutsideSpan { divisions } => api_error!(StaffTrajectoryTimeOutsideSpan, message; divisions: divisions),
        E::RetuneWithCurves => api_error!(StaffRetuneCurvesPresent, message),
    }
}

fn analysis(reason: AnalysisError, message: String) -> ApiError {
    use AnalysisError as E;
    match reason {
        E::TranspositionOutOfRange { value } => {
            api_error!(StaffTranspositionOutOfRange, message; value: value, min: I32_MIN, max: I32_MAX)
        }
        E::RatioNotCanonical { ratio } => api_error!(StaffRatioExtentRatioNotCanonical, message; text: ratio),
        E::RatioExtentNotPositive { lower_cents, upper_cents } => api_error!(StaffRatioExtentHeightNotPositive, message;
            lower_cents: lower_cents, upper_cents: upper_cents),
        E::NoteOutsideRatioExtent { n_per, n_gen, cents, lower_cents, upper_cents } => {
            api_error!(StaffRatioExtentNoteOutside, message;
                n_per: n_per, n_gen: n_gen, cents: cents, lower_cents: lower_cents, upper_cents: upper_cents)
        }
        E::CoverageOutsideRatioExtent { cents, lower_cents, upper_cents } => {
            api_error!(StaffRatioExtentCoverageOutside, message;
                cents: cents, lower_cents: lower_cents, upper_cents: upper_cents)
        }
        E::ExtraCentsNotFinite { index } => api_error!(StaffExtraCentsNotFinite, message; index: index),
        E::MinBandPeriodsTooSmall { value } => api_error!(StaffFrameOptionsMinBandPeriodsOutOfRange, message;
            value: value, min: 1, max: u32::MAX),
        E::TonicAmbitMelodyEmpty => api_error!(StaffTonicAmbitMelodyEmpty, message),
        E::IdentityAlterationOutOfRange { n_per, n_gen, alter } => {
            api_error!(StaffSpellingIdentityAlterationOutOfRange, message; n_per: n_per, n_gen: n_gen, alter: alter)
        }
        E::KeyNumberUnspellable { key_number } => {
            api_error!(StaffSpellingKeyNumberUnspellable, message; key_number: key_number)
        }
        E::KeyNumberAlterationOutOfRange { key_number, alter } => {
            api_error!(StaffSpellingKeyNumberAlterationOutOfRange, message; key_number: key_number, alter: alter)
        }
        E::ReferenceFrequencyNotPositive { frequency_hz } => {
            api_error!(StaffReferenceNoFrequency, message; frequency_hz: frequency_hz)
        }
        E::SoundingFrequencyNotPositive { frequency_hz } => {
            api_error!(StaffSoundingFrequencyNotPositive, message; frequency_hz: frequency_hz)
        }
        E::SpelledNotePeriodOutOfRange { value } => {
            api_error!(StaffSpelledNotePeriodOutOfRange, message; value: value, min: I32_MIN, max: I32_MAX)
        }
        E::SpelledNoteClassOutOfRange { value } => {
            api_error!(StaffSpelledNoteClassOutOfRange, message; value: value, min: I32_MIN, max: I32_MAX)
        }
        E::ReframedNoteOutOfRange { value } => {
            api_error!(StaffReframedNoteOutOfRange, message; value: value, min: I32_MIN, max: I32_MAX)
        }
        E::TonicAlterationOutOfRange { alter, min, max } => {
            api_error!(StaffTonicSpellingAlterationOutOfRange, message; value: alter, min: min, max: max)
        }
        E::SectionFrameIntervalInvalid { lower_cents, upper_cents } => api_error!(StaffSectionFrameIntervalInvalid, message;
            lower_cents: lower_cents, upper_cents: upper_cents),
        E::FrameAlignmentCoverageEmpty => api_error!(StaffFrameAlignmentCoverageEmpty, message),
        E::SongwideSpansEmpty => api_error!(StaffSongwideAmbitSpansEmpty, message),
        E::SongwideSpanDurationZero { index } => api_error!(StaffSongwideAmbitSpanDurationZero, message; index: index),
        E::SongwideMelodyEmpty => api_error!(StaffSongwideAmbitMelodyEmpty, message),
        E::ModeChangeArrowTie => api_error!(StaffModeChangeArrowTie, message),
        E::ModeRotationOutOfRange { mode_rotation, min, max } => {
            api_error!(StaffModeRotationOutOfRange, message; value: mode_rotation, min: min, max: max)
        }
    }
}

/// Staff JSON a caller gave that `serde_json` refused, as `code`; the message
/// is the parser's own text after `prefix` (empty for none).
pub(crate) fn staff_json_unreadable(code: ApiErrorCode, prefix: &str, error: &serde_json::Error) -> ApiError {
    crate::error::json_unreadable(code, error, format!("{prefix}{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_staff_refusal_keeps_the_staff_sentence_and_its_values() {
        let error = ApiError::from(MeloStaffError::Reference(ReferenceError::PitchDisplacementOutOfRange {
            name: "n_per",
            value: 1 << 40,
        }));
        assert_eq!(error.code_text(), "staff.pitch_displacement.out_of_range");
        assert_eq!(
            error.message(),
            "The displacement between these pitch names exceeds the lattice coordinate range."
        );
        assert_eq!(error.fields_json(), r#"{"name":"n_per","value":1099511627776,"min":-2147483648,"max":2147483647}"#);
        let error = ApiError::from(MeloStaffError::AmbiguousReverse { matches: vec![(0, 1), (1, -11)] });
        assert_eq!(error.fields_json(), r#"{"matches":[[0,1],[1,-11]]}"#);
    }
}
