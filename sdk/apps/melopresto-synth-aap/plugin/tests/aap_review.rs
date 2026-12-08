// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The cases a second reading of the plug-in found untested: a note's pitch
//! under later bends, channel-mode messages, held-note limits, the
//! non-registered parameter select, the per-block operation cap, the mapping
//! policy, blocks longer than prepared, malformed event buffers, refused
//! instantiation, a second instance, presets and state applied and adopted
//! without allocation, and control calls from another thread while blocks
//! are processed.

use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melo_synth_bridge::melo_synth::registry::{PARAM_AROUSAL, PARAM_BLUE_AXIS, PARAM_INSTRUMENT};
use melo_synth_bridge::melo_synth::{SynthOp, TimedOp};
use melopresto_synth_aap::aap::*;
use melopresto_synth_aap::metadata::param_rows;
use melopresto_synth_aap::plugin::{
    configured_synth, set_library_text, GetAndroidAudioPluginFactory, Instance,
};
use melopresto_synth_aap::wire::{
    key_cents_to_hz, AapParam, UmpDecoder, MAX_HELD, MAX_OPS_PER_BLOCK, OPS_CAPACITY,
};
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

const ID: &[u8] = b"urn:org.melopresto/synth\0";

fn library() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    library_text_from_dir(&dir).expect("Sounds/library reads")
}

fn params() -> Vec<AapParam> {
    param_rows(&configured_synth(&library(), false).unwrap())
        .into_iter()
        .map(|r| r.param)
        .collect()
}

fn decode(d: &mut UmpDecoder, words: &[u32]) -> Vec<TimedOp> {
    let mut out = Vec::with_capacity(OPS_CAPACITY);
    d.decode(words, 256, &mut out);
    out
}

fn offsets(ops: &[TimedOp]) -> Vec<f32> {
    ops.iter()
        .filter_map(|o| match o.op {
            SynthOp::NotePitchOffset { cents, .. } => Some(cents),
            _ => None,
        })
        .collect()
}

fn starts(ops: &[TimedOp]) -> Vec<f64> {
    ops.iter()
        .filter_map(|o| match o.op {
            SynthOp::NoteStart { frequency_hz, .. } => Some(frequency_hz),
            _ => None,
        })
        .collect()
}

fn ends(ops: &[TimedOp]) -> usize {
    ops.iter()
        .filter(|o| matches!(o.op, SynthOp::NoteEnd { .. }))
        .count()
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (b / a).log2()
}

fn bend14(ch: u32, value: u32) -> u32 {
    0x20E0_0000 | (ch << 16) | ((value & 0x7F) << 8) | (value >> 7)
}

// --- pitch of a held note ---------------------------------------------------------------------

#[test]
fn a_note_started_by_pitch_7_9_keeps_its_pitch_under_a_centred_bend() {
    let mut d = UmpDecoder::new(48_000.0, params());
    let p79 = ((69.5f64 * 512.0).round() as u32) & 0xFFFF;
    let ops = decode(&mut d, &[0x4090_4503, (0xC000 << 16) | p79]);
    assert!((cents(440.0, starts(&ops)[0]) - 50.0).abs() < 0.2);
    let per_note = decode(&mut d, &[0x4060_4500, 0x8000_0000]);
    let channel = decode(&mut d, &[0x40E0_0000, 0x8000_0000]);
    for cents in offsets(&per_note).into_iter().chain(offsets(&channel)) {
        assert!(
            cents.abs() < 1e-3,
            "a centred bend moved the note by {cents} cents"
        );
    }
    // Bends that are not centred move it from its own pitch, not from its key's:
    // a per-note bend of +40 cents, then a channel bend of +100 cents (half of 200).
    let up40 = (2_147_483_648.0 + 40.0 / 4800.0 * 2_147_483_648.0) as u32;
    let o = offsets(&decode(&mut d, &[0x4060_4500, up40]));
    assert_eq!(o.len(), 1, "the per-note bend is stated");
    assert!((o[0] - 40.0).abs() < 0.01, "{o:?}");
    let o = offsets(&decode(&mut d, &[0x40E0_0000, 0xC000_0000]));
    assert_eq!(o.len(), 1, "the channel bend is stated");
    assert!((o[0] - 140.0).abs() < 0.01, "{o:?}");
}

