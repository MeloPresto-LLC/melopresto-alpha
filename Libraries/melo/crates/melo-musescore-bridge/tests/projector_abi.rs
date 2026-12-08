// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The typed C interface to the shared projector, called as MeloPresto Score
//! calls it: create off the audio thread, project on it.

use melo_musescore_bridge::projector_abi::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::{c_char, CStr, CString};
use std::path::PathBuf;

struct CountingAllocator;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn record() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record();
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

fn vst3(lists_tuning_expression: bool) -> MeloProjectorPluginReport {
    MeloProjectorPluginReport {
        format: MELO_PROJECTOR_FORMAT_VST3,
        vst3_lists_tuning_expression: u32::from(lists_tuning_expression),
        vst3_maps_midi_pitch_bend: 1,
        clap_takes_note_events: 0,
        clap_takes_midi_bytes: 0,
        mts_esp_master_available: 0,
    }
}

fn clap(takes_note_events: bool, takes_midi_bytes: bool) -> MeloProjectorPluginReport {
    MeloProjectorPluginReport {
        format: MELO_PROJECTOR_FORMAT_CLAP,
        vst3_lists_tuning_expression: 0,
        vst3_maps_midi_pitch_bend: 0,
        clap_takes_note_events: u32::from(takes_note_events),
        clap_takes_midi_bytes: u32::from(takes_midi_bytes),
        mts_esp_master_available: 0,
    }
}

fn shipped_profiles() -> CString {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../sdk/realtime-export/profiles");
    CString::new(folder.to_str().unwrap()).unwrap()
}

fn create_in(
    folder: Option<&CString>,
    name: &str,
    version: &str,
    report: MeloProjectorPluginReport,
) -> (*mut MeloRealtimeProjector, MeloProjectorPlan) {
    let name = CString::new(name).unwrap();
    let version = CString::new(version).unwrap();
    let mut plan = MeloProjectorPlan {
        mode: 0,
        note_identity: 0,
        note_transport: 0,
        profile_id: [0; MELO_PROJECTOR_PROFILE_ID_CAPACITY],
    };
    let mut error = [0 as c_char; 256];
    let handle = unsafe {
        melo_realtime_projector_create(
            folder.map_or(std::ptr::null(), |folder| folder.as_ptr()),
            name.as_ptr(),
            version.as_ptr(),
            &report,
            &mut plan,
            error.as_mut_ptr(),
            error.len() as u32,
        )
    };
    assert!(!handle.is_null(), "{:?}", unsafe { CStr::from_ptr(error.as_ptr()) });
    (handle, plan)
}

fn create(name: &str, version: &str, advertises: bool) -> (*mut MeloRealtimeProjector, MeloProjectorPlan) {
    create_in(None, name, version, vst3(advertises))
}

fn profile_id(plan: &MeloProjectorPlan) -> &str {
    unsafe { CStr::from_ptr(plan.profile_id.as_ptr()) }.to_str().unwrap()
}

fn input(kind: u32, voice: u64, key_number: i32, cents: f64) -> MeloProjectorInput {
    MeloProjectorInput { kind, key_number, voice, cents, strength: 0.8, has_generators_from_re: 0, generators_from_re: 0 }
}

/// A note start that states the note's generators from Re.
fn lattice_note(voice: u64, key_number: i32, cents: f64, generators_from_re: i16) -> MeloProjectorInput {
    MeloProjectorInput { has_generators_from_re: 1, generators_from_re, ..input(MELO_PROJECTOR_INPUT_NOTE_START, voice, key_number, cents) }
}

#[test]
fn the_structs_have_the_layout_the_header_states() {
    assert_eq!(std::mem::size_of::<MeloProjectorInput>(), 32);
    assert_eq!(std::mem::size_of::<MeloProjectorRecord>(), 40);
    assert_eq!(std::mem::size_of::<MeloProjectorPluginReport>(), 24);
    assert_eq!(std::mem::size_of::<MeloProjectorPlan>(), 76);
    assert_eq!(MELO_PROJECTOR_SETUP_RECORDS, 96);
    assert_eq!(MELO_PROJECTOR_KEY_TABLE_CHANNELS, 5);
    // The fields a caller fills by offset: the generators take the four bytes after the strength.
    assert_eq!(std::mem::offset_of!(MeloProjectorInput, strength), 24);
    assert_eq!(std::mem::offset_of!(MeloProjectorInput, has_generators_from_re), 28);
    assert_eq!(std::mem::offset_of!(MeloProjectorInput, generators_from_re), 30);
    assert_eq!(std::mem::offset_of!(MeloProjectorPluginReport, mts_esp_master_available), 20);
}

