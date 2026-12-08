// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_midi::{Midi1Message, MpeEnable, MpePolicy, MpeProjector};
use melo_realtime_export::{ExpressionSnapshot, VoiceId};

fn print_messages(frame: u32, messages: &[Midi1Message]) {
    for message in messages {
        print!("{frame}");
        for byte in message.bytes() {
            print!(" {byte:02X}");
        }
        println!();
    }
}

fn main() {
    let cents = std::env::args()
        .nth(1)
        .map(|value| value.parse::<f64>().expect("pitch cents must be numeric"))
        .unwrap_or(50.0);
    let pitch_bend_range = std::env::args()
        .nth(2)
        .map(|value| {
            value
                .parse::<u8>()
                .expect("pitch-bend range must be an integer")
        })
        .unwrap_or(12);
    // The schedule for a receiver that takes the MPE configuration message
    // and the bend-range message; the bend follows the Note On by one frame.
    let policy = MpePolicy::new(15, u16::from(pitch_bend_range) * 100, true, MpeEnable::ConfigurationMessage, true)
        .expect("valid MPE lower zone");
    let mut encoder = MpeProjector::new(policy);
    for (index, message) in encoder
        .setup()
        .expect("MPE setup")
        .as_slice()
        .iter()
        .enumerate()
    {
        print_messages((index as u32) * 24, core::slice::from_ref(message));
    }
    let expression =
        ExpressionSnapshot::new(0.75, -0.5, 0.75, 0.125).expect("valid MeloPresto expression");
    let voice = VoiceId::new(1).expect("nonzero voice");
    let start = encoder.note_on(voice, 69, cents, 0.8, Some(expression)).expect("MPE note start");
    print_messages(4_800, start.at_note_on.as_slice());
    print_messages(4_801, start.after_note_on.as_slice());
    print_messages(
        4_800,
        encoder
            .mapped_control_update(Some(voice), 1, 0.0)
            .expect("initial neutral per-note vibrato intensity")
            .as_slice(),
    );
    print_messages(
        4_800,
        encoder
            .mapped_control_update(Some(voice), 11, 0.0)
            .expect("initial neutral per-note tremolo intensity")
            .as_slice(),
    );
    print_messages(
        24_000,
        encoder
            .expression_update(
                voice,
                ExpressionSnapshot::new(-0.25, 0.5, 0.0, 0.0)
                    .expect("valid changed MeloPresto expression"),
            )
            .expect("MPE expression update")
            .as_slice(),
    );
    print_messages(
        38_400,
        encoder
            .mapped_control_update(Some(voice), 1, 0.0)
            .expect("neutral per-note vibrato intensity")
            .as_slice(),
    );
    print_messages(
        67_200,
        encoder
            .mapped_control_update(Some(voice), 1, 1.0)
            .expect("full per-note vibrato intensity")
            .as_slice(),
    );
    print_messages(
        96_000,
        encoder
            .mapped_control_update(Some(voice), 11, 0.0)
            .expect("neutral per-note tremolo intensity")
            .as_slice(),
    );
    print_messages(
        124_800,
        encoder
            .mapped_control_update(Some(voice), 11, 1.0)
            .expect("full per-note tremolo intensity")
            .as_slice(),
    );
    print_messages(
        192_000,
        encoder
            .note_off(voice)
            .expect("MPE note release")
            .as_slice(),
    );
}