#[test]
fn a_channel_bend_before_a_pitch_7_9_note_applies_from_its_start() {
    let mut d = UmpDecoder::new(48_000.0, params());
    // Bend range 200 cents (nothing stated); bend +100 cents (+50%).
    decode(&mut d, &[0x40E0_0000, 0xC000_0000]);
    let p79 = (69u32 * 512) & 0xFFFF;
    let ops = decode(&mut d, &[0x4090_4503, (0xC000 << 16) | p79]);
    assert!(
        (cents(440.0, starts(&ops)[0]) - 100.0).abs() < 0.01,
        "{}",
        cents(440.0, starts(&ops)[0])
    );
    // The same bend again changes nothing; the bend back to centre takes the 100 cents away.
    let ops = decode(&mut d, &[0x40E0_0000, 0xC000_0000]);
    assert!(offsets(&ops).iter().all(|c| c.abs() < 1e-3), "{ops:?}");
    let o = offsets(&decode(&mut d, &[0x40E0_0000, 0x8000_0000]));
    assert_eq!(o.len(), 1);
    assert!((o[0] + 100.0).abs() < 0.01, "{o:?}");
}

#[test]
fn a_per_note_bend_applies_on_top_of_pitch_7_25() {
    let mut d = UmpDecoder::new(48_000.0, params());
    let ops = decode(&mut d, &[0x2090_4564]);
    let start = starts(&ops)[0];
    decode(
        &mut d,
        &[0x4000_4503, (69.71f64 * 33_554_432.0).round() as u32],
    );
    // +40 cents of a 4800-cent per-note range.
    let bend = (2_147_483_648.0 + 40.0 / 4800.0 * 2_147_483_648.0) as u32;
    let ops = decode(&mut d, &[0x4060_4500, bend]);
    let now = start * (f64::from(offsets(&ops)[0]) / 1200.0).exp2();
    assert!(
        (cents(440.0, now) - 111.0).abs() < 0.01,
        "{}",
        cents(440.0, now)
    );
}

#[test]
fn a_bend_range_change_rescales_the_bend_already_held() {
    let mut d = UmpDecoder::new(48_000.0, params());
    // +50% of the default 200 cents = +100 cents, then a note.
    decode(&mut d, &[bend14(0, 12288), 0x2090_4564]);
    // RPN 0 states 400 cents: the same bend is now +200 cents.
    let ops = decode(&mut d, &[0x20B0_6500, 0x20B0_6400, 0x20B0_0604]);
    let o = offsets(&ops);
    assert_eq!(o.len(), 1, "{ops:?}");
    assert!((o[0] - 100.0).abs() < 0.01, "{o:?}");
}

// --- channel mode messages and held-note limits ------------------------------------------------

#[test]
fn all_notes_off_frees_the_held_notes_of_its_own_channel_only() {
    let mut d = UmpDecoder::new(48_000.0, params());
    let mut words: Vec<u32> = (0..MAX_HELD as u32 - 1)
        .map(|k| 0x2090_0064 | ((30 + k) << 8))
        .collect();
    words.push(0x2091_4064); // one note on channel 1
    decode(&mut d, &words);
    let ops = decode(&mut d, &[0x20B0_7B00]); // CC 123 on channel 0
    assert_eq!(ends(&ops), MAX_HELD - 1, "{ops:?}");
    let ops = decode(&mut d, &[0x2090_3C64]);
    assert_eq!(
        starts(&ops).len(),
        1,
        "a note after all notes off starts: {ops:?}"
    );
    // The note on channel 1 is still held: its key on channel 1 ends it.
    let ops = decode(&mut d, &[0x2081_4000]);
    assert_eq!(ends(&ops), 1, "{ops:?}");
}

#[test]
fn all_sound_off_ends_its_own_channels_notes() {
    let mut d = UmpDecoder::new(48_000.0, params());
    decode(&mut d, &[0x2090_4564, 0x2091_4664]);
    let ops = decode(&mut d, &[0x20B0_7800]); // CC 120 on channel 0
    assert_eq!(ends(&ops), 1, "{ops:?}");
    assert!(
        !ops.iter().any(|o| matches!(o.op, SynthOp::Reset)),
        "a note is still held on channel 1: {ops:?}"
    );
}

#[test]
fn a_note_beyond_the_held_capacity_ends_the_oldest_and_starts() {
    let mut d = UmpDecoder::new(48_000.0, params());
    let words: Vec<u32> = (0..MAX_HELD as u32)
        .map(|k| 0x2090_0064 | ((k % 16) << 16) | ((30 + k / 16) << 8))
        .collect();
    decode(&mut d, &words);
    let ops = decode(&mut d, &[0x2090_5064]);
    assert_eq!(ends(&ops), 1, "{ops:?}");
    assert_eq!(starts(&ops).len(), 1, "{ops:?}");
}