#[test]
fn a_plug_in_with_no_profile_is_projected_from_its_own_report() {
    let (handle, plan) = create("Unknown Synth", "3.0", true);
    assert_eq!(plan.mode, MELO_PROJECTOR_MODE_VST3_TUNING_EXPRESSION);
    assert_eq!(plan.profile_id[0], 0);
    let mut out = [MeloProjectorRecord::default(); 4];
    let mut count = 0_u32;
    let status = unsafe {
        melo_realtime_projector_project(
            handle,
            &input(MELO_PROJECTOR_INPUT_NOTE_START, 7, 69, 50.0),
            out.as_mut_ptr(),
            4,
            &mut count,
        )
    };
    assert_eq!((status, count), (MELO_PROJECTOR_OK, 2));
    assert_eq!((out[0].kind, out[0].note_id, out[0].key_number, out[0].tuning_cents), (MELO_PROJECTOR_RECORD_NOTE_ON, 7, 69, 0.0));
    assert_eq!((out[1].kind, out[1].note_id), (MELO_PROJECTOR_RECORD_TUNING_EXPRESSION, 7));
    assert_eq!(out[1].value, 0.5 + 50.0 / 24000.0);
    unsafe { melo_realtime_projector_destroy(handle) };

    let (plain, plan) = create("Unknown Synth", "3.0", false);
    assert_eq!(plan.mode, MELO_PROJECTOR_MODE_KEY_NUMBER_ONLY);
    unsafe { melo_realtime_projector_destroy(plain) };
}

#[test]
fn a_short_buffer_reports_what_is_needed_and_changes_nothing() {
    let (handle, _) = create("Unknown Synth", "3.0", true);
    let mut out = [MeloProjectorRecord::default(); 4];
    let mut count = 0_u32;
    let start = input(MELO_PROJECTOR_INPUT_NOTE_START, 7, 69, 50.0);
    let status = unsafe { melo_realtime_projector_project(handle, &start, out.as_mut_ptr(), 1, &mut count) };
    assert_eq!((status, count), (MELO_PROJECTOR_OUTPUT_TOO_SMALL, 2));
    assert_eq!(out[0], MeloProjectorRecord::default(), "nothing was written");
    // The note was not started, so it starts now.
    let status = unsafe { melo_realtime_projector_project(handle, &start, out.as_mut_ptr(), 4, &mut count) };
    assert_eq!((status, count), (MELO_PROJECTOR_OK, 2));
    unsafe { melo_realtime_projector_destroy(handle) };
}

#[test]
fn faults_come_back_as_status_codes() {
    let (handle, _) = create("Unknown Synth", "3.0", true);
    let mut out = [MeloProjectorRecord::default(); 4];
    let mut count = 9_u32;
    let run = |event: MeloProjectorInput, out: &mut [MeloProjectorRecord; 4], count: &mut u32| unsafe {
        melo_realtime_projector_project(handle, &event, out.as_mut_ptr(), 4, count)
    };
    assert_eq!(run(input(MELO_PROJECTOR_INPUT_NOTE_START, 0, 69, 0.0), &mut out, &mut count), MELO_PROJECTOR_VOICE_TOKEN_INVALID);
    assert_eq!(count, 0);
    assert_eq!(run(input(MELO_PROJECTOR_INPUT_NOTE_START, 1, 128, 0.0), &mut out, &mut count), MELO_PROJECTOR_KEY_NUMBER_OUT_OF_RANGE);
    assert_eq!(run(input(MELO_PROJECTOR_INPUT_NOTE_START, 1, 70_000, 0.0), &mut out, &mut count), MELO_PROJECTOR_KEY_NUMBER_OUT_OF_RANGE);
    assert_eq!(run(input(MELO_PROJECTOR_INPUT_NOTE_END, 1, 0, 0.0), &mut out, &mut count), MELO_PROJECTOR_VOICE_UNKNOWN);
    assert_eq!(run(input(99, 1, 0, 0.0), &mut out, &mut count), MELO_PROJECTOR_INVALID_ARGUMENT);
    assert_eq!(
        unsafe { melo_realtime_projector_project(std::ptr::null_mut(), &input(0, 0, 0, 0.0), out.as_mut_ptr(), 4, &mut count) },
        MELO_PROJECTOR_INVALID_ARGUMENT
    );
    unsafe { melo_realtime_projector_destroy(handle) };
    unsafe { melo_realtime_projector_destroy(std::ptr::null_mut()) };
}

