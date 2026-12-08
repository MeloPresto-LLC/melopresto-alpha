// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Typed C interface to the shared projector for MeloPresto Score's hosted
//! synthesizer plug-ins. Declared in `include/melo_realtime_projector.h`.
//!
//! This file decides nothing. `melo_realtime_projector_create` hands the
//! plug-in's name, version and own report to the session crate's one hosted
//! selection and prepares `melo-api`'s projector from the result; it runs off
//! the audio thread and may read profile files. `melo_realtime_projector_project`
//! runs on the audio thread: it writes into storage the caller supplies,
//! allocates nothing, takes no lock (`RT-001`, `RT-003`), and checks the
//! storage's capacity before any voice state changes, so a short buffer never
//! leaves half a note delivered.

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use melo_api::{
    melo_realtime_projector_midi1 as midi1, melo_realtime_projector_prepare,
    melo_realtime_projector_project as project, NoteIdentity, RealtimeProjector,
    RealtimeProjectorError, RealtimeProjectorInput, RealtimeProjectorRecord, RealtimeProjectorRecordKind,
    RealtimeProjectorRoute, REALTIME_PROJECTOR_KEY_TABLE_CHANNELS, REALTIME_PROJECTOR_SETUP_RECORDS,
};
use melo_realtime_session::{load_receiver_profiles, select_hosted_plugin, HostedNoteTransport, HostedPluginReport};

/// Opaque to C.
pub struct MeloRealtimeProjector {
    projector: RealtimeProjector,
    scratch: [RealtimeProjectorRecord; REALTIME_PROJECTOR_SETUP_RECORDS],
}

pub const MELO_PROJECTOR_MODE_VST3_TUNING_EXPRESSION: u32 = 1;
pub const MELO_PROJECTOR_MODE_VST3_NOTE_ON_TUNING: u32 = 2;
pub const MELO_PROJECTOR_MODE_MPE: u32 = 3;
pub const MELO_PROJECTOR_MODE_KEY_NUMBER_ONLY: u32 = 4;
pub const MELO_PROJECTOR_MODE_CLAP_TUNING_EXPRESSION: u32 = 5;
/// A tuning table per MIDI channel, which the host sets as MTS-ESP master
/// (MTS-ESP is ODDSound's shared tuning table); each note goes on the
/// channel of its accidental class.
pub const MELO_PROJECTOR_MODE_KEY_TABLE_PER_ACCIDENTAL_CLASS: u32 = 6;

/// The channels whose tables that mode writes: channel indexes 0 through 4.
pub const MELO_PROJECTOR_KEY_TABLE_CHANNELS: u32 = REALTIME_PROJECTOR_KEY_TABLE_CHANNELS as u32;

pub const MELO_PROJECTOR_FORMAT_VST3: u32 = 1;
pub const MELO_PROJECTOR_FORMAT_CLAP: u32 = 2;

pub const MELO_PROJECTOR_TRANSPORT_NOTE_EVENTS: u32 = 1;
pub const MELO_PROJECTOR_TRANSPORT_MIDI_BYTES: u32 = 2;

pub const MELO_PROJECTOR_IDENTITY_UNKNOWN: u32 = 0;
pub const MELO_PROJECTOR_IDENTITY_NOTE_ID: u32 = 1;
pub const MELO_PROJECTOR_IDENTITY_CHANNEL_AND_KEY: u32 = 2;
pub const MELO_PROJECTOR_IDENTITY_KEY: u32 = 3;

pub const MELO_PROJECTOR_INPUT_SETUP: u32 = 0;
pub const MELO_PROJECTOR_INPUT_NOTE_START: u32 = 1;
pub const MELO_PROJECTOR_INPUT_NOTE_END: u32 = 2;
pub const MELO_PROJECTOR_INPUT_PITCH_CHANGE: u32 = 3;
pub const MELO_PROJECTOR_INPUT_RESET: u32 = 4;