#[test]
fn a_non_registered_parameter_data_entry_leaves_the_bend_range() {
    let mut d = UmpDecoder::new(48_000.0, params());
    // RPN 0 = 2 key steps (200 cents), then NRPN 1/2 selected, Data Entry 48.
    let ops = decode(
        &mut d,
        &[
            0x20B0_6500,
            0x20B0_6400,
            0x20B0_0602,
            0x20B0_6301,
            0x20B0_6202,
            0x20B0_0630,
            0x2090_4564,
            bend14(0, 16383),
        ],
    );
    let o = offsets(&ops);
    assert!((o[0] - 200.0 * 8191.0 / 8192.0).abs() < 0.01, "{o:?}");
}

#[test]
fn a_note_end_is_never_dropped_at_the_operation_cap() {
    let mut d = UmpDecoder::new(48_000.0, params());
    let notes: Vec<u32> = (0..MAX_HELD as u32)
        .map(|k| 0x2090_0064 | ((k % 16) << 16) | ((30 + k / 16) << 8))
        .collect();
    decode(&mut d, &notes);
    let mut words = Vec::new();
    for _ in 0..MAX_OPS_PER_BLOCK {
        words.extend([0x500F_007E, 0x7F00_0000, 2, 0x8000_0000]);
    }
    words.extend(notes.iter().map(|w| w & !0x0010_0000 & 0xFFFF_FF00)); // note offs
    let mut out = Vec::with_capacity(OPS_CAPACITY);
    d.decode(&words, 256, &mut out);
    assert_eq!(ends(&out), MAX_HELD, "every held note ends");
    assert!(out.len() <= OPS_CAPACITY && out.capacity() == OPS_CAPACITY);
}

#[test]
fn jr_timestamps_place_and_clamp_the_words_after_them() {
    let mut d = UmpDecoder::new(48_000.0, params());
    // 50 ticks = 76.8 frames; then 3125 more ticks = 0.1 s, clamped to the block's last frame.
    let ops = decode(
        &mut d,
        &[0x0020_0032, 0x2090_4564, 0x0020_0C35, 0x2090_4664],
    );
    assert_eq!(ops[0].sample_offset, 76);
    assert_eq!(ops[1].sample_offset, 255);
    assert_eq!(key_cents_to_hz(6_900.0), 440.0);
}

// --- the C layout --------------------------------------------------------------------------------

struct FakeBuffer {
    frames: usize,
    capacity: i32,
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
    fake(b).frames as i32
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
extern "C" fn event_capacity(b: *mut aap_buffer_t, _d: c_int, _bus: i32) -> i32 {
    fake(b).capacity
}

struct Rig {
    fb: Box<FakeBuffer>,
    buffer: aap_buffer_t,
}

impl Rig {
    fn new(frames: usize) -> Self {
        let mut fb = Box::new(FakeBuffer {
            frames,
            capacity: 8192,
            events: vec![0; 2048],
            left: vec![0.0; frames],
            right: vec![0.0; frames],
            channels: [std::ptr::null_mut(); 2],
            out_events: vec![0; 2048],
        });
        fb.channels = [fb.left.as_mut_ptr(), fb.right.as_mut_ptr()];
        let buffer = aap_buffer_t {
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
        Self { fb, buffer }
    }
    fn words(&mut self, words: &[u32]) {
        self.fb.events[1] = (words.len() * 4) as u32;
        self.fb.events[8..8 + words.len()].copy_from_slice(words);
    }
}

extern "C" fn no_info(
    _e: *mut c_void,
    _h: *mut AndroidAudioPluginHost,
    _id: *const c_char,
) -> aap_plugin_info_t {
    aap_plugin_info_t {
        members: [std::ptr::null_mut(); 13],
    }
}

/// A host extension record whose `get` function pointer is null.
static mut NULL_INFO: [*const c_void; 1] = [std::ptr::null()];

extern "C" fn host_extension(_h: *mut AndroidAudioPluginHost, uri: *const c_char) -> *mut c_void {
    let _ = no_info;
    let uri = unsafe { std::ffi::CStr::from_ptr(uri) }.to_bytes();
    if uri == b"urn://androidaudioplugin.org/extensions/plugin-info/v3" {
        return std::ptr::addr_of_mut!(NULL_INFO) as *mut c_void;
    }
    std::ptr::null_mut()
}

fn host() -> AndroidAudioPluginHost {
    AndroidAudioPluginHost {
        context: std::ptr::null_mut(),
        get_extension: Some(host_extension),
        request_process: None,
    }
}

fn factory() -> &'static mut AndroidAudioPluginFactory {
    set_library_text(library());
    unsafe { &mut *GetAndroidAudioPluginFactory() }
}

fn instantiate(f: &mut AndroidAudioPluginFactory) -> *mut AndroidAudioPlugin {
    let mut h = host();
    let p = (f.instantiate)(f, ID.as_ptr() as *const c_char, &mut h);
    assert!(!p.is_null());
    p
}

fn inst(p: *mut AndroidAudioPlugin) -> &'static Instance {
    melopresto_synth_aap::plugin::instance_for_tests(p).expect("a live instance")
}