#[test]
fn a_missing_name_or_an_unreadable_folder_is_refused_with_a_reason() {
    let mut error = [0 as c_char; 256];
    let version = CString::new("1.0").unwrap();
    let handle = unsafe {
        melo_realtime_projector_create(std::ptr::null(), std::ptr::null(), version.as_ptr(), &vst3(false), std::ptr::null_mut(), error.as_mut_ptr(), 256)
    };
    assert!(handle.is_null());
    assert_eq!(unsafe { CStr::from_ptr(error.as_ptr()) }.to_str().unwrap(), "the plug-in name is missing");

    let folder = CString::new("/nonexistent/melo-profiles").unwrap();
    let name = CString::new("Synth").unwrap();
    let handle = unsafe {
        melo_realtime_projector_create(folder.as_ptr(), name.as_ptr(), version.as_ptr(), &vst3(false), std::ptr::null_mut(), error.as_mut_ptr(), 256)
    };
    assert!(handle.is_null());
    assert!(unsafe { CStr::from_ptr(error.as_ptr()) }.to_str().unwrap().starts_with("/nonexistent/melo-profiles"));
}

#[test]
fn the_shipped_profile_folder_loads_through_the_interface() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../sdk/realtime-export/profiles");
    let folder = CString::new(folder.to_str().unwrap()).unwrap();
    let name = CString::new("Unknown Synth").unwrap();
    let version = CString::new("1.0").unwrap();
    let mut error = [0 as c_char; 256];
    let handle = unsafe {
        melo_realtime_projector_create(folder.as_ptr(), name.as_ptr(), version.as_ptr(), &vst3(false), std::ptr::null_mut(), error.as_mut_ptr(), 256)
    };
    assert!(!handle.is_null(), "{:?}", unsafe { CStr::from_ptr(error.as_ptr()) });
    unsafe { melo_realtime_projector_destroy(handle) };
}

#[test]
fn ten_thousand_notes_through_the_c_interface_allocate_nothing() {
    let (handle, _) = create("Unknown Synth", "3.0", true);
    let mut out = [MeloProjectorRecord::default(); 4];
    let mut count = 0_u32;
    let mut total = 0_u32;

    ALLOCATIONS.with(|allocations| allocations.set(0));
    ARMED.with(|armed| armed.set(true));
    for index in 0..10_000_u64 {
        let token = index + 1;
        let cents = (index % 99) as f64 - 49.0;
        for event in [
            input(MELO_PROJECTOR_INPUT_NOTE_START, token, 48 + (index % 36) as i32, cents),
            input(MELO_PROJECTOR_INPUT_PITCH_CHANGE, token, 0, -cents),
            input(MELO_PROJECTOR_INPUT_NOTE_END, token, 0, 0.0),
        ] {
            let status = unsafe { melo_realtime_projector_project(handle, &event, out.as_mut_ptr(), 4, &mut count) };
            total += count + status as u32;
        }
    }
    ARMED.with(|armed| armed.set(false));

    assert_eq!(ALLOCATIONS.with(Cell::get), 0, "the projection path allocated");
    assert_eq!(total, 40_000, "two records at each start, one at each change and each end, every status zero");
    unsafe { melo_realtime_projector_destroy(handle) };
}

#[test]
fn a_vst3_plug_in_takes_its_notes_as_note_events() {
    let (handle, plan) = create("Unknown Synth", "3.0", true);
    assert_eq!(plan.note_transport, MELO_PROJECTOR_TRANSPORT_NOTE_EVENTS);
    unsafe { melo_realtime_projector_destroy(handle) };
    let folder = shipped_profiles();
    let (surge, plan) = create_in(Some(&folder), "Surge XT", "1.3.4", vst3(false));
    assert_eq!((plan.mode, plan.note_transport), (MELO_PROJECTOR_MODE_MPE, MELO_PROJECTOR_TRANSPORT_NOTE_EVENTS));
    assert_eq!(profile_id(&plan), "surge-xt-1");
    unsafe { melo_realtime_projector_destroy(surge) };
    // The same profile, and a build that maps no parameter to MIDI pitch bend: MPE cannot reach it.
    let unmapped = MeloProjectorPluginReport { vst3_maps_midi_pitch_bend: 0, ..vst3(false) };
    let (plain, plan) = create_in(Some(&folder), "Surge XT", "1.3.4", unmapped);
    assert_eq!(plan.mode, MELO_PROJECTOR_MODE_KEY_NUMBER_ONLY);
    assert_eq!(profile_id(&plan), "surge-xt-1");
    unsafe { melo_realtime_projector_destroy(plain) };
}

