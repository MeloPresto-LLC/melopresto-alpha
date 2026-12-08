// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! UniFFI bindings over `melo-api`.
//!
//! This crate is intentionally thin: it exposes binding-safe `melo-api` calls
//! and delegates theory, geometry, labels, hit testing, and DTf0 lookup to
//! `melo-api` (`KERN-008`).

#![allow(non_snake_case)]

use std::sync::{Arc, Mutex};

/// A refusal. `code` is the `melo-api` code text (for example
/// `layout.pane.out_of_range`), `fields_json` its fields as one JSON object
/// and `text` its message for logs. A refusal written by this binding itself
/// (a lock that cannot be taken, JSON this binding cannot read or write) has
/// an empty `code` and the fields `{}`. The field is named `text`, not
/// `message`, because UniFFI's Kotlin exception already has a `message`.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum MeloApiError {
    #[error("{text}")]
    Api {
        code: String,
        fields_json: String,
        text: String,
    },
}

impl From<String> for MeloApiError {
    fn from(text: String) -> Self {
        Self::Api {
            code: String::new(),
            fields_json: "{}".to_string(),
            text,
        }
    }
}

impl From<melo_api::ApiError> for MeloApiError {
    fn from(error: melo_api::ApiError) -> Self {
        Self::Api {
            code: error.code_text().to_string(),
            fields_json: error.fields_json(),
            text: error.message().to_string(),
        }
    }
}

#[uniffi::export]
pub fn note_label_pack_ids_json() -> Result<String, MeloApiError> {
    serde_json::to_string(&melo_api::note_label_pack_ids()).map_err(|e| e.to_string().into())
}

#[uniffi::export]
pub fn note_class_display_label(nGen: i32, pack_id: String) -> Result<String, MeloApiError> {
    melo_api::note_class_display_label(nGen, &pack_id).map_err(Into::into)
}

#[uniffi::export]
pub fn note_name_display_label(
    nPer: i32,
    nGen: i32,
    pack_id: String,
) -> Result<String, MeloApiError> {
    melo_api::note_name_display_label(nPer, nGen, &pack_id).map_err(Into::into)
}

#[uniffi::export]
pub fn is_diatonic(nGen: i32) -> bool {
    melo_api::is_diatonic(nGen)
}

#[uniffi::export]
pub fn octave_number(nPer: i32, nGen: i32) -> Result<i32, MeloApiError> {
    melo_api::octave_number(nPer, nGen).map_err(Into::into)
}

#[uniffi::export]
/// The 2032 note number at lattice position `(nPer, nGen)`, or `null` when the
/// 2032 note table holds no note there (a coordinate outside 16 bits names
/// no note).
pub fn dtf0_note_for_period_generator(nPer: i32, nGen: i32) -> Option<u16> {
    match (i16::try_from(nPer), i16::try_from(nGen)) {
        (Ok(nPer), Ok(nGen)) => melo_api::dtf0_note_for_period_generator(nPer, nGen),
        _ => None,
    }
}

#[derive(uniffi::Object)]
pub struct RealtimePlatformSessionBridge {
    inner: Mutex<melo_api::RealtimePlatformSession>,
}

#[uniffi::export]
impl RealtimePlatformSessionBridge {
    #[uniffi::constructor]
    pub fn new(max_voices: u32, queue_capacity: u32) -> Result<Arc<Self>, MeloApiError> {
        let max_voices = usize::try_from(max_voices).map_err(|error| error.to_string())?;
        let queue_capacity = usize::try_from(queue_capacity).map_err(|error| error.to_string())?;
        let inner = melo_api::RealtimePlatformSession::new(max_voices, queue_capacity)?;
        Ok(Arc::new(Self {
            inner: Mutex::new(inner),
        }))
    }

    pub fn connect(&self, route: String, mode: String) -> Result<(), MeloApiError> {
        let mode = parse_output_mode(&mode)?;
        self.with_session(|session| session.connect(route, mode))
    }

