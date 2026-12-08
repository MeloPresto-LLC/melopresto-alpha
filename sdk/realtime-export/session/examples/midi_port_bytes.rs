// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Prints, as JSON, what the session crate selects for a MIDI port and the
//! MIDI 1.0 bytes its `MidiPortOutput` forms for a list of note events: the
//! same selection and the same output that MeloPresto Jammer's MIDI port
//! destination uses (`engine/src/midi_port.rs`).
//!
//! It reads one JSON document from standard input:
//!
//! ```json
//! {"profiles": "<folder of receiver profiles>",
//!  "port": {"name": "Android USB Peripheral Port", "version": "", "route": "usb"},
//!  "transport": "MIDI1_BYTES",
//!  "receiver": null,
//!  "events": [{"op": "setup"},
//!             {"op": "note_start", "voice": 1, "frequency_hz": 293.66, "strength": 0.9},
//!             {"op": "note_end", "voice": 1}]}
//! ```
//!
//! `receiver` is what the jammist states, as the app stores it (a
//! `ReceiverStatement` in JSON), or null for nothing stated. It writes the
//! selection and, for each event in order, its packets (bytes, and whether a
//! packet must follow the Note On of the same note) or the reason it was
//! refused. The USB check beside the AAP measuring tool
//! (`sdk/conformance/realtime-export/android-aap/usb_midi_check.py`) compares
//! the bytes a phone sent with these, so that check forms no message of its own.
//!
//! Run from `Libraries/melo`: `cargo run -p melo-realtime-session --example midi_port_bytes < request.json`

use std::io::Read;

use melo_realtime_session::{
    load_receiver_profiles, select_midi_port_for_receiver, EndpointIdentity, MidiPortOutput, MidiPortPacket, MidiPortReport,
    ReceiverStatement,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    profiles: String,
    port: Port,
    transport: String,
    receiver: Option<ReceiverStatement>,
    events: Vec<Event>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Port {
    name: String,
    version: String,
    route: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Setup,
    NoteStart { voice: u64, frequency_hz: f64, strength: f32 },
    NoteEnd { voice: u64 },
    Reset,
}

fn packets(packets: &[MidiPortPacket]) -> Value {
    packets.iter().map(|packet| json!({"bytes": packet.bytes, "after_note_on": packet.after_note_on})).collect()
}

fn run(text: &str) -> Result<Value, String> {
    let request: Request = serde_json::from_str(text).map_err(|error| format!("the request: {error}"))?;
    let profiles = load_receiver_profiles(std::path::Path::new(&request.profiles))?;
    let report = match request.transport.as_str() {
        "MIDI1_BYTES" => MidiPortReport::midi1_bytes(),
        "UMP" => MidiPortReport::universal_midi_packets(),
        other => return Err(format!("unknown MIDI transport {other}")),
    };
    let statement = request.receiver.unwrap_or(ReceiverStatement::Nothing);
    let endpoint = EndpointIdentity::new(&request.port.name, &request.port.version, &request.port.route);
    let selected = select_midi_port_for_receiver(endpoint, report, &statement, &profiles, "midi-port-bytes")?;
    let policy = selected.policy.ok_or("no MIDI 1.0 route for this port")?;
    let mut output = MidiPortOutput::new(policy);
    let events: Vec<Value> = request
        .events
        .iter()
        .map(|event| {
            let (op, produced) = match *event {
                Event::Setup => ("setup", output.setup()),
                Event::NoteStart { voice, frequency_hz, strength } => {
                    ("note_start", output.note_start_at_frequency(voice, frequency_hz, strength))
                }
                Event::NoteEnd { voice } => ("note_end", output.note_end(voice)),
                Event::Reset => ("reset", Ok(output.reset())),
            };
            match produced {
                Ok(produced) => json!({"op": op, "packets": packets(&produced), "refused": null}),
                Err(reason) => json!({"op": op, "packets": [], "refused": reason}),
            }
        })
        .collect();
    Ok(json!({
        "receiver": statement,
        "profile": selected.selection.mode.selected_profile,
        "mode": format!("{:?}", selected.selection.mode.name),
        "reason": selected.selection.mode.reason,
        "events": events,
    }))
}

fn main() {
    let mut text = String::new();
    if let Err(error) = std::io::stdin().read_to_string(&mut text) {
        eprintln!("standard input: {error}");
        std::process::exit(2);
    }
    match run(&text) {
        Ok(document) => println!("{document}"),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
