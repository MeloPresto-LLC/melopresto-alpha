// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0
//! A MeloPresto Sound states every parameter. The engine substitutes nothing,
//! so a sound that omits a parameter is refused (`KERN-002`).

use melo_sound::read_melo_sound_str;
use serde_json::Value;

/// Every parameter a MeloPresto Sound states, as a path into its JSON.
const PARAMETERS: &[&[&str]] = &[
    &["melosound_version"],
    &["tuning", "generator_cents"],
    &["tuning", "period_cents"],
    &["tuning", "prime_limit"],
    &["tuning", "reference_tone"],
    &["tuning", "tone_diamond"],
    &["exciter", "type"],
    &["exciter", "type_id"],
    &["exciter", "pluck", "position"],
    &["exciter", "pluck", "size"],
    &["exciter", "impact", "hardness"],
    &["exciter", "continuous", "fade"],
    &["exciter", "continuous", "pitch"],
    &["exciter", "continuous", "q"],
    &["exciter", "bow", "attack"],
    &["exciter", "bow", "decay"],
    &["exciter", "bow", "sustain"],
    &["exciter", "bow", "release"],
    &["exciter", "noise", "attack"],
    &["exciter", "noise", "decay"],
    &["exciter", "noise", "sustain"],
    &["exciter", "noise", "release"],
    &["resonator", "material"],
    &["resonator", "brightness"],
    &["resonator", "decay"],
    &["resonator", "note_off_decay"],
    &["body", "model"],
    &["body", "xfade"],
    &["fx", "reverb", "mix"],
    &["fx", "reverb", "damping"],
    &["fx", "reverb", "room_size"],
    &["fx", "vibrato", "amount"],
    &["fx", "vibrato", "attack"],
    &["fx", "vibrato", "speed"],
    &["global", "volume"],
    &["expression", "arousal", "negative_scale"],
    &["expression", "arousal", "retained_energy"],
    &["expression", "arousal", "richness_band_boost_max"],
    &["expression", "arousal", "doppelganger_width_erb_fraction_max"],
    &["expression", "arousal", "doppelganger_width_exponent"],
    &["expression", "arousal", "doppelganger_pair_energy_max"],
    &["expression", "arousal", "doppelganger_pair_energy_ceiling"],
    &["expression", "arousal", "brightness_offset_max"],
    &["expression", "arousal", "brightness_tilt_divisor"],
    &["expression", "arousal", "brightness_tilt_exponent"],
    &["expression", "arousal", "master_gain_db_max"],
    &["expression", "arousal", "resonator_brightness_depth"],
    &["expression", "arousal", "resonator_decay_depth"],
    &["expression", "arousal", "host_shimmer_depth"],
    &["expression", "arousal", "host_shimmer_rate_hz"],
    &["expression", "arousal", "doppelganger_shimmer_depth"],
    &["expression", "arousal", "doppelganger_shimmer_rate_hz"],
    &["expression", "arousal", "doppelganger_jitter_depth"],
    &["expression", "arousal", "doppelganger_jitter_rate_hz"],
    &["expression", "dynamics", "master_gain_depth"],
    &["expression", "dynamics", "volume_depth"],
    &["expression", "dynamics", "brightness_depth"],
    &["expression", "dynamics", "decay_depth"],
    &["expression", "vibrato_intensity", "depth_max"],
    &["expression", "vibrato_intensity", "rate_min_hz"],
    &["expression", "vibrato_intensity", "rate_max_hz"],
    &["expression", "tremolo_intensity", "depth_max"],
    &["expression", "tremolo_intensity", "rate_min_hz"],
    &["expression", "tremolo_intensity", "rate_max_hz"],
];

fn library_sound() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../Sounds/library/sounds/harpsichord.melosound"
    );
    serde_json::from_str(&std::fs::read_to_string(path).expect("library sound"))
        .expect("library sound is JSON")
}

fn without(mut sound: Value, path: &[&str]) -> Value {
    let (last, parents) = path.split_last().expect("parameter path");
    let mut node = &mut sound;
    for key in parents {
        node = node.get_mut(*key).expect("parameter group");
    }
    node.as_object_mut()
        .expect("parameter group is an object")
        .remove(*last)
        .expect("parameter is stated in the library sound");
    sound
}

#[test]
fn a_sound_that_states_every_parameter_is_read() {
    read_melo_sound_str(&library_sound().to_string()).expect("complete sound");
}

#[test]
fn a_sound_that_omits_any_parameter_is_refused() {
    for path in PARAMETERS {
        let incomplete = without(library_sound(), path).to_string();
        assert!(
            read_melo_sound_str(&incomplete).is_err(),
            "a sound without {} must be refused",
            path.join(".")
        );
    }
}