    pub fn request_route(&self, route: String, mode: String) -> Result<bool, MeloApiError> {
        let mode = parse_output_mode(&mode)?;
        self.with_session(|session| session.request_route(route, mode))
    }

    pub fn start_voice(
        &self,
        voice_id: u64,
        note_on_packets_json: String,
        note_off_packets_json: String,
    ) -> Result<(), MeloApiError> {
        let note_on_packets = parse_packet_groups(&note_on_packets_json)?;
        let note_off_packets = parse_packet_groups(&note_off_packets_json)?;
        self.with_session(|session| {
            session.start_voice(melo_api::PreparedPlatformVoice {
                voice_id,
                note_on_packets,
                note_off_packets,
            })
        })
    }

    pub fn end_voice(&self, voice_id: u64) -> Result<(), MeloApiError> {
        self.with_session(|session| session.end_voice(voice_id))
    }

    pub fn update_expression(&self, packets_json: String) -> Result<(), MeloApiError> {
        let packets = parse_packet_groups(&packets_json)?;
        self.with_session(|session| session.update_expression(packets))
    }

    pub fn take_next_json(&self) -> Result<Option<String>, MeloApiError> {
        let mut session = self.inner.lock().map_err(|_| MeloApiError::from("platform session lock poisoned".to_string()))?;
        session
            .take_next()
            .map(|dispatch| {
                serde_json::to_string(&dispatch).map_err(|error| error.to_string().into())
            })
            .transpose()
    }

    pub fn reset_json(&self) -> Result<String, MeloApiError> {
        let releases = self.with_session(|session| session.reset())?;
        serde_json::to_string(&releases).map_err(|error| error.to_string().into())
    }

    pub fn disconnect(&self) -> Result<(), MeloApiError> {
        let mut session = self.inner.lock().map_err(|_| MeloApiError::from("platform session lock poisoned".to_string()))?;
        session.disconnect();
        Ok(())
    }
}

impl RealtimePlatformSessionBridge {
    fn with_session<T>(
        &self,
        operation: impl FnOnce(
            &mut melo_api::RealtimePlatformSession,
        ) -> Result<T, melo_api::ApiError>,
    ) -> Result<T, MeloApiError> {
        let mut session = self.inner.lock().map_err(|_| MeloApiError::from("platform session lock poisoned".to_string()))?;
        operation(&mut session).map_err(Into::into)
    }
}

fn parse_packet_groups(json: &str) -> Result<Vec<Vec<u8>>, MeloApiError> {
    serde_json::from_str(json).map_err(|error| error.to_string().into())
}

fn parse_output_mode(
    value: &str,
) -> Result<melo_api::OutputModeName, MeloApiError> {
    match value {
        "native_midi2" => Ok(melo_api::OutputModeName::NativeMidi2),
        "legacy_midi2" => Ok(melo_api::OutputModeName::LegacyMidi2),
        "legacy_midi1_mpe" => Ok(melo_api::OutputModeName::LegacyMidi1Mpe),
        "legacy_midi1_mts" => Ok(melo_api::OutputModeName::LegacyMidi1Mts),
        "legacy_midi1_basic" => Ok(melo_api::OutputModeName::LegacyMidi1Basic),
        "native_osc" => Ok(melo_api::OutputModeName::NativeOsc),
        "legacy_osc_mapped" => Ok(melo_api::OutputModeName::LegacyOscMapped),
        _ => Err(MeloApiError::from("unknown output mode".to_string())),
    }
}

uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kernel_refusal_crosses_the_binding_with_its_code_fields_and_message() {
        let MeloApiError::Api { code, fields_json, text } =
            whobawi_pane_layout_json(f64::NAN, 700.0, 4.0, 18.0, false, 0, 0).unwrap_err();
        assert_eq!(code, "layout.pane.not_finite");
        assert_eq!(fields_json, r#"{"name":"width"}"#);
        assert_eq!(text, "Invalid instrument dimensions or finger calibration");
        let MeloApiError::Api { code, fields_json, .. } = MeloApiError::from("platform session lock poisoned".to_string());
        assert_eq!((code.as_str(), fields_json.as_str()), ("", "{}"));
    }
    #[test]
    fn layout_hits_and_labels_cross_the_binding_through_api() {
        let defaults: serde_json::Value =
            serde_json::from_str(&universal_defaults_json()).expect("universal defaults value");
        assert_eq!(defaults["fingertip_width_mm"], 18.0);
        let pane_json = whobawi_pane_layout_json(558.0, 314.0, 160.0 / 25.4, 18.0, false, 0, 0)
            .expect("pane json");
        let layout: serde_json::Value = serde_json::from_str(&pane_json).expect("layout value");
        assert!(!layout["cells"].as_array().expect("cells").is_empty());
        let hits_json = whobawi_touch_hits_json(pane_json, 279.0, 157.0).expect("hits json");
        let hits: serde_json::Value = serde_json::from_str(&hits_json).expect("hits value");
        assert_eq!(hits.as_array().expect("hits array").len(), 1);
        assert_eq!(
            note_class_display_label(0, "melo-canonical-solfa".to_string()).expect("label"),
            "Re"
        );
        assert!(is_diatonic(0));
        assert_eq!(octave_number(-1, 0).expect("in-scope octave"), -1);
        assert_eq!(dtf0_note_for_period_generator(-1, 0), Some(50));
        assert_eq!(dtf0_note_for_period_generator(i32::MAX, 0), None);
    }

    #[test]
    fn the_view_anchors_for_notes_cross_the_binding_through_api() {
        for (mirrored, notes) in [(false, "[]"), (true, r#"[{"nPer":0,"nGen":0},{"nPer":-1,"nGen":3}]"#)] {
            assert_eq!(
                whobawi_pane_view_anchors_for_notes_json(558.0, 314.0, 160.0 / 25.4, 18.0, mirrored, notes.to_string())
                    .expect("anchors json"),
                melo_api::whobawi_pane_view_anchors_for_notes_json(558.0, 314.0, 160.0 / 25.4, 18.0, mirrored, notes)
                    .expect("anchors json")
            );
        }
        let MeloApiError::Api { code, .. } =
            whobawi_pane_view_anchors_for_notes_json(558.0, 314.0, 160.0 / 25.4, 18.0, false, "{".to_string())
                .unwrap_err();
        assert_eq!(code, "layout.pane_notes.unreadable");
    }

    #[test]
    fn octave_number_survives_extreme_coordinates() {
        // Mobile callers can pass any i32; extreme coordinates must surface
        // as an error, never a wrap or panic (adversarial review 2026-08-25,
        // octave-overflow family).
        assert!(octave_number(0, i32::MAX).is_err());
        assert!(octave_number(i32::MIN, -2).is_err());
    }
}

#[uniffi::export]
pub fn whobawi_pane_layout_json(
    width: f64,
    height: f64,
    px_per_mm: f64,
    finger_width_mm: f64,
    mirrored: bool,
    anchor_n_gen:i32,
    anchor_octave:i32,
) -> Result<String, MeloApiError> {
    melo_api::whobawi_pane_layout_json(width, height, px_per_mm, finger_width_mm, mirrored,anchor_n_gen,anchor_octave)
        .map_err(Into::into)
}

#[uniffi::export]
pub fn whobawi_pane_view_anchors_for_notes_json(
    width: f64,
    height: f64,
    px_per_mm: f64,
    finger_width_mm: f64,
    mirrored: bool,
    notes_json: String,
) -> Result<String, MeloApiError> {
    melo_api::whobawi_pane_view_anchors_for_notes_json(width, height, px_per_mm, finger_width_mm, mirrored, &notes_json)
        .map_err(Into::into)
}

#[uniffi::export]
pub fn universal_defaults_json() -> String {
    melo_api::universal_defaults_json()
}

#[uniffi::export]
pub fn whobawi_touch_hits_json(
    layout_json: String,
    x: f64,
    y: f64,
) -> Result<String, MeloApiError> {
    melo_api::whobawi_touch_hits_json(&layout_json, x, y).map_err(Into::into)
}

#[uniffi::export]
pub fn song_validate_json(input: String) -> Result<String, MeloApiError> {
    melo_api::song_validate_json(&input).map_err(Into::into)
}

#[uniffi::export]
pub fn song_state_snapshot_json(input: String, index: u32) -> Result<String, MeloApiError> {
    melo_api::song_state_snapshot_json(&input, index as usize).map_err(Into::into)
}

#[derive(uniffi::Object)]
pub struct NativeMidiPort {
    inner: std::sync::Mutex<melo_api::NativeMidi2Port>,
}
#[uniffi::export]
impl NativeMidiPort {
    #[uniffi::constructor]
    pub fn new(
        organization: Option<u16>,
        development: bool,
        device: u8,
        group: u8,
        pitch_bend_range: u8,
    ) -> Result<Self, MeloApiError> {
        Ok(Self {
            inner: std::sync::Mutex::new(melo_api::NativeMidi2Port::new(
                organization,
                development,
                device,
                group,
                pitch_bend_range,
            )?),
        })
    }
    pub fn voice_capacity(&self)->Result<u32,MeloApiError> {
        Ok(self.inner.lock().map_err(|_|"MIDI port lock poisoned".to_string())?.voice_capacity())
    }
    pub fn prepare_snapshot(&self, snapshot_json: String) -> Result<Vec<u8>, MeloApiError> {
        let snapshot = serde_json::from_str(&snapshot_json).map_err(|e| e.to_string())?;
        self.inner
            .lock()
            .map_err(|_| "MIDI port lock poisoned".to_string())?
            .prepare(snapshot)
            .map(|p| p.concat())
            .map_err(Into::into)
    }
    pub fn encode_event(&self, event_json: String) -> Result<Vec<u8>, MeloApiError> {
        let event = serde_json::from_str(&event_json).map_err(|e| e.to_string())?;
        self.inner
            .lock()
            .map_err(|_| "MIDI port lock poisoned".to_string())?
            .encode(event)
            .map(|p| p.concat())
            .map_err(Into::into)
    }
    pub fn update_snapshot(&self,snapshot_json:String)->Result<Vec<u8>,MeloApiError> {
        let snapshot=serde_json::from_str(&snapshot_json).map_err(|e|e.to_string())?;
        self.inner.lock().map_err(|_|"MIDI port lock poisoned".to_string())?.update(snapshot).map(|p|p.concat()).map_err(Into::into)
    }
    // The events of `bytes` as a JSON (JavaScript Object Notation) list:
    // `note_on`, `note_off` and `tuning`, whose `snapshot` is the whole
    // stated state at that tuning. Expression events are not listed: the
    // Kotlin dispatch (`JsonPerformanceNative.receiveEvents`) refuses an
    // unknown kind. A line comment keeps the generated Kotlin unchanged.
    pub fn receive_ump(&self, bytes: Vec<u8>) -> Result<String, MeloApiError> {
        let mut port = self
            .inner
            .lock()
            .map_err(|_| "MIDI port lock poisoned".to_string())?;
        let mut events = vec![melo_api::NativeMidiEventDto::NoteOff { voice: 0 }; bytes.len() / 8];
        let count = port.receive(&bytes, &mut events).map_err(melo_api::ApiError::from)?;
        let mut listed = Vec::with_capacity(count);
        for event in &events[..count] {
            match event {
                melo_api::NativeMidiEventDto::Tuning { state_revision, effective_sequence, tuning } => {
                    let mut snapshot = port.snapshot().ok_or_else(|| "Missing prepared state".to_string())?.clone();
                    snapshot.revision = *state_revision;
                    snapshot.effective_sequence = *effective_sequence;
                    snapshot.tuning = *tuning;
                    let snapshot = serde_json::to_string(&snapshot).map_err(|e| e.to_string())?;
                    listed.push(format!(r#"{{"kind":"tuning","state_revision":{state_revision},"snapshot":{snapshot}}}"#));
                }
                melo_api::NativeMidiEventDto::Expression { .. } => {}
                event => listed.push(serde_json::to_string(event).map_err(|e| e.to_string())?),
            }
        }
        Ok(format!("[{}]", listed.join(",")))
    }
}
#[uniffi::export]
pub fn captured_realtime_snapshot(prior:String,tuning:String,revision:u64,effective_sequence:u64)->Result<String,MeloApiError> {
    let prior=serde_json::from_str(&prior).map_err(|e|e.to_string())?;
    let tuning=serde_json::from_str(&tuning).map_err(|e|e.to_string())?;
    let snapshot=melo_api::captured_realtime_snapshot(prior,tuning,revision,effective_sequence)?;
    serde_json::to_string(&snapshot).map_err(|e|e.to_string().into())
}
#[uniffi::export]
pub fn session_sysex8_encode(payload: Vec<u8>, group: u8, stream: u8) -> Result<Vec<u8>, MeloApiError> {
    melo_api::sysex8_encode_bytes(&payload, group, stream)
        .map(|packets| packets.concat())
        .map_err(Into::into)
}
#[derive(uniffi::Object)]
pub struct SessionSysex8Decoder {
    inner: std::sync::Mutex<melo_api::MidiSysex8Decoder>,
}
#[uniffi::export]
impl SessionSysex8Decoder {
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(Default::default()),
        }
    }
    pub fn receive(&self, bytes: Vec<u8>) -> Result<Vec<Vec<u8>>, MeloApiError> {
        self.inner
            .lock()
            .map_err(|_| "Session decoder lock poisoned".to_string())?
            .receive(&bytes)
            .map_err(Into::into)
    }
    pub fn reset(&self) -> Result<(), MeloApiError> {
        self.inner
            .lock()
            .map_err(|_| "Session decoder lock poisoned".to_string())?
            .reset();
        Ok(())
    }
}

#[derive(uniffi::Object)]
pub struct MidiCiNegotiation {
    inner: std::sync::Mutex<melo_api::NativeMidiCi>,
}
#[uniffi::export]
impl MidiCiNegotiation {
    #[uniffi::constructor]
    pub fn development(muid: u32, initiator: bool) -> Result<Self, MeloApiError> {
        Ok(Self {
            inner: std::sync::Mutex::new(melo_api::NativeMidiCi::development(muid, initiator)?),
        })
    }
    pub fn begin(&self) -> Result<Vec<u8>, MeloApiError> {
        self.inner
            .lock()
            .map_err(|_| "MIDI-CI lock poisoned".to_string())?
            .begin()
            .map_err(Into::into)
    }
    pub fn receive_json(&self, bytes: Vec<u8>) -> Result<String, MeloApiError> {
        let result = self
            .inner
            .lock()
            .map_err(|_| "MIDI-CI lock poisoned".to_string())?
            .receive(&bytes)?;
        serde_json::to_string(&result).map_err(|e| e.to_string().into())
    }
    pub fn send_definition_json(&self, definition_json: String) -> Result<Vec<u8>, MeloApiError> {
        let definition = serde_json::from_str(&definition_json).map_err(|e| e.to_string())?;
        self.inner
            .lock()
            .map_err(|_| "MIDI-CI lock poisoned".to_string())?
            .send_definition(definition)
            .map_err(Into::into)
    }
    pub fn verify_prepared_json(&self, requested:String,actual:String)->Result<(),MeloApiError> {
        let requested=serde_json::from_str(&requested).map_err(|e|e.to_string())?;
        let actual=serde_json::from_str(&actual).map_err(|e|e.to_string())?;
        melo_api::verify_prepared_realtime_snapshot(&requested,&actual).map_err(Into::into)
    }
    pub fn verify_snapshot_json(&self, snapshot_json: String) -> Result<(), MeloApiError> {
        let snapshot = serde_json::from_str(&snapshot_json).map_err(|e| e.to_string())?;
        self.inner
            .lock()
            .map_err(|_| "MIDI-CI lock poisoned".to_string())?
            .verify_snapshot(&snapshot)
            .map_err(Into::into)
    }
}
