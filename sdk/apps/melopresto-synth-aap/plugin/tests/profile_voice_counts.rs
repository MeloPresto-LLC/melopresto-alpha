// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Each receiver profile of a plug-in of this library states how many notes
//! the plug-in sounds at once; MeloPresto Jammer's engine ends its oldest
//! held note at that count. Each stated count is held here to its engine's own.
use melo_realtime_session::ReceiverProfile;

fn stated(profile: &str) -> Option<u32> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../realtime-export/profiles").join(profile);
    ReceiverProfile::from_json(&std::fs::read_to_string(path).unwrap()).unwrap().voice_count
}

#[test]
fn melopresto_synths_profile_states_its_adapters_voices() {
    assert_eq!(stated("melopresto-synth-in-jammer-0-1.json"), Some(melo_synth_bridge::melo_synth::MAX_VOICES as u32));
    assert_eq!(melo_synth_bridge::melo_synth::MAX_VOICES, 16);
}

#[test]
fn melopresto_singers_profile_states_the_singers_voices() {
    assert_eq!(stated("melopresto-singer-in-jammer-0-1.json"), Some(melopresto_synth_aap::singer::SINGER_VOICES as u32));
    assert_eq!(melopresto_synth_aap::singer::SINGER_VOICES, 32);
}
