// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Generated VST3 parameter authority for the MeloPresto Dynamic Tonality profile.

use crate::{
    MAX_NGEN_TRANSPORT as MAX_NGEN, MAX_NPER_TRANSPORT, MIN_NGEN_TRANSPORT as MIN_NGEN,
    MIN_NPER_TRANSPORT,
};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub const PROFILE_CONTRACT: &str = "melo.vst3.dynamic-tonality-profile";
pub const PROFILE_WIRE_MAJOR: u16 = 1;
pub const PROFILE_WIRE_MINOR: u16 = 0;
pub const PROFILE_CAPABILITY_V1_0: u32 = 0x0001_0000;
pub const PROFILE_PARAM_ID_START: u32 = 0x4A50_0100;
pub const PROFILE_PARAM_ID_END: u32 = 0x4A50_017F;

pub const PARAM_CAPABILITY: u32 = 0x4A50_0100;
pub const PARAM_SLOT: u32 = 0x4A50_0101;
pub const PARAM_GENERATION: u32 = 0x4A50_0102;
pub const PARAM_SCHEMA_VERSION: u32 = 0x4A50_0103;
pub const PARAM_FLAGS: u32 = 0x4A50_0104;
pub const PARAM_NPER_MIN: u32 = 0x4A50_0105;
pub const PARAM_NPER_MAX: u32 = 0x4A50_0106;
pub const PARAM_NGEN_MIN: u32 = 0x4A50_0107;
pub const PARAM_NGEN_MAX: u32 = 0x4A50_0108;
pub const PARAM_ORIGIN_NPER: u32 = 0x4A50_0109;
pub const PARAM_ORIGIN_NGEN: u32 = 0x4A50_010A;
pub const PARAM_ORIGIN_FREQUENCY_HI: u32 = 0x4A50_010B;
pub const PARAM_ORIGIN_FREQUENCY_LO: u32 = 0x4A50_010C;
pub const PARAM_PERIOD_LOG2_HI: u32 = 0x4A50_010D;
pub const PARAM_PERIOD_LOG2_LO: u32 = 0x4A50_010E;
pub const PARAM_GENERATOR_LOG2_HI: u32 = 0x4A50_010F;
pub const PARAM_GENERATOR_LOG2_LO: u32 = 0x4A50_0110;
pub const PARAM_DIGEST_WORD_0: u32 = 0x4A50_0111;
pub const PARAM_COMMIT: u32 = 0x4A50_0119;

const U32_MAX_F64: f64 = u32::MAX as f64;
const COMMIT_MAX: u64 = (1_u64 << 33) - 1;
const REQUIRED_IDS: std::ops::RangeInclusive<u32> = PARAM_CAPABILITY..=PARAM_COMMIT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ProfileParameterMetadata {
    pub param_id: u32,
    pub stable_id: &'static str,
    pub step_count: i32,
    pub flags: u32,
}

const PROFILE_PARAMETER_METADATA: [ProfileParameterMetadata; 26] = [
    metadata(PARAM_CAPABILITY, "melo.profile.capability", 0),
    metadata(PARAM_SLOT, "melo.profile.slot", 1),
    metadata(PARAM_GENERATION, "melo.profile.generation", 0),
    metadata(PARAM_SCHEMA_VERSION, "melo.profile.schemaVersion", 0),
    metadata(PARAM_FLAGS, "melo.profile.flags", 0),
    metadata(PARAM_NPER_MIN, "melo.profile.nPerMin", 127),
    metadata(PARAM_NPER_MAX, "melo.profile.nPerMax", 127),
    metadata(PARAM_NGEN_MIN, "melo.profile.nGenMin", 34),
    metadata(PARAM_NGEN_MAX, "melo.profile.nGenMax", 34),
    metadata(PARAM_ORIGIN_NPER, "melo.profile.originNPer", 127),
    metadata(PARAM_ORIGIN_NGEN, "melo.profile.originNGen", 34),
    metadata(
        PARAM_ORIGIN_FREQUENCY_HI,
        "melo.profile.originFrequencyHi",
        0,
    ),
    metadata(
        PARAM_ORIGIN_FREQUENCY_LO,
        "melo.profile.originFrequencyLo",
        0,
    ),
    metadata(PARAM_PERIOD_LOG2_HI, "melo.profile.periodLog2Hi", 0),
    metadata(PARAM_PERIOD_LOG2_LO, "melo.profile.periodLog2Lo", 0),
    metadata(PARAM_GENERATOR_LOG2_HI, "melo.profile.generatorLog2Hi", 0),
    metadata(PARAM_GENERATOR_LOG2_LO, "melo.profile.generatorLog2Lo", 0),
    metadata(PARAM_DIGEST_WORD_0, "melo.profile.digestWord0", 0),
    metadata(PARAM_DIGEST_WORD_0 + 1, "melo.profile.digestWord1", 0),
    metadata(PARAM_DIGEST_WORD_0 + 2, "melo.profile.digestWord2", 0),
    metadata(PARAM_DIGEST_WORD_0 + 3, "melo.profile.digestWord3", 0),
    metadata(PARAM_DIGEST_WORD_0 + 4, "melo.profile.digestWord4", 0),
    metadata(PARAM_DIGEST_WORD_0 + 5, "melo.profile.digestWord5", 0),
    metadata(PARAM_DIGEST_WORD_0 + 6, "melo.profile.digestWord6", 0),
    metadata(PARAM_DIGEST_WORD_0 + 7, "melo.profile.digestWord7", 0),
    metadata(PARAM_COMMIT, "melo.profile.commit", 0),
];

