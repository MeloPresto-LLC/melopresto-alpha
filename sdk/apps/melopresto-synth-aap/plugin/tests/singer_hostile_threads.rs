// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! For MeloPresto Singer, as `hostile_threads.rs` for MeloPresto Synth: the same instance code.
//! A hostile host calls anything from any thread at any time: several
//! threads call `process` on one instance at once, while others prepare it,
//! deactivate and activate it, and get and set its state and preset. The
//! instance makes its own guarantee (one call in flight touches what the
//! instance shares; any other returns silence or is refused, never waits
//! without bound): every block written stays within its own buffer, and
//! nothing is read after it is freed (run under AddressSanitizer, as the
//! plug-in README says).

use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melopresto_synth_aap::aap::*;
use melopresto_synth_aap::plugin::{set_library_text, GetAndroidAudioPluginFactory};
use std::ffi::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const ID: &[u8] = b"urn:org.melopresto/singer\0";
const FRAMES: usize = 128;
const GUARD: f32 = 7.0;
/// Threads calling `process` at once (with one, no call overlaps another and the test fails).
const PROCESS_THREADS: usize = 4;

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
extern "C" fn num_frames(_b: *mut aap_buffer_t) -> i32 {
    FRAMES as i32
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

struct Rig {
    fb: Box<FakeBuffer>,
    buffer: aap_buffer_t,
}

impl Rig {
    /// A buffer whose input holds `notes` MIDI 1.0 note starts and ends.
    fn new(seed: u32) -> Self {
        let mut events = vec![0u32; 2048];
        let notes = 200usize;
        for k in 0..notes {
            let key = 30 + ((seed + k as u32) % 60);
            events[8 + k] = if k % 2 == 0 { 0x2090_0064 | (key << 8) } else { 0x2080_0000 | (key << 8) };
        }
        events[1] = (notes * 4) as u32;
        let mut fb = Box::new(FakeBuffer {
            events,
            left: vec![GUARD; FRAMES + 256],
            right: vec![GUARD; FRAMES + 256],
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
        self.fb.left[FRAMES..].iter().chain(self.fb.right[FRAMES..].iter()).all(|v| *v == GUARD)
    }
}

struct Plugin(*mut AndroidAudioPlugin);
unsafe impl Send for Plugin {}
unsafe impl Sync for Plugin {}

/// One buffer for every call on the instance, as the AAP library has one per instance.
struct Shared(Box<Rig>);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

fn ext<T>(p: *mut AndroidAudioPlugin, uri: &[u8]) -> *mut T {
    (unsafe { &*p }.get_extension)(p, uri.as_ptr() as *const c_char) as *mut T
}

fn control_loop(p: *mut AndroidAudioPlugin, rig: *mut Rig, stop: &AtomicBool, seed: i32) {
    let pl = unsafe { &*p };
    let st: *mut aap_state_extension_t = ext(p, b"urn://androidaudioplugin.org/extensions/state/v4\0");
    let pr: *mut aap_presets_extension_t = ext(p, b"urn://androidaudioplugin.org/extensions/presets/v4\0");
    let mut k = seed;
    while !stop.load(Ordering::Relaxed) {
        (pl.prepare)(p, 48_000, unsafe { &mut (*rig).buffer });
        (pl.deactivate)(p);
        (pl.activate)(p);
        let e = unsafe { &*st };
        let size = (e.get_state_size)(st, p);
        let mut bytes = vec![0u8; size.max(1)];
        let mut s = aap_state_t { data: bytes.as_mut_ptr() as *mut c_void, data_size: size };
        (e.get_state)(st, p, &mut s);
        let mut back = aap_state_t { data: bytes.as_mut_ptr() as *mut c_void, data_size: s.data_size };
        (e.set_state)(st, p, &mut back);
        (unsafe { &*pr }.set_preset_index)(pr, p, k % 4);
        k += 1;
    }
}

/// Four threads call `process` on one instance with the instance's one buffer, two threads make
/// control calls, and the instance is released while they still call: calls overlap (some are
/// refused), nothing is written past the buffer, and nothing is used after it is freed (run under
/// AddressSanitizer).
#[test]
fn calls_from_many_threads_at_once_on_one_instance_and_a_release_among_them_are_safe() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    set_library_text(library_text_from_dir(&dir).expect("Sounds/library reads"));
    let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
    let mut host = AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None };
    let p = (factory.instantiate)(factory, ID.as_ptr() as *const c_char, &mut host);
    assert!(!p.is_null());
    let plugin = Arc::new(Plugin(p));
    let shared = Arc::new(Shared(Box::new(Rig::new(0))));
    let rig = &*shared.0 as *const Rig as *mut Rig;
    {
        let pl = unsafe { &*p };
        (pl.prepare)(p, 48_000, unsafe { &mut (*rig).buffer });
        (pl.activate)(p);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let mut threads = Vec::new();
    for _ in 0..PROCESS_THREADS {
        let (plugin, stop, shared) = (Arc::clone(&plugin), Arc::clone(&stop), Arc::clone(&shared));
        threads.push(std::thread::spawn(move || {
            let p = plugin.0;
            let rig = &*shared.0 as *const Rig as *mut Rig;
            let pl = unsafe { &*p };
            while !stop.load(Ordering::Relaxed) {
                (pl.process)(p, unsafe { &mut (*rig).buffer }, FRAMES as i32, 0);
            }
        }));
    }
    for seed in 0..2 {
        let (plugin, stop, shared) = (Arc::clone(&plugin), Arc::clone(&stop), Arc::clone(&shared));
        threads.push(std::thread::spawn(move || {
            let rig = &*shared.0 as *const Rig as *mut Rig;
            control_loop(plugin.0, rig, &stop, seed);
        }));
    }
    std::thread::sleep(std::time::Duration::from_millis(1200));
    // Calls of `process` on the instance refused because another `process` was in flight, counted by
    // the instance itself before it is released (after release every call is refused, overlap or
    // not; control calls and prepares refused by each other are not counted).
    let overlapped = melopresto_synth_aap::plugin::singer_for_tests(p).expect("live").refused_processes();
    // Released while every thread still calls.
    (factory.release)(factory, p);
    std::thread::sleep(std::time::Duration::from_millis(300));
    stop.store(true, Ordering::Relaxed);
    for thread in threads {
        thread.join().expect("a calling thread");
    }
    assert!(shared.0.guard_intact(), "a block was written past the buffer");
    assert!(overlapped > 0, "no process was refused before the release: the calls of process never overlapped");
}