fn ext<T>(p: *mut AndroidAudioPlugin, uri: &[u8]) -> *mut T {
    (unsafe { &*p }.get_extension)(p, uri.as_ptr() as *const c_char) as *mut T
}

#[test]
fn the_mapping_policy_lets_both_control_changes_and_parameter_sysex8_reach_process() {
    let f = factory();
    let p = instantiate(f);
    let midi: *mut aap_midi_extension_t =
        ext(p, b"urn://androidaudioplugin.org/extensions/midi2/v3\0");
    let policy = (unsafe { &*midi }.get_mapping_policy)(midi, p);
    assert_eq!(policy & 1, 1, "ACC is the plug-in's own");
    assert_eq!(
        policy & 2,
        2,
        "CC is the plug-in's own: RPN, the MPE Configuration Message and CC 123 reach it"
    );
    assert_eq!(
        policy & 4,
        0,
        "parameter SysEx8 stays the host's parameter carrier"
    );
    (f.release)(f, p);
}

#[test]
fn instantiate_refuses_a_null_host_a_null_id_and_another_plug_ins_id() {
    let f = factory();
    let mut h = host();
    assert!((f.instantiate)(f, std::ptr::null(), &mut h).is_null());
    assert!((f.instantiate)(f, ID.as_ptr() as *const c_char, std::ptr::null_mut()).is_null());
    let other = CString::new("urn:org.example/other").unwrap();
    assert!((f.instantiate)(f, other.as_ptr(), &mut h).is_null());
}

#[test]
fn a_host_plug_in_info_record_without_a_function_is_not_called() {
    let f = factory();
    let p = instantiate(f);
    let info = (unsafe { &*p }.get_plugin_info)(p);
    assert!(info.members.iter().all(|m| m.is_null()));
    (f.release)(f, p);
}

#[test]
fn process_before_prepare_and_a_block_longer_than_prepared_leave_no_old_samples() {
    let f = factory();
    let p = instantiate(f);
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    rig.fb.left.fill(9.0);
    rig.fb.right.fill(9.0);
    (pl.process)(p, &mut rig.buffer, 256, 0);
    assert!(
        rig.fb
            .left
            .iter()
            .chain(rig.fb.right.iter())
            .all(|v| *v == 0.0),
        "process before prepare writes silence"
    );
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    (pl.activate)(p);
    // The host now hands a block of 1000 frames.
    let mut long = Rig::new(1000);
    long.fb.left.fill(9.0);
    long.fb.right.fill(9.0);
    long.words(&[0x2090_4564]);
    (pl.process)(p, &mut long.buffer, 1000, 0);
    assert!(
        long.fb
            .left
            .iter()
            .chain(long.fb.right.iter())
            .all(|v| *v != 9.0),
        "every frame is written"
    );
    assert!(
        long.fb.left[800..].iter().any(|v| v.abs() > 1e-4),
        "the note sounds to the end of the block"
    );
    (pl.deactivate)(p);
    (f.release)(f, p);
}

#[test]
fn a_malformed_event_header_is_read_within_its_capacity() {
    let f = factory();
    let p = instantiate(f);
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    (pl.activate)(p);
    // Header length in bytes, buffer capacity in bytes (header included), and
    // the notes that may be read: whole words within both.
    for (length, capacity, notes) in [
        (1_000_000u32, 64i32, 8usize),
        (6, 8192, 1),
        (7, 40, 1),
        (u32::MAX, 32, 0),
        (4, 0, 0),
    ] {
        // Reset between cases: deactivate, activate, one empty block.
        (pl.deactivate)(p);
        (pl.activate)(p);
        rig.fb.capacity = 8192;
        rig.words(&[]);
        (pl.process)(p, &mut rig.buffer, 256, 0);
        for (k, w) in rig.fb.events[8..].iter_mut().enumerate() {
            *w = 0x2090_0064 | ((30 + (k as u32 % 64)) << 8);
        }
        rig.fb.events[0] = 0;
        rig.fb.events[1] = length;
        rig.fb.capacity = capacity;
        (pl.process)(p, &mut rig.buffer, 256, 0);
        let voices = inst(p).with_audio(|a| a.synth.host_voice_count());
        assert_eq!(voices, notes, "length {length}, capacity {capacity}");
    }
    (f.release)(f, p);
}

