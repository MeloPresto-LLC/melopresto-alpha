// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! MeloPresto Support's words for the AAP (Audio Plugins For Android)
//! measuring tools, written and read by the shared code alone.
//!
//! It reads one JSON document from standard input. To send:
//!
//! ```json
//! {"mode": "send", "library": "<Sounds/library folder>", "sound": "Pipes", "group": 0,
//!  "tuning": {"period_cents": 1200.0, "generator_cents": 696.578, "reference_tone_hz": 293.66,
//!             "tone_diamond_x": 50.0, "tone_diamond_y": 40.0},
//!  "prime_limit": 11,
//!  "events": [{"op": "state"},
//!             {"op": "note_start", "voice": 1, "n_per": 3, "n_gen": -5, "strength": 0.9},
//!             {"op": "motion", "arousal": 0.5, "blue_axis": 1.0, "motion_vibrato_intensity": 0.0, "tremolo_intensity": 0.0},
//!             {"op": "key_change", "n_per": 0, "n_gen": 1},
//!             {"op": "note_end", "voice": 1}]}
//! ```
//!
//! The sender is set up as MeloPresto Jammer's in-app synthesizer is for a
//! song: the Kernel's sound-production component (`ModalEngine`) holding the
//! library, sounding `sound`, prepared from the stated state (the Kernel's
//! syntonic definition at `prime_limit`, with `tuning`). Each note event is
//! the component's own (`realtime_note_on_2032`, `realtime_note_off_2032`),
//! written by the Kernel's port (`melo_api::NativeMidi2Port`); the stated
//! state is `melo_support_state_words`. For each event it prints the packets
//! and the pitch every held note then sounds in the component, Blue Axis bend
//! included: what a receiver that sounds as the in-app synthesizer sounds.
//!
//! To read, `{"mode": "read", "group": 0, "blocks": [{"block": 0, "words": [...]}, ...]}`
//! prints, block by block, what a receiver reads: each stated state on the
//! state stream, and the events the Kernel's receiving port reads from the
//! other packets.
//!
//! Run from `Libraries/melo`: `cargo run -p melo-realtime-session --example melo_support_words < request.json`

use std::io::Read;
use std::path::Path;

use melo_api::{
    DtSnapshotDto, DtTuningDto, ExportEventDto, ExportEventKindDto, ExpressionSnapshotDto,
    MidiSysex8Decoder, ModalEngine, NativeMidi2Port, NativeMidiEventDto,
};
use melo_realtime_session::{
    melo_support_state_words, read_melo_support_state, MELO_SUPPORT_STATE_STREAM,
};
use serde::Deserialize;
use serde_json::{json, Value};

