// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Every note-button of MeloPresto Jammer's default button-field whose
//! note-class is a natural, Do₋₃ to Mi₃ (45), is sung at the Kernel's pitch
//! and with the syllable of its note-class, under MeloPresto Jammer's
//! default state and under two others. The pitch is measured on the
//! rendered audio.
mod common;
use common::*;
use melo_api::DtTuningDto;
use melosinger::{Singer, HIGHEST_HZ, LOWEST_HZ};
use melosinger_support::{Refused, StatedSinger, DEFAULT_LEVEL};

/// The pitch of the note at `(n_per, n_gen)` under `state`, from the
/// Kernel's `note_frequency`: not the function the singer asks
/// (`note_start_event`), so the two are held to each other here.
fn kernel_hz(n_per: i32, n_gen: i32, state: &melo_api::DtSnapshotDto) -> f64 {
    melo_api::note_frequency(n_per, n_gen, state, &syntonic())
        .expect("frequency")
        .frequency_hz
}

/// Sing every note-button under `tuning`, each alone for 2.2 s. Returns, per
/// note-button sung, its name, the Kernel's pitch and the error of the sung
/// pitch in cents; and the names of those refused because the Kernel's
/// pitch lies outside what MeloSinger sings. Every note sung is checked to
/// sound, to lie within 100 cents of the Kernel's pitch by a measure that
/// does not depend on that pitch, and within 1 cent of it by its mean
/// frequency (`common::sung_error_cents`); every note refused is silent.
fn sing_all(tuning: DtTuningDto) -> (Vec<(String, f64, f64)>, Vec<String>) {
    let stated = state(tuning);
    let (mut sung, mut refused) = (Vec::new(), Vec::new());
    for (name, n_per, n_gen) in note_buttons() {
        let want = kernel_hz(n_per, n_gen, &stated);
        let mut singer = StatedSinger::new(RATE, stated.clone(), syntonic()).unwrap();
        let started = singer.note_start(7, n_per, n_gen, 0.7);
        if !(LOWEST_HZ..=HIGHEST_HZ).contains(&want) {
            // Told, and silent: never sung at another pitch or octave.
            assert_eq!(
                started,
                Err(Refused::PitchOutOfRange { hz: want }),
                "{name}"
            );
            assert!(
                render(&mut singer, 0.3).iter().all(|v| *v == 0.0),
                "{name} sounds"
            );
            refused.push(name);
            continue;
        }
        // The pitch asked of the singer is the Kernel's, to the last bit.
        assert_eq!(started, Ok(want), "{name}");
        let x = render(&mut singer, 2.2);
        // The syllable is the note-class's: the same samples as MeloSinger
        // itself singing that note-class at that pitch.
        let mut core = Singer::new(RATE);
        core.on_pitch(0, want, n_gen, 0.7).unwrap();
        for (i, v) in x.iter().enumerate() {
            assert_eq!(
                v.to_bits(),
                (core.sample() * DEFAULT_LEVEL).to_bits(),
                "{name}: sample {i}"
            );
        }
        // And the Kernel names that note-class as the note-button is named.
        let class = melo_api::canonical_note_class_name(n_gen).unwrap();
        assert!(
            name.starts_with(&class),
            "{name} is not of note-class {class}"
        );
        let error = sung_error_cents(&x, want, 1.0)
            .unwrap_or_else(|why| panic!("{name} ({want:.3} Hz): {why}"));
        let from = (MEASURED_FROM * RATE) as usize;
        let windows = mean_frequency(&x, want, from, x.len()).unwrap().1;
        eprintln!(
            "NOTE\t{name}\t{want:.4}\tlevel {:.4}\tfundamental {:.2} of the strongest peak near it\tleast window amplitude {:.5}\tmost below {:.3}",
            level(&x[from..]),
            fundamental_share(&x, want),
            windows.least_amplitude,
            windows.most_below
        );
        sung.push((name, want, error));
    }
    (sung, refused)
}