#[test]
fn two_instances_sound_independently() {
    let f = factory();
    let a = instantiate(f);
    let b = instantiate(f);
    let (pa, pb) = unsafe { (&*a, &*b) };
    let mut ra = Rig::new(256);
    let mut rb = Rig::new(256);
    (pa.prepare)(a, 48_000, &mut ra.buffer);
    (pb.prepare)(b, 48_000, &mut rb.buffer);
    (pa.activate)(a);
    (pb.activate)(b);
    ra.words(&[0x2090_4564]);
    (pa.process)(a, &mut ra.buffer, 256, 0);
    (pb.process)(b, &mut rb.buffer, 256, 0);
    assert!(ra.fb.left.iter().any(|v| v.abs() > 1e-4));
    assert!(
        rb.fb.left.iter().all(|v| *v == 0.0),
        "the second instance heard no note"
    );
    (f.release)(f, a);
    (f.release)(f, b);
}

fn state_bytes(p: *mut AndroidAudioPlugin) -> Vec<u8> {
    let st: *mut aap_state_extension_t =
        ext(p, b"urn://androidaudioplugin.org/extensions/state/v4\0");
    let e = unsafe { &*st };
    let size = (e.get_state_size)(st, p);
    let mut bytes = vec![0u8; size];
    let mut s = aap_state_t {
        data: bytes.as_mut_ptr() as *mut c_void,
        data_size: size,
    };
    (e.get_state)(st, p, &mut s);
    bytes.truncate(s.data_size);
    bytes
}

fn set_state(p: *mut AndroidAudioPlugin, bytes: &mut [u8]) {
    let st: *mut aap_state_extension_t =
        ext(p, b"urn://androidaudioplugin.org/extensions/state/v4\0");
    let mut s = aap_state_t {
        data: bytes.as_mut_ptr() as *mut c_void,
        data_size: bytes.len(),
    };
    (unsafe { &*st }.set_state)(st, p, &mut s);
}

/// One held note rendered for `blocks` blocks after the words of `first`.
fn hear(p: *mut AndroidAudioPlugin, rig: &mut Rig, first: &[u32], blocks: usize) -> Vec<f32> {
    let pl = unsafe { &*p };
    let mut out = Vec::new();
    rig.words(first);
    (pl.process)(p, &mut rig.buffer, 256, 0);
    out.extend_from_slice(&rig.fb.left);
    rig.words(&[0x2090_4564]);
    for _ in 0..blocks {
        (pl.process)(p, &mut rig.buffer, 256, 0);
        out.extend_from_slice(&rig.fb.left);
        rig.words(&[]);
    }
    out
}

fn rms_difference(a: &[f32], b: &[f32]) -> f64 {
    (a.iter()
        .zip(b)
        .map(|(x, y)| f64::from(x - y).powi(2))
        .sum::<f64>()
        / a.len() as f64)
        .sqrt()
}

fn sounds_like(heard: &[f32], like: &[f32], unlike: &[&[f32]], what: &str) {
    let near = rms_difference(heard, like);
    for other in unlike {
        let far = rms_difference(heard, other);
        assert!(
            near * 4.0 < far,
            "{what}: {near} from the expected sound, {far} from another"
        );
    }
}

/// A fresh instance whose sound is chosen directly (not through the
/// hand-off), with arousal set by its AAP parameter: the reference sound.
fn reference(sound: &str, arousal: u32) -> Vec<f32> {
    let f = factory();
    let p = instantiate(f);
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    (pl.activate)(p);
    let index = inst(p)
        .control()
        .instrument_names()
        .iter()
        .position(|n| n == sound)
        .unwrap() as u32;
    inst(p)
        .with_audio(|a| a.synth.select_instrument(index))
        .unwrap();
    let heard = hear(
        p,
        &mut rig,
        &[0x500F_007E, 0x7F00_0000, arousal_index() as u32, arousal],
        30,
    );
    (f.release)(f, p);
    heard
}

fn arousal_index() -> usize {
    params()
        .iter()
        .position(|p| matches!(p, AapParam::Registry { id, .. } if *id == PARAM_AROUSAL))
        .unwrap()
}

