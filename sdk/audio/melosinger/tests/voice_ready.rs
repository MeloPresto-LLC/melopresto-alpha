// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The voice compiled into the library is 44 MB of pages backed by the
//! library's file. `touch_voice` reads one byte of every page, so that a
//! host can bring them into memory on a control thread before the first
//! note asks for them on the thread that renders.
use melosinger::{touch_voice, voice_bytes};

#[test]
fn touching_the_voice_reads_a_byte_of_every_page_of_both_recordings() {
    let voice = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/voice.f32")).unwrap();
    let noise = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/fricatives.f32"
    ))
    .unwrap();
    assert_eq!(voice_bytes(), voice.len() + noise.len());
    assert_eq!(voice_bytes(), 44_101_824);
    // The sum of the bytes read: every 4096th byte of each, and each one's last.
    let sum = |bytes: &[u8]| {
        bytes
            .iter()
            .step_by(4096)
            .map(|b| u64::from(*b))
            .sum::<u64>()
            + u64::from(*bytes.last().unwrap())
    };
    assert_eq!(touch_voice(), sum(&voice) + sum(&noise));
    // It asks for no memory and can be called again.
    assert_eq!(touch_voice(), sum(&voice) + sum(&noise));
}