fn report(what: &str, sung: &[(String, f64, f64)], refused: &[String]) {
    let mut worst: Vec<&(String, f64, f64)> = sung.iter().collect();
    worst.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));
    for (name, hz, error) in sung {
        eprintln!("PITCH\t{what}\t{name}\t{hz:.4}\t{error:+.3}");
    }
    // By octave: the largest error among the note-buttons of each octave number.
    for octave in ["₋₃", "₋₂", "₋₁", "₀", "₁", "₂", "₃"] {
        let of: Vec<&(String, f64, f64)> = sung
            .iter()
            .filter(|(name, _, _)| name[2..].eq(octave))
            .collect();
        if let Some(most) = of.iter().max_by(|a, b| a.2.abs().total_cmp(&b.2.abs())) {
            eprintln!(
                "OCTAVE\t{what}\t{octave}\t{} sung\tlargest error {} {:+.3} cents",
                of.len(),
                most.0,
                most.2
            );
        }
    }
    eprintln!(
        "WORST\t{what}\t{} sung, {} refused {:?}; worst {}",
        sung.len(),
        refused.len(),
        refused,
        worst
            .iter()
            .take(3)
            .map(|(name, _, error)| format!("{name} {error:+.3}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
}

#[test]
fn under_the_default_state_every_note_button_is_sung_in_tune() {
    let (sung, refused) = sing_all(default_tuning());
    report("default", &sung, &refused);
    assert_eq!((sung.len(), refused.len()), (45, 0), "{refused:?}");
    assert_eq!(sung[0].0, "Do₋₃");
    assert_eq!(sung[44].0, "Mi₃");
    for (name, hz, error) in &sung {
        assert!(
            error.abs() <= 1.0,
            "{name} ({hz:.3} Hz) is sung {error:+.3} cents from the Kernel's pitch"
        );
    }
}

#[test]
fn after_a_key_change_of_a_perfect_fifth_every_note_button_is_sung_in_tune_or_refused() {
    // The Reference Pitch moves up a perfect fifth (one generator), to
    // 440 Hz: every note-button sounds 700 cents higher, and the four whose
    // pitch is now above MeloSinger's highest are refused.
    let stated = default_state();
    let reference_tone_hz =
        melo_api::transposed_reference_pitch(0, 1, &stated, &syntonic()).unwrap();
    assert!(
        (reference_tone_hz - 440.0).abs() < 0.01,
        "{reference_tone_hz}"
    );
    let (sung, refused) = sing_all(DtTuningDto {
        reference_tone_hz,
        ..default_tuning()
    });
    report("key change of a perfect fifth", &sung, &refused);
    assert_eq!(refused, ["Ti₂", "Do₃", "Re₃", "Mi₃"]);
    assert_eq!(sung.len(), 41);
    for (name, hz, error) in &sung {
        assert!(
            error.abs() <= 1.0,
            "{name} ({hz:.3} Hz) is sung {error:+.3} cents from the Kernel's pitch"
        );
    }
}

#[test]
fn with_a_generator_of_696_58_cents_every_note_button_is_sung_in_tune() {
    let (sung, refused) = sing_all(DtTuningDto {
        generator_cents: 696.58,
        ..default_tuning()
    });
    report("generator 696.58", &sung, &refused);
    assert_eq!((sung.len(), refused.len()), (45, 0), "{refused:?}");
    // Away from 12-edo (equal division of the octave into 12 steps): Mi₀
    // lies two generators above Re₀, so 6.84 cents below its 12-edo pitch.
    let mi = sung.iter().find(|(name, _, _)| name == "Mi₀").unwrap().1;
    assert!((cents(mi, 293.660004 * 2f64.powf(200.0 / 1200.0)) + 6.84).abs() < 0.01);
    for (name, hz, error) in &sung {
        assert!(
            error.abs() <= 1.0,
            "{name} ({hz:.3} Hz) is sung {error:+.3} cents from the Kernel's pitch"
        );
    }
}

#[test]
fn which_note_buttons_take_the_plain_reading_under_the_default_state() {
    // MeloSinger reads a note plainly, as before the two switches for
    // singing further out existed, when its pitch lies within 50 cents of
    // the recorded range (keys 60 to 79). Beyond that, a note's consonant
    // keeps its recorded length, and above it the recording is low-passed.
    // Under the default state: Do₀ to So₁ (12) are read plainly; Do₋₃ to
    // Ti₋₁ (21) lie further below; La₁ to Mi₃ (12) lie further above.
    let stated = default_state();
    let (mut below, mut plain, mut above) = (Vec::new(), Vec::new(), Vec::new());
    for (name, n_per, n_gen) in note_buttons() {
        let hz = kernel_hz(n_per, n_gen, &stated);
        let from_key_60 = cents(hz, 261.625_565_300_598_6);
        if from_key_60 < -50.0 {
            below.push(name);
        } else if from_key_60 > 1950.0 {
            above.push(name);
        } else {
            assert!(
                (-0.03..=1900.0).contains(&from_key_60),
                "{name} lies {from_key_60} cents from key 60"
            );
            plain.push(name);
        }
    }
    eprintln!("READING\tplain: {plain:?}\nREADING\tbelow: {below:?}\nREADING\tabove: {above:?}");
    assert_eq!((below.len(), plain.len(), above.len()), (21, 12, 12));
    assert_eq!((below[0].as_str(), below[20].as_str()), ("Do₋₃", "Ti₋₁"));
    assert_eq!((plain[0].as_str(), plain[11].as_str()), ("Do₀", "So₁"));
    assert_eq!((above[0].as_str(), above[11].as_str()), ("La₁", "Mi₃"));
}