pub const MELO_PROJECTOR_RECORD_NOTE_ON: u32 = 1;
pub const MELO_PROJECTOR_RECORD_NOTE_OFF: u32 = 2;
pub const MELO_PROJECTOR_RECORD_TUNING_EXPRESSION: u32 = 3;
pub const MELO_PROJECTOR_RECORD_MIDI_CONTROLLER_WRITE: u32 = 4;
pub const MELO_PROJECTOR_RECORD_KEY_TABLE_WRITE: u32 = 5;

pub const MELO_PROJECTOR_OK: i32 = 0;
pub const MELO_PROJECTOR_OUTPUT_TOO_SMALL: i32 = 1;
pub const MELO_PROJECTOR_VOICE_TOKEN_INVALID: i32 = 2;
pub const MELO_PROJECTOR_VOICE_ALREADY_SOUNDING: i32 = 3;
pub const MELO_PROJECTOR_VOICE_UNKNOWN: i32 = 4;
pub const MELO_PROJECTOR_VOICE_CAPACITY_EXHAUSTED: i32 = 5;
pub const MELO_PROJECTOR_KEY_NUMBER_OUT_OF_RANGE: i32 = 6;
pub const MELO_PROJECTOR_CENTS_OUT_OF_RANGE: i32 = 7;
pub const MELO_PROJECTOR_STRENGTH_OUT_OF_RANGE: i32 = 8;
pub const MELO_PROJECTOR_HELD_NOTE_PITCH_CHANGE_UNSUPPORTED: i32 = 9;
pub const MELO_PROJECTOR_INVALID_ARGUMENT: i32 = 10;
pub const MELO_PROJECTOR_PANIC: i32 = 11;
pub const MELO_PROJECTOR_ACCIDENTAL_CLASS_UNKNOWN: i32 = 12;
pub const MELO_PROJECTOR_KEY_TABLE_ENTRY_IN_USE: i32 = 13;

/// The most records one setup can produce; the capacity a caller needs.
pub const MELO_PROJECTOR_SETUP_RECORDS: u32 = REALTIME_PROJECTOR_SETUP_RECORDS as u32;

pub const MELO_PROJECTOR_PROFILE_ID_CAPACITY: usize = 64;

/// What the host observed about the plug-in it loaded. Fields of the other
/// format are zero.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MeloProjectorPluginReport {
    pub format: u32,
    /// VST3: the plug-in lists the tuning note expression.
    pub vst3_lists_tuning_expression: u32,
    /// VST3: the plug-in maps a parameter to MIDI pitch bend on the first
    /// member channel (`IMidiMapping`).
    pub vst3_maps_midi_pitch_bend: u32,
    /// CLAP: the note port takes CLAP note events.
    pub clap_takes_note_events: u32,
    /// CLAP: the note port takes MIDI 1.0 bytes.
    pub clap_takes_midi_bytes: u32,
    /// Either format: the host could register as MTS-ESP master now.
    pub mts_esp_master_available: u32,
}

