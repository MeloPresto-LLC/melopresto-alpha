// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_vst3::profile::{
    decode_commit_normalized, decode_u32_normalized, encode_commit_normalized,
    encode_u32_normalized, profile_parameter_metadata, validate_profile_parameter_metadata,
    vst3_profile_conformance_fixture_json, KernelTuningProfileV1, ProfileParameterPoint,
    Vst3ProfileError, Vst3ProfileReceiver, PARAM_CAPABILITY, PARAM_COMMIT, PARAM_DIGEST_WORD_0,
    PARAM_FLAGS, PARAM_GENERATION, PARAM_NPER_MAX, PARAM_NPER_MIN, PARAM_ORIGIN_FREQUENCY_HI,
    PARAM_ORIGIN_FREQUENCY_LO, PARAM_SLOT, PROFILE_PARAM_ID_END, PROFILE_PARAM_ID_START,
};

fn profile() -> KernelTuningProfileV1 {
    KernelTuningProfileV1::new(
        1,
        0,
        -64,
        63,
        -17,
        17,
        0,
        0,
        293.664_767_917_407_6,
        1.0,
        (3.0_f64 / 2.0).log2(),
    )
    .expect("canonical profile")
}

fn set_value(points: &mut [ProfileParameterPoint], param_id: u32, normalized: f64) {
    points
        .iter_mut()
        .find(|point| point.param_id == param_id)
        .expect("parameter point")
        .normalized = normalized;
}

#[test]
fn decimal_json_round_trip_preserves_every_profile_carrier_bit() {
    for generation in [1, 2, 12345, u32::MAX] {
        let expected=profile().parameter_points(generation%2,generation,0).unwrap();
        let text=serde_json::to_string(&expected).unwrap();
        let values:serde_json::Value=serde_json::from_str(&text).unwrap();
        let actual:Vec<_>=values.as_array().unwrap().iter().map(|v|ProfileParameterPoint{
            param_id:v["param_id"].as_u64().unwrap() as u32,
            sample_offset:v["sample_offset"].as_u64().unwrap() as u32,
            normalized:v["normalized"].as_f64().unwrap(),
        }).collect();
        for (a,b) in expected.iter().zip(&actual) {assert_eq!(a.normalized.to_bits(),b.normalized.to_bits(),"Parameter {} changed through decimal JSON",a.param_id);}
        Vst3ProfileReceiver::new().apply_block(&actual).unwrap();
    }
}

#[test]
fn metadata_is_complete_unique_writable_and_uses_wide_continuous_carriers() {
    let metadata = profile_parameter_metadata();
    assert_eq!(metadata.len(), 26);
    let mut ids = metadata
        .iter()
        .map(|item| item.param_id)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), metadata.len());
    assert!(ids
        .iter()
        .all(|id| (PROFILE_PARAM_ID_START..=PROFILE_PARAM_ID_END).contains(id)));
    assert!(metadata.iter().all(|item| item.flags == 0));
    assert_eq!(
        metadata
            .iter()
            .find(|item| item.param_id == PARAM_SLOT)
            .unwrap()
            .step_count,
        1
    );
    assert_eq!(
        metadata
            .iter()
            .find(|item| item.param_id == PARAM_GENERATION)
            .unwrap()
            .step_count,
        0
    );
    assert_eq!(
        metadata
            .iter()
            .find(|item| item.param_id == PARAM_COMMIT)
            .unwrap()
            .step_count,
        0
    );
    for word in 0..8 {
        assert_eq!(
            metadata
                .iter()
                .find(|item| item.param_id == PARAM_DIGEST_WORD_0 + word)
                .unwrap()
                .step_count,
            0
        );
    }
}

#[test]
fn discovery_rejects_absent_duplicate_or_malformed_metadata() {
    let metadata = profile_parameter_metadata();
    validate_profile_parameter_metadata(metadata).expect("canonical metadata");

    let mut absent = metadata.to_vec();
    absent.retain(|item| item.param_id != PARAM_CAPABILITY);
    assert_eq!(
        validate_profile_parameter_metadata(&absent),
        Err(Vst3ProfileError::MissingMetadata(PARAM_CAPABILITY))
    );

    let mut duplicate = metadata.to_vec();
    duplicate.push(metadata[0]);
    assert_eq!(
        validate_profile_parameter_metadata(&duplicate),
        Err(Vst3ProfileError::DuplicateParamId(PARAM_CAPABILITY))
    );

    let mut malformed = metadata.to_vec();
    malformed[0].flags = 1;
    assert_eq!(
        validate_profile_parameter_metadata(&malformed),
        Err(Vst3ProfileError::MalformedMetadata(PARAM_CAPABILITY))
    );
}

