// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! One Score-side native MIDI session behind the existing versioned C request.
//! The Network MIDI transport supplies ordering and owns reconnection; a new
//! transport generation must open a new handle before accepting any notes.

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};

use melo_api::{DtSnapshotDto, MidiSysex8Decoder, NativeMidi2Port, NativeMidiCi, NativeMidiEventDto};
use serde_json::{json, Value};

use crate::BridgeError;

const SNAPSHOT_TAG: &[u8] = b"melo-score-snapshot-v1\0";
const READY_TAG: &[u8] = b"melo-score-ready-v1";
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);
static SESSION: OnceLock<Mutex<Option<(u64, Session)>>> = OnceLock::new();

struct Session {
    ci: NativeMidiCi,
    snapshot_decoder: MidiSysex8Decoder,
    port: NativeMidi2Port,
    prepared: bool,
    ready: bool,
    stopped: bool,
}

fn slot() -> &'static Mutex<Option<(u64, Session)>> {
    SESSION.get_or_init(|| Mutex::new(None))
}

fn handle(request: &Value) -> Result<u64, BridgeError> {
    request["handle"].as_u64().filter(|value| *value != 0)
        .ok_or_else(|| BridgeError::from("native Score session needs a nonzero handle"))
}

fn bytes(request: &Value) -> Result<Vec<u8>, BridgeError> {
    let value = request.get("bytes").ok_or_else(|| BridgeError::from("native Score input needs bytes"))?;
    let bytes: Vec<u8> = serde_json::from_value(value.clone())
        .map_err(|_| BridgeError::from("native Score input needs a byte array"))?;
    if bytes.is_empty() || bytes.len() > 256 {
        return Err(BridgeError::from("native Score input must be one Network MIDI UMP command of at most 256 bytes"));
    }
    Ok(bytes)
}

/// The Kernel owns both sides' tuning interpretation. Score supplies the
/// effective staff request at the edit tick; only the three shared musical
/// facts are compared, allowing the native codec's binary32 projection.
pub(super) fn match_staff(request: &Value) -> Result<Value, BridgeError> {
    let snapshot: DtSnapshotDto = serde_json::from_value(request["snapshot"].clone())
        .map_err(|_| BridgeError::from("native Score needs a valid source snapshot"))?;
    melo_api::validate_realtime_snapshot(snapshot.clone())?;
    let state = request["state"].to_string();
    let metrics: Value = serde_json::from_str(&melo_api::melo_staff_state_v1_staff_metrics_json(&state)?)
        .map_err(|_| BridgeError::from("Kernel staff metrics are unreadable"))?;
    let shared = [
        ("period_cents", snapshot.tuning.period_cents),
        ("generator_cents", snapshot.tuning.generator_cents),
        ("reference_frequency_hz", snapshot.tuning.reference_tone_hz),
    ];
    for (name, source) in shared {
        let staff = metrics[name].as_f64().ok_or_else(|| BridgeError::from("Kernel staff metric is missing"))?;
        if source != staff && source != (staff as f32) as f64 {
            return Err(BridgeError::from(format!("native Score source and staff differ at {name}")));
        }
    }
    Ok(json!(true))
}

pub(super) fn open(request: &Value) -> Result<Value, BridgeError> {
    let muid = request["muid"].as_u64().and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| BridgeError::from("native Score session needs a valid MIDI-CI identifier"))?;
    let session = Session {
        ci: NativeMidiCi::development(muid, false)?,
        snapshot_decoder: MidiSysex8Decoder::default(),
        port: NativeMidi2Port::new(None, true, 0x7f, 0, 96)?,
        prepared: false,
        ready: false,
        stopped: false,
    };
    let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    *slot().lock().map_err(|_| BridgeError::from("native Score session lock failed"))? = Some((id, session));
    Ok(json!({ "handle": id }))
}

pub(super) fn close(request: &Value) -> Result<Value, BridgeError> {
    let id = handle(request)?;
    let mut guard = slot().lock().map_err(|_| BridgeError::from("native Score session lock failed"))?;
    if guard.as_ref().is_some_and(|(current, _)| *current == id) {
        *guard = None;
    }
    Ok(json!(true))
}

pub(super) fn receive(request: &Value) -> Result<Value, BridgeError> {
    let id = handle(request)?;
    let input = bytes(request)?;
    let mut guard = slot().lock().map_err(|_| BridgeError::from("native Score session lock failed"))?;
    let (current, session) = guard.as_mut().ok_or_else(|| BridgeError::from("native Score session is closed"))?;
    if *current != id || session.stopped {
        return Err(BridgeError::from("native Score session is stale or stopped"));
    }
    let result = session.ingest(&input);
    if result.is_err() {
        session.stopped = true;
    }
    result
}

