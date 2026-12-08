// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The AAP plug-in on the host machine: the factory and instance through the
//! C layout with a synthetic `aap_buffer_t`, the Universal MIDI Packet
//! carriers into exact pitch, AAP parameter SysEx8, JR Timestamps, presets
//! and state, the generated `aap_metadata.xml`, and no allocation in
//! `process` after `prepare`.

use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melo_synth_bridge::melo_synth::registry::{PARAM_BLUE_AXIS, PARAM_INSTRUMENT};
use melo_synth_bridge::melo_synth::{SynthOp, TimedOp};
use melopresto_synth_aap::aap::*;
use melopresto_synth_aap::metadata::{aap_metadata_xml, param_rows};
use melopresto_synth_aap::plugin::{
    configured_synth, set_library_text, GetAndroidAudioPluginFactory, Instance, DEFAULT_SOUND_NAME,
};
use melopresto_synth_aap::wire::{key_cents_to_hz, AapParam, UmpDecoder};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::atomic::{AtomicUsize, Ordering};

struct CountingAlloc;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}
fn armed() -> bool {
    ARMED.try_with(|a| a.get()).unwrap_or(false)
}
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if armed() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if armed() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if armed() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(ptr, layout, new_size)
    }
}
#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn library_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library")
}

fn library() -> String {
    library_text_from_dir(&library_dir()).expect("Sounds/library reads")
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (b / a).log2()
}

fn no_host() -> AndroidAudioPluginHost {
    AndroidAudioPluginHost {
        context: std::ptr::null_mut(),
        get_extension: None,
        request_process: None,
    }
}

/// One block through the instance, into two channels of `frames` frames.
fn block(i: &Instance, words: &[u32], frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0f32; frames];
    let mut r = vec![0.0f32; frames];
    i.render(words, &mut [&mut l[..], &mut r[..]], frames);
    (l, r)
}

fn instance() -> Instance {
    let i = Instance::new(
        &library(),
        CString::new("urn:org.melopresto/synth").unwrap(),
        no_host(),
    )
    .unwrap();
    i.prepare(48_000.0, 256).unwrap();
    i.activate();
    i
}

fn params() -> Vec<AapParam> {
    param_rows(&configured_synth(&library(), false).unwrap())
        .into_iter()
        .map(|r| r.param)
        .collect()
}

fn decode(d: &mut UmpDecoder, words: &[u32]) -> Vec<TimedOp> {
    let mut out = Vec::with_capacity(64);
    d.decode(words, 256, &mut out);
    out
}

fn start_hz(ops: &[TimedOp]) -> Vec<f64> {
    ops.iter()
        .filter_map(|o| match o.op {
            SynthOp::NoteStart { frequency_hz, .. } => Some(frequency_hz),
            _ => None,
        })
        .collect()
}

// --- carriers ------------------------------------------------------------------------------

#[test]
fn midi1_notes_sound_the_standard_pitch_of_their_key() {
    let mut d = UmpDecoder::new(48_000.0, params());
    let ops = decode(&mut d, &[0x2090_4564, 0x2080_4500]);
    assert_eq!(start_hz(&ops), vec![440.0]);
    assert!(matches!(ops[1].op, SynthOp::NoteEnd { .. }));
}

#[test]
fn mpe_with_its_configuration_message_carries_each_notes_offset_before_or_after_the_note_on() {
    let mut d = UmpDecoder::new(48_000.0, params());
    // MPE Configuration Message: RPN 6 on channel 0, 15 member channels.
    let mcm = [0x20B0_6500, 0x20B0_6406, 0x20B0_060F];
    let bend = |ch: u32, c: f64| {
        let v = (8192.0 + (c / 4800.0 * 8192.0)).round() as u32;
        0x20E0_0000 | (ch << 16) | ((v & 0x7F) << 8) | (v >> 7)
    };
    let mut words = mcm.to_vec();
    words.extend([bend(1, 31.0), 0x2091_4564]); // bend before the note-on
    let ops = decode(&mut d, &words);
    let hz = start_hz(&ops);
    assert!(
        (cents(440.0, hz[0]) - 31.0).abs() < 0.6,
        "{}",
        cents(440.0, hz[0])
    );
    // A bend after the note-on retunes the held note.
    let ops = decode(&mut d, &[bend(1, 71.0)]);
    let SynthOp::NotePitchOffset { cents: offset, .. } = ops[0].op else {
        panic!("{ops:?}")
    };
    assert!((f64::from(offset) - 40.0).abs() < 1.2, "{offset}");
    // Two notes on one key, on two channels, each with its own offset.
    let ops = decode(
        &mut d,
        &[bend(2, -31.0), 0x2092_4564, bend(3, 50.0), 0x2093_4564],
    );
    let hz = start_hz(&ops);
    assert!((cents(440.0, hz[0]) + 31.0).abs() < 0.6);
    assert!((cents(440.0, hz[1]) - 50.0).abs() < 0.6);
}

