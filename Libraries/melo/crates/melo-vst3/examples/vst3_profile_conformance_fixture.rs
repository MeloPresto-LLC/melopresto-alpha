// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

fn main() {
    print!(
        "{}",
        melo_vst3::profile::vst3_profile_conformance_fixture_json()
            .expect("VST3 profile conformance fixture")
    );
}