#[test]
fn generated_wide_integer_conversions_are_lossless_and_noncanonical_values_fail() {
    for value in [0, 1, 0x7fff_ffff, 0x8000_0000, 0xffff_fffe, u32::MAX] {
        let normalized = encode_u32_normalized(value);
        assert_eq!(decode_u32_normalized(normalized), Some(value));
    }
    assert_eq!(decode_u32_normalized(f64::NAN), None);
    assert_eq!(decode_u32_normalized(-0.1), None);
    assert_eq!(decode_u32_normalized(1.1), None);
    assert_eq!(decode_u32_normalized(0.5 / f64::from(u32::MAX)), None);

    for slot in [0, 1] {
        for generation in [0, 1, 0x7fff_ffff, 0x8000_0000, u32::MAX] {
            let normalized = encode_commit_normalized(slot, generation).expect("commit");
            assert_eq!(
                decode_commit_normalized(normalized),
                Some((slot, generation))
            );
        }
    }
    assert_eq!(encode_commit_normalized(2, 1), None);
}

#[test]
fn complete_reordered_transaction_publishes_atomically() {
    let profile = profile();
    let mut points = profile.parameter_points(1, 7, 64).expect("points");
    points.reverse();
    let mut receiver = Vst3ProfileReceiver::new();
    let committed = receiver.apply_block(&points).expect("commit");
    assert_eq!(committed.slot, 1);
    assert_eq!(committed.generation, 7);
    assert_eq!(committed.sample_offset, 64);
    assert_eq!(committed.profile, profile);
    assert!(receiver.is_authorized());
}

#[test]
fn partial_corrupt_and_current_slot_transactions_leave_the_previous_profile_current() {
    let profile = profile();
    let mut receiver = Vst3ProfileReceiver::new();
    receiver
        .apply_block(&profile.parameter_points(1, 7, 0).unwrap())
        .unwrap();
    let accepted = receiver.current().cloned().expect("current");

    let mut missing = profile.parameter_points(0, 8, 32).unwrap();
    missing.retain(|point| point.param_id != PARAM_FLAGS);
    assert!(matches!(
        receiver.apply_block(&missing),
        Err(Vst3ProfileError::MissingField(PARAM_FLAGS))
    ));
    assert_eq!(receiver.current(), Some(&accepted));

    let mut corrupt = profile.parameter_points(0, 8, 32).unwrap();
    set_value(
        &mut corrupt,
        PARAM_DIGEST_WORD_0,
        encode_u32_normalized(0xdead_beef),
    );
    assert_eq!(
        receiver.apply_block(&corrupt),
        Err(Vst3ProfileError::DigestMismatch)
    );
    assert_eq!(receiver.current(), Some(&accepted));

    let current_slot = profile.parameter_points(1, 8, 32).unwrap();
    assert_eq!(
        receiver.apply_block(&current_slot),
        Err(Vst3ProfileError::CurrentSlot)
    );
    assert_eq!(receiver.current(), Some(&accepted));
}

#[test]
fn repeated_stale_and_malformed_generations_are_rejected_while_skip_and_wrap_are_newer() {
    let profile = profile();
    let mut receiver = Vst3ProfileReceiver::new();
    receiver
        .apply_block(&profile.parameter_points(1, u32::MAX - 1, 0).unwrap())
        .unwrap();
    assert_eq!(
        receiver.apply_block(&profile.parameter_points(0, u32::MAX - 1, 0).unwrap()),
        Err(Vst3ProfileError::GenerationNotNewer)
    );
    assert_eq!(
        receiver.apply_block(&profile.parameter_points(0, u32::MAX - 2, 0).unwrap()),
        Err(Vst3ProfileError::GenerationNotNewer)
    );
    receiver
        .apply_block(&profile.parameter_points(0, 1, 0).unwrap())
        .expect("wrapped generation is newer");
    receiver
        .apply_block(&profile.parameter_points(1, 9, 0).unwrap())
        .expect("skipped generation is newer");

    let mut malformed = profile.parameter_points(0, 10, 0).unwrap();
    set_value(&mut malformed, PARAM_GENERATION, 0.5 / f64::from(u32::MAX));
    assert!(matches!(
        receiver.apply_block(&malformed),
        Err(Vst3ProfileError::NoncanonicalInteger(PARAM_GENERATION))
    ));
}