#[test]
fn a_clap_plug_in_is_selected_for_as_a_clap_plug_in() {
    let folder = shipped_profiles();
    // The CLAP build of Surge XT follows the CLAP tuning note expression; its VST3 build does not.
    let (surge, plan) = create_in(Some(&folder), "Surge XT", "1.3.4", clap(true, true));
    assert_eq!(plan.mode, MELO_PROJECTOR_MODE_CLAP_TUNING_EXPRESSION);
    assert_eq!(plan.note_transport, MELO_PROJECTOR_TRANSPORT_NOTE_EVENTS);
    assert_eq!(plan.note_identity, MELO_PROJECTOR_IDENTITY_NOTE_ID);
    assert_eq!(profile_id(&plan), "surge-xt-1-clap");
    let mut out = [MeloProjectorRecord::default(); 4];
    let mut count = 0_u32;
    let status = unsafe {
        melo_realtime_projector_project(surge, &input(MELO_PROJECTOR_INPUT_NOTE_START, 7, 69, 21.5), out.as_mut_ptr(), 4, &mut count)
    };
    assert_eq!((status, count), (MELO_PROJECTOR_OK, 2));
    assert_eq!((out[0].kind, out[0].note_id, out[0].key_number), (MELO_PROJECTOR_RECORD_NOTE_ON, 7, 69));
    // A CLAP host sends tuning_cents / 100 as the expression's value: the whole offset is in tuning_cents.
    assert_eq!((out[1].kind, out[1].note_id, out[1].tuning_cents), (MELO_PROJECTOR_RECORD_TUNING_EXPRESSION, 7, 21.5));
    unsafe { melo_realtime_projector_destroy(surge) };

    // Dexed's CLAP note port takes MIDI bytes only, and its profile confirms MPE.
    let (dexed, plan) = create_in(Some(&folder), "Dexed", "1.1.0", clap(false, true));
    assert_eq!((plan.mode, plan.note_transport), (MELO_PROJECTOR_MODE_MPE, MELO_PROJECTOR_TRANSPORT_MIDI_BYTES));
    assert_eq!(profile_id(&plan), "dexed-1-clap");
    unsafe { melo_realtime_projector_destroy(dexed) };

    // No profile: key numbers alone, as the note port takes them.
    let (plain, plan) = create_in(None, "Unprofiled", "2.0", clap(true, true));
    assert_eq!((plan.mode, plan.note_transport), (MELO_PROJECTOR_MODE_KEY_NUMBER_ONLY, MELO_PROJECTOR_TRANSPORT_NOTE_EVENTS));
    unsafe { melo_realtime_projector_destroy(plain) };
    let (bytes_only, plan) = create_in(None, "Unprofiled", "2.0", clap(false, true));
    assert_eq!((plan.mode, plan.note_transport), (MELO_PROJECTOR_MODE_KEY_NUMBER_ONLY, MELO_PROJECTOR_TRANSPORT_MIDI_BYTES));
    unsafe { melo_realtime_projector_destroy(bytes_only) };
}

#[test]
fn a_report_that_names_no_format_or_no_note_input_is_refused() {
    let name = CString::new("Synth").unwrap();
    let version = CString::new("1.0").unwrap();
    let mut error = [0 as c_char; 256];
    let refused = |report: *const MeloProjectorPluginReport, error: &mut [c_char; 256]| {
        let handle = unsafe {
            melo_realtime_projector_create(std::ptr::null(), name.as_ptr(), version.as_ptr(), report, std::ptr::null_mut(), error.as_mut_ptr(), 256)
        };
        assert!(handle.is_null());
        unsafe { CStr::from_ptr(error.as_ptr()) }.to_str().unwrap().to_string()
    };
    assert_eq!(refused(std::ptr::null(), &mut error), "the plug-in report is missing");
    let unknown = MeloProjectorPluginReport { format: 9, ..vst3(false) };
    assert_eq!(refused(&unknown, &mut error), "the plug-in report names no known format");
    assert!(!refused(&clap(false, false), &mut error).is_empty());
}