#[test]
fn midi2_note_on_pitch_and_registered_per_note_pitch_are_exact() {
    let mut d = UmpDecoder::new(48_000.0, params());
    let pitch79 = ((69.31f64 * 512.0).round() as u32) & 0xFFFF;
    let ops = decode(&mut d, &[0x4090_4503, (0xC000 << 16) | pitch79]);
    let start = start_hz(&ops)[0];
    // Pitch 7.9 has steps of 100/512 cents.
    assert!((cents(440.0, start) - 31.0).abs() < 100.0 / 1024.0);
    // Registered per-note controller 3 (Pitch 7.25) moves the held note to
    // the stated pitch, within its own step of 100/2^25 cents.
    let ops = decode(
        &mut d,
        &[0x4000_4503, (69.71f64 * 33_554_432.0).round() as u32],
    );
    let SynthOp::NotePitchOffset { cents: offset, .. } = ops[0].op else {
        panic!("{ops:?}")
    };
    let now = start * (f64::from(offset) / 1200.0).exp2();
    assert!(
        (cents(440.0, now) - 71.0).abs() < 0.01,
        "{}",
        cents(440.0, now)
    );
}

#[test]
fn jr_timestamps_place_the_words_after_them_in_the_block() {
    let mut d = UmpDecoder::new(48_000.0, params());
    // 50 ticks = 1.6 ms = 76.8 frames; 3125 more ticks = 0.1 s = 4800
    // frames, clamped to the block's last frame.
    let ops = decode(
        &mut d,
        &[0x0020_0032, 0x2090_4564, 0x0020_0C35, 0x2090_4664],
    );
    assert_eq!(ops[0].sample_offset, 76);
    assert_eq!(ops[1].sample_offset, 255);
}

#[test]
fn aap_parameter_sysex8_sets_the_registry_parameter_by_its_aap_index() {
    let rows = params();
    let blue = rows
        .iter()
        .position(|p| matches!(p, AapParam::Registry { id, .. } if *id == PARAM_BLUE_AXIS))
        .unwrap();
    let mut d = UmpDecoder::new(48_000.0, rows);
    let ops = decode(
        &mut d,
        &[0x500F_007E, 0x7F00_0000, blue as u32, 0xFFFF_FFFF],
    );
    assert_eq!(
        ops[0].op,
        SynthOp::Param {
            id: PARAM_BLUE_AXIS,
            plain: 1.0
        }
    );
    // Motion vibrato and tremolo follow the eight registry parameters.
    let ops = decode(
        &mut d,
        &[
            0x500F_007E,
            0x7F00_0000,
            8,
            0x8000_0000,
            0x500F_007E,
            0x7F00_0000,
            9,
            0,
        ],
    );
    assert!(matches!(ops[0].op, SynthOp::MotionVibrato(v) if (v - 0.5).abs() < 1e-6));
    assert!(matches!(ops[1].op, SynthOp::Tremolo(v) if v == 0.0));
    // A SysEx8 of another organization is skipped.
    let ops = decode(&mut d, &[0x501E_0000, 0x7D00_4A01, 0, 0]);
    assert!(ops.is_empty());
}

#[test]
fn key_cents_decode_is_the_standard_transport() {
    assert_eq!(key_cents_to_hz(6_900.0), 440.0);
    assert!((cents(440.0, key_cents_to_hz(6_931.0)) - 31.0).abs() < 1e-9);
}

// --- the instance ----------------------------------------------------------------------------

