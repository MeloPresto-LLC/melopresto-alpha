// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! For MeloPresto Singer, as `instance_cap.rs` for MeloPresto Synth: the same instance code.
//! Its own test binary, so that only these instances count: one process
//! serves at most `MAX_INSTANCES` instances, and a host asking for more is
//! refused cleanly (no instance, the others unharmed); a released instance
//! makes room again.

use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melopresto_synth_aap::aap::AndroidAudioPluginHost;
use melopresto_synth_aap::plugin::{live_instances, set_library_text, GetAndroidAudioPluginFactory, MAX_INSTANCES};
use std::ffi::c_char;
use std::sync::Mutex;

/// The two tests share the process's instance count: one runs at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

#[test]
fn instances_beyond_the_cap_are_refused_and_a_released_one_makes_room() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    set_library_text(library_text_from_dir(&dir).expect("Sounds/library reads"));
    let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
    let mut host = AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None };
    let id = b"urn:org.melopresto/singer\0".as_ptr() as *const c_char;
    let made: Vec<_> = (0..MAX_INSTANCES).map(|_| (factory.instantiate)(factory, id, &mut host)).collect();
    assert!(made.iter().all(|p| !p.is_null()));
    for _ in 0..3 {
        assert!((factory.instantiate)(factory, id, &mut host).is_null(), "an instance beyond the cap was made");
    }
    (factory.release)(factory, made[0]);
    let again = (factory.instantiate)(factory, id, &mut host);
    assert!(!again.is_null(), "a released instance makes room");
    (factory.release)(factory, again);
    for p in &made[1..] {
        (factory.release)(factory, *p);
    }
    assert_eq!(live_instances(), 0, "every place was given back");
}

/// When the service's last client is gone (a host that died without releasing), every instance is freed
/// and its place given back; a call made afterwards with an old instance's pointer is refused, and the
/// library's own late release of it is harmless.
#[test]
fn releasing_every_instance_gives_every_place_back_and_old_pointers_are_refused() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    set_library_text(library_text_from_dir(&dir).expect("Sounds/library reads"));
    let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
    let mut host = AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None };
    let id = b"urn:org.melopresto/singer\0".as_ptr() as *const c_char;
    let made: Vec<_> = (0..3).map(|_| (factory.instantiate)(factory, id, &mut host)).collect();
    assert_eq!(live_instances(), 3);
    assert_eq!(melopresto_synth_aap::plugin::release_all(), 3);
    assert_eq!(live_instances(), 0, "a place was kept by an instance of a host that is gone");
    for p in &made {
        assert!(melopresto_synth_aap::plugin::singer_for_tests(*p).is_none());
        (unsafe { &**p }.activate)(*p);
        (factory.release)(factory, *p);
    }
    assert_eq!(live_instances(), 0);
}

/// A release whose wait runs out (a call still under way) neither frees the instance nor gives its
/// place back; once the last call leaves, the reaper frees it (not the thread that made the call).
#[test]
fn an_instance_a_call_still_holds_at_release_keeps_its_place_until_the_call_leaves() {
    use melopresto_synth_aap::plugin::{hold_call_for_tests, instances_left_allocated};
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    set_library_text(library_text_from_dir(&dir).expect("Sounds/library reads"));
    let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
    let mut host = AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None };
    let p = (factory.instantiate)(factory, b"urn:org.melopresto/singer\0".as_ptr() as *const c_char, &mut host);
    let call = hold_call_for_tests(p).expect("a live instance");
    (factory.release)(factory, p); // waits RELEASE_WAIT_MS, then gives up
    assert_eq!(live_instances(), 1, "the place of an instance still allocated was given back");
    assert_eq!(instances_left_allocated(), 1);
    let _ = melopresto_synth_aap::plugin::freed_on_for_tests();
    drop(call);
    assert!(until_none_served(), "the last call to leave did not have it freed");
    assert_eq!(instances_left_allocated(), 0);
    let freed = melopresto_synth_aap::plugin::freed_on_for_tests();
    assert_eq!(freed.len(), 1);
    assert_ne!(freed[0], std::thread::current().id(), "freed on the thread that made the call");
}

fn one_instance() -> (&'static mut melopresto_synth_aap::aap::AndroidAudioPluginFactory, *mut melopresto_synth_aap::aap::AndroidAudioPlugin) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    set_library_text(library_text_from_dir(&dir).expect("Sounds/library reads"));
    let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
    let mut host = AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None };
    let p = (factory.instantiate)(factory, b"urn:org.melopresto/singer\0".as_ptr() as *const c_char, &mut host);
    assert!(!p.is_null());
    (factory, p)
}

struct Plugin(*mut melopresto_synth_aap::aap::AndroidAudioPlugin);
unsafe impl Send for Plugin {}

/// Waits (at most 5 s) until no instance is served: a freeing handed to another thread has finished.
fn until_none_served() -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while live_instances() != 0 {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    true
}