#[test]
fn state_and_presets_round_trip_and_are_adopted_without_allocation() {
    let f = factory();
    let a = instantiate(f);
    let pa = unsafe { &*a };
    let mut rig = Rig::new(256);
    (pa.prepare)(a, 48_000, &mut rig.buffer);
    (pa.activate)(a);
    let names = configured_synth(&library(), false)
        .unwrap()
        .instrument_names();
    let presets: *mut aap_presets_extension_t =
        ext(a, b"urn://androidaudioplugin.org/extensions/presets/v4\0");
    let pe = unsafe { &*presets };
    assert_eq!((pe.get_preset_count)(presets, a) as usize, names.len());
    for (index, name) in names.iter().enumerate() {
        let mut preset = aap_preset_t {
            id: 0,
            name: [0; AAP_PRESETS_EXTENSION_MAX_NAME_LENGTH],
        };
        (pe.get_preset)(
            presets,
            a,
            index as i32,
            &mut preset,
            None,
            std::ptr::null_mut(),
        );
        let got: Vec<u8> = preset
            .name
            .iter()
            .take_while(|c| **c != 0)
            .map(|c| *c as u8)
            .collect();
        assert_eq!(
            (preset.id, String::from_utf8(got).unwrap()),
            (index as i32, name.clone())
        );
    }
    // Arousal high by its AAP index, then the preset "Capiano" through the hand-off.
    let high = 0xF000_0000u32;
    rig.words(&[0x500F_007E, 0x7F00_0000, arousal_index() as u32, high]);
    (pa.process)(a, &mut rig.buffer, 256, 0);
    let capiano = names.iter().position(|n| n == "Capiano").unwrap();
    (pe.set_preset_index)(presets, a, capiano as i32);
    ALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|x| x.set(true));
    rig.words(&[]);
    (pa.process)(a, &mut rig.buffer, 256, 0); // adopts the prepared preset
    ARMED.with(|x| x.set(false));
    assert_eq!(
        ALLOCS.load(Ordering::SeqCst),
        0,
        "adopting a preset allocates nothing on the audio thread"
    );
    let heard_a = hear(a, &mut rig, &[], 30);
    let capiano_high = reference("Capiano", high);
    let others: [&[f32]; 2] = [&reference("Pipes", high), &reference("Capiano", 0)];
    sounds_like(
        &heard_a,
        &capiano_high,
        &others,
        "the adopted preset, with the arousal kept",
    );
    // A second instance takes the state: the preset and the arousal, heard.
    let mut saved = state_bytes(a);
    let b = instantiate(f);
    let pb = unsafe { &*b };
    let mut rb = Rig::new(256);
    (pb.prepare)(b, 48_000, &mut rb.buffer);
    (pb.activate)(b);
    set_state(b, &mut saved);
    ALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|x| x.set(true));
    (pb.process)(b, &mut rb.buffer, 256, 0); // adopts the state
    ARMED.with(|x| x.set(false));
    assert_eq!(
        ALLOCS.load(Ordering::SeqCst),
        0,
        "adopting a state allocates nothing on the audio thread"
    );
    let heard_b = hear(b, &mut rb, &[], 30);
    sounds_like(&heard_b, &capiano_high, &others, "the restored state");
    assert_eq!(
        state_bytes(b),
        saved,
        "the second instance holds the first one's state"
    );
    // A state that cannot be read leaves the state as it was.
    let mut garbage = b"not a state".to_vec();
    set_state(b, &mut garbage);
    (pb.process)(b, &mut rb.buffer, 256, 0);
    assert_eq!(state_bytes(b), saved);
    let _ = (PARAM_BLUE_AXIS, PARAM_INSTRUMENT);
    (f.release)(f, a);
    (f.release)(f, b);
}

#[test]
fn a_state_asked_for_after_only_its_size_is_the_state_now() {
    let f = factory();
    let a = instantiate(f);
    let pa = unsafe { &*a };
    let mut rig = Rig::new(256);
    (pa.prepare)(a, 48_000, &mut rig.buffer);
    (pa.activate)(a);
    let st: *mut aap_state_extension_t =
        ext(a, b"urn://androidaudioplugin.org/extensions/state/v4\0");
    let e = unsafe { &*st };
    let _ = (e.get_state_size)(st, a); // only the size, and no state asked for
    let presets: *mut aap_presets_extension_t =
        ext(a, b"urn://androidaudioplugin.org/extensions/presets/v4\0");
    let names = configured_synth(&library(), false)
        .unwrap()
        .instrument_names();
    let shortest = names
        .iter()
        .enumerate()
        .min_by_key(|(_, n)| n.len())
        .unwrap()
        .0;
    (unsafe { &*presets }.set_preset_index)(presets, a, shortest as i32);
    (pa.process)(a, &mut rig.buffer, 256, 0);
    let now = inst(a).control().state_bytes();
    let mut bytes = vec![0u8; 4096];
    let mut s = aap_state_t {
        data: bytes.as_mut_ptr() as *mut c_void,
        data_size: bytes.len(),
    };
    (e.get_state)(st, a, &mut s);
    bytes.truncate(s.data_size);
    assert_eq!(bytes, now, "the state the host receives is the state now");
    (f.release)(f, a);
}

