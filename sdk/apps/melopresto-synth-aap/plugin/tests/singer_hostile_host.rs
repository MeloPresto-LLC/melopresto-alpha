// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! For MeloPresto Singer, as `hostile_host.rs` for MeloPresto Synth: the same instance code.
//! The plug-in's service is exported: any installed app can bind it and call
//! it with values of its own choosing. Each value the caller controls is
//! bounded, and a hostile value is refused or clamped, never followed out of
//! range: a block longer than the host's buffer, a prepared size beyond the
//! stated maximum, event buffers whose stated length or capacity is wrong,
//! a cut-short packet, a state larger than the stated maximum, parameter and
//! preset indices out of range. (The cap on instances is in its own test
//! binary, `instance_cap.rs`, so that other tests' instances do not count.)

use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melopresto_synth_aap::aap::*;
use melopresto_synth_aap::plugin::{
    set_library_text, GetAndroidAudioPluginFactory, MAX_BLOCK_FRAMES, MAX_STATE_BYTES,
};
use melopresto_synth_aap::engine::Control;
use std::ffi::{c_char, c_int, c_void};

/// An instance of MeloPresto Singer.
type Instance = melopresto_synth_aap::plugin::Instance<melopresto_synth_aap::singer::SingerEngine>;

const ID: &[u8] = b"urn:org.melopresto/singer\0";
/// Written after each output channel's frames, and never to be written.
const GUARD: f32 = 7.0;
const GUARD_FRAMES: usize = 4096;

fn library() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    library_text_from_dir(&dir).expect("Sounds/library reads")
}

struct FakeBuffer {
    /// What the buffer states it holds.
    frames: i32,
    capacity: i32,
    events: Vec<u32>,
    /// `frames` frames, then `GUARD_FRAMES` guard frames.
    left: Vec<f32>,
    right: Vec<f32>,
    channels: [*mut f32; 2],
    out_events: Vec<u32>,
}