/// What was selected for the plug-in, for the host to show and to act on.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MeloProjectorPlan {
    pub mode: u32,
    pub note_identity: u32,
    /// How the host hands the records to the plug-in.
    pub note_transport: u32,
    /// The matching profile's id, NUL-terminated; empty when none matched.
    pub profile_id: [c_char; MELO_PROJECTOR_PROFILE_ID_CAPACITY],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MeloProjectorInput {
    pub kind: u32,
    /// The MIDI 1.0 key number, 0 through 127.
    pub key_number: i32,
    /// The note's token: not zero, and unique among sounding notes.
    pub voice: u64,
    /// The note's offset from that key's 12-TET pitch.
    pub cents: f64,
    /// 0 through 1.
    pub strength: f32,
    /// Not zero: `generators_from_re` states the note's generators from Re.
    pub has_generators_from_re: u16,
    /// A note start's generators from Re (`nGen`), from the Kernel. The
    /// key-table mode reads the note's accidental class from them.
    pub generators_from_re: i16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MeloProjectorRecord {
    pub value: f64,
    pub kind: u32,
    /// Not zero: deliver one sample after the note-on of the same event.
    pub after_note_on: u32,
    pub note_id: i32,
    pub tuning_cents: f32,
    pub velocity: f32,
    pub channel: i16,
    pub key_number: i16,
    pub controller: i16,
    pub reserved: i16,
}

fn status(error: RealtimeProjectorError) -> i32 {
    match error {
        RealtimeProjectorError::OutputTooSmall { .. } => MELO_PROJECTOR_OUTPUT_TOO_SMALL,
        RealtimeProjectorError::VoiceTokenInvalid => MELO_PROJECTOR_VOICE_TOKEN_INVALID,
        RealtimeProjectorError::VoiceAlreadySounding => MELO_PROJECTOR_VOICE_ALREADY_SOUNDING,
        RealtimeProjectorError::VoiceUnknown => MELO_PROJECTOR_VOICE_UNKNOWN,
        RealtimeProjectorError::VoiceCapacityExhausted => MELO_PROJECTOR_VOICE_CAPACITY_EXHAUSTED,
        RealtimeProjectorError::KeyNumberOutOfRange => MELO_PROJECTOR_KEY_NUMBER_OUT_OF_RANGE,
        RealtimeProjectorError::CentsOutOfRange => MELO_PROJECTOR_CENTS_OUT_OF_RANGE,
        RealtimeProjectorError::StrengthOutOfRange => MELO_PROJECTOR_STRENGTH_OUT_OF_RANGE,
        RealtimeProjectorError::HeldNotePitchChangeUnsupported => MELO_PROJECTOR_HELD_NOTE_PITCH_CHANGE_UNSUPPORTED,
        RealtimeProjectorError::AccidentalClassUnknown => MELO_PROJECTOR_ACCIDENTAL_CLASS_UNKNOWN,
        RealtimeProjectorError::KeyTableEntryInUse => MELO_PROJECTOR_KEY_TABLE_ENTRY_IN_USE,
        RealtimeProjectorError::NotAMidi1Message
        | RealtimeProjectorError::Midi1FieldOutOfRange
        | RealtimeProjectorError::FrequencyOutOfRange => {
            MELO_PROJECTOR_INVALID_ARGUMENT
        }
    }
}

fn write_text(destination: *mut c_char, capacity: usize, text: &str) {
    if destination.is_null() || capacity == 0 {
        return;
    }
    let bytes = text.as_bytes();
    let length = bytes.len().min(capacity - 1);
    for (index, byte) in bytes[..length].iter().enumerate() {
        unsafe { destination.add(index).write(*byte as c_char) };
    }
    unsafe { destination.add(length).write(0) };
}

unsafe fn text<'a>(pointer: *const c_char, what: &str) -> Result<&'a str, String> {
    if pointer.is_null() {
        return Err(format!("{what} is missing"));
    }
    unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .map_err(|_| format!("{what} is not UTF-8"))
}

unsafe fn create(
    profiles_folder: *const c_char,
    plugin_name: *const c_char,
    plugin_version: *const c_char,
    report: *const MeloProjectorPluginReport,
    plan: *mut MeloProjectorPlan,
) -> Result<*mut MeloRealtimeProjector, String> {
    let name = unsafe { text(plugin_name, "the plug-in name") }?;
    let version = unsafe { text(plugin_version, "the plug-in version") }?;
    if report.is_null() {
        return Err("the plug-in report is missing".to_string());
    }
    let report = unsafe { &*report };
    let report = match report.format {
        MELO_PROJECTOR_FORMAT_VST3 => {
            HostedPluginReport::vst3(report.vst3_lists_tuning_expression != 0, report.vst3_maps_midi_pitch_bend != 0)
        }
        MELO_PROJECTOR_FORMAT_CLAP => {
            HostedPluginReport::clap(report.clap_takes_note_events != 0, report.clap_takes_midi_bytes != 0)
        }
        _ => return Err("the plug-in report names no known format".to_string()),
    }
    .with_mts_esp_master(report.mts_esp_master_available != 0);
    let profiles = if profiles_folder.is_null() {
        Vec::new()
    } else {
        load_receiver_profiles(Path::new(unsafe { text(profiles_folder, "the profiles folder") }?))?
    };
    let hosted = select_hosted_plugin(name, version, report, &profiles, "hosted-plug-in")?;
    if !plan.is_null() {
        let mut out = MeloProjectorPlan {
            mode: match hosted.policy.route {
                RealtimeProjectorRoute::Vst3TuningExpression => MELO_PROJECTOR_MODE_VST3_TUNING_EXPRESSION,
                RealtimeProjectorRoute::ClapTuningExpression => MELO_PROJECTOR_MODE_CLAP_TUNING_EXPRESSION,
                RealtimeProjectorRoute::Vst3NoteOnTuning => MELO_PROJECTOR_MODE_VST3_NOTE_ON_TUNING,
                RealtimeProjectorRoute::Mpe(_) => MELO_PROJECTOR_MODE_MPE,
                RealtimeProjectorRoute::KeyNumberOnly => MELO_PROJECTOR_MODE_KEY_NUMBER_ONLY,
                RealtimeProjectorRoute::KeyTablePerAccidentalClass { .. } => {
                    MELO_PROJECTOR_MODE_KEY_TABLE_PER_ACCIDENTAL_CLASS
                }
            },
            note_identity: match hosted.policy.identity {
                NoteIdentity::Unknown => MELO_PROJECTOR_IDENTITY_UNKNOWN,
                NoteIdentity::NoteId => MELO_PROJECTOR_IDENTITY_NOTE_ID,
                NoteIdentity::ChannelAndKey => MELO_PROJECTOR_IDENTITY_CHANNEL_AND_KEY,
                NoteIdentity::Key => MELO_PROJECTOR_IDENTITY_KEY,
            },
            note_transport: match hosted.note_transport {
                HostedNoteTransport::NoteEvents => MELO_PROJECTOR_TRANSPORT_NOTE_EVENTS,
                HostedNoteTransport::MidiBytes => MELO_PROJECTOR_TRANSPORT_MIDI_BYTES,
                // Only an AAP (Audio Plugins For Android) plug-in is sent Universal MIDI Packets, and this
                // interface takes reports of VST3 and CLAP plug-ins alone.
                HostedNoteTransport::UniversalMidiPackets => {
                    return Err("this interface hosts no plug-in that takes Universal MIDI Packets".to_string())
                }
            },
            profile_id: [0; MELO_PROJECTOR_PROFILE_ID_CAPACITY],
        };
        write_text(
            out.profile_id.as_mut_ptr(),
            MELO_PROJECTOR_PROFILE_ID_CAPACITY,
            hosted.selection.mode.selected_profile.as_deref().unwrap_or(""),
        );
        unsafe { plan.write(out) };
    }
    Ok(Box::into_raw(Box::new(MeloRealtimeProjector {
        projector: melo_realtime_projector_prepare(hosted.policy),
        scratch: [RealtimeProjectorRecord::default(); REALTIME_PROJECTOR_SETUP_RECORDS],
    })))
}

/// Select for one hosted plug-in and prepare its projector. Off the audio
/// thread. `profiles_folder` may be null (no profiles). Returns null on
/// failure, with the reason written to `error` as NUL-terminated UTF-8.
///
/// # Safety
/// The three text pointers are null or NUL-terminated; `report` is null or
/// points to a `MeloProjectorPluginReport`; `plan` is null or points to a
/// `MeloProjectorPlan`; `error` is null or has `error_capacity` bytes.
#[no_mangle]
pub unsafe extern "C" fn melo_realtime_projector_create(
    profiles_folder: *const c_char,
    plugin_name: *const c_char,
    plugin_version: *const c_char,
    report: *const MeloProjectorPluginReport,
    plan: *mut MeloProjectorPlan,
    error: *mut c_char,
    error_capacity: u32,
) -> *mut MeloRealtimeProjector {
    let outcome = catch_unwind(AssertUnwindSafe(|| unsafe {
        create(profiles_folder, plugin_name, plugin_version, report, plan)
    }));
    let reason = match outcome {
        Ok(Ok(handle)) => return handle,
        Ok(Err(reason)) => reason,
        Err(_) => "panic contained at the bridge boundary".to_string(),
    };
    write_text(error, error_capacity as usize, &reason);
    std::ptr::null_mut()
}

/// Release a projector. Off the audio thread. Null is a safe no-op.
///
/// # Safety
/// `projector` is null or a pointer `melo_realtime_projector_create`
/// returned, passed exactly once.
#[no_mangle]
pub unsafe extern "C" fn melo_realtime_projector_destroy(projector: *mut MeloRealtimeProjector) {
    if !projector.is_null() {
        drop(unsafe { Box::from_raw(projector) });
    }
}

/// One neutral event becomes ordered records in `out`. Audio thread.
/// `count` receives the number written, or, with
/// `MELO_PROJECTOR_OUTPUT_TOO_SMALL`, the number needed. On any status but
/// `MELO_PROJECTOR_OK` nothing has changed.
///
/// # Safety
/// `projector` came from `melo_realtime_projector_create`; `input` points to
/// one input; `out` has `capacity` records; `count` is null or one `u32`.
/// One thread at a time uses a projector.
#[no_mangle]
pub unsafe extern "C" fn melo_realtime_projector_project(
    projector: *mut MeloRealtimeProjector,
    input: *const MeloProjectorInput,
    out: *mut MeloProjectorRecord,
    capacity: u32,
    count: *mut u32,
) -> i32 {
    if projector.is_null() || input.is_null() || (out.is_null() && capacity != 0) {
        return MELO_PROJECTOR_INVALID_ARGUMENT;
    }
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let state = unsafe { &mut *projector };
        let input = unsafe { &*input };
        let Ok(key_number) = i16::try_from(input.key_number) else {
            return (MELO_PROJECTOR_KEY_NUMBER_OUT_OF_RANGE, 0);
        };
        let neutral = match input.kind {
            MELO_PROJECTOR_INPUT_SETUP => RealtimeProjectorInput::setup(),
            MELO_PROJECTOR_INPUT_NOTE_START if input.has_generators_from_re != 0 => {
                RealtimeProjectorInput::note_start_with_generators(
                    input.voice,
                    key_number,
                    input.cents,
                    input.strength,
                    i32::from(input.generators_from_re),
                )
            }
            MELO_PROJECTOR_INPUT_NOTE_START => {
                RealtimeProjectorInput::note_start(input.voice, key_number, input.cents, input.strength)
            }
            MELO_PROJECTOR_INPUT_NOTE_END => RealtimeProjectorInput::note_end(input.voice),
            MELO_PROJECTOR_INPUT_PITCH_CHANGE => RealtimeProjectorInput::pitch_change(input.voice, input.cents),
            MELO_PROJECTOR_INPUT_RESET => RealtimeProjectorInput::reset(),
            _ => return (MELO_PROJECTOR_INVALID_ARGUMENT, 0),
        };
        let usable = (capacity as usize).min(REALTIME_PROJECTOR_SETUP_RECORDS);
        match project(&mut state.projector, neutral, &mut state.scratch[..usable]) {
            Ok(written) => {
                for (index, record) in state.scratch[..written].iter().enumerate() {
                    let translated = MeloProjectorRecord {
                        value: record.value,
                        kind: match record.kind {
                            RealtimeProjectorRecordKind::NoteOn => MELO_PROJECTOR_RECORD_NOTE_ON,
                            RealtimeProjectorRecordKind::NoteOff => MELO_PROJECTOR_RECORD_NOTE_OFF,
                            RealtimeProjectorRecordKind::TuningExpression => MELO_PROJECTOR_RECORD_TUNING_EXPRESSION,
                            RealtimeProjectorRecordKind::MidiControllerWrite => {
                                MELO_PROJECTOR_RECORD_MIDI_CONTROLLER_WRITE
                            }
                            RealtimeProjectorRecordKind::KeyTableWrite => MELO_PROJECTOR_RECORD_KEY_TABLE_WRITE,
                        },
                        after_note_on: u32::from(record.after_note_on),
                        note_id: record.note_id,
                        tuning_cents: record.tuning_cents,
                        velocity: record.velocity,
                        channel: record.channel,
                        key_number: record.key_number,
                        controller: record.controller,
                        reserved: 0,
                    };
                    unsafe { out.add(index).write(translated) };
                }
                (MELO_PROJECTOR_OK, written as u32)
            }
            Err(RealtimeProjectorError::OutputTooSmall { needed }) => (MELO_PROJECTOR_OUTPUT_TOO_SMALL, needed as u32),
            Err(error) => (status(error), 0),
        }
    }));
    let (code, written) = outcome.unwrap_or((MELO_PROJECTOR_PANIC, 0));
    if !count.is_null() {
        unsafe { count.write(written) };
    }
    code
}