/// Both channels of `blocks` blocks of one held note on `sound`, the sound
/// chosen directly.
fn stereo(sound: &str, same_pointer: bool, blocks: usize) -> (Vec<f32>, Vec<f32>) {
    let f = factory();
    let p = instantiate(f);
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    if same_pointer {
        rig.fb.channels[1] = rig.fb.channels[0];
    }
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    (pl.activate)(p);
    let index = inst(p)
        .control()
        .instrument_names()
        .iter()
        .position(|n| n == sound)
        .unwrap() as u32;
    inst(p)
        .with_audio(|a| a.synth.select_instrument(index))
        .unwrap();
    let (mut l, mut r) = (Vec::new(), Vec::new());
    rig.words(&[0x2090_4564]);
    for _ in 0..blocks {
        (pl.process)(p, &mut rig.buffer, 256, 0);
        l.extend_from_slice(&rig.fb.left);
        r.extend_from_slice(&rig.fb.right);
        rig.words(&[]);
    }
    (f.release)(f, p);
    (l, r)
}

#[test]
fn one_host_pointer_for_both_channels_is_written_once_with_the_left_channel() {
    // A sound whose two channels differ, so that a second write would show.
    let names = configured_synth(&library(), false)
        .unwrap()
        .instrument_names();
    let sound = names
        .iter()
        .find(|n| {
            let (l, r) = stereo(n, false, 8);
            l != r
        })
        .expect("a sound with two different channels")
        .clone();
    let (left, _) = stereo(&sound, false, 8);
    let (shared, _) = stereo(&sound, true, 8);
    assert_eq!(
        shared, left,
        "{sound}: the shared buffer holds the left channel"
    );
}

#[test]
fn the_state_bytes_are_the_ones_whose_size_was_stated() {
    let f = factory();
    let a = instantiate(f);
    let pa = unsafe { &*a };
    let mut rig = Rig::new(256);
    (pa.prepare)(a, 48_000, &mut rig.buffer);
    (pa.activate)(a);
    let st: *mut aap_state_extension_t =
        ext(a, b"urn://androidaudioplugin.org/extensions/state/v4\0");
    let e = unsafe { &*st };
    let size = (e.get_state_size)(st, a);
    // A preset with a longer name changes the state between the two calls.
    let presets: *mut aap_presets_extension_t =
        ext(a, b"urn://androidaudioplugin.org/extensions/presets/v4\0");
    let names = configured_synth(&library(), false)
        .unwrap()
        .instrument_names();
    let longest = names
        .iter()
        .enumerate()
        .max_by_key(|(_, n)| n.len())
        .unwrap()
        .0;
    (unsafe { &*presets }.set_preset_index)(presets, a, longest as i32);
    (pa.process)(a, &mut rig.buffer, 256, 0);
    let mut bytes = vec![0u8; size];
    let mut s = aap_state_t {
        data: bytes.as_mut_ptr() as *mut c_void,
        data_size: size,
    };
    (e.get_state)(st, a, &mut s);
    assert_eq!(
        s.data_size, size,
        "the host receives the state whose size it was told"
    );
    (f.release)(f, a);
}

