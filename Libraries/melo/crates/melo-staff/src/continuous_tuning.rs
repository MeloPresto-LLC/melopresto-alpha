// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0
//! Exact score-time transport around the existing tuning-curve evaluator.
use crate::{GeneratorTuningTrajectoryV1, InterpolationV1, MeloStaffError, ScoreTime, TrajectoryError,
    TrajectorySegmentV1, TuningAt, CENTS_TOLERANCE_V1};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContinuousTuningSegment {
    pub start: ScoreTime,
    pub end: ScoreTime,
    pub generator_start_cents: f64,
    pub generator_end_cents: f64,
    pub interpolation: InterpolationV1,
}

impl crate::CheckAfterReading for ContinuousTuningSegment {
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError> {
        Ok(Self {
            start: self.start.check_after_reading(&crate::reference::path_field(path, "start"))?,
            end: self.end.check_after_reading(&crate::reference::path_field(path, "end"))?,
            ..self
        })
    }
}

fn invalid(reason: TrajectoryError) -> MeloStaffError {
    MeloStaffError::Trajectory(reason)
}

impl ContinuousTuningSegment {
    fn evaluator(&self) -> GeneratorTuningTrajectoryV1 {
        GeneratorTuningTrajectoryV1 { segments: vec![TrajectorySegmentV1 {
            start_divisions: 0, duration_divisions: 1,
            start_cents: self.generator_start_cents, end_cents: self.generator_end_cents,
            interpolation: self.interpolation,
        }] }
    }

    pub fn validate(&self) -> Result<(), MeloStaffError> {
        if self.end <= self.start { return Err(invalid(TrajectoryError::CurveDurationNotPositive { start: self.start, end: self.end })); }
        self.evaluator().validate()
    }

    pub fn generator_cents_at(&self, at: ScoreTime) -> Result<f64, MeloStaffError> {
        self.validate()?;
        self.evaluator().generator_cents_at(at.fraction_between(self.start, self.end)?)
    }
}

pub(crate) fn effective_generator(initial: f64, tunings: &[TuningAt], curves: &[ContinuousTuningSegment], at: ScoreTime) -> Result<f64, MeloStaffError> {
    let latest = tunings.iter().rev().find(|t| t.at <= at);
    let baseline = latest.map_or(initial, |t| t.generator_cents);
    if let Some(curve) = curves.iter().rev().find(|s| s.start <= at) {
        if at <= curve.end { return curve.generator_cents_at(at); }
        if latest.is_none_or(|t| t.at <= curve.end) { return Ok(curve.generator_end_cents); }
    }
    Ok(baseline)
}

pub(crate) fn validate_curves(initial: f64, tunings: &[TuningAt], curves: &[ContinuousTuningSegment]) -> Result<(), MeloStaffError> {
    for (index, curve) in curves.iter().enumerate() {
        curve.validate()?;
        if index > 0 && curves[index - 1].end > curve.start {
            return Err(invalid(TrajectoryError::CurvesOverlap { index }));
        }
        let before = effective_generator(initial, tunings, &curves[..index], curve.start)?;
        if (before - curve.generator_start_cents).abs() > CENTS_TOLERANCE_V1 {
            return Err(invalid(TrajectoryError::CurveStartsOffTuning { index }));
        }
        for tuning in tunings.iter().filter(|t| t.at > curve.start && t.at <= curve.end) {
            if (curve.generator_cents_at(tuning.at)? - tuning.generator_cents).abs() > CENTS_TOLERANCE_V1 {
                return Err(invalid(TrajectoryError::DiscreteTuningContradictsCurve { index, at: tuning.at }));
            }
        }
    }
    Ok(())
}