#[test]
fn a_record_becomes_the_midi_bytes_a_clap_note_port_takes() {
    let folder = shipped_profiles();
    let (dexed, _) = create_in(Some(&folder), "Dexed", "1.1.0", clap(false, true));
    let mut out = [MeloProjectorRecord::default(); 4];
    let mut count = 0_u32;
    let status = unsafe {
        melo_realtime_projector_project(dexed, &input(MELO_PROJECTOR_INPUT_NOTE_START, 1, 69, 0.0), out.as_mut_ptr(), 4, &mut count)
    };
    assert_eq!((status, count), (MELO_PROJECTOR_OK, 2));
    let mut wire = Vec::new();
    for record in &out[..2] {
        let mut bytes = [0_u8; 3];
        let mut length = 0_u32;
        assert_eq!(unsafe { melo_realtime_projector_midi1(record, bytes.as_mut_ptr(), &mut length) }, MELO_PROJECTOR_OK);
        wire.push((bytes[..length as usize].to_vec(), record.after_note_on));
    }
    // Note-on on the first member channel, key 69, strength 0.8; then that channel's pitch bend at its centre, one sample later.
    assert_eq!(wire, [(vec![0x91, 69, 102], 0), (vec![0xE1, 0, 64], 1)]);
    unsafe { melo_realtime_projector_destroy(dexed) };

    let expression = MeloProjectorRecord { kind: MELO_PROJECTOR_RECORD_TUNING_EXPRESSION, note_id: 1, ..MeloProjectorRecord::default() };
    let mut bytes = [0_u8; 3];
    let mut length = 7_u32;
    assert_eq!(unsafe { melo_realtime_projector_midi1(&expression, bytes.as_mut_ptr(), &mut length) }, MELO_PROJECTOR_INVALID_ARGUMENT);
    assert_eq!(length, 0);
    assert_eq!(unsafe { melo_realtime_projector_midi1(std::ptr::null(), bytes.as_mut_ptr(), &mut length) }, MELO_PROJECTOR_INVALID_ARGUMENT);
}