/// One projected record as the MIDI 1.0 message that carries it, for a host
/// whose plan says `MELO_PROJECTOR_TRANSPORT_MIDI_BYTES`. Audio thread: no
/// allocation, no lock. `length` receives the number of bytes written, 0 on
/// any status but `MELO_PROJECTOR_OK`. A tuning note expression and a
/// key-table write are not MIDI 1.0 messages and are refused.
///
/// # Safety
/// `record` is null or points to one record; `bytes` is null or has room for
/// three bytes; `length` is null or one `u32`.
#[no_mangle]
pub unsafe extern "C" fn melo_realtime_projector_midi1(
    record: *const MeloProjectorRecord,
    bytes: *mut u8,
    length: *mut u32,
) -> i32 {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        if record.is_null() || bytes.is_null() {
            return (MELO_PROJECTOR_INVALID_ARGUMENT, 0);
        }
        let record = unsafe { &*record };
        let kind = match record.kind {
            MELO_PROJECTOR_RECORD_NOTE_ON => RealtimeProjectorRecordKind::NoteOn,
            MELO_PROJECTOR_RECORD_NOTE_OFF => RealtimeProjectorRecordKind::NoteOff,
            MELO_PROJECTOR_RECORD_TUNING_EXPRESSION => RealtimeProjectorRecordKind::TuningExpression,
            MELO_PROJECTOR_RECORD_MIDI_CONTROLLER_WRITE => RealtimeProjectorRecordKind::MidiControllerWrite,
            MELO_PROJECTOR_RECORD_KEY_TABLE_WRITE => RealtimeProjectorRecordKind::KeyTableWrite,
            _ => return (MELO_PROJECTOR_INVALID_ARGUMENT, 0),
        };
        let neutral = RealtimeProjectorRecord {
            kind,
            after_note_on: record.after_note_on != 0,
            channel: record.channel,
            key_number: record.key_number,
            note_id: record.note_id,
            tuning_cents: record.tuning_cents,
            velocity: record.velocity,
            controller: record.controller,
            value: record.value,
        };
        match midi1(&neutral) {
            Ok(message) => {
                for index in 0..usize::from(message.length) {
                    unsafe { bytes.add(index).write(message.bytes[index]) };
                }
                (MELO_PROJECTOR_OK, u32::from(message.length))
            }
            Err(error) => (status(error), 0),
        }
    }));
    let (code, written) = outcome.unwrap_or((MELO_PROJECTOR_PANIC, 0));
    if !length.is_null() {
        unsafe { length.write(written) };
    }
    code
}