/// A call under way when `release` begins, which leaves inside the wait: `release` frees the instance
/// itself, on its own thread, before it returns; the count of instances left allocated stays 0 (it
/// never wraps), and the thread that served the call never frees.
#[test]
fn a_release_that_overlaps_a_call_frees_on_its_own_thread_and_counts_nothing_left() {
    use melopresto_synth_aap::plugin::{freed_on_for_tests, hold_call_for_tests, instances_left_allocated};
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (factory, p) = one_instance();
    let _ = freed_on_for_tests();
    let (held, leave) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
    let plugin = Plugin(p);
    let caller = std::thread::spawn(move || {
        let plugin = plugin;
        let call = hold_call_for_tests(plugin.0).expect("a live instance");
        held.0.send(std::thread::current().id()).unwrap();
        leave.1.recv().unwrap();
        drop(call);
    });
    let caller_id = held.1.recv().unwrap();
    let plugin = Plugin(p);
    let releaser = std::thread::spawn(move || {
        let plugin = plugin;
        let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
        (factory.release)(factory, plugin.0);
        (std::thread::current().id(), live_instances())
    });
    std::thread::sleep(std::time::Duration::from_millis(100));
    leave.0.send(()).unwrap();
    caller.join().unwrap();
    let (releaser_id, served_when_release_returned) = releaser.join().unwrap();
    let _ = factory;
    assert_eq!(instances_left_allocated(), 0, "the count of instances left allocated wrapped or kept one");
    assert_eq!(served_when_release_returned, 0, "release returned before the place was free");
    assert_eq!(freed_on_for_tests(), vec![releaser_id], "not freed once, by release on its own thread");
    assert_ne!(releaser_id, caller_id);
}

/// At the deadline call R is under way; a call T arrives and counts itself; R leaves; release gives up
/// and counts the instance left allocated; T finds it dead and leaves. The instance is freed (by a
/// thread that served neither call), its place given back, and nothing is counted left.
#[test]
fn a_call_arriving_during_a_release_that_gives_up_still_sees_the_instance_freed() {
    use melopresto_synth_aap::plugin::{arriving_call_for_tests, freed_on_for_tests, hold_call_for_tests, instances_left_allocated};
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (_factory, p) = one_instance();
    let _ = freed_on_for_tests();
    let r = hold_call_for_tests(p).expect("a live instance");
    let plugin = Plugin(p);
    let releaser = std::thread::spawn(move || {
        let plugin = plugin;
        let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
        (factory.release)(factory, plugin.0); // gives up after RELEASE_WAIT_MS: T is still counted
        std::thread::current().id()
    });
    std::thread::sleep(std::time::Duration::from_millis(200));
    let t = arriving_call_for_tests(p).expect("the record");
    drop(r);
    let releaser_id = releaser.join().unwrap();
    assert_eq!(live_instances(), 1, "the place of an instance a call still counted was given back");
    assert_eq!(instances_left_allocated(), 1);
    drop(t);
    assert!(until_none_served(), "the instance was left for ever: the last call out freed nothing");
    assert_eq!(instances_left_allocated(), 0);
    let freed = freed_on_for_tests();
    assert_eq!(freed.len(), 1, "freed {} times", freed.len());
    assert_ne!(freed[0], std::thread::current().id(), "freed on the thread that made the calls");
    assert_ne!(freed[0], releaser_id);
}

/// With every place taken, a call under way on one instance that leaves inside the wait: right after
/// `release` returns, an `instantiate` succeeds.
#[test]
fn right_after_a_release_in_time_at_the_cap_an_instance_can_be_made() {
    use melopresto_synth_aap::plugin::hold_call_for_tests;
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (factory, first) = one_instance();
    let mut host = AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None };
    let id = b"urn:org.melopresto/singer\0".as_ptr() as *const c_char;
    let mut made: Vec<_> = (1..MAX_INSTANCES).map(|_| (factory.instantiate)(factory, id, &mut host)).collect();
    assert!(made.iter().all(|p| !p.is_null()));
    let (held, leave) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
    let plugin = Plugin(first);
    let caller = std::thread::spawn(move || {
        let plugin = plugin;
        let call = hold_call_for_tests(plugin.0).expect("a live instance");
        held.0.send(()).unwrap();
        leave.1.recv().unwrap();
        drop(call);
    });
    held.1.recv().unwrap();
    let plugin = Plugin(first);
    let releaser = std::thread::spawn(move || {
        let plugin = plugin;
        let factory = unsafe { &mut *GetAndroidAudioPluginFactory() };
        (factory.release)(factory, plugin.0);
        let mut host = AndroidAudioPluginHost { context: std::ptr::null_mut(), get_extension: None, request_process: None };
        Plugin((factory.instantiate)(factory, b"urn:org.melopresto/singer\0".as_ptr() as *const c_char, &mut host))
    });
    std::thread::sleep(std::time::Duration::from_millis(100));
    leave.0.send(()).unwrap();
    caller.join().unwrap();
    let again = releaser.join().unwrap().0;
    assert!(!again.is_null(), "an instantiate right after release at the cap was refused: the place was not yet free");
    made.push(again);
    for p in made {
        (factory.release)(factory, p);
    }
    assert!(until_none_served());
}
