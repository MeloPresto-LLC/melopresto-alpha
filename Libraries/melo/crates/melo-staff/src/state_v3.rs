// SPDX-License-Identifier: MPL-2.0
//! Reference-free staff configuration for the versioned timeline boundary.

use crate::{AnalysisError, MeloStaffError, MeloStaffStateV2, MosEmbeddingV1, StaffExtentV1, ReferenceProjection, TonicAmbitV1, ToneDiamondPointV1};
use serde::{Deserialize, Serialize};

#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum StaffConfigurationVersion {
    #[serde(rename = "melostaff-v3")]
    V3,
}

/// Persisted per-staff configuration. Reference authority lives once in the
/// composition's ReferenceTimeline; effective state is reconstructed (API-002).
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaffConfigurationV3 {
    schema: StaffConfigurationVersion,
    pub scale: Vec<String>,
    pub collection_rotation: i32,
    pub mode_rotation: u32,
    pub generator_cents: f64,
    pub period_cents: f64,
    pub embedding: MosEmbeddingV1,
    pub extent: StaffExtentV1,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tonic_ambit: Option<TonicAmbitV1>,
    /// The Tone Diamond point in effect from this configuration on, beside
    /// the generator and the period (owner decision 2026-11-17). Absent
    /// means no point is stated (`KERN-020`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone_diamond: Option<ToneDiamondPointV1>,
}

/// The mode rotations of the seven-note White collection: Re-mode is 0, and
/// each of the other six modes is one more.
const MODE_ROTATIONS: std::ops::RangeInclusive<u32> = 0..=6;

impl StaffConfigurationV3 {
    /// Newly authored White collection in 12-tet. No reference is inferred
    /// from a file or carried by this configuration.
    pub fn standard_diatonic(mode_rotation: u32) -> Result<Self, MeloStaffError> {
        if !MODE_ROTATIONS.contains(&mode_rotation) {
            return Err(MeloStaffError::Analysis(AnalysisError::ModeRotationOutOfRange {
                mode_rotation,
                min: *MODE_ROTATIONS.start(),
                max: *MODE_ROTATIONS.end(),
            }));
        }
        let configuration = Self {
            schema: StaffConfigurationVersion::V3,
            scale: ["M2", "m2", "M2", "M2", "M2", "m2", "M2"].iter().map(|label| label.to_string()).collect(),
            collection_rotation: 0,
            mode_rotation,
            generator_cents: melo_defaults::NEW_STAFF_GENERATOR_CENTS,
            period_cents: crate::PERIOD_CENTS_V1,
            embedding: MosEmbeddingV1 { large_steps: 5, small_steps: 2 },
            extent: StaffExtentV1 {
                lower: crate::LatticePositionV1 { nPer: 1, nGen: -2 },
                upper: crate::LatticePositionV1 { nPer: 2, nGen: -2 },
            },
            tonic_ambit: None,
            tone_diamond: None,
        };
        configuration.validate()?;
        Ok(configuration)
    }

    /// Extract only the configuration; a configuration carries no reference.
    pub fn from_effective(state: &MeloStaffStateV2) -> Self {
        Self {
            schema: StaffConfigurationVersion::V3,
            scale: state.scale.clone(),
            collection_rotation: state.collection_rotation,
            mode_rotation: state.mode_rotation,
            generator_cents: state.generator_cents,
            period_cents: state.period_cents,
            embedding: state.embedding,
            extent: state.extent,
            tonic_ambit: state.tonic_ambit,
            tone_diamond: state.tone_diamond,
        }
    }

    pub fn validate(&self) -> Result<(), MeloStaffError> {
        self.with_reference(ReferenceProjection::new(crate::SpelledPitch::new_staff_default()?)).validate()
    }

    /// Internal reuse of the established geometry/tuning implementation.
    pub fn with_reference(&self, reference: ReferenceProjection) -> MeloStaffStateV2 {
        MeloStaffStateV2 {
            scale: self.scale.clone(),
            collection_rotation: self.collection_rotation,
            mode_rotation: self.mode_rotation,
            generator_cents: self.generator_cents,
            period_cents: self.period_cents,
            embedding: self.embedding,
            extent: self.extent,
            tonic_ambit: self.tonic_ambit,
            tone_diamond: self.tone_diamond,
            reference,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_round_trip_never_carries_a_reference() {
        let state = crate::StaffRequestV3::standard_diatonic_for_tonic(crate::SpelledPitch::parse("C4").unwrap(), 0).unwrap().resolve().unwrap();
        let configuration = StaffConfigurationV3::from_effective(&state);
        configuration.validate().unwrap();
        let json = serde_json::to_value(&configuration).unwrap();
        assert_eq!(json["schema"], "melostaff-v3");
        assert!(json.get("reference").is_none());
        assert_eq!(serde_json::from_value::<StaffConfigurationV3>(json.clone()).unwrap(), configuration);
        let mut conflicting = json;
        conflicting["reference"] = serde_json::json!({"reference-pitch": {"key_number": 62}});
        assert!(serde_json::from_value::<StaffConfigurationV3>(conflicting).is_err());
    }
}