#[test]
fn the_instance_starts_on_pipes_and_sounds_a_note_at_its_exact_pitch() {
    let i = instance();
    let names = i.control().instrument_names();
    assert_eq!(
        i.control().param_plain(PARAM_INSTRUMENT),
        Some(names.iter().position(|n| n == DEFAULT_SOUND_NAME).unwrap() as f64)
    );
    let pitch79 = ((69.31f64 * 512.0).round() as u32) & 0xFFFF;
    let (l, _) = block(&i, &[0x4090_4503, (0xC000 << 16) | pitch79], 256);
    assert!(
        l.iter().any(|v| v.abs() > 1e-4),
        "the note sounds in its first block"
    );
    let v = i.with_audio(|a| a.synth.host_voice(1)).expect("voice 1");
    assert!((cents(440.0, f64::from(v.sounding_hz)) - 31.0).abs() < 0.2);
    for _ in 0..4 {
        block(&i, &[], 256);
    }
}

#[test]
fn process_does_not_allocate_after_prepare() {
    let i = instance();
    let mut l = vec![0.0f32; 256];
    let mut r = vec![0.0f32; 256];
    i.render(&[], &mut [&mut l[..], &mut r[..]], 256);
    let mut words = vec![0x20B0_6500, 0x20B0_6406, 0x20B0_060F];
    for ch in 1..=15u32 {
        words.push(0x20E0_0000 | (ch << 16) | 0x2050);
        words.push(0x2090_4064 | (ch << 16) | (ch << 8));
    }
    words.extend([
        0x500F_007E,
        0x7F00_0000,
        2,
        0x9000_0000,
        0x0020_0010,
        0x20B0_7B00,
    ]);
    ALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    i.render(&words, &mut [&mut l[..], &mut r[..]], 256);
    for _ in 0..4 {
        i.render(&[], &mut [&mut l[..], &mut r[..]], 256);
    }
    ARMED.with(|a| a.set(false));
    assert_eq!(ALLOCS.load(Ordering::SeqCst), 0);
}

// --- the C layout ------------------------------------------------------------------------------

struct FakeBuffer {
    events: Vec<u32>,
    left: Vec<f32>,
    right: Vec<f32>,
    channels: [*mut f32; 2],
    out_events: Vec<u32>,
}

fn fake(b: *mut aap_buffer_t) -> &'static mut FakeBuffer {
    unsafe { &mut *((*b).impl_ as *mut FakeBuffer) }
}
extern "C" fn num_frames(b: *mut aap_buffer_t) -> i32 {
    fake(b).left.len() as i32
}
extern "C" fn channel_count(_b: *mut aap_buffer_t, _d: c_int, _bus: i32) -> i32 {
    2
}
extern "C" fn channels(b: *mut aap_buffer_t, _d: c_int, _bus: i32) -> *mut *mut f32 {
    fake(b).channels.as_mut_ptr()
}
extern "C" fn event_buffer(b: *mut aap_buffer_t, d: c_int, _bus: i32) -> *mut c_void {
    if d == AAP_PORT_DIRECTION_INPUT {
        fake(b).events.as_mut_ptr() as *mut c_void
    } else {
        fake(b).out_events.as_mut_ptr() as *mut c_void
    }
}
extern "C" fn event_capacity(_b: *mut aap_buffer_t, _d: c_int, _bus: i32) -> i32 {
    8192
}