fn fake(b: *mut aap_buffer_t) -> &'static mut FakeBuffer {
    unsafe { &mut *((*b).impl_ as *mut FakeBuffer) }
}
extern "C" fn num_frames(b: *mut aap_buffer_t) -> i32 {
    fake(b).frames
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
    fn new(frames: i32) -> Self {
        let room = frames.max(0) as usize + GUARD_FRAMES;
        let mut fb = Box::new(FakeBuffer {
            frames,
            capacity: 8192,
            events: vec![0; 2048],
            left: vec![GUARD; room],
            right: vec![GUARD; room],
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

    fn guard_intact(&self) -> bool {
        let n = self.fb.frames.max(0) as usize;
        self.fb.left[n..].iter().chain(self.fb.right[n..].iter()).all(|v| *v == GUARD)
    }
}

fn host() -> AndroidAudioPluginHost {
    AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None }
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
    melopresto_synth_aap::plugin::singer_for_tests(p).expect("a live instance")
}

#[test]
fn a_block_longer_than_the_hosts_buffer_writes_only_the_buffers_frames() {
    let f = factory();
    let p = instantiate(f);
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    (pl.activate)(p);
    // The caller states a block four times the buffer it prepared and maps.
    (pl.process)(p, &mut rig.buffer, 1024, 0);
    assert!(rig.guard_intact(), "frames past the host buffer were written");
    // A buffer that states a negative size, or none, is written nowhere.
    let mut negative = Rig::new(-5);
    (pl.process)(p, &mut negative.buffer, 64, 0);
    assert!(negative.guard_intact());
    let mut none = Rig::new(64);
    none.buffer.num_frames = None;
    (pl.process)(p, &mut none.buffer, 64, 0);
    assert!(none.fb.left.iter().all(|v| *v == GUARD), "a buffer that states no size is not written");
    (f.release)(f, p);
}

#[test]
fn a_prepared_size_beyond_the_stated_maximum_is_refused_before_any_allocation() {
    let f = factory();
    let p = instantiate(f);
    let i = inst(p);
    assert!(i.prepare(48_000.0, MAX_BLOCK_FRAMES as u32).is_ok());
    assert_eq!(i.prepared_frames(), MAX_BLOCK_FRAMES);
    for hostile in [MAX_BLOCK_FRAMES as u32 + 1, 1 << 24, u32::MAX] {
        assert!(i.prepare(48_000.0, hostile).is_err(), "{hostile} frames were prepared");
        assert_eq!(i.prepared_frames(), 0, "a refused prepare leaves the instance unprepared");
    }
    // Through the C entry point: a buffer stating i32::MAX frames prepares nothing.
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    rig.fb.frames = i32::MAX;
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    assert_eq!(i.prepared_frames(), 0);
    rig.fb.frames = 256;
    (pl.activate)(p);
    (pl.process)(p, &mut rig.buffer, 256, 0);
    assert!(rig.guard_intact());
    assert!(rig.fb.left[..256].iter().all(|v| *v == 0.0), "an unprepared instance writes silence");
    (f.release)(f, p);
}

#[test]
fn event_buffers_with_a_wrong_length_or_capacity_are_read_within_both() {
    let f = factory();
    let p = instantiate(f);
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    (pl.activate)(p);
    // Every word after the header is a note start; the header states `length` bytes and the
    // buffer `capacity` bytes, header included. The events vector itself is 8 KiB.
    for (length, capacity) in [
        (u32::MAX, 8192),          // a length far beyond the buffer
        (1 << 20, 8192),           // a length beyond the capacity
        (4, -1),                   // a negative capacity
        (4, 16),                   // a capacity smaller than the header
        (6, 8192),                 // a length that cuts a word
    ] {
        for (k, w) in rig.fb.events[8..].iter_mut().enumerate() {
            *w = 0x2090_0064 | ((30 + (k as u32 % 64)) << 8);
        }
        rig.fb.events[1] = length;
        rig.fb.capacity = capacity;
        (pl.process)(p, &mut rig.buffer, 256, 0);
        assert!(rig.guard_intact(), "length {length}, capacity {capacity}");
    }
    // A packet cut short at the end of the stated words is skipped, not read past.
    rig.fb.capacity = 8192;
    rig.fb.events[8] = 0x4090_3C00; // a MIDI 2.0 Note On: two words
    rig.fb.events[1] = 4; // only its first word is stated
    (pl.deactivate)(p);
    (pl.activate)(p);
    (pl.process)(p, &mut rig.buffer, 256, 0);
    (pl.process)(p, &mut rig.buffer, 256, 0);
    assert_eq!(inst(p).with_audio(|a| a.synth.held_notes()), 0);
    (f.release)(f, p);
}

#[test]
fn a_state_larger_than_the_stated_maximum_is_refused_without_being_read() {
    let f = factory();
    let p = instantiate(f);
    let st = (unsafe { &*p }.get_extension)(p, b"urn://androidaudioplugin.org/extensions/state/v4\0".as_ptr() as *const c_char)
        as *mut aap_state_extension_t;
    let e = unsafe { &*st };
    let before = inst(p).control().state_bytes();
    // A size beyond the maximum with a buffer far smaller: read, it would run off the buffer.
    let mut small = vec![0u8; 16];
    let mut s = aap_state_t { data: small.as_mut_ptr() as *mut c_void, data_size: MAX_STATE_BYTES + 1 };
    (e.set_state)(st, p, &mut s);
    let mut huge = aap_state_t { data: small.as_mut_ptr() as *mut c_void, data_size: usize::MAX };
    (e.set_state)(st, p, &mut huge);
    assert_eq!(inst(p).control().state_bytes(), before, "the state is unchanged");
    // get_state with a buffer smaller than the state writes nothing and says so.
    let mut tiny = [0u8; 1];
    let mut out = aap_state_t { data: tiny.as_mut_ptr() as *mut c_void, data_size: 1 };
    (e.get_state)(st, p, &mut out);
    assert_eq!(out.data_size, 0);
    (f.release)(f, p);
}

#[test]
fn preset_and_parameter_indices_out_of_range_are_refused() {
    let f = factory();
    let p = instantiate(f);
    let pr = (unsafe { &*p }.get_extension)(p, b"urn://androidaudioplugin.org/extensions/presets/v4\0".as_ptr() as *const c_char)
        as *mut aap_presets_extension_t;
    let e = unsafe { &*pr };
    let mut preset = aap_preset_t { id: 0, name: [0; AAP_PRESETS_EXTENSION_MAX_NAME_LENGTH] };
    for index in [-1, i32::MIN, 1_000_000, i32::MAX] {
        (e.get_preset)(pr, p, index, &mut preset, None, std::ptr::null_mut());
        assert_eq!(preset.id, -1, "preset {index}");
        (e.set_preset_index)(pr, p, index);
    }
    // An AAP parameter change for an index the plug-in does not have is not followed.
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    (pl.activate)(p);
    let words = [0x5000_007E, 0x7F00_0000, 0x0000_FFFF, 0xFFFF_FFFF];
    rig.fb.events[8..12].copy_from_slice(&words);
    rig.fb.events[1] = 16;
    (pl.process)(p, &mut rig.buffer, 256, 0);
    assert!(rig.guard_intact());
    (f.release)(f, p);
}

#[test]
fn a_refused_prepare_after_a_good_one_leaves_the_instance_unprepared_with_nothing_half_applied() {
    let f = factory();
    let p = instantiate(f);
    let i = inst(p);
    i.prepare(48_000.0, 256).expect("a good prepare");
    // 22,049 Hz and 8,000 Hz are within what an instance may ask an engine for and below what
    // MeloSinger sings at: the singer itself refuses them.
    for hostile in [7_999.0, 8_000.0, 22_049.0, 192_001.0, 1.0e9, f64::NAN, -48_000.0] {
        assert!(i.prepare(hostile, 256).is_err(), "{hostile} Hz was prepared");
        assert_eq!(i.prepared_frames(), 0, "{hostile} Hz left the instance prepared");
        assert_eq!(i.with_audio(|a| a.synth.sample_rate()), 48_000.0, "{hostile} Hz was half applied");
    }
    // The bounds are the sound engine's own: its lowest and highest rates are prepared.
    for edge in [22_050.0, 192_000.0] {
        assert!(i.prepare(edge, 256).is_ok(), "{edge} Hz was refused");
    }
    (f.release)(f, p);
}

#[test]
fn the_words_decoded_in_one_block_are_capped_and_the_rest_counted() {
    use melopresto_synth_aap::plugin::MAX_WORDS_PER_BLOCK;
    let f = factory();
    let p = instantiate(f);
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    rig.fb.events = vec![0; 8 + 60_000];
    rig.fb.capacity = (rig.fb.events.len() * 4) as i32;
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    (pl.activate)(p);
    // MPE configuration messages (RPN 6 on every channel), the costliest packet to decode.
    for (k, w) in rig.fb.events[8..].iter_mut().enumerate() {
        let channel = (k / 4 % 16) as u32;
        *w = match k % 4 {
            0 => 0x20B0_6500 | (channel << 16),
            1 => 0x20B0_6406 | (channel << 16),
            2 => 0x20B0_060F | (channel << 16),
            _ => 0x20B0_2600 | (channel << 16),
        };
    }
    rig.fb.events[1] = (60_000 * 4) as u32;
    (pl.process)(p, &mut rig.buffer, 256, 0);
    let (decoded, dropped) = inst(p).with_audio(|a| (a.last_decode().words, a.last_decode().dropped_words));
    assert!(decoded as usize <= MAX_WORDS_PER_BLOCK, "{decoded} words were decoded in one block");
    assert_eq!(decoded + dropped, 60_000, "every word beyond the cap is counted");
    assert!(rig.guard_intact());
    (f.release)(f, p);
}

#[test]
fn a_stated_state_in_every_block_is_taken_up_at_a_bounded_rate() {
    use melopresto_synth_aap::plugin::MIN_STATE_INTERVAL_MS;
    use std::sync::atomic::Ordering;
    let f = factory();
    let p = instantiate(f);
    let i = inst(p);
    let shared = i.native();
    let start = std::time::Instant::now();
    let mut generation = 1u64;
    while start.elapsed() < std::time::Duration::from_millis(400) {
        shared.publish(&[0u8; 64], generation);
        generation += 1;
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    std::thread::sleep(std::time::Duration::from_millis(50));
    let taken = shared.taken_states.load(Ordering::Relaxed);
    let bound = 450 / MIN_STATE_INTERVAL_MS + 2;
    assert!(taken <= bound, "{taken} states were taken up in 450 ms (at most {bound})");
    assert!(taken >= 1);
    (f.release)(f, p);
}

#[test]
fn a_process_refused_because_another_is_in_flight_writes_nothing_at_all() {
    let f = factory();
    let p = instantiate(f);
    let pl = unsafe { &*p };
    let mut rig = Rig::new(256);
    (pl.prepare)(p, 48_000, &mut rig.buffer);
    (pl.activate)(p);
    rig.fb.out_events[1] = 77;
    let held = inst(p).hold_in_flight_for_tests();
    (pl.process)(p, &mut rig.buffer, 256, 0);
    drop(held);
    assert_eq!(rig.fb.out_events[1], 77, "the refused call wrote the output event header");
    assert!(rig.fb.left.iter().chain(rig.fb.right.iter()).all(|v| *v == GUARD), "the refused call wrote audio");
    (pl.process)(p, &mut rig.buffer, 256, 0);
    assert_eq!(rig.fb.out_events[1], 0, "a call that runs states an empty output");
    (f.release)(f, p);
}