#[test]
fn unsupported_flags_and_field_after_commit_are_rejected() {
    let profile = profile();
    let mut receiver = Vst3ProfileReceiver::new();
    let mut flags = profile.parameter_points(1, 1, 10).unwrap();
    set_value(&mut flags, PARAM_FLAGS, encode_u32_normalized(1));
    assert_eq!(
        receiver.apply_block(&flags),
        Err(Vst3ProfileError::UnsupportedFlags)
    );

    let mut late = profile.parameter_points(1, 1, 10).unwrap();
    late.iter_mut()
        .find(|point| point.param_id == PARAM_FLAGS)
        .unwrap()
        .sample_offset = 11;
    assert_eq!(
        receiver.apply_block(&late),
        Err(Vst3ProfileError::FieldAfterCommit(PARAM_FLAGS))
    );
}

#[test]
fn unsupported_capability_invalid_binary64_bounds_origin_and_duplicate_commit_are_rejected() {
    let profile = profile();
    let mut receiver = Vst3ProfileReceiver::new();

    let mut capability = profile.parameter_points(1, 1, 10).unwrap();
    set_value(
        &mut capability,
        PARAM_CAPABILITY,
        encode_u32_normalized(0x0002_0000),
    );
    assert_eq!(
        receiver.apply_block(&capability),
        Err(Vst3ProfileError::UnsupportedCapability)
    );

    let mut nonfinite = profile.parameter_points(1, 1, 10).unwrap();
    let bits = f64::NAN.to_bits();
    set_value(
        &mut nonfinite,
        PARAM_ORIGIN_FREQUENCY_HI,
        encode_u32_normalized((bits >> 32) as u32),
    );
    set_value(
        &mut nonfinite,
        PARAM_ORIGIN_FREQUENCY_LO,
        encode_u32_normalized(bits as u32),
    );
    assert_eq!(
        receiver.apply_block(&nonfinite),
        Err(Vst3ProfileError::InvalidBinary64(PARAM_ORIGIN_FREQUENCY_HI))
    );

    let mut invalid_bounds = profile.parameter_points(1, 1, 10).unwrap();
    set_value(&mut invalid_bounds, PARAM_NPER_MIN, 1.0);
    set_value(&mut invalid_bounds, PARAM_NPER_MAX, 0.0);
    assert_eq!(
        receiver.apply_block(&invalid_bounds),
        Err(Vst3ProfileError::InvalidBounds)
    );

    let mut origin_outside = profile.parameter_points(1, 1, 10).unwrap();
    let encoded_one = (-64..=63)
        .enumerate()
        .find_map(|(offset, value)| (value == 1).then_some(offset as f64 / 127.0))
        .unwrap();
    set_value(&mut origin_outside, PARAM_NPER_MIN, encoded_one);
    assert_eq!(
        receiver.apply_block(&origin_outside),
        Err(Vst3ProfileError::OriginOutsideBounds)
    );

    let mut two_commits = profile.parameter_points(1, 1, 10).unwrap();
    two_commits.push(
        *two_commits
            .iter()
            .find(|point| point.param_id == PARAM_COMMIT)
            .unwrap(),
    );
    assert_eq!(
        receiver.apply_block(&two_commits),
        Err(Vst3ProfileError::TwoCommitsAtOffset)
    );
}

#[test]
fn restored_state_is_provisional_until_the_host_recommits() {
    let profile = profile();
    let mut live = Vst3ProfileReceiver::new();
    let committed = live
        .apply_block(&profile.parameter_points(1, 7, 0).unwrap())
        .unwrap();
    assert!(live.is_authorized());

    let mut restored = Vst3ProfileReceiver::new();
    restored.restore_provisional(committed).expect("restore");
    assert!(restored.current().is_some());
    assert!(!restored.is_authorized());
    restored
        .apply_block(&profile.parameter_points(0, 7, 0).unwrap())
        .expect("matching generation recommit");
    assert!(restored.is_authorized());
    restored.clear_authorization();
    assert!(!restored.is_authorized());
    restored
        .apply_block(&profile.parameter_points(1, 8, 0).unwrap())
        .expect("playback restart generation");
    assert!(restored.is_authorized());
}

#[test]
fn tracked_conformance_fixture_is_generated_and_current() {
    let tracked_path = format!(
        "{}/../../../../sdk/conformance/melo_vst3_dynamic_tonality_profile_v1.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let tracked = std::fs::read_to_string(&tracked_path)
        .unwrap_or_else(|error| panic!("tracked fixture {tracked_path}: {error}"));
    let fresh = vst3_profile_conformance_fixture_json().expect("fixture");
    assert_eq!(tracked.trim_end(), fresh.trim_end());
    let document: serde_json::Value = serde_json::from_str(&fresh).expect("JSON");
    assert_eq!(
        document["schema"],
        "melo.vst3.dynamic-tonality-profile.conformance.v1"
    );
    assert_eq!(document["parameters"].as_array().unwrap().len(), 26);
    assert!(document["vectors"].as_array().unwrap().len() >= 24);
}
