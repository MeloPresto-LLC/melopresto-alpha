// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use melo_midi::*;
#[test]
fn standard_absolute_pitch_and_controller_words_are_exact() {
    let value = midi2_absolute_pitch_value(69.5).unwrap();
    assert_eq!(value, 0x8b000000);
    assert_eq!(
        midi2_registered_pitch(0, 1, 69, value).unwrap().words(),
        &[0x40014503, 0x8b000000]
    );
    assert_eq!(
        midi2_channel_control(0, 1, 16, 0x12345678).unwrap().words(),
        &[0x40b11000, 0x12345678]
    );
    assert_eq!(
        midi2_channel_control(0, 1, 128, 0x12345678)
            .unwrap()
            .words(),
        &[0x40d10000, 0x12345678]
    );
    for value in [f64::NAN, f64::INFINITY, -0.01, 128.0] {
        assert!(midi2_absolute_pitch_value(value).is_err());
    }
    assert!(midi2_registered_pitch(16, 0, 0, 0).is_err());
    assert!(midi2_channel_control(0, 16, 16, 0).is_err());
    assert!(midi2_channel_control(0, 0, 129, 0).is_err());
}
