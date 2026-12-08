// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use melo_midi::{BasicMidi1Encoder, BasicMidi1Policy, Midi1Message, MtsSingleNote};
use melo_realtime_export::{LatticePoint, SoundingPitch, VoiceId};

fn print_message(frame: u32, message: &Midi1Message) {
    print!("{frame}");
    for byte in message.bytes() {
        print!(" {byte:02X}");
    }
    println!();
}

fn print_bytes(frame: u32, bytes: &[u8]) {
    print!("{frame}");
    for byte in bytes {
        print!(" {byte:02X}");
    }
    println!();
}

fn pitch(note: f64) -> SoundingPitch {
    SoundingPitch::from_frequency_hz(440.0 * 2.0_f64.powf((note - 69.0) / 12.0))
        .expect("valid test pitch")
}

fn basic() {
    let mut encoder = BasicMidi1Encoder::<4>::new(BasicMidi1Policy::PolyphonicQuantized)
        .expect("bounded basic encoder");
    let voices = [
        (1, LatticePoint::new(0, 0), pitch(62.0), 0.5),
        (2, LatticePoint::new(-2, 4), pitch(66.0), 0.75),
        (3, LatticePoint::new(0, 1), pitch(69.0), 1.0),
    ];
    for (token, lattice, sounding_pitch, strength) in voices {
        for message in encoder
            .note_on(
                VoiceId::new(token).expect("nonzero voice"),
                lattice,
                LatticePoint::new(0, 0),
                sounding_pitch,
                strength,
            )
            .expect("basic note start")
            .as_slice()
        {
            print_message(4_800, message);
        }
    }
    for token in 1..=3 {
        for message in encoder
            .note_off(VoiceId::new(token).expect("nonzero voice"))
            .expect("basic note release")
            .as_slice()
        {
            print_message(52_800, message);
        }
    }
}

fn mts() {
    let target = pitch(69.5);
    let tuning = MtsSingleNote::encode(0x7f, 0, 69, target).expect("MTS single-note change");
    print_bytes(2_400, tuning.bytes());
    print_bytes(4_800, &[0x90, 69, 112]);
    print_bytes(52_800, &[0x80, 69, 0]);
}

fn mts_control() {
    print_bytes(4_800, &[0x90, 69, 112]);
    print_bytes(52_800, &[0x80, 69, 0]);
}

fn mts_esp() {
    print_bytes(4_800, &[0x90, 69, 112]);
    print_bytes(480_000, &[0x80, 69, 0]);
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("basic") => basic(),
        Some("mts") => mts(),
        Some("mts-control") => mts_control(),
        Some("mts-esp") => mts_esp(),
        _ => panic!("choose basic, mts, mts-control, or mts-esp"),
    }
}