const fn metadata(
    param_id: u32,
    stable_id: &'static str,
    step_count: i32,
) -> ProfileParameterMetadata {
    ProfileParameterMetadata {
        param_id,
        stable_id,
        step_count,
        flags: 0,
    }
}

pub fn profile_parameter_metadata() -> &'static [ProfileParameterMetadata] {
    &PROFILE_PARAMETER_METADATA
}

pub fn validate_profile_parameter_metadata(
    metadata: &[ProfileParameterMetadata],
) -> Result<(), Vst3ProfileError> {
    let mut ids = BTreeSet::new();
    for item in metadata {
        if !ids.insert(item.param_id) {
            return Err(Vst3ProfileError::DuplicateParamId(item.param_id));
        }
    }
    for expected in PROFILE_PARAMETER_METADATA {
        let actual = metadata
            .iter()
            .find(|item| item.param_id == expected.param_id)
            .ok_or(Vst3ProfileError::MissingMetadata(expected.param_id))?;
        if actual != &expected {
            return Err(Vst3ProfileError::MalformedMetadata(expected.param_id));
        }
    }
    Ok(())
}

pub fn encode_u32_normalized(value: u32) -> f64 {
    f64::from(value) / U32_MAX_F64
}

pub fn decode_u32_normalized(normalized: f64) -> Option<u32> {
    decode_canonical_integer(normalized, u64::from(u32::MAX)).map(|value| value as u32)
}

pub fn encode_commit_normalized(slot: u32, generation: u32) -> Option<f64> {
    if slot > 1 {
        return None;
    }
    let word = (u64::from(slot) << 32) | u64::from(generation);
    Some(word as f64 / COMMIT_MAX as f64)
}

pub fn decode_commit_normalized(normalized: f64) -> Option<(u32, u32)> {
    let word = decode_canonical_integer(normalized, COMMIT_MAX)?;
    Some(((word >> 32) as u32, word as u32))
}

fn decode_canonical_integer(normalized: f64, max: u64) -> Option<u64> {
    if !normalized.is_finite() || !(0.0..=1.0).contains(&normalized) {
        return None;
    }
    let value = (normalized * max as f64).round() as u64;
    let canonical = value as f64 / max as f64;
    (canonical.to_bits() == normalized.to_bits()).then_some(value)
}

fn encode_signed(value: i32, minimum: i32, maximum: i32) -> Option<f64> {
    (minimum..=maximum)
        .contains(&value)
        .then(|| f64::from(value - minimum) / f64::from(maximum - minimum))
}

