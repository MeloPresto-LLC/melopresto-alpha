// SPDX-License-Identifier: MPL-2.0
//! Disposable request context for existing engraving and playback operations.
//! Only configuration and reference_timeline have persistence contracts. Hosts
//! assemble the remaining context from the composition at the requested time.

use crate::{LatticeDeltaV1, MeloStaffError, MeloStaffStateV2, ReferenceError, TrajectoryError, ReferenceTimeline, ScoreTime, SpelledPitch, StaffConfigurationV3, ToneDiamondPointV1, TuningAt};
use crate::reference::path_field;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum RequestVersion {
    #[serde(rename = "melostaff-request-v3")]
    V3,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaffRequestV3 {
    schema: RequestVersion,
    pub configuration: StaffConfigurationV3,
    pub reference_timeline: ReferenceTimeline,
    pub at: ScoreTime,
    pub initial_generator_cents: f64,
    pub initial_period_cents: f64,
    /// The Tone Diamond point at score time zero; absent when none is stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_tone_diamond: Option<ToneDiamondPointV1>,
    pub tunings: Vec<TuningAt>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub generator_trajectories: Vec<crate::ContinuousTuningSegment>,
}

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaffConfigurationAt {
    pub at: ScoreTime,
    pub configuration: StaffConfigurationV3,
}

impl crate::CheckAfterReading for StaffConfigurationAt {
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError> {
        Ok(Self { at: self.at.check_after_reading(&path_field(path, "at"))?, configuration: self.configuration })
    }
}

impl crate::CheckAfterReading for StaffRequestV3 {
    fn check_after_reading(self, path: &str) -> Result<Self, MeloStaffError> {
        Ok(Self {
            reference_timeline: self.reference_timeline.check_after_reading(&path_field(path, "reference_timeline"))?,
            at: self.at.check_after_reading(&path_field(path, "at"))?,
            tunings: self.tunings.check_after_reading(&path_field(path, "tunings"))?,
            generator_trajectories: self
                .generator_trajectories
                .check_after_reading(&path_field(path, "generator_trajectories"))?,
            ..self
        })
    }
}

impl StaffRequestV3 {
    /// Author from an explicit conventional tonic spelling at the ingestion
    /// boundary. Subtract its structural tonic vector to obtain the one Re0
    /// spelling; no keyboard number is used as an intermediate authority.
    pub fn standard_diatonic_for_tonic(tonic: SpelledPitch, mode_rotation: u32) -> Result<Self, MeloStaffError> {
        tonic.validate()?;
        let configuration = StaffConfigurationV3::standard_diatonic(mode_rotation)?;
        let default = ReferenceTimeline::new(SpelledPitch::new_staff_default()?);
        let at = ScoreTime::new(0, 1)?;
        let mut request = Self::new(configuration, default, at, melo_defaults::NEW_STAFF_GENERATOR_CENTS, crate::PERIOD_CENTS_V1, Vec::new())?;
        let label = request.resolve()?.tonic_pitch_label()?;
        let (period, generator) = tonic.lattice_from_a4();
        let initial = SpelledPitch::from_lattice_from_a4((period - i64::from(label.nPer), generator - i64::from(label.nGen)))
            .map_err(|error| MeloStaffError::Reference(ReferenceError::TonicReSpellingOutOfRange { tonic, mode_rotation, cause: Box::new(error) }))?;
        request.reference_timeline = ReferenceTimeline::new(initial);
        request.resolve()?;
        Ok(request)
    }

    /// Assemble a disposable context from the stored staff configuration
    /// history and the composition's sole reference timeline.
    pub fn from_timeline(configurations: &[StaffConfigurationAt], reference_timeline: ReferenceTimeline, at: ScoreTime) -> Result<Self, MeloStaffError> {
        let invalid = MeloStaffError::Reference;
        let first = configurations.first().ok_or(invalid(ReferenceError::ConfigurationsEmpty))?;
        if first.at != ScoreTime::new(0, 1)? { return Err(invalid(ReferenceError::FirstConfigurationNotAtZero { at: first.at })); }
        let mut previous = first.at;
        let mut tuning = (first.configuration.generator_cents, first.configuration.period_cents, first.configuration.tone_diamond);
        let mut tunings = Vec::new();
        let mut current = &first.configuration;
        for (index, entry) in configurations.iter().enumerate() {
            entry.configuration.validate()?;
            if index != 0 && entry.at <= previous { return Err(invalid(ReferenceError::ConfigurationsNotIncreasing { index, at: entry.at })); }
            let next_tuning = (entry.configuration.generator_cents, entry.configuration.period_cents, entry.configuration.tone_diamond);
            if next_tuning != tuning {
                tunings.push(TuningAt { at: entry.at, generator_cents: next_tuning.0, period_cents: next_tuning.1, tone_diamond: next_tuning.2 });
                tuning = next_tuning;
            }
            if entry.at <= at { current = &entry.configuration; }
            previous = entry.at;
        }
        Self::assemble(current.clone(), reference_timeline, at, (first.configuration.generator_cents, first.configuration.period_cents, first.configuration.tone_diamond), tunings)
    }

    /// An indicator describes one timeline boundary, not an aggregate of
    /// unrelated or skipped events under different source tunings.
    pub fn validate_indicator_destination(&self, next: &Self) -> Result<(), MeloStaffError> {
        let incompatible = self.reference_timeline != next.reference_timeline
            || self.initial_generator_cents != next.initial_generator_cents
            || self.initial_period_cents != next.initial_period_cents
            || self.initial_tone_diamond != next.initial_tone_diamond
            || self.tunings != next.tunings
            || self.generator_trajectories != next.generator_trajectories
            || next.at < self.at;
        let skipped_key = self.reference_timeline.events().iter().any(|event| event.at() > self.at && event.at() < next.at);
        let skipped_tuning = self.tunings.iter().any(|tuning| tuning.at > self.at && tuning.at < next.at);
        if incompatible || skipped_key || skipped_tuning {
            return Err(MeloStaffError::Reference(ReferenceError::IndicatorBoundariesNotAdjacent));
        }
        Ok(())
    }

    /// This separate operation accepts a structural interval only. There is no
    /// destination pitch field and no absolute-reference assignment at an event.
    pub fn edited_relative_key(&self, at: ScoreTime, interval: LatticeDeltaV1) -> Result<ReferenceTimeline, MeloStaffError> {
        self.resolve()?;
        let mut timeline = self.reference_timeline.clone();
        timeline.set_change(at, interval)?;
        self.validate_replacement_timeline(&timeline)?;
        Ok(timeline)
    }

    fn validate_replacement_timeline(&self, timeline: &ReferenceTimeline) -> Result<(), MeloStaffError> {
        // Validate every intermediate reference, including changes after the
        // edited header; a later overflow must not permit a partial revision.
        let last = timeline.events().last().map(|event| event.at()).unwrap_or(self.at).max(self.at);
        timeline.resolve(last, self.initial_generator_cents, self.initial_period_cents, &self.tunings)?;
        Ok(())
    }

    /// A request whose score states no Tone Diamond point at time zero.
    pub fn new(configuration: StaffConfigurationV3, reference_timeline: ReferenceTimeline, at: ScoreTime, initial_generator_cents: f64, initial_period_cents: f64, tunings: Vec<TuningAt>) -> Result<Self, MeloStaffError> {
        Self::assemble(configuration, reference_timeline, at, (initial_generator_cents, initial_period_cents, None), tunings)
    }

    fn assemble(configuration: StaffConfigurationV3, reference_timeline: ReferenceTimeline, at: ScoreTime, initial: (f64, f64, Option<ToneDiamondPointV1>), tunings: Vec<TuningAt>) -> Result<Self, MeloStaffError> {
        let (initial_generator_cents, initial_period_cents, initial_tone_diamond) = initial;
        let request = Self { schema: RequestVersion::V3, configuration, reference_timeline, at, initial_generator_cents, initial_period_cents, initial_tone_diamond, tunings, generator_trajectories: Vec::new() };
        request.resolve()?;
        Ok(request)
    }

    pub fn resolve(&self) -> Result<MeloStaffStateV2, MeloStaffError> {
        self.configuration.validate()?;
        // Validate the complete authored discrete history before applying a curve.
        self.reference_timeline.resolve(self.at, self.initial_generator_cents, self.initial_period_cents, &self.tunings)?;
        crate::continuous_tuning::validate_curves(self.initial_generator_cents, &self.tunings, &self.generator_trajectories)?;
        let (_, period, tone_diamond) = self.tunings.iter().rev().find(|tuning| tuning.at <= self.at)
            .map(|tuning| (tuning.generator_cents, tuning.period_cents, tuning.tone_diamond))
            .unwrap_or((self.initial_generator_cents, self.initial_period_cents, self.initial_tone_diamond));
        let generator = crate::continuous_tuning::effective_generator(self.initial_generator_cents, &self.tunings, &self.generator_trajectories, self.at)?;
        if self.configuration.generator_cents != generator || self.configuration.period_cents != period || self.configuration.tone_diamond != tone_diamond {
            return Err(MeloStaffError::Reference(ReferenceError::ConfigurationDisagreesWithTuning { at: self.at }));
        }
        // Current tuning applies to every structural reference displacement.
        // This projection does not rewrite the authored discrete history.
        let reference = self.reference_timeline.resolve(self.at, generator, period, &[])?;
        let state = self.configuration.with_reference(reference);
        state.validate()?;
        Ok(state)
    }

    /// Attach source curves to a disposable request. The last endpoint holds
    /// until a later explicit discrete tuning or another curve changes it.
    pub fn with_trajectories(mut self, curves: Vec<crate::ContinuousTuningSegment>) -> Result<Self, MeloStaffError> {
        crate::continuous_tuning::validate_curves(self.initial_generator_cents, &self.tunings, &curves)?;
        self.configuration.generator_cents = crate::continuous_tuning::effective_generator(self.initial_generator_cents, &self.tunings, &curves, self.at)?;
        self.generator_trajectories = curves;
        self.resolve()?;
        Ok(self)
    }

    pub fn replace_configuration(&mut self, state: &MeloStaffStateV2) -> Result<(), MeloStaffError> {
        let mut next = self.clone();
        next.configuration = StaffConfigurationV3::from_effective(state);
        next.resolve()?;
        *self = next;
        Ok(())
    }

    /// The existing whole-piece tuning operation revises every source context,
    /// preserving authored interval vectors and the initial pitch spelling.
    pub fn retune(&mut self, generator_cents: f64) -> Result<(), MeloStaffError> {
        if !self.generator_trajectories.is_empty() {
            return Err(MeloStaffError::Trajectory(TrajectoryError::RetuneWithCurves));
        }
        let retuned = self.resolve()?.retune_generator(generator_cents)?;
        let mut next = self.clone();
        next.configuration = StaffConfigurationV3::from_effective(&retuned);
        next.initial_generator_cents = generator_cents;
        for tuning in &mut next.tunings { tuning.generator_cents = generator_cents; }
        next.resolve()?;
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LatticeDeltaV1, SpelledPitch};

    #[test]
    fn explicit_tonic_authoring_preserves_spelling_without_numeric_reference_storage() {
        for name in ["C4", "C#4", "Db4", "B#3", "Cb4", "F##4", "Gbb4"] {
            let tonic = SpelledPitch::parse(name).unwrap();
            for mode in 0..7 {
                if name == "Gbb4" && mode == 6 {
                    let error = StaffRequestV3::standard_diatonic_for_tonic(tonic, mode).unwrap_err();
                    assert!(matches!(error, MeloStaffError::Reference(ReferenceError::TonicReSpellingOutOfRange { .. })), "{error:?}");
                    continue;
                }
                let request = StaffRequestV3::standard_diatonic_for_tonic(tonic, mode).unwrap_or_else(|error| panic!("{name}, mode {mode}: {error:?}"));
                let state = request.resolve().unwrap();
                let label = state.tonic_pitch_label().unwrap();
                assert_eq!((label.step, label.alter, label.octave), tonic.components(), "{name}, mode {mode}");
                let pitch = state.note_sounding_pitch(label.nPer, label.nGen, &dt_tuning::Dtf0JiMap::default()).unwrap();
                assert!((pitch.frequency_hz - tonic.frequency_hz()).abs() < 1e-9);
                let serialized = serde_json::to_string(&request).unwrap();
                assert!(!serialized.contains("key_number"));
                assert!(!serialized.contains("reference-pitch"));
                assert!(request.reference_timeline.events().is_empty());
            }
        }
        let sharp = StaffRequestV3::standard_diatonic_for_tonic(SpelledPitch::parse("C#4").unwrap(), 0).unwrap();
        let flat = StaffRequestV3::standard_diatonic_for_tonic(SpelledPitch::parse("Db4").unwrap(), 0).unwrap();
        assert_ne!(sharp.reference_timeline, flat.reference_timeline);
        assert!(StaffConfigurationV3::standard_diatonic(7).is_err());
    }

    #[test]
    fn request_serialization_preserves_spelling_and_reconstructs_effective_state() {
        let baseline = crate::StaffRequestV3::standard_diatonic_for_tonic(crate::SpelledPitch::parse("C4").unwrap(), 0).unwrap().resolve().unwrap();
        for name in ["C#4", "Db4"] {
            let initial = SpelledPitch::parse(name).unwrap();
            let request = StaffRequestV3::new(StaffConfigurationV3::from_effective(&baseline), ReferenceTimeline::new(initial), ScoreTime::new(0, 1).unwrap(), 700.0, 1200.0, vec![]).unwrap();
            let state = request.resolve().unwrap();
            let sounding = state.note_sounding_pitch(0, 0, &dt_tuning::Dtf0JiMap::default()).unwrap();
            assert!((sounding.frequency_hz - 277.1826309768721).abs() < 1e-9);
            assert_eq!((sounding.step, sounding.alter, sounding.octave), initial.components());
            let encoded = serde_json::to_string(&request).unwrap();
            assert!(!encoded.contains("key_number"));
            assert_eq!(serde_json::from_str::<StaffRequestV3>(&encoded).unwrap().resolve().unwrap(), state);
        }
    }

    #[test]
    fn retuning_preserves_events_but_resolves_their_new_source_tuning() {
        let baseline = crate::StaffRequestV3::standard_diatonic_for_tonic(crate::SpelledPitch::parse("C4").unwrap(), 0).unwrap().resolve().unwrap();
        let at = ScoreTime::new(7, 8).unwrap();
        let mut timeline = ReferenceTimeline::new(SpelledPitch::parse("D4").unwrap());
        timeline.set_change(at, LatticeDeltaV1 { n_per: -1, n_gen: 3 }).unwrap();
        let mut request = StaffRequestV3::new(StaffConfigurationV3::from_effective(&baseline), timeline, at, 700.0, 1200.0, vec![]).unwrap();
        let original = serde_json::to_value(&request.reference_timeline).unwrap();
        for generator in [4800.0 / 7.0, 720.0, 700.0] {
            request.retune(generator).unwrap();
            assert_eq!(serde_json::to_value(&request.reference_timeline).unwrap(), original);
            let expected = 293.6647679174076 * 2.0_f64.powf((-1200.0 + 3.0 * generator) / 1200.0);
            assert!((request.resolve().unwrap().reference_frequency_hz() - expected).abs() < 1e-9);
        }
    }
}
