// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! For MeloPresto Singer, as `refusals.rs` for MeloPresto Synth: the same instance code.
//! A `prepare` refused because something else was busy leaves the instance unprepared and silent,
//! and a panic inside the audio side's exclusion gives the exclusion back.

use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melopresto_synth_aap::aap::AndroidAudioPluginHost;
use melopresto_synth_aap::engine::Control;
use std::ffi::CString;
use std::sync::Arc;

/// An instance of MeloPresto Singer.
type Instance = melopresto_synth_aap::plugin::Instance<melopresto_synth_aap::singer::SingerEngine>;

fn plug_in() -> Arc<Instance> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    let host = AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None };
    Arc::new(Instance::new_singer(&library_text_from_dir(&dir).unwrap(), CString::new("urn:org.melopresto/singer").unwrap(), host).unwrap())
}

fn sounds(i: &Instance) -> bool {
    let mut l = vec![0.0f32; 256];
    let mut r = vec![0.0f32; 256];
    i.render(&[0x2090_3C64], &mut [&mut l[..], &mut r[..]], 256)
}

#[test]
fn a_prepare_refused_because_another_control_call_was_in_flight_leaves_the_instance_unprepared() {
    let i = plug_in();
    i.prepare(48_000.0, 256).unwrap();
    i.activate();
    // The holder takes the control lock, says so, and keeps it until told to let go.
    let (taken_tx, taken_rx) = std::sync::mpsc::channel();
    let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
    let holder = {
        let i = Arc::clone(&i);
        std::thread::spawn(move || {
            i.control_call("hold", || {
                taken_tx.send(()).unwrap();
                go_rx.recv().unwrap();
            })
            .unwrap();
        })
    };
    taken_rx.recv().unwrap();
    assert!(i.prepare(44_100.0, 512).is_err(), "prepare was not refused");
    assert_eq!(i.prepared_frames(), 0, "the refused prepare left the old preparation in place");
    assert!(!sounds(&i), "the refused prepare left the instance sounding");
    go_tx.send(()).unwrap();
    holder.join().unwrap();
    i.prepare(48_000.0, 256).unwrap();
    assert!(sounds(&i), "a successful prepare sounds again");
}

#[test]
fn a_panic_holding_the_audio_side_gives_it_back() {
    let i = plug_in();
    i.prepare(48_000.0, 256).unwrap();
    i.activate();
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| i.with_audio(|_| panic!("inside the exclusion"))));
    assert!(caught.is_err());
    assert!(sounds(&i), "the exclusion was left held");
}

#[test]
fn a_panic_inside_prepare_leaves_the_instance_unprepared() {
    let i = plug_in();
    i.prepare(48_000.0, 256).unwrap();
    i.activate();
    i.arm_fault_for_tests(melopresto_synth_aap::plugin::test_faults::PANIC_IN_PREPARE);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| i.prepare(48_000.0, 256)));
    assert!(caught.is_err());
    assert_eq!(i.prepared_frames(), 0, "a prepare that panicked left the instance prepared");
    assert!(!sounds(&i));
}

/// The outcome of the latest prepare wins, whatever order the calls finish in.
#[test]
fn an_earlier_prepare_that_states_last_does_not_overwrite_a_later_one() {
    use melopresto_synth_aap::plugin::Latest;
    let latest = Latest::new(false);
    latest.record(1, true); // A begins
    latest.record(2, true); // B begins
    latest.record(2, true); // B refused
    latest.record(1, false); // A succeeds, but after B stated
    assert!(latest.get(), "an earlier prepare's success overwrote a later prepare's refusal");
    latest.record(3, true);
    latest.record(3, false);
    assert!(!latest.get());
}

#[test]
fn a_poisoned_state_lock_still_gives_the_state() {
    use melopresto_synth_aap::aap::*;
    let i = plug_in();
    i.poison_stated_state_for_tests();
    let want = i.control().state_bytes();
    assert!(!want.is_empty());
    // Through the C entry points, as a host asks for the state.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    melopresto_synth_aap::plugin::set_library_text(library_text_from_dir(&dir).unwrap());
    let factory = unsafe { &mut *melopresto_synth_aap::plugin::GetAndroidAudioPluginFactory() };
    let mut host = AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None };
    let p = (factory.instantiate)(factory, b"urn:org.melopresto/singer\0".as_ptr() as *const std::ffi::c_char, &mut host);
    melopresto_synth_aap::plugin::singer_for_tests(p).unwrap().poison_stated_state_for_tests();
    let st = (unsafe { &*p }.get_extension)(p, b"urn://androidaudioplugin.org/extensions/state/v4\0".as_ptr() as *const std::ffi::c_char)
        as *mut aap_state_extension_t;
    let e = unsafe { &*st };
    let size = (e.get_state_size)(st, p);
    let mut bytes = vec![0u8; size];
    let mut s = aap_state_t { data: bytes.as_mut_ptr() as *mut std::ffi::c_void, data_size: size };
    (e.get_state)(st, p, &mut s);
    assert_eq!(s.data_size, size, "a poisoned lock made get_state write nothing");
    (factory.release)(factory, p);
}

/// What `hostile_threads` reads as proof that calls of `process` overlapped counts refusals of
/// `process` only: a `prepare` refused while no `process` ran adds nothing to it.
#[test]
fn a_refused_prepare_is_not_counted_as_an_overlapping_process() {
    let i = plug_in();
    i.prepare(48_000.0, 256).unwrap();
    let (taken_tx, taken_rx) = std::sync::mpsc::channel();
    let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
    let holder = {
        let i = Arc::clone(&i);
        std::thread::spawn(move || {
            i.control_call("hold", || {
                taken_tx.send(()).unwrap();
                go_rx.recv().unwrap();
            })
            .unwrap();
        })
    };
    taken_rx.recv().unwrap();
    assert!(i.prepare(44_100.0, 512).is_err(), "prepare was not refused");
    go_tx.send(()).unwrap();
    holder.join().unwrap();
    assert!(i.refused_calls() >= 1, "the refused prepare was not counted at all");
    assert_eq!(i.refused_processes(), 0, "a refused prepare was counted where hostile_threads looks for overlapping calls of process");
}
