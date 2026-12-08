// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Replays a two-coordinate fixture through Score's real Network MIDI input.
//! Run with a MeloPresto staff selected in metronome real-time note input mode.

use melo_realtime_session::score_network::{ScoreLink, ScorePhase};
use std::env;
use std::fs;
use std::net::ToSocketAddrs;
use std::thread;
use std::time::{Duration, Instant};

use melo_api::{
    DtSnapshotDto, ExportEventDto, ExportEventKindDto, LatticePointDto, SoundingPitchDto,
};
use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone)]
struct Note {
    token: u64,
    beat: u64,
    length: u64,
    n_per: i32,
    n_gen: i32,
    pitch: i32,
    name: String,
}

fn required_i64(value: &Value, key: &str) -> Result<i64> {
    value[key]
        .as_i64()
        .ok_or_else(|| format!("missing integer {key}").into())
}

fn notes_from_fixture(fixture: &Value) -> Result<Vec<Note>> {
    if fixture["schema"] != "melo-score-live-melody-v1"
        || fixture["meter"] != serde_json::json!([4, 4])
    {
        return Err("unexpected live melody fixture schema or meter".into());
    }
    let items = fixture["notes"].as_array().ok_or("fixture has no notes")?;
    let mut notes = Vec::new();
    for item in items {
        let n_per = i32::try_from(required_i64(item, "n_per")?)?;
        let n_gen = i32::try_from(required_i64(item, "n_gen")?)?;
        let pitch = i32::try_from(required_i64(item, "pitch")?)?;
        let beat = u64::try_from(required_i64(item, "beat")?)?;
        let length = u64::try_from(required_i64(item, "length")?)?;
        let token = u64::try_from(required_i64(item, "token")?)?;
        let name = item["name"]
            .as_str()
            .ok_or("fixture note has no name")?
            .to_owned();
        if name != melo_api::note_name_display_label(n_per, n_gen, "melo-canonical-solfa")?
            || pitch != 62 + 12 * n_per + 7 * n_gen
            || beat >= 16
            || !(1..=2).contains(&length)
            || beat + length > 16
        {
            return Err(format!("invalid name, pitch, or time for fixture token {token}").into());
        }
        notes.push(Note {
            token,
            beat,
            length,
            n_per,
            n_gen,
            pitch,
            name,
        });
    }
    notes.sort_by_key(|note| (note.beat, note.token));
    if notes.len() != 15
        || notes
            .iter()
            .map(|note| note.token)
            .collect::<std::collections::HashSet<_>>()
            .len()
            != notes.len()
    {
        return Err("fixture needs fifteen distinct note tokens".into());
    }
    let coincident = notes
        .iter()
        .filter(|note| note.beat == 12)
        .collect::<Vec<_>>();
    if coincident.len() != 2
        || coincident[0].pitch != coincident[1].pitch
        || (coincident[0].n_per, coincident[0].n_gen) == (coincident[1].n_per, coincident[1].n_gen)
    {
        return Err("fixture needs two simultaneous, distinct names at one MIDI pitch".into());
    }
    Ok(notes)
}

fn run() -> Result<()> {
    let args = env::args().collect::<Vec<_>>();
    if !(3..=5).contains(&args.len()) {
        return Err(
            "usage: live_score_fixture <fixture.json> <host:port> [step-ms] [--prepare-only]"
                .into(),
        );
    }
    let fixture: Value = serde_json::from_slice(&fs::read(&args[1])?)?;
    let notes = notes_from_fixture(&fixture)?;
    let reference = fixture["reference_frequency_hz"]
        .as_f64()
        .ok_or("fixture has no reference frequency")?;
    let step_ms = args
        .get(3)
        .filter(|value| value.as_str() != "--prepare-only")
        .map(|value| value.parse::<u64>())
        .transpose()?
        .unwrap_or(750);
    if !(500..=2000).contains(&step_ms) {
        return Err("step duration must be 500 to 2000 milliseconds".into());
    }
    let prepare_only = args.iter().any(|arg| arg == "--prepare-only");
    let mut snapshot: DtSnapshotDto =
        (&melo_api::realtime_export_conformance_snapshot(1, false)?).into();
    snapshot.tuning.period_cents = fixture["period_cents"]
        .as_f64()
        .ok_or("fixture has no period")?;
    snapshot.tuning.generator_cents = fixture["generator_cents"]
        .as_f64()
        .ok_or("fixture has no generator")?;
    snapshot.tuning.reference_tone_hz = reference;
    melo_api::validate_realtime_snapshot(snapshot.clone())?;
    let peer = args[2]
        .to_socket_addrs()?
        .next()
        .ok_or("no Score address")?;
    let mut link = ScoreLink::connect(peer, snapshot)?;
    while link.phase() != ScorePhase::Ready {
        link.poll()?;
        thread::sleep(Duration::from_millis(1));
    }
    eprintln!("Score accepted the matching staff state");
    if prepare_only {
        link.close()?;
        return Ok(());
    }
    let started = Instant::now();
    let mut sequence = 10u64;
    for beat in 0..=16u64 {
        let due_ms = if beat == 0 {
            0
        } else {
            400 + (beat - 1) * step_ms
        };
        while started.elapsed() < Duration::from_millis(due_ms) {
            link.poll()?;
            thread::sleep(Duration::from_millis(1));
        }
        for note in notes.iter().filter(|note| note.beat + note.length == beat) {
            link.send_event(ExportEventDto {
                sequence,
                kind: ExportEventKindDto::NoteEnd,
                voice_token: Some(note.token),
                lattice: None,
                sounding_pitch: None,
                strength: None,
                expression: None,
                snapshot_revision: 1,
            })?;
            sequence += 1;
        }
        for note in notes.iter().filter(|note| note.beat == beat) {
            let cents = f64::from(note.n_per) * 1200.0 + f64::from(note.n_gen) * 700.0;
            let frequency_hz = reference * 2.0f64.powf(cents / 1200.0);
            link.send_event(ExportEventDto {
                sequence,
                kind: ExportEventKindDto::NoteStart,
                voice_token: Some(note.token),
                lattice: Some(LatticePointDto {
                    nPer: note.n_per,
                    nGen: note.n_gen,
                }),
                sounding_pitch: Some(SoundingPitchDto { frequency_hz }),
                strength: Some(0.8),
                expression: None,
                snapshot_revision: 1,
            })?;
            sequence += 1;
            eprintln!(
                "beat {}: {} ({}, {})",
                note.beat, note.name, note.n_per, note.n_gen
            );
        }
    }
    let drain = Instant::now();
    while drain.elapsed() < Duration::from_millis(200) {
        link.poll()?;
        thread::sleep(Duration::from_millis(1));
        thread::yield_now();
    }
    link.close()?;
    eprintln!(
        "sent {} nonempty UMP packets; received {} Score UMP packets",
        link.packet_counts().0,
        link.packet_counts().1
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("live Score fixture refused: {error}");
        std::process::exit(1);
    }
}