/// Score confirms its selected staff against the returned snapshot before a
/// ready packet can leave the bridge. This is the final capture gate.
pub(super) fn confirm(request: &Value) -> Result<Value, BridgeError> {
    let id = handle(request)?;
    let mut guard = slot().lock().map_err(|_| BridgeError::from("native Score session lock failed"))?;
    let (current, session) = guard.as_mut().ok_or_else(|| BridgeError::from("native Score session is closed"))?;
    if *current != id || session.stopped || !session.prepared || session.ready {
        return Err(BridgeError::from("native Score session is not awaiting staff confirmation"));
    }
    session.ready = true;
    Ok(json!({ "outgoing": melo_api::sysex8_encode_bytes(READY_TAG, 0, 1)?, "ready": true }))
}

impl Session {
    fn ingest(&mut self, input: &[u8]) -> Result<Value, BridgeError> {
        let mut offset = 0;
        let mut outgoing = Vec::<Vec<u8>>::new();
        let mut events = Vec::<NativeMidiEventDto>::new();
        let mut accepted_snapshot = None::<DtSnapshotDto>;
        while offset < input.len() {
            let kind = input[offset] >> 4;
            let size = match kind { 3 | 4 => 8, 5 => 16, _ => return Err(BridgeError::from("unsupported native Score UMP message type")) };
            if offset + size > input.len() {
                return Err(BridgeError::from("truncated native Score UMP packet"));
            }
            let packet = &input[offset..offset + size];
            match kind {
                3 if !self.prepared => {
                    let reply = self.ci.receive(packet)?;
                    if reply.restart_required {
                        return Err(BridgeError::from("MIDI-CI identifier collision requires a new session"));
                    }
                    outgoing.extend(reply.outgoing);
                }
                3 => return Err(BridgeError::from("native Score definition changed during fixed-state capture")),
                5 if !self.prepared => {
                    for payload in self.snapshot_decoder.receive(packet)? {
                        let json = payload.strip_prefix(SNAPSHOT_TAG)
                            .ok_or_else(|| BridgeError::from("native Score expected its tagged state snapshot"))?;
                        let snapshot: DtSnapshotDto = serde_json::from_slice(json)
                            .map_err(|_| BridgeError::from("native Score state snapshot is malformed"))?;
                        self.ci.verify_snapshot(&snapshot)?;
                        self.port.prepare(snapshot.clone())?;
                        accepted_snapshot = Some(snapshot);
                        self.prepared = true;
                    }
                }
                4 | 5 if self.ready => {
                    let mut received = vec![NativeMidiEventDto::NoteOff { voice: 0 }; packet.len() / 8];
                    let count = self.port.receive(packet, &mut received)
                        .map_err(|error| BridgeError::from(melo_api::ApiError::from(error)))?;
                    received.truncate(count);
                    if received.iter().any(|event| matches!(event, NativeMidiEventDto::Tuning { .. })) {
                        return Err(BridgeError::from("native Score capture stopped at a source tuning change"));
                    }
                    events.extend(received);
                }
                4 => return Err(BridgeError::from("native Score note arrived before state preparation")),
                5 => return Err(BridgeError::from("native Score state packet arrived before staff confirmation")),
                _ => return Err(BridgeError::from("unsupported native Score UMP message type")),
            }
            offset += size;
        }
        Ok(json!({ "outgoing": outgoing, "events": events, "ready": self.ready,
            "snapshot": accepted_snapshot }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use melo_api::{ExportEventDto, ExportEventKindDto, LatticePointDto, SoundingPitchDto};

    fn score_feed(handle: u64, bytes: &[u8]) -> Result<Value, BridgeError> {
        receive(&json!({ "handle": handle, "bytes": bytes }))
    }

    fn negotiate(handle: u64, source: &mut NativeMidiCi, first: Vec<u8>) {
        let mut queue = VecDeque::from([(true, first)]);
        let mut turns = 0;
        while let Some((to_score, stream)) = queue.pop_front() {
            turns += 1;
            assert!(turns < 1000, "MIDI-CI negotiation did not settle");
            for packet in stream.chunks_exact(8) {
                if to_score {
                    let reply = score_feed(handle, packet).unwrap();
                    for response in reply["outgoing"].as_array().unwrap() {
                        queue.push_back((false, serde_json::from_value(response.clone()).unwrap()));
                    }
                } else {
                    let reply = source.receive(packet).unwrap();
                    for response in reply.outgoing {
                        queue.push_back((true, response));
                    }
                }
            }
        }
    }

    #[test]
    fn a_negotiated_snapshot_precedes_exact_note_events_and_close_rejects_stale_voice() {
        let id = open(&json!({ "muid": 0x123456 })).unwrap()["handle"].as_u64().unwrap();
        let mut source = NativeMidiCi::development(0x654321, true).unwrap();
        let mut snapshot: DtSnapshotDto =
            (&melo_api::realtime_export_conformance_snapshot(1, false).unwrap()).into();
        snapshot.effective_sequence = 1;
        let early = score_feed(id, &[0x40, 0, 0, 0, 0, 0, 0, 0]);
        assert!(early.is_err());
        assert!(score_feed(id, &[0x40, 0, 0, 0, 0, 0, 0, 0]).is_err());
        close(&json!({ "handle": id })).unwrap();

        let id = open(&json!({ "muid": 0x123457 })).unwrap()["handle"].as_u64().unwrap();
        let discovery = source.begin().unwrap();
        negotiate(id, &mut source, discovery);
        let definition = source.send_definition(snapshot.definition.clone()).unwrap();
        negotiate(id, &mut source, definition);
        let payload = [SNAPSHOT_TAG, serde_json::to_vec(&snapshot).unwrap().as_slice()].concat();
        let mut prepared = false;
        for packet in melo_api::sysex8_encode_bytes(&payload, 0, 0).unwrap() {
            let reply = score_feed(id, &packet).unwrap();
            prepared = !reply["snapshot"].is_null() || prepared;
        }
        assert!(prepared);
        let premature = melo_api::sysex8_encode_bytes(READY_TAG, 0, 1).unwrap();
        assert!(score_feed(id, &premature[0]).is_err());
        close(&json!({ "handle": id })).unwrap();

        let id = open(&json!({ "muid": 0x123458 })).unwrap()["handle"].as_u64().unwrap();
        let mut source = NativeMidiCi::development(0x654322, true).unwrap();
        let discovery = source.begin().unwrap();
        negotiate(id, &mut source, discovery);
        let definition = source.send_definition(snapshot.definition.clone()).unwrap();
        negotiate(id, &mut source, definition);
        let payload = [SNAPSHOT_TAG, serde_json::to_vec(&snapshot).unwrap().as_slice()].concat();
        for packet in melo_api::sysex8_encode_bytes(&payload, 0, 0).unwrap() {
            score_feed(id, &packet).unwrap();
        }
        assert_eq!(confirm(&json!({ "handle": id })).unwrap()["ready"], true);

        let mut sender = NativeMidi2Port::new(None, true, 0x7f, 0, 96).unwrap();
        sender.prepare(snapshot).unwrap();
        let mut written = Vec::new();
        for (sequence, voice, n_per, n_gen) in [(1, 1, 0, 0), (2, 2, 7, -12)] {
            let event = ExportEventDto {
                sequence, kind: ExportEventKindDto::NoteStart, voice_token: Some(voice),
                lattice: Some(LatticePointDto { nPer: n_per, nGen: n_gen }),
                sounding_pitch: Some(SoundingPitchDto { frequency_hz: 293.66 }),
                strength: Some(0.8), expression: None, snapshot_revision: 1,
            };
            for packet in sender.encode(event).unwrap() {
                let reply = score_feed(id, &packet).unwrap();
                written.extend(reply["events"].as_array().unwrap().iter().cloned());
            }
        }
        assert_eq!(written.len(), 2);
        assert_eq!((written[0]["n_per"].as_i64(), written[0]["n_gen"].as_i64()), (Some(0), Some(0)));
        assert_eq!((written[1]["n_per"].as_i64(), written[1]["n_gen"].as_i64()), (Some(7), Some(-12)));
        let first_voice = written[0]["voice"].as_u64().unwrap();
        let second_voice = written[1]["voice"].as_u64().unwrap();
        assert_ne!(first_voice, second_voice);
        for (sequence, token, expected) in [(3, 1, first_voice), (4, 2, second_voice)] {
            let release = ExportEventDto {
                sequence, kind: ExportEventKindDto::NoteEnd, voice_token: Some(token),
                lattice: None, sounding_pitch: None, strength: None, expression: None, snapshot_revision: 1,
            };
            let mut actual = Vec::new();
            for packet in sender.encode(release).unwrap() {
                let reply = score_feed(id, &packet).unwrap();
                actual.extend(reply["events"].as_array().unwrap().iter().cloned());
            }
            assert_eq!(actual.len(), 1);
            assert_eq!(actual[0]["kind"], "note_off");
            assert_eq!(actual[0]["voice"], expected);
        }
        let carrier_only = score_feed(id, &[0x40, 0, 0, 0, 0, 0, 0, 0]);
        assert!(carrier_only.is_err() || carrier_only.unwrap()["events"].as_array().unwrap().is_empty());
        close(&json!({ "handle": id })).unwrap();
        assert!(score_feed(id, &[0x40, 0, 0, 0, 0, 0, 0, 0]).is_err());
    }
}