fn decode_signed(normalized: f64, minimum: i32, maximum: i32) -> Option<i32> {
    if !normalized.is_finite() || !(0.0..=1.0).contains(&normalized) {
        return None;
    }
    let span = maximum - minimum;
    let offset = (normalized * f64::from(span)).round() as i32;
    let value = minimum + offset;
    (encode_signed(value, minimum, maximum)?.to_bits() == normalized.to_bits()).then_some(value)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KernelTuningProfileV1 {
    pub schema_version: u32,
    pub flags: u32,
    pub n_per_min: i32,
    pub n_per_max: i32,
    pub n_gen_min: i32,
    pub n_gen_max: i32,
    pub origin_n_per: i32,
    pub origin_n_gen: i32,
    pub origin_frequency_hz: f64,
    pub period_log2: f64,
    pub generator_log2: f64,
}

impl KernelTuningProfileV1 {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        schema_version: u32,
        flags: u32,
        n_per_min: i32,
        n_per_max: i32,
        n_gen_min: i32,
        n_gen_max: i32,
        origin_n_per: i32,
        origin_n_gen: i32,
        origin_frequency_hz: f64,
        period_log2: f64,
        generator_log2: f64,
    ) -> Result<Self, Vst3ProfileError> {
        if schema_version == 0 {
            return Err(Vst3ProfileError::InvalidProfile(
                "schema version must be nonzero",
            ));
        }
        if flags != 0 {
            return Err(Vst3ProfileError::UnsupportedFlags);
        }
        if n_per_min > n_per_max || n_gen_min > n_gen_max {
            return Err(Vst3ProfileError::InvalidBounds);
        }
        if !(n_per_min..=n_per_max).contains(&origin_n_per)
            || !(n_gen_min..=n_gen_max).contains(&origin_n_gen)
        {
            return Err(Vst3ProfileError::OriginOutsideBounds);
        }
        if n_per_min != MIN_NPER_TRANSPORT
            || n_per_max != MAX_NPER_TRANSPORT
            || n_gen_min != MIN_NGEN
            || n_gen_max != MAX_NGEN
        {
            return Err(Vst3ProfileError::InvalidBounds);
        }
        if !origin_frequency_hz.is_finite() || origin_frequency_hz <= 0.0 {
            return Err(Vst3ProfileError::InvalidBinary64(PARAM_ORIGIN_FREQUENCY_HI));
        }
        if !period_log2.is_finite() {
            return Err(Vst3ProfileError::InvalidBinary64(PARAM_PERIOD_LOG2_HI));
        }
        if !generator_log2.is_finite() {
            return Err(Vst3ProfileError::InvalidBinary64(PARAM_GENERATOR_LOG2_HI));
        }
        Ok(Self {
            schema_version,
            flags,
            n_per_min,
            n_per_max,
            n_gen_min,
            n_gen_max,
            origin_n_per,
            origin_n_gen,
            origin_frequency_hz,
            period_log2,
            generator_log2,
        })
    }

    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut bytes = b"melo.kernel.tuning-profile.v1\0".to_vec();
        bytes.extend_from_slice(&self.schema_version.to_be_bytes());
        bytes.extend_from_slice(&self.flags.to_be_bytes());
        for value in [
            self.n_per_min,
            self.n_per_max,
            self.n_gen_min,
            self.n_gen_max,
            self.origin_n_per,
            self.origin_n_gen,
        ] {
            bytes.extend_from_slice(&value.to_be_bytes());
        }
        for value in [
            self.origin_frequency_hz,
            self.period_log2,
            self.generator_log2,
        ] {
            bytes.extend_from_slice(&value.to_bits().to_be_bytes());
        }
        bytes
    }

    pub fn digest(&self) -> [u8; 32] {
        let mut digest = Sha256::new();
        digest.update(b"melo.kernel.tuning-profile.v1\0");
        digest.update(self.schema_version.to_be_bytes());
        digest.update(self.flags.to_be_bytes());
        for value in [
            self.n_per_min,
            self.n_per_max,
            self.n_gen_min,
            self.n_gen_max,
            self.origin_n_per,
            self.origin_n_gen,
        ] {
            digest.update(value.to_be_bytes());
        }
        for value in [
            self.origin_frequency_hz,
            self.period_log2,
            self.generator_log2,
        ] {
            digest.update(value.to_bits().to_be_bytes());
        }
        digest.finalize().into()
    }

    pub fn parameter_points(
        &self,
        slot: u32,
        generation: u32,
        sample_offset: u32,
    ) -> Result<Vec<ProfileParameterPoint>, Vst3ProfileError> {
        if slot > 1 {
            return Err(Vst3ProfileError::InvalidSlot);
        }
        let mut values = Vec::with_capacity(PROFILE_PARAMETER_METADATA.len());
        push_u32_point(
            &mut values,
            PARAM_CAPABILITY,
            PROFILE_CAPABILITY_V1_0,
            sample_offset,
        );
        values.push(ProfileParameterPoint {
            param_id: PARAM_SLOT,
            sample_offset,
            normalized: f64::from(slot),
        });
        push_u32_point(&mut values, PARAM_GENERATION, generation, sample_offset);
        push_u32_point(
            &mut values,
            PARAM_SCHEMA_VERSION,
            self.schema_version,
            sample_offset,
        );
        push_u32_point(&mut values, PARAM_FLAGS, self.flags, sample_offset);
        for (param_id, value, minimum, maximum) in [
            (
                PARAM_NPER_MIN,
                self.n_per_min,
                MIN_NPER_TRANSPORT,
                MAX_NPER_TRANSPORT,
            ),
            (
                PARAM_NPER_MAX,
                self.n_per_max,
                MIN_NPER_TRANSPORT,
                MAX_NPER_TRANSPORT,
            ),
            (PARAM_NGEN_MIN, self.n_gen_min, MIN_NGEN, MAX_NGEN),
            (PARAM_NGEN_MAX, self.n_gen_max, MIN_NGEN, MAX_NGEN),
            (
                PARAM_ORIGIN_NPER,
                self.origin_n_per,
                MIN_NPER_TRANSPORT,
                MAX_NPER_TRANSPORT,
            ),
            (PARAM_ORIGIN_NGEN, self.origin_n_gen, MIN_NGEN, MAX_NGEN),
        ] {
            values.push(ProfileParameterPoint {
                param_id,
                sample_offset,
                normalized: encode_signed(value, minimum, maximum)
                    .ok_or(Vst3ProfileError::InvalidBounds)?,
            });
        }
        for (hi_id, value) in [
            (PARAM_ORIGIN_FREQUENCY_HI, self.origin_frequency_hz),
            (PARAM_PERIOD_LOG2_HI, self.period_log2),
            (PARAM_GENERATOR_LOG2_HI, self.generator_log2),
        ] {
            let bits = value.to_bits();
            push_u32_point(&mut values, hi_id, (bits >> 32) as u32, sample_offset);
            push_u32_point(&mut values, hi_id + 1, bits as u32, sample_offset);
        }
        for (index, word) in self.digest().chunks_exact(4).enumerate() {
            push_u32_point(
                &mut values,
                PARAM_DIGEST_WORD_0 + index as u32,
                u32::from_be_bytes(word.try_into().expect("four-byte digest word")),
                sample_offset,
            );
        }
        values.push(ProfileParameterPoint {
            param_id: PARAM_COMMIT,
            sample_offset,
            normalized: encode_commit_normalized(slot, generation).expect("validated slot"),
        });
        Ok(values)
    }
}

