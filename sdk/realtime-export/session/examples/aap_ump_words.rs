// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! Prints, as JSON, what the session crate selects for one installed AAP
//! (Audio Plugins For Android) plug-in and the UMP (Universal MIDI Packet)
//! words its `UmpOutput` produces for a list of note events.
//!
//! It reads one JSON document from standard input:
//!
//! ```json
//! {"profiles": "<folder of receiver profiles>", "group": 0,
//!  "plugin": {"package": "...", "plugin_id": "...", "version_name": "...", "version_code": 60, "has_midi2_port": true},
//!  "events": [{"op": "setup"},
//!             {"op": "note_start", "voice": 1, "key_number": 69, "cents": 31.0, "strength": 0.8},
//!             {"op": "pitch_change", "voice": 1, "cents": 40.0},
//!             {"op": "note_end", "voice": 1},
//!             {"op": "reset"}]}
//! ```
//!
//! and writes the selection and, for each event in order, its packets or the
//! reason it was refused. When the selection is MeloPresto Support
//! (`select_hosted_plugin_route`), the route's kind is `melopresto_support`
//! and every event is refused: MeloPresto Support sends lattice positions,
//! not key numbers and offsets, and its words come from the example program
//! `melo_support_words`. The end-to-end check beside the AAP measuring tool
//! (`sdk/conformance/realtime-export/android-aap/run_part2_e2e.py`) feeds
//! exactly these words to the real plug-ins, so that check builds no
//! message of its own.
//!
//! Run from `Libraries/melo`: `cargo run -p melo-realtime-session --example aap_ump_words < request.json`

use std::io::Read;

use melo_realtime_session::{
    aap_plugin_endpoint, load_receiver_profiles, select_hosted_plugin_route, HostedPluginReport, HostedPluginRoute,
    RealtimeProjectorRoute, UmpOutput, UmpOutputPacket,
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    profiles: String,
    group: u8,
    plugin: Plugin,
    events: Vec<Event>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plugin {
    package: String,
    plugin_id: String,
    version_name: String,
    version_code: u64,
    has_midi2_port: bool,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Setup,
    NoteStart { voice: u64, key_number: i16, cents: f64, strength: f32 },
    PitchChange { voice: u64, cents: f64 },
    NoteEnd { voice: u64 },
    Reset,
}

fn packets(packets: &[UmpOutputPacket]) -> Value {
    packets
        .iter()
        .map(|packet| json!({"words": packet.words, "after_note_on": packet.after_note_on}))
        .collect()
}

fn run(text: &str) -> Result<Value, String> {
    let request: Request = serde_json::from_str(text).map_err(|error| format!("the request: {error}"))?;
    let profiles = load_receiver_profiles(std::path::Path::new(&request.profiles))?;
    let plugin = &request.plugin;
    let endpoint = aap_plugin_endpoint(&plugin.package, &plugin.plugin_id, &plugin.version_name, plugin.version_code);
    let hosted = match select_hosted_plugin_route(
        &endpoint.stable_id,
        &endpoint.firmware,
        HostedPluginReport::aap(plugin.has_midi2_port),
        &profiles,
        "aap-ump-words",
    )? {
        HostedPluginRoute::Projected(hosted) => hosted,
        HostedPluginRoute::MeloPrestoSupport(native) => {
            let refused = "MeloPresto Support sends lattice positions; its words come from melo_support_words";
            let events: Vec<Value> = request
                .events
                .iter()
                .map(|event| {
                    let op = match event {
                        Event::Setup => "setup",
                        Event::NoteStart { .. } => "note_start",
                        Event::PitchChange { .. } => "pitch_change",
                        Event::NoteEnd { .. } => "note_end",
                        Event::Reset => "reset",
                    };
                    json!({"op": op, "packets": [], "refused": refused})
                })
                .collect();
            return Ok(json!({
                "endpoint": {"stable_id": endpoint.stable_id, "firmware": endpoint.firmware, "route": endpoint.route},
                "profile": native.selection.mode.selected_profile,
                "mode": format!("{:?}", native.selection.mode.name),
                "reason": native.selection.mode.reason,
                "confidence": format!("{:?}", native.selection.mode.confidence),
                "setup_required": native.selection.report.setup.required,
                "route": {"kind": "melopresto_support", "transport": format!("{:?}", native.transport)},
                "note_identity": "lattice_position",
                "note_transport": format!("{:?}", native.transport),
                "group": request.group,
                "held_notes_at_end": 0,
                "events": events,
            }));
        }
    };
    let route = match hosted.policy.route {
        RealtimeProjectorRoute::Mpe(policy) => json!({
            "kind": "mpe",
            "pitch_bend_range_cents": policy.pitch_bend_range_cents(),
            "enable": format!("{:?}", policy.enable()),
            "pitch_bend_follows_note_on": policy.pitch_bend_follows_note_on(),
            "pitch_bend_range_settable": policy.pitch_bend_range_settable(),
        }),
        RealtimeProjectorRoute::KeyNumberOnly => json!({"kind": "key_number_only"}),
        other => json!({"kind": format!("{other:?}")}),
    };
    let mut output = UmpOutput::new(hosted.policy, request.group)?;
    let events: Vec<Value> = request
        .events
        .iter()
        .map(|event| {
            let (op, produced) = match *event {
                Event::Setup => ("setup", output.setup()),
                Event::NoteStart { voice, key_number, cents, strength } => {
                    ("note_start", output.note_start(voice, key_number, cents, strength))
                }
                Event::PitchChange { voice, cents } => ("pitch_change", output.pitch_change(voice, cents)),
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
        "endpoint": {"stable_id": endpoint.stable_id, "firmware": endpoint.firmware, "route": endpoint.route},
        "profile": hosted.selection.mode.selected_profile,
        "mode": format!("{:?}", hosted.selection.mode.name),
        "reason": hosted.selection.mode.reason,
        "confidence": format!("{:?}", hosted.selection.mode.confidence),
        "setup_required": hosted.selection.report.setup.required,
        "route": route,
        "note_identity": format!("{:?}", hosted.policy.identity),
        "note_transport": format!("{:?}", hosted.note_transport),
        "group": request.group,
        "held_notes_at_end": output.held_note_count(),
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