/// The device byte and the per-note pitch bend range both ends use on an AAP plug-in's port.
const DEVICE: u8 = 0;
const PITCH_BEND_RANGE: u8 = 48;

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Send {
        library: String,
        sound: String,
        group: u8,
        tuning: DtTuningDto,
        prime_limit: u8,
        events: Vec<Event>,
    },
    Read {
        group: u8,
        blocks: Vec<Block>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    State,
    /// A message on the state stream that the receiver must refuse: the
    /// stated-state header, then text that is not a state.
    UnreadableState,
    NoteStart {
        voice: u64,
        n_per: i16,
        n_gen: i16,
        strength: f32,
    },
    Motion {
        arousal: f32,
        blue_axis: f32,
        motion_vibrato_intensity: f32,
        tremolo_intensity: f32,
    },
    KeyChange {
        n_per: i32,
        n_gen: i32,
    },
    NoteEnd {
        voice: u64,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Block {
    block: u64,
    words: Vec<u32>,
}

/// The library text as the web binding takes it, from the library's folders.
fn library_text(folder: &Path) -> Result<String, String> {
    let read = |kind: &str, suffix: &str| -> Result<Vec<(String, String)>, String> {
        let mut names: Vec<String> = std::fs::read_dir(folder.join(kind))
            .map_err(|error| format!("{kind}: {error}"))?
            .filter_map(|entry| {
                entry
                    .ok()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
            })
            .filter(|name| name.ends_with(suffix))
            .collect();
        names.sort();
        names
            .into_iter()
            .map(|name| {
                let text = std::fs::read_to_string(folder.join(kind).join(&name))
                    .map_err(|error| format!("{name}: {error}"))?;
                Ok((name, text))
            })
            .collect()
    };
    let texts = |list: Vec<(String, String)>| {
        Value::Array(list.into_iter().map(|(_, text)| text.into()).collect())
    };
    let sounds: Vec<Value> = read("sounds", ".melosound")?
        .into_iter()
        .map(|(file_name, text)| json!({"file_name": file_name, "text": text}))
        .collect();
    Ok(json!({
        "temperaments": texts(read("temperaments", ".temperament.json")?),
        "bodies": texts(read("bodies", ".body.json")?),
        "sounds": sounds,
    })
    .to_string())
}

fn words(packets: Vec<Vec<u8>>) -> Vec<Value> {
    packets
        .iter()
        .map(|bytes| {
            let words: Vec<u32> = bytes
                .chunks(4)
                .map(|w| u32::from_be_bytes([w[0], w[1], w[2], w[3]]))
                .collect();
            json!({"words": words})
        })
        .collect()
}

struct Sender {
    engine: ModalEngine,
    port: NativeMidi2Port,
    snapshot: DtSnapshotDto,
    sequence: u64,
    group: u8,
    /// Each held voice: its 2032 note and its lattice position.
    held: Vec<(u64, u16, i16, i16)>,
}

impl Sender {
    fn next(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    fn apply(&mut self, event: &Event) -> Result<Vec<Value>, String> {
        let text = |error: melo_api::ApiError| error.to_string();
        Ok(match *event {
            Event::UnreadableState => {
                melo_api::sysex8_encode_bytes(b"MeloPresto state 1\n{not a state", self.group, MELO_SUPPORT_STATE_STREAM)
                    .map_err(text)?
                    .into_iter()
                    .map(|bytes| json!({"words": bytes.chunks(4).map(|w| u32::from_be_bytes([w[0], w[1], w[2], w[3]])).collect::<Vec<_>>()}))
                    .collect()
            }
            Event::State => melo_support_state_words(&self.snapshot, self.group)?
                .chunks(4)
                .map(|w| json!({"words": w}))
                .collect(),
            Event::NoteStart {
                voice,
                n_per,
                n_gen,
                strength,
            } => {
                let note = melo_api::dtf0_note_for_period_generator(n_per, n_gen)
                    .ok_or_else(|| format!("no 2032 note at ({n_per}, {n_gen})"))?;
                let sequence = self.next();
                let start = self
                    .engine
                    .realtime_note_on_2032(note, strength, sequence, voice, self.snapshot.revision)
                    .map_err(text)?;
                self.held.push((voice, note, n_per, n_gen));
                words(self.port.encode(start).map_err(text)?)
            }
            Event::Motion {
                arousal,
                blue_axis,
                motion_vibrato_intensity,
                tremolo_intensity,
            } => {
                self.engine.set_arousal(arousal).map_err(text)?;
                self.engine.set_blue_axis(blue_axis).map_err(text)?;
                self.engine
                    .set_motion_vibrato_intensity(motion_vibrato_intensity)
                    .map_err(text)?;
                self.engine
                    .set_tremolo_intensity(tremolo_intensity)
                    .map_err(text)?;
                let expression = ExpressionSnapshotDto {
                    arousal,
                    blue_axis,
                    motion_vibrato_intensity,
                    tremolo_intensity,
                };
                let event = ExportEventDto {
                    sequence: self.next(),
                    kind: ExportEventKindDto::Expression,
                    voice_token: None,
                    lattice: None,
                    sounding_pitch: None,
                    strength: None,
                    expression: Some(expression),
                    snapshot_revision: self.snapshot.revision,
                };
                words(self.port.encode(event).map_err(text)?)
            }
            Event::KeyChange { n_per, n_gen } => {
                self.engine
                    .transpose_reference_by_lattice_interval(n_per, n_gen)
                    .map_err(text)?;
                let sequence = self.next();
                let tuning = self.engine.realtime_tuning_snapshot().map_err(text)?;
                let next = melo_api::captured_realtime_snapshot(
                    self.snapshot.clone(),
                    tuning,
                    self.snapshot.revision + 1,
                    sequence,
                )
                .map_err(text)?;
                let packets = self.port.update(next.clone()).map_err(text)?;
                self.snapshot = next;
                words(packets)
            }
            Event::NoteEnd { voice } => {
                let index = self
                    .held
                    .iter()
                    .position(|held| held.0 == voice)
                    .ok_or_else(|| format!("voice {voice} is not held"))?;
                let (_, note, _, _) = self.held.remove(index);
                let sequence = self.next();
                let end = self
                    .engine
                    .realtime_note_off_2032(note, sequence, voice, self.snapshot.revision)
                    .map_err(text)?;
                words(self.port.encode(end).map_err(text)?)
            }
        })
    }

    /// The pitch each held note sounds in the component now: its pitch and the Blue Axis bend.
    fn sounding(&self) -> Result<Vec<Value>, String> {
        self.held
            .iter()
            .map(|&(voice, _, n_per, n_gen)| {
                let unbent = self.engine.note_frequency(i32::from(n_per), i32::from(n_gen)).map_err(|e| e.to_string())?;
                let bend = self.engine.blue_axis_delta_cents(n_gen as i8);
                Ok(json!({"voice": voice, "n_per": n_per, "n_gen": n_gen, "unbent_hz": unbent, "bend_cents": bend,
                          "hz": unbent * 2f64.powf(bend / 1200.0)}))
            })
            .collect()
    }
}

fn send(
    library: &str,
    sound: &str,
    group: u8,
    tuning: DtTuningDto,
    prime_limit: u8,
    events: &[Event],
) -> Result<Value, String> {
    let text = |error: melo_api::ApiError| error.to_string();
    let mut engine =
        ModalEngine::from_library_text(&library_text(Path::new(library))?).map_err(text)?;
    engine.set_instrument(sound).map_err(text)?;
    let snapshot = melo_api::syntonic_realtime_snapshot(tuning, 1, prime_limit).map_err(text)?;
    let snapshot =
        melo_api::prepare_modal_realtime_snapshot(&mut engine, snapshot).map_err(text)?;
    let mut port =
        NativeMidi2Port::new(None, true, DEVICE, group, PITCH_BEND_RANGE).map_err(text)?;
    port.prepare(snapshot.clone()).map_err(text)?;
    let sequence = snapshot.effective_sequence;
    let mut sender = Sender {
        engine,
        port,
        snapshot: snapshot.clone(),
        sequence,
        group,
        held: Vec::new(),
    };
    let mut printed = Vec::new();
    for event in events {
        let packets = sender.apply(event)?;
        printed.push(json!({"packets": packets, "sounding": sender.sounding()?}));
    }
    Ok(json!({"state": snapshot, "events": printed}))
}

/// The native words of `native` read by `port` (or noted as unread), appended to `read`.
fn read_native(port: &mut Option<NativeMidi2Port>, native: &mut Vec<u8>, read: &mut Vec<Value>) {
    if native.is_empty() {
        return;
    }
    match port.as_mut() {
        Some(port) => {
            let mut events = vec![NativeMidiEventDto::NoteOff { voice: 0 }; native.len() / 8 + 1];
            match port.receive(native, &mut events) {
                Ok(count) => {
                    read.extend(events[..count].iter().map(|event| json!({"event": event})))
                }
                Err(error) => read.push(json!({"refused": error.to_string()})),
            }
        }
        None => read.push(json!({"unread_words_before_a_state": native.len() / 4})),
    }
    native.clear();
}

fn read(group: u8, blocks: &[Block]) -> Result<Value, String> {
    let mut decoder = MidiSysex8Decoder::default();
    let mut port: Option<NativeMidi2Port> = None;
    let mut out = Vec::new();
    for block in blocks {
        // In the order sent: the native words before a stated state are read
        // under the state before it, those after it under it.
        let mut read = Vec::new();
        let mut native = Vec::new();
        let mut at = 0;
        while at < block.words.len() {
            let w0 = block.words[at];
            let size = match w0 >> 28 {
                0x0..=0x2 | 0x6 | 0x7 => 1,
                0x3 | 0x4 | 0x8..=0xA => 2,
                0xB | 0xC => 3,
                _ => 4,
            };
            let packet = &block.words[at..(at + size).min(block.words.len())];
            at += size;
            let bytes: Vec<u8> = packet.iter().flat_map(|w| w.to_be_bytes()).collect();
            match w0 >> 28 {
                0x5 if (w0 >> 8) & 0xFF == u32::from(MELO_SUPPORT_STATE_STREAM) => {
                    read_native(&mut port, &mut native, &mut read);
                    for payload in decoder.receive(&bytes).map_err(|e| e.to_string())? {
                        let snapshot = read_melo_support_state(&payload)?;
                        let mut prepared =
                            NativeMidi2Port::new(None, true, DEVICE, group, PITCH_BEND_RANGE)
                                .map_err(|e| e.to_string())?;
                        prepared
                            .prepare(snapshot.clone())
                            .map_err(|e| e.to_string())?;
                        port = Some(prepared);
                        read.push(json!({"state": snapshot}));
                    }
                }
                0x4 | 0x5 => native.extend(bytes),
                _ => {}
            }
        }
        read_native(&mut port, &mut native, &mut read);
        if !read.is_empty() {
            out.push(json!({"block": block.block, "read": read}));
        }
    }
    Ok(Value::Array(out))
}

fn main() {
    let mut text = String::new();
    if let Err(error) = std::io::stdin().read_to_string(&mut text) {
        eprintln!("standard input: {error}");
        std::process::exit(2);
    }
    let outcome = serde_json::from_str::<Request>(&text)
        .map_err(|error| format!("the request: {error}"))
        .and_then(|request| match request {
            Request::Send {
                library,
                sound,
                group,
                tuning,
                prime_limit,
                events,
            } => send(&library, &sound, group, tuning, prime_limit, &events),
            Request::Read { group, blocks } => read(group, &blocks),
        });
    match outcome {
        Ok(document) => println!("{document}"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