fn push_u32_point(
    points: &mut Vec<ProfileParameterPoint>,
    param_id: u32,
    value: u32,
    sample_offset: u32,
) {
    points.push(ProfileParameterPoint {
        param_id,
        sample_offset,
        normalized: encode_u32_normalized(value),
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ProfileParameterPoint {
    pub param_id: u32,
    pub sample_offset: u32,
    pub normalized: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CommittedVst3Profile {
    pub profile: KernelTuningProfileV1,
    pub digest: [u8; 32],
    pub generation: u32,
    pub slot: u32,
    pub sample_offset: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vst3ProfileError {
    MissingMetadata(u32),
    DuplicateParamId(u32),
    MalformedMetadata(u32),
    MissingField(u32),
    DuplicateField(u32),
    UnknownReservedParameter(u32),
    NoncanonicalInteger(u32),
    UnsupportedCapability,
    UnsupportedFlags,
    InvalidSlot,
    InvalidBounds,
    OriginOutsideBounds,
    InvalidBinary64(u32),
    DigestMismatch,
    GenerationNotNewer,
    CurrentSlot,
    FieldAfterCommit(u32),
    TwoCommitsAtOffset,
    InvalidProfile(&'static str),
    Json(String),
}

#[derive(Debug, Default)]
pub struct Vst3ProfileReceiver {
    current: Option<CommittedVst3Profile>,
    authorized: bool,
}

impl Vst3ProfileReceiver {
    pub const fn new() -> Self {
        Self {
            current: None,
            authorized: false,
        }
    }

    pub fn current(&self) -> Option<&CommittedVst3Profile> {
        self.current.as_ref()
    }

    pub const fn is_authorized(&self) -> bool {
        self.authorized
    }

    pub fn clear_authorization(&mut self) {
        self.authorized = false;
    }

    pub fn restore_provisional(
        &mut self,
        restored: CommittedVst3Profile,
    ) -> Result<(), Vst3ProfileError> {
        if restored.slot > 1 {
            return Err(Vst3ProfileError::InvalidSlot);
        }
        if restored.profile.digest() != restored.digest {
            return Err(Vst3ProfileError::DigestMismatch);
        }
        self.current = Some(restored);
        self.authorized = false;
        Ok(())
    }

    pub fn apply_block(
        &mut self,
        points: &[ProfileParameterPoint],
    ) -> Result<CommittedVst3Profile, Vst3ProfileError> {
        let mut commit = None;
        for point in points {
            if point.param_id == PARAM_COMMIT {
                if commit.is_some() {
                    return Err(Vst3ProfileError::TwoCommitsAtOffset);
                }
                commit = Some(*point);
            }
        }
        let Some(commit) = commit else {
            return Err(Vst3ProfileError::MissingField(PARAM_COMMIT));
        };
        let (slot, generation) = decode_commit_normalized(commit.normalized)
            .ok_or(Vst3ProfileError::NoncanonicalInteger(PARAM_COMMIT))?;
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.slot == slot)
        {
            return Err(Vst3ProfileError::CurrentSlot);
        }

        let mut fields = [None; PROFILE_PARAMETER_METADATA.len() - 1];
        for point in points {
            if !(PROFILE_PARAM_ID_START..=PROFILE_PARAM_ID_END).contains(&point.param_id) {
                continue;
            }
            if !REQUIRED_IDS.contains(&point.param_id) {
                return Err(Vst3ProfileError::UnknownReservedParameter(point.param_id));
            }
            if point.param_id == PARAM_COMMIT {
                continue;
            }
            if point.sample_offset > commit.sample_offset {
                return Err(Vst3ProfileError::FieldAfterCommit(point.param_id));
            }
            if point.sample_offset < commit.sample_offset {
                continue;
            }
            let index = (point.param_id - PARAM_CAPABILITY) as usize;
            if let Some(existing) = fields[index].replace(point.normalized) {
                if existing.to_bits() != point.normalized.to_bits() {
                    return Err(Vst3ProfileError::DuplicateField(point.param_id));
                }
            }
        }
        for (index, field) in fields.iter().enumerate() {
            if field.is_none() {
                return Err(Vst3ProfileError::MissingField(
                    PARAM_CAPABILITY + index as u32,
                ));
            }
        }

        let field = |param_id: u32| {
            fields[(param_id - PARAM_CAPABILITY) as usize].expect("required fields were checked")
        };

        let u32_field = |param_id| {
            decode_u32_normalized(field(param_id))
                .ok_or(Vst3ProfileError::NoncanonicalInteger(param_id))
        };
        if u32_field(PARAM_CAPABILITY)? != PROFILE_CAPABILITY_V1_0 {
            return Err(Vst3ProfileError::UnsupportedCapability);
        }
        let field_slot = decode_canonical_integer(field(PARAM_SLOT), 1)
            .ok_or(Vst3ProfileError::NoncanonicalInteger(PARAM_SLOT))?
            as u32;
        if field_slot != slot {
            return Err(Vst3ProfileError::InvalidSlot);
        }
        let field_generation = u32_field(PARAM_GENERATION)?;
        if field_generation != generation {
            return Err(Vst3ProfileError::GenerationNotNewer);
        }
        if self.authorized
            && self
                .current
                .as_ref()
                .is_some_and(|current| (generation.wrapping_sub(current.generation) as i32) <= 0)
        {
            return Err(Vst3ProfileError::GenerationNotNewer);
        }

        let signed_field = |param_id, minimum, maximum| {
            decode_signed(field(param_id), minimum, maximum)
                .ok_or(Vst3ProfileError::NoncanonicalInteger(param_id))
        };
        let binary64 = |hi_id| {
            let hi = u32_field(hi_id)?;
            let lo = u32_field(hi_id + 1)?;
            Ok::<f64, Vst3ProfileError>(f64::from_bits((u64::from(hi) << 32) | u64::from(lo)))
        };
        let profile = KernelTuningProfileV1::new(
            u32_field(PARAM_SCHEMA_VERSION)?,
            u32_field(PARAM_FLAGS)?,
            signed_field(PARAM_NPER_MIN, MIN_NPER_TRANSPORT, MAX_NPER_TRANSPORT)?,
            signed_field(PARAM_NPER_MAX, MIN_NPER_TRANSPORT, MAX_NPER_TRANSPORT)?,
            signed_field(PARAM_NGEN_MIN, MIN_NGEN, MAX_NGEN)?,
            signed_field(PARAM_NGEN_MAX, MIN_NGEN, MAX_NGEN)?,
            signed_field(PARAM_ORIGIN_NPER, MIN_NPER_TRANSPORT, MAX_NPER_TRANSPORT)?,
            signed_field(PARAM_ORIGIN_NGEN, MIN_NGEN, MAX_NGEN)?,
            binary64(PARAM_ORIGIN_FREQUENCY_HI)?,
            binary64(PARAM_PERIOD_LOG2_HI)?,
            binary64(PARAM_GENERATOR_LOG2_HI)?,
        )?;
        let mut transmitted_digest = [0_u8; 32];
        for index in 0..8 {
            transmitted_digest[index * 4..index * 4 + 4]
                .copy_from_slice(&u32_field(PARAM_DIGEST_WORD_0 + index as u32)?.to_be_bytes());
        }
        let digest = profile.digest();
        if transmitted_digest != digest {
            return Err(Vst3ProfileError::DigestMismatch);
        }
        let committed = CommittedVst3Profile {
            profile,
            digest,
            generation,
            slot,
            sample_offset: commit.sample_offset,
        };
        self.current = Some(committed);
        self.authorized = true;
        Ok(committed)
    }
}

pub fn vst3_profile_conformance_fixture_json() -> Result<String, Vst3ProfileError> {
    let profile = KernelTuningProfileV1::new(
        1,
        0,
        MIN_NPER_TRANSPORT,
        MAX_NPER_TRANSPORT,
        MIN_NGEN,
        MAX_NGEN,
        0,
        0,
        293.664_767_917_407_6,
        1.0,
        (3.0_f64 / 2.0).log2(),
    )?;
    let vectors = [
        ("absent-capability", "unsupported", "silent"),
        ("supported-v1-0", "supported", "commit"),
        ("unsupported-major", "unsupported", "reject"),
        ("unknown-required-flag", "unsupported", "reject"),
        ("duplicate-param-id", "unsupported", "reject"),
        ("colliding-param-id", "unsupported", "reject"),
        ("missing-field", "do-not-commit", "reject"),
        ("malformed-normalized-integer", "do-not-send", "reject"),
        ("nonfinite-binary64", "do-not-send", "reject"),
        ("invalid-bounds", "do-not-send", "reject"),
        ("origin-outside-bounds", "do-not-send", "reject"),
        ("digest-mismatch", "do-not-send", "reject"),
        ("stale-generation", "advance-generation", "reject"),
        ("repeated-generation", "advance-generation", "reject"),
        ("wrapped-generation", "send", "commit"),
        ("skipped-generation", "send", "commit"),
        ("write-current-slot", "use-noncurrent-slot", "reject"),
        ("reordered-queues-same-offset", "send", "commit"),
        ("field-after-commit", "do-not-send", "reject"),
        ("two-commits-one-offset", "do-not-send", "reject"),
        (
            "instantiate-before-first-note",
            "send-complete-profile",
            "authorize",
        ),
        ("playback-restart", "recommit-new-generation", "authorize"),
        (
            "mid-block-change",
            "send-atomic-offset",
            "publish-at-offset",
        ),
        ("restore-without-recommit", "recommit", "silent"),
        ("reset-or-reconnect", "recommit", "silent"),
        (
            "old-profile-note-after-commit",
            "discard-note",
            "reject-note",
        ),
    ]
    .into_iter()
    .map(|(id, host_expectation, plugin_expectation)| {
        json!({
            "id": id,
            "host_expectation": host_expectation,
            "plugin_expectation": plugin_expectation
        })
    })
    .collect::<Vec<_>>();
    let document = json!({
        "schema": "melo.vst3.dynamic-tonality-profile.conformance.v1",
        "contract": PROFILE_CONTRACT,
        "wire_major": PROFILE_WIRE_MAJOR,
        "wire_minor": PROFILE_WIRE_MINOR,
        "reserved_param_id_start": PROFILE_PARAM_ID_START,
        "reserved_param_id_end": PROFILE_PARAM_ID_END,
        "parameters": PROFILE_PARAMETER_METADATA,
        "canonical_serialization": {
            "byte_order": "network",
            "digest": "SHA-256",
            "bytes_hex": hex(&profile.canonical_bytes()),
            "digest_hex": hex(&profile.digest())
        },
        "valid_transaction": profile.parameter_points(1, 7, 64)?,
        "vectors": vectors
    });
    serde_json::to_string_pretty(&document)
        .map(|json| format!("{json}\n"))
        .map_err(|error| Vst3ProfileError::Json(error.to_string()))
}

fn hex(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        write!(encoded, "{byte:02x}").expect("writing to String cannot fail");
    }
    encoded
}