#[test]
fn the_factory_makes_an_instance_that_sounds_through_the_c_layout() {
    set_library_text(library());
    let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
    let id = CString::new("urn:org.melopresto/synth").unwrap();
    let mut host = no_host();
    let plugin = (factory.instantiate)(factory, id.as_ptr() as *const c_char, &mut host);
    assert!(!plugin.is_null());
    let mut fb = Box::new(FakeBuffer {
        events: vec![0; 2048],
        left: vec![0.0; 256],
        right: vec![0.0; 256],
        channels: [std::ptr::null_mut(); 2],
        out_events: vec![0; 2048],
    });
    fb.channels = [fb.left.as_mut_ptr(), fb.right.as_mut_ptr()];
    let mut buffer = aap_buffer_t {
        impl_: &mut *fb as *mut FakeBuffer as *mut c_void,
        num_frames: Some(num_frames),
        num_ports: None,
        get_buffer: None,
        get_buffer_size: None,
        get_bus_count: None,
        get_audio_channel_count: Some(channel_count),
        get_audio_channels: Some(channels),
        get_event_buffer: Some(event_buffer),
        get_event_buffer_capacity: Some(event_capacity),
    };
    let p = unsafe { &mut *plugin };
    (p.prepare)(plugin, 48_000, &mut buffer);
    (p.activate)(plugin);
    // Header: length 4 bytes; then one MIDI 1.0 note-on.
    fb.events[1] = 4;
    fb.events[8] = 0x2090_4564;
    fb.out_events[1] = 99;
    (p.process)(plugin, &mut buffer, 256, 0);
    assert!(fb.left.iter().any(|v| v.abs() > 1e-4));
    assert!(fb.right.iter().any(|v| v.abs() > 1e-4));
    assert_eq!(fb.out_events[1], 0, "the output event buffer is emptied");
    // Presets: one per catalog sound, by name.
    let presets = (p.get_extension)(
        plugin,
        b"urn://androidaudioplugin.org/extensions/presets/v4\0".as_ptr() as *const c_char,
    ) as *mut aap_presets_extension_t;
    let ext = unsafe { &mut *presets };
    let count = (ext.get_preset_count)(presets, plugin);
    assert!(count >= 15);
    let mut preset = aap_preset_t {
        id: 0,
        name: [0; AAP_PRESETS_EXTENSION_MAX_NAME_LENGTH],
    };
    (ext.get_preset)(presets, plugin, 0, &mut preset, None, std::ptr::null_mut());
    assert_eq!(preset.id, 0);
    assert_ne!(preset.name[0], 0);
    // State round trip.
    let state = (p.get_extension)(
        plugin,
        b"urn://androidaudioplugin.org/extensions/state/v4\0".as_ptr() as *const c_char,
    ) as *mut aap_state_extension_t;
    let st = unsafe { &mut *state };
    let size = (st.get_state_size)(state, plugin);
    let mut bytes = vec![0u8; size];
    let mut s = aap_state_t {
        data: bytes.as_mut_ptr() as *mut c_void,
        data_size: size,
    };
    (st.get_state)(state, plugin, &mut s);
    assert_eq!(s.data_size, size);
    (st.set_state)(state, plugin, &mut s);
    let midi = (p.get_extension)(
        plugin,
        b"urn://androidaudioplugin.org/extensions/midi2/v3\0".as_ptr() as *const c_char,
    ) as *mut aap_midi_extension_t;
    assert_eq!(
        (unsafe { &*midi }.get_mapping_policy)(midi, plugin),
        AAP_PARAMETERS_MAPPING_POLICY_CC | AAP_PARAMETERS_MAPPING_POLICY_ACC
    );
    (p.deactivate)(plugin);
    (factory.release)(factory, plugin);
}

// --- metadata ----------------------------------------------------------------------------------

#[test]
fn the_metadata_states_an_instrument_with_the_midi2_port_and_the_registry_ranges() {
    let synth = configured_synth(&library(), false).unwrap();
    let xml = aap_metadata_xml(&synth, "0.1.0");
    assert!(xml.contains("category=\"Instrument\""));
    assert!(xml.contains("name=\"MeloPresto Synth\""));
    assert!(xml.contains("library=\"libmelopresto_synth_aap.so\""));
    assert!(xml.contains("urn://androidaudioplugin.org/extensions/midi2/v3"));
    assert!(xml.contains("urn://androidaudioplugin.org/extensions/presets/v4"));
    assert!(xml.contains("<port direction=\"input\" content=\"midi2\" name=\"MIDI In\" />"));
    assert!(xml.contains("<port direction=\"output\" content=\"audio\" name=\"Audio Out L\" />"));
    let rows = param_rows(&synth);
    assert_eq!(rows.len(), 10);
    for (index, row) in rows.iter().enumerate() {
        assert!(xml.contains(&format!(
            "<parameter id=\"{index}\" name=\"{}\" minimum=\"{}\" maximum=\"{}\"",
            row.name, row.min, row.max
        )));
    }
    assert!(xml.contains("name=\"Pipes\""));
}