#[test]
fn the_header_compiles_as_c_and_as_cxx() {
    let header = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("include/melo_realtime_projector.h");
    for (language, standard) in [("c", "-std=c11"), ("c++", "-std=c++17")] {
        let output = std::process::Command::new("cc")
            .args(["-fsyntax-only", "-Wall", "-Wextra", "-Werror", "-x", language, standard])
            .arg(&header)
            .output()
            .expect("the C compiler runs");
        assert!(output.status.success(), "{language}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

/// A folder holding one profile: a VST3 plug-in measured to be an MTS-ESP
/// client (MTS-ESP is ODDSound's shared tuning table) that reads a table per
/// MIDI channel and whose held notes follow the table.
fn table_reader_profiles() -> CString {
    let folder = std::env::temp_dir().join(format!("melo-bridge-table-reader-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("table-reader.json"),
        r#"{"schema_version":"melo-receiver-profile/v2","profile_id":"table-reader","display_name":"Table Reader","profile_kind":"built_in","category":"legacy",
            "voice_allocation_policy":"omit_new_note","basic_midi_policy":"polyphonic_quantized",
            "endpoint_match":{"stable_id_prefix":"Table Reader","firmware_prefix":"1.","route_prefix":"vst3"},
            "facts":[{"domain":"microtuning","key":"mts_esp_client","value":true},{"domain":"microtuning","key":"mts_esp_per_channel","value":true},
                     {"domain":"microtuning","key":"mts_esp_held_note_follows","value":true},{"domain":"ordering","key":"note_identity","value":"channel_and_key"}],
            "source_evidence":["test"]}"#,
    )
    .unwrap();
    CString::new(folder.to_str().unwrap()).unwrap()
}

#[test]
fn an_mts_esp_client_is_sent_key_table_writes_when_the_host_could_register_as_master() {
    let folder = table_reader_profiles();
    let unmapped = MeloProjectorPluginReport { vst3_maps_midi_pitch_bend: 0, ..vst3(false) };
    // The host could not register as master: key numbers alone.
    let (plain, plan) = create_in(Some(&folder), "Table Reader", "1.0", unmapped);
    assert_eq!(plan.mode, MELO_PROJECTOR_MODE_KEY_NUMBER_ONLY);
    unsafe { melo_realtime_projector_destroy(plain) };

    let available = MeloProjectorPluginReport { mts_esp_master_available: 1, ..unmapped };
    let (handle, plan) = create_in(Some(&folder), "Table Reader", "1.0", available);
    assert_eq!(plan.mode, MELO_PROJECTOR_MODE_KEY_TABLE_PER_ACCIDENTAL_CLASS);
    assert_eq!((plan.note_identity, plan.note_transport), (MELO_PROJECTOR_IDENTITY_CHANNEL_AND_KEY, MELO_PROJECTOR_TRANSPORT_NOTE_EVENTS));
    assert_eq!(profile_id(&plan), "table-reader");

    let mut out = [MeloProjectorRecord::default(); 4];
    let mut count = 0_u32;
    let run = |event: MeloProjectorInput, out: &mut [MeloProjectorRecord; 4], count: &mut u32| unsafe {
        melo_realtime_projector_project(handle, &event, out.as_mut_ptr(), 4, count)
    };
    // A sharp six generators above Re: the third channel's table, then the note-on there.
    assert_eq!((run(lattice_note(1, 68, -20.5, 6), &mut out, &mut count), count), (MELO_PROJECTOR_OK, 2));
    assert_eq!((out[0].kind, out[0].channel, out[0].key_number, out[0].tuning_cents), (MELO_PROJECTOR_RECORD_KEY_TABLE_WRITE, 2, 68, -20.5));
    assert_eq!((out[1].kind, out[1].channel, out[1].key_number, out[1].note_id), (MELO_PROJECTOR_RECORD_NOTE_ON, 2, 68, 1));
    // A flat six generators below Re shares the key number and sounds on the second channel.
    assert_eq!((run(lattice_note(2, 68, 20.5, -6), &mut out, &mut count), count), (MELO_PROJECTOR_OK, 2));
    assert_eq!((out[0].kind, out[0].channel, out[1].channel), (MELO_PROJECTOR_RECORD_KEY_TABLE_WRITE, 1, 1));
    // A note that states no generators, and a second sharp that needs the sounding key at another offset.
    assert_eq!((run(input(MELO_PROJECTOR_INPUT_NOTE_START, 3, 60, 0.0), &mut out, &mut count), count), (MELO_PROJECTOR_ACCIDENTAL_CLASS_UNKNOWN, 0));
    assert_eq!((run(lattice_note(3, 68, 41.0, 5), &mut out, &mut count), count), (MELO_PROJECTOR_KEY_TABLE_ENTRY_IN_USE, 0));
    // A held note that alone sounds on its key is moved by a table write.
    assert_eq!((run(input(MELO_PROJECTOR_INPUT_PITCH_CHANGE, 1, 0, -14.0), &mut out, &mut count), count), (MELO_PROJECTOR_OK, 1));
    assert_eq!((out[0].kind, out[0].channel, out[0].key_number, out[0].tuning_cents), (MELO_PROJECTOR_RECORD_KEY_TABLE_WRITE, 2, 68, -14.0));

    // A key-table write is not a MIDI 1.0 message.
    let mut bytes = [0_u8; 3];
    let mut length = 7_u32;
    assert_eq!(unsafe { melo_realtime_projector_midi1(&out[0], bytes.as_mut_ptr(), &mut length) }, MELO_PROJECTOR_INVALID_ARGUMENT);
    assert_eq!(length, 0);
    unsafe { melo_realtime_projector_destroy(handle) };
    std::fs::remove_dir_all(folder.to_str().unwrap()).unwrap();
}

#[test]
fn generators_change_nothing_on_the_other_routes() {
    let (handle, _) = create("Unknown Synth", "3.0", true);
    let mut out = [MeloProjectorRecord::default(); 4];
    let mut count = 0_u32;
    let status = unsafe { melo_realtime_projector_project(handle, &lattice_note(7, 69, 50.0, 6), out.as_mut_ptr(), 4, &mut count) };
    assert_eq!((status, count), (MELO_PROJECTOR_OK, 2));
    assert_eq!((out[0].kind, out[0].channel, out[1].kind), (MELO_PROJECTOR_RECORD_NOTE_ON, 0, MELO_PROJECTOR_RECORD_TUNING_EXPRESSION));
    unsafe { melo_realtime_projector_destroy(handle) };
}