#[test]
fn control_calls_from_another_thread_while_blocks_are_processed() {
    let f = factory();
    let a = instantiate(f);
    let mut rig = Rig::new(256);
    let pa = unsafe { &*a };
    (pa.prepare)(a, 48_000, &mut rig.buffer);
    (pa.activate)(a);
    let plugin = a as usize;
    let control = std::thread::spawn(move || {
        let p = plugin as *mut AndroidAudioPlugin;
        let pl = unsafe { &*p };
        let presets: *mut aap_presets_extension_t =
            ext(p, b"urn://androidaudioplugin.org/extensions/presets/v4\0");
        let mut prep = Rig::new(256);
        let started = std::time::Instant::now();
        let mut round = 0;
        // Until a block has met a control call holding the audio side (or 20 s).
        while inst(p).excluded_blocks() == 0 && started.elapsed().as_secs() < 20 || round < 50 {
            (unsafe { &*presets }.set_preset_index)(presets, p, round % 5);
            let mut bytes = state_bytes(p);
            set_state(p, &mut bytes);
            // prepare reallocates what process uses: it holds the exclusion.
            (pl.prepare)(p, 48_000, &mut prep.buffer);
            if round % 20 == 0 {
                (pl.deactivate)(p);
                (pl.activate)(p);
            }
            round += 1;
        }
    });
    while !control.is_finished() {
        for words in [[0x2090_4564u32], [0x2080_4500]] {
            rig.fb.left.fill(9.0);
            rig.fb.right.fill(9.0);
            rig.words(&words);
            (pa.process)(a, &mut rig.buffer, 256, 0);
            assert!(
                rig.fb
                    .left
                    .iter()
                    .chain(rig.fb.right.iter())
                    .all(|v| v.is_finite() && *v != 9.0),
                "every frame written"
            );
        }
    }
    control.join().unwrap();
    assert!(
        inst(a).excluded_blocks() > 0,
        "some blocks met a control call holding the audio side"
    );
    (f.release)(f, a);
}

#[test]
fn a_note_off_lost_while_prepare_holds_the_audio_side_leaves_no_note_sounding() {
    let f = factory();
    let p = instantiate(f);
    let i = inst(p);
    i.prepare(48_000.0, 256).unwrap();
    i.activate();
    let mut l = vec![0.0f32; 256];
    let mut r = vec![0.0f32; 256];
    i.render(&[0x2090_4564], &mut [&mut l[..], &mut r[..]], 256);
    assert!(l.iter().any(|v| v.abs() > 1e-4), "the note sounds");
    // The Note Off arrives while a prepare holds the audio side: lost, block silent.
    i.with_audio(|_| {
        assert!(!i.render(&[0x2080_4500], &mut [&mut l[..], &mut r[..]], 256));
    });
    assert!(l.iter().all(|v| *v == 0.0));
    // That prepare resets every voice, so nothing sounds after it.
    i.prepare(48_000.0, 256).unwrap();
    for _ in 0..4 {
        i.render(&[], &mut [&mut l[..], &mut r[..]], 256);
        assert!(
            l.iter().chain(r.iter()).all(|v| *v == 0.0),
            "no note is left sounding"
        );
    }
    (f.release)(f, p);
}

// --- MPE zones ---------------------------------------------------------------------------------

#[test]
fn a_bend_on_the_zones_master_channel_moves_every_note_of_the_zone() {
    let mut d = UmpDecoder::new(48_000.0, params());
    // Lower zone, 15 member channels; a member bend of +31 cents before its note.
    let member_bend = (8192.0 + 31.0 / 4800.0 * 8192.0_f64).round() as u32;
    let ops = decode(
        &mut d,
        &[
            0x20B0_6500,
            0x20B0_6406,
            0x20B0_060F,
            bend14(1, member_bend),
            0x2091_4564,
        ],
    );
    let start = starts(&ops)[0];
    // A master-channel bend of +100 cents (half of its 200) applies on top.
    let o = offsets(&decode(&mut d, &[bend14(0, 12288)]));
    assert_eq!(o.len(), 1, "the member's note is retuned");
    let now = start * (f64::from(o[0]) / 1200.0).exp2();
    assert!(
        (cents(440.0, now) - 131.0).abs() < 0.6,
        "{}",
        cents(440.0, now)
    );
    // A note started while the master bend is held starts with it.
    let ops = decode(&mut d, &[0x2092_4564]);
    assert!((cents(440.0, starts(&ops)[0]) - 100.0).abs() < 0.01);
}

#[test]
fn all_notes_off_on_the_zones_master_channel_ends_the_zones_notes() {
    let mut d = UmpDecoder::new(48_000.0, params());
    decode(
        &mut d,
        &[
            0x20B0_6500,
            0x20B0_6406,
            0x20B0_0603,
            0x2091_4564,
            0x2092_4664,
            0x2095_4764,
        ],
    );
    // Channel 5 is outside a three-channel zone: it keeps its note.
    let ops = decode(&mut d, &[0x20B0_7B00]);
    assert_eq!(ends(&ops), 2, "{ops:?}");
    let ops = decode(&mut d, &[0x20B0_7800]); // all sound off on the master
    assert!(
        !ops.iter().any(|o| matches!(o.op, SynthOp::Reset)),
        "a note is still held on channel 5"
    );
}
