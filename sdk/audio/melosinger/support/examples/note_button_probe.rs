// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Renders what `verify_note_buttons.py` measures with Praat:
//! `cargo run --release --offline -p melosinger-support --example note_button_probe -- /absolute/new-directory`.
//! Every note-button of MeloPresto Jammer's default button-field whose
//! note-class is a natural (Do₋₃ to Mi₃, 45), held alone under three stated
//! states (the default; after a key change of a perfect fifth; a generator
//! of 696.58 cents); three held notes across a key change of a major second;
//! and each Blue Note held while the Blue Axis moves to each end. Writes
//! 48 kHz one-channel WAV files and `manifest.tsv`; for a moving pitch,
//! `<file>.asked.tsv` gives the Kernel's pitch at the start of each block.
//! Beside each held note-button it renders the prepared key that note is
//! read from, on the same syllable, at the key's own pitch (`key_...wav`),
//! and beside each moving note the same note held still, so that the
//! measure can tell what the recording's own variation is.
use melo_api::{DtSnapshotDto, DtTuningDto, ExpressionSnapshotDto, TemperamentData};
use melosinger::Singer;
use melosinger_support::StatedSinger;
use std::io::Write;

const RATE: f64 = 48000.0;
const BLOCK: usize = 192;

fn library(file: &str) -> String {
    let path = format!(
        "{}/../../../../Sounds/library/{file}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}
fn syntonic() -> TemperamentData {
    TemperamentData::from_json(&library("temperaments/syntonic.temperament.json")).unwrap()
}
/// MeloPresto Jammer's default tuning: that of the MeloPresto Sound it starts on.
fn default_tuning() -> DtTuningDto {
    let tuning = melo_api::read_melo_sound_json_str(&library("sounds/pipes.melosound"))
        .unwrap()
        .tuning;
    DtTuningDto {
        period_cents: f64::from(tuning.period_cents),
        generator_cents: f64::from(tuning.generator_cents),
        reference_tone_hz: f64::from(tuning.reference_tone),
        tone_diamond_x: tuning.tone_diamond.x,
        tone_diamond_y: tuning.tone_diamond.y,
    }
}
fn state(tuning: DtTuningDto) -> DtSnapshotDto {
    melo_api::syntonic_realtime_snapshot(tuning, 1, 5).unwrap()
}
fn note_buttons() -> Vec<(String, i32, i32)> {
    const NATURALS: [(&str, i32); 7] = [
        ("Do", -2),
        ("Re", 0),
        ("Mi", 2),
        ("Fa", -3),
        ("So", -1),
        ("La", 1),
        ("Ti", 3),
    ];
    let digits = ['₀', '₁', '₂', '₃'];
    let mut buttons = Vec::new();
    for octave in -3i32..=3 {
        for (name, n_gen) in NATURALS.iter().take(if octave == 3 { 3 } else { 7 }) {
            let label = format!(
                "{name}{}{}",
                if octave < 0 { "₋" } else { "" },
                digits[octave.unsigned_abs() as usize]
            );
            let n_per = (-16..=16)
                .find(|n_per| {
                    melo_api::note_name_display_label(*n_per, *n_gen, "melo-canonical-solfa")
                        .is_ok_and(|kernel| kernel == label)
                })
                .unwrap();
            buttons.push((label, n_per, *n_gen));
        }
    }
    buttons
}
fn write_wav(path: &std::path::Path, x: &[f32]) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let data = (x.len() * 4) as u32;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    // IEEE float, one channel, 48 kHz, 4 bytes per frame, 32 bits.
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&3u16.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&48000u32.to_le_bytes()).unwrap();
    f.write_all(&192000u32.to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&32u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for v in x {
        f.write_all(&v.to_le_bytes()).unwrap();
    }
}
fn render(singer: &mut StatedSinger, blocks: usize, x: &mut Vec<f32>) {
    for _ in 0..blocks {
        let mut out = [0.0f32; BLOCK];
        singer.render(&mut out);
        x.extend_from_slice(&out);
    }
}
fn axis(blue_axis: f32) -> ExpressionSnapshotDto {
    ExpressionSnapshotDto {
        arousal: 0.0,
        blue_axis,
        motion_vibrato_intensity: 0.0,
        tremolo_intensity: 0.0,
    }
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("output directory"));
    std::fs::create_dir_all(&out).unwrap();
    let mut manifest =
        String::from("file\tkind\tstate\tnote\tn_per\tn_gen\tkernel_hz\tend_hz\tkey\tkey_file\n");
    let fifth =
        melo_api::transposed_reference_pitch(0, 1, &state(default_tuning()), &syntonic()).unwrap();
    let states = [
        ("default", default_tuning()),
        (
            "key_change_perfect_fifth",
            DtTuningDto {
                reference_tone_hz: fifth,
                ..default_tuning()
            },
        ),
        (
            "generator_696.58",
            DtTuningDto {
                generator_cents: 696.58,
                ..default_tuning()
            },
        ),
    ];
    for (label, tuning) in states {
        for (index, (name, n_per, n_gen)) in note_buttons().into_iter().enumerate() {
            let mut singer = StatedSinger::new(RATE, state(tuning), syntonic()).unwrap();
            let file = format!("held_{label}_{index:02}_{name}.wav");
            match singer.note_start(1, n_per, n_gen, 0.7) {
                Ok(hz) => {
                    let mut x = Vec::new();
                    render(&mut singer, (2.4 * RATE) as usize / BLOCK, &mut x);
                    write_wav(&out.join(&file), &x);
                    // The prepared key the note is read from (the nearest of
                    // keys 60 to 79), at its own pitch, long enough to hold
                    // the stretch of the recording the note reads.
                    let key = (69.0 + 12.0 * (hz / 440.0).log2())
                        .round()
                        .clamp(60.0, 79.0);
                    let key_hz = 440.0 * 2f64.powf((key - 69.0) / 12.0);
                    let key_file = format!("key_{key}_{}.wav", &name[..2]);
                    if !out.join(&key_file).exists() {
                        let mut core = Singer::new(RATE);
                        core.on_pitch(1, key_hz, n_gen, 0.7).unwrap();
                        let y: Vec<f32> = (0..(8.6 * RATE) as usize)
                            .map(|_| core.sample() * 0.8)
                            .collect();
                        write_wav(&out.join(&key_file), &y);
                    }
                    manifest += &format!("{file}\theld\t{label}\t{name}\t{n_per}\t{n_gen}\t{hz}\t\t{key}\t{key_file}\n");
                }
                Err(why) => {
                    manifest +=
                        &format!("\trefused\t{label}\t{name}\t{n_per}\t{n_gen}\t{why:?}\t\t\t\n")
                }
            }
        }
    }
    // Held across a key change of a major second, 1.2 s after the start.
    let second =
        melo_api::transposed_reference_pitch(-1, 2, &state(default_tuning()), &syntonic()).unwrap();
    for (name, n_per, n_gen) in [("So₀", 0, -1), ("La₀", 0, 1), ("Do₁", 2, -2)] {
        let mut singer = StatedSinger::new(RATE, state(default_tuning()), syntonic()).unwrap();
        let before = singer.note_start(1, n_per, n_gen, 0.7).unwrap();
        let mut x = Vec::new();
        render(&mut singer, 300, &mut x);
        singer
            .restate(
                DtTuningDto {
                    reference_tone_hz: second,
                    ..default_tuning()
                },
                2,
            )
            .unwrap();
        let after = melo_api::note_frequency(n_per, n_gen, singer.state(), &syntonic())
            .unwrap()
            .frequency_hz;
        render(&mut singer, 350, &mut x);
        let file = format!("key_change_{name}.wav");
        write_wav(&out.join(&file), &x);
        manifest += &format!(
            "{file}\tkey_change\tdefault\t{name}\t{n_per}\t{n_gen}\t{before}\t{after}\t\t\n"
        );
    }
    // Each Blue Note held while the Blue Axis moves from its middle to an
    // end between 0.6 s and 1.0 s, told once per block; and Do₁, which is
    // not a Blue Note.
    for to in [1.0f32, -1.0] {
        for n_gen in (-17..=17)
            .filter(|g| melo_api::blue_axis_bend_cents(*g, 1.0).unwrap() != 0.0)
            .chain([-2])
        {
            let n_per = (-8..8)
                .find(|p| {
                    melo_api::note_frequency(*p, n_gen, &state(default_tuning()), &syntonic())
                        .unwrap()
                        .frequency_hz
                        >= 293.0
                })
                .unwrap();
            let name =
                melo_api::note_name_display_label(n_per, n_gen, "melo-canonical-solfa").unwrap();
            let mut singer = StatedSinger::new(RATE, state(default_tuning()), syntonic()).unwrap();
            let rest = singer.note_start(1, n_per, n_gen, 0.7).unwrap();
            let (mut x, mut asked, mut hz) = (Vec::new(), String::from("seconds\thz\n"), rest);
            for block in 0..(2.4 * RATE) as usize / BLOCK {
                let t = (block * BLOCK) as f64 / RATE;
                let position = to * ((t - 0.6) / 0.4).clamp(0.0, 1.0) as f32;
                singer.express(axis(position)).unwrap();
                hz = rest
                    * 2f64.powf(melo_api::blue_axis_bend_cents(n_gen, position).unwrap() / 1200.0);
                asked += &format!("{t}\t{hz}\n");
                render(&mut singer, 1, &mut x);
            }
            let file = format!(
                "blue_axis_{}_{name}.wav",
                if to > 0.0 { "up" } else { "down" }
            );
            write_wav(&out.join(&file), &x);
            std::fs::write(out.join(format!("{file}.asked.tsv")), asked).unwrap();
            // The same note held still.
            let still_file = format!("still_{name}.wav");
            if !out.join(&still_file).exists() {
                let mut singer =
                    StatedSinger::new(RATE, state(default_tuning()), syntonic()).unwrap();
                singer.note_start(1, n_per, n_gen, 0.7).unwrap();
                let mut y = Vec::new();
                render(&mut singer, (2.4 * RATE) as usize / BLOCK, &mut y);
                write_wav(&out.join(&still_file), &y);
            }
            manifest += &format!("{file}\tblue_axis\tdefault\t{name}\t{n_per}\t{n_gen}\t{rest}\t{hz}\t\t{still_file}\n");
        }
    }
    std::fs::write(out.join("manifest.tsv"), manifest).unwrap();
}
