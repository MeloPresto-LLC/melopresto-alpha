// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: MPL-2.0
//! The host-addressable opaque-voice surface of `ModalEngine` (MeloPresto Synth VST3
//! Binding Requirement 4): start / release / retune / query by a caller-
//! supplied 32-bit identifier, duplicate active identifier is an error, retune
//! preserves the voice (no restrike), an explicit deterministic voice-steal
//! disposition, lattice metadata above `dt-sound`, Blue Axis / live tuning
//! held-note behaviour, and zero heap allocation after prepare.

use dt_synth::MAX_VOICES;
use melo_sound::{HostVoiceError, HostVoiceLattice, HostVoiceStart, ModalEngine};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

// --- allocation instrument (same as realtime_allocation.rs) ----------------

struct CountingAlloc;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
// Per-thread arming: cargo runs tests on parallel threads, so a global flag
// would count other tests' allocations. A const-initialised thread_local
// needs no allocation of its own.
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

fn arm() {
    ALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
}

fn disarm() -> usize {
    ARMED.with(|a| a.set(false));
    ALLOCS.load(Ordering::SeqCst)
}

// --- helpers ---------------------------------------------------------------

fn lib_dir() -> String {
    format!(
        "{}/../../../../Sounds/library",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// Reads the library directory (file-name order, `.json` / `.melosound` only) and builds the engine from the parsed text.
fn load_library(lib_dir: impl AsRef<std::path::Path>) -> ModalEngine {
    let dir = lib_dir.as_ref();
    let files = |sub: &str, ext: &str| -> Vec<std::path::PathBuf> {
        let mut paths: Vec<_> = std::fs::read_dir(dir.join(sub))
            .expect("read library subdirectory")
            .map(|entry| entry.expect("dir entry").path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some(ext))
            .collect();
        paths.sort();
        paths
    };
    let text = |p: &std::path::PathBuf| std::fs::read_to_string(p).expect("read library file");
    let temperaments = files("temperaments", "json")
        .iter()
        .map(|p| melo_sound::read_temperament_str(&text(p)).expect("temperament"))
        .collect();
    let bodies = files("bodies", "json")
        .iter()
        .map(|p| melo_sound::read_body_str(&text(p)).expect("body"))
        .collect();
    let sounds = files("sounds", "melosound")
        .iter()
        .map(|p| melo_sound::read_melo_sound_str(&text(p)).expect("sound"))
        .collect();
    ModalEngine::from_parts(temperaments, bodies, sounds).expect("library loads")
}

fn engine() -> ModalEngine {
    engine_with("Harpsichord")
}

fn engine_with(instrument: &str) -> ModalEngine {
    let mut engine = load_library(lib_dir());
    engine.set_instrument(instrument);
    engine
        .set_sample_rate(48_000.0)
        .expect("48 kHz is in range");
    engine
}

fn render(engine: &mut ModalEngine, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0f32; frames];
    let mut r = vec![0.0f32; frames];
    engine.render(&mut l, &mut r);
    (l, r)
}

fn rms(buf: &[f32]) -> f32 {
    (buf.iter().map(|v| v * v).sum::<f32>() / buf.len().max(1) as f32).sqrt()
}

fn cents_between(a: f32, b: f32) -> f32 {
    1200.0 * (b / a).log2()
}

const TE: HostVoiceLattice = HostVoiceLattice {
    n_per: 0,
    n_gen: -4,
}; // a blue class
const RE: HostVoiceLattice = HostVoiceLattice { n_per: 0, n_gen: 0 }; // not blue

// --- identity ----------------------------------------------------------------

#[test]
fn two_equal_frequency_host_voices_start_and_release_independently() {
    let mut e = engine();
    assert_eq!(
        e.host_voice_start(1, 220.0, 0.8, None),
        Ok(HostVoiceStart::Started)
    );
    assert_eq!(
        e.host_voice_start(2, 220.0, 0.8, None),
        Ok(HostVoiceStart::Started)
    );
    assert_eq!(e.host_voice_count(), 2);
    assert_eq!(e.active_voice_count(), 2);

    e.host_voice_release(1).expect("release 1");
    let v1 = e
        .host_voice(1)
        .expect("voice 1 still reserved while its tail rings");
    let v2 = e.host_voice(2).expect("voice 2");
    assert!(v1.releasing, "first unison voice is releasing");
    assert!(!v2.releasing, "second unison voice is still held");

    // Releasing the second one leaves nothing held; both tails end.
    e.host_voice_release(2).expect("release 2");
    for _ in 0..400 {
        render(&mut e, 512);
    }
    assert_eq!(e.host_voice_count(), 0, "slots free once the tails end");
    assert_eq!(e.active_voice_count(), 0);
}

#[test]
fn duplicate_active_identifier_is_an_error_and_unknown_ids_are_not_found() {
    let mut e = engine();
    e.host_voice_start(7, 440.0, 0.8, None).unwrap();
    assert_eq!(
        e.host_voice_start(7, 330.0, 0.8, None),
        Err(HostVoiceError::DuplicateActive(7))
    );
    assert_eq!(e.host_voice_count(), 1);
    assert_eq!(e.host_voice_release(8), Err(HostVoiceError::NotFound(8)));
    assert_eq!(
        e.host_voice_set_expression_cents(8, 10.0),
        Err(HostVoiceError::NotFound(8))
    );
    assert_eq!(
        e.host_voice_set_lattice(8, RE),
        Err(HostVoiceError::NotFound(8))
    );
    // A releasing voice still owns its id until the tail ends.
    e.host_voice_release(7).unwrap();
    assert_eq!(
        e.host_voice_start(7, 440.0, 0.8, None),
        Err(HostVoiceError::DuplicateActive(7))
    );
}

#[test]
fn invalid_inputs_are_refused_without_touching_the_bank() {
    let mut e = engine();
    assert_eq!(
        e.host_voice_start(1, 0.0, 0.8, None),
        Err(HostVoiceError::InvalidFrequency)
    );
    assert_eq!(
        e.host_voice_start(1, f32::NAN, 0.8, None),
        Err(HostVoiceError::InvalidFrequency)
    );
    assert_eq!(
        e.host_voice_start(1, 440.0, f32::INFINITY, None),
        Err(HostVoiceError::InvalidVelocity)
    );
    assert_eq!(
        e.host_voice_start(
            1,
            440.0,
            0.8,
            Some(HostVoiceLattice {
                n_per: 0,
                n_gen: 18
            })
        ),
        Err(HostVoiceError::LatticeOutOfScope)
    );
    assert_eq!(e.host_voice_count(), 0);
    assert_eq!(e.active_voice_count(), 0);
    e.host_voice_start(1, 440.0, 0.8, None).unwrap();
    assert_eq!(
        e.host_voice_set_expression_cents(1, f32::NAN),
        Err(HostVoiceError::InvalidCents)
    );
    assert_eq!(e.host_voice(1).unwrap().expression_cents, 0.0);
}

// --- retune without restrike ----------------------------------------------

/// Peak RMS over 256-sample windows of a buffer (the attack level proxy).
fn peak_window_rms(buf: &[f32]) -> f32 {
    buf.chunks(256).map(rms).fold(0.0, f32::max)
}

#[test]
fn expression_retune_moves_the_pitch_exactly_and_does_not_restrike() {
    // A struck (impact) preset so the attack is an actual transient.
    let mut e = engine_with("Capiano");
    e.host_voice_start(1, 220.0, 0.9, None).unwrap();
    // The strike attack: the loudest 256-sample window of the first 4096.
    let (attack, _) = render(&mut e, 4096);
    let attack_peak = peak_window_rms(&attack);
    // Let it decay well past the attack, then measure just before the retune.
    render(&mut e, 8192);
    let (before, _) = render(&mut e, 256);
    let before_rms = rms(&before);
    assert!(
        before_rms < attack_peak,
        "the note has decayed past its attack"
    );

    e.host_voice_set_expression_cents(1, 50.0).unwrap();
    let info = e.host_voice(1).unwrap();
    assert!(
        (cents_between(220.0, info.sounding_hz) - 50.0).abs() < 1.0e-3,
        "sounding pitch follows the expression exactly: {} Hz",
        info.sounding_hz
    );
    assert_eq!(info.base_hz, 220.0, "the host's base frequency is retained");
    assert_eq!(e.active_voice_count(), 1, "retune replaces no voice");

    let (after, _) = render(&mut e, 4096);
    let after_peak = peak_window_rms(&after);
    assert!(
        after_peak <= before_rms * 1.25,
        "no energy jump after retune: the envelope continues (before {before_rms}, after peak {after_peak}, attack peak {attack_peak})"
    );

    // Contrast: an actual restrike at the same point IS detected by the same
    // proxy, so the assertion above is discriminating.
    let mut f = engine_with("Capiano");
    f.host_voice_start(1, 220.0, 0.9, None).unwrap();
    render(&mut f, 4096 + 8192);
    let (before_f, _) = render(&mut f, 256);
    f.host_voice_release(1).unwrap();
    f.host_voice_start(2, 220.0 * 2f32.powf(50.0 / 1200.0), 0.9, None)
        .unwrap();
    let (restruck, _) = render(&mut f, 4096);
    assert!(
        peak_window_rms(&restruck) > rms(&before_f) * 1.25,
        "a genuine restrike shows a new attack (before {}, restruck peak {})",
        rms(&before_f),
        peak_window_rms(&restruck)
    );
}

#[test]
fn a_dyad_bends_one_voice_while_the_partner_stays_fixed() {
    let mut e = engine();
    e.host_voice_start(1, 220.0, 0.8, None).unwrap();
    e.host_voice_start(2, 275.0, 0.8, None).unwrap();
    e.host_voice_set_expression_cents(1, -35.0).unwrap();
    let v1 = e.host_voice(1).unwrap();
    let v2 = e.host_voice(2).unwrap();
    assert!((cents_between(220.0, v1.sounding_hz) + 35.0).abs() < 1.0e-3);
    assert_eq!(v2.sounding_hz, 275.0, "the partner does not move");
    assert_eq!(v2.expression_cents, 0.0);
}

// --- voice stealing ----------------------------------------------------------

#[test]
fn voice_steal_is_deterministic_and_frees_the_stolen_slot() {
    let mut e = engine();
    for id in 0..MAX_VOICES as u32 {
        assert_eq!(
            e.host_voice_start(id, 200.0 + id as f32, 0.8, None),
            Ok(HostVoiceStart::Started)
        );
    }
    assert_eq!(e.host_voice_count(), MAX_VOICES);

    // Nothing is releasing: the oldest (id 0) is stolen.
    let outcome = e
        .host_voice_start(100, 300.0, 0.8, None)
        .expect("start at capacity");
    assert_eq!(
        outcome,
        HostVoiceStart::StoleOldest(Some(0)),
        "the oldest host voice (id 0) is the one stolen"
    );
    assert!(e.host_voice(0).is_none(), "stolen voice's slot is freed");
    assert!(e.host_voice(100).is_some());
    assert_eq!(e.host_voice_count(), MAX_VOICES);

    // A releasing voice is preferred over the oldest held one.
    e.host_voice_release(5).unwrap();
    let outcome = e
        .host_voice_start(101, 310.0, 0.8, None)
        .expect("start at capacity");
    assert_eq!(
        outcome,
        HostVoiceStart::StoleReleasing(Some(5)),
        "the releasing host voice (id 5) is the one stolen"
    );
    assert!(
        e.host_voice(5).is_none(),
        "the releasing voice was the one stolen"
    );
    assert!(e.host_voice(1).is_some(), "the oldest held voice survives");
    assert_eq!(e.host_voice_count(), MAX_VOICES);
}

// --- lattice metadata, Blue Axis, live tuning ------------------------------

#[test]
fn lattice_identity_is_carried_and_queried_above_the_render_core() {
    let mut e = engine();
    e.host_voice_start(1, 440.0, 0.8, Some(TE)).unwrap();
    e.host_voice_start(2, 440.0, 0.8, None).unwrap();
    assert_eq!(e.host_voice(1).unwrap().lattice, Some(TE));
    assert_eq!(e.host_voice(2).unwrap().lattice, None);
    // Identity can arrive after the note started (same-offset identity
    // expression after Note On) and is then authoritative.
    e.host_voice_set_lattice(2, RE).unwrap();
    assert_eq!(e.host_voice(2).unwrap().lattice, Some(RE));
    assert_eq!(
        e.host_voice_set_lattice(
            2,
            HostVoiceLattice {
                n_per: 0,
                n_gen: -18
            }
        ),
        Err(HostVoiceError::LatticeOutOfScope)
    );
}

#[test]
fn blue_axis_moves_only_blue_class_lattice_voices_and_keeps_their_envelopes() {
    let mut e = engine();
    e.host_voice_start(1, 440.0, 0.8, Some(TE)).unwrap(); // Te: blue
    e.host_voice_start(2, 440.0, 0.8, Some(RE)).unwrap(); // Re: not blue
    e.host_voice_start(3, 440.0, 0.8, None).unwrap(); // no identity
    render(&mut e, 2048);
    let before = e.active_voice_count();

    e.set_blue_axis(0.8).unwrap();
    let expected = e.blue_axis_delta_cents(-4);
    assert!(expected != 0.0, "Te is a blue class; the axis must move it");
    let te = e.host_voice(1).unwrap();
    let re = e.host_voice(2).unwrap();
    let none = e.host_voice(3).unwrap();
    assert!(
        ((cents_between(440.0, te.sounding_hz) as f64) - expected).abs() < 1.0e-3,
        "Te follows the Blue Axis by {expected} cents, got {}",
        cents_between(440.0, te.sounding_hz)
    );
    assert_eq!(re.sounding_hz, 440.0, "a non-blue class stays put");
    assert_eq!(
        none.sounding_hz, 440.0,
        "a voice without identity stays put"
    );
    assert_eq!(e.active_voice_count(), before, "no voice was replaced");

    // Axis back to centre is a bit-exact no-op (D-BA5).
    e.set_blue_axis(0.0).unwrap();
    assert_eq!(e.host_voice(1).unwrap().sounding_hz, 440.0);
}

#[test]
fn live_generator_and_period_edits_apply_the_lattice_derivative_to_identified_voices() {
    let mut e = engine();
    let gen0 = e.tuning_generator_cents().unwrap();
    let per0 = e.tuning_period_cents().unwrap();
    let lattice = HostVoiceLattice { n_per: 1, n_gen: 3 };
    e.host_voice_start(1, 440.0, 0.8, Some(lattice)).unwrap();
    e.host_voice_start(2, 440.0, 0.8, None).unwrap();

    e.set_tuning_generator_cents(gen0 + 2.0).unwrap();
    let v1 = e.host_voice(1).unwrap();
    assert!(
        (cents_between(440.0, v1.sounding_hz) - 6.0).abs() < 1.0e-3,
        "nGen = 3 × +2 cents = +6 cents, got {}",
        cents_between(440.0, v1.sounding_hz)
    );
    assert_eq!(e.host_voice(2).unwrap().sounding_hz, 440.0);

    e.set_tuning_period_cents(per0 - 3.0).unwrap();
    let v1 = e.host_voice(1).unwrap();
    assert!(
        (cents_between(440.0, v1.sounding_hz) - 3.0).abs() < 1.0e-3,
        "+6 (generator) + nPer = 1 × −3 (period) = +3 cents, got {}",
        cents_between(440.0, v1.sounding_hz)
    );
    // The expression composes on top, once.
    e.host_voice_set_expression_cents(1, 10.0).unwrap();
    let v1 = e.host_voice(1).unwrap();
    assert!((cents_between(440.0, v1.sounding_hz) - 13.0).abs() < 1.0e-3);
}

#[test]
fn arousal_and_volume_edits_keep_host_voice_identity_and_pitch() {
    let mut e = engine();
    e.host_voice_start(1, 330.0, 0.8, Some(TE)).unwrap();
    render(&mut e, 1024);
    e.set_arousal(0.5).unwrap();
    e.set_output_volume(0.9).unwrap();
    let v = e.host_voice(1).unwrap();
    assert_eq!(v.id, 1);
    assert_eq!(v.sounding_hz, 330.0);
    assert_eq!(e.active_voice_count(), 1);
    let (l, _) = render(&mut e, 1024);
    assert!(l.iter().all(|x| x.is_finite()));
}

// --- reset / panic -----------------------------------------------------------

#[test]
fn reset_drops_every_voice_immediately() {
    let mut e = engine();
    e.host_voice_start(1, 220.0, 0.8, None).unwrap();
    e.host_voice_start(2, 330.0, 0.8, None).unwrap();
    render(&mut e, 512);
    e.all_voices_reset();
    assert_eq!(e.host_voice_count(), 0);
    assert_eq!(e.active_voice_count(), 0);
    let (l, r) = render(&mut e, 512);
    // Only the reverb tail of the earlier audio may remain; the bank is silent.
    assert!(rms(&l) < 0.05 && rms(&r) < 0.05);
    // Ids are immediately reusable.
    assert_eq!(
        e.host_voice_start(1, 220.0, 0.8, None),
        Ok(HostVoiceStart::Started)
    );
}

// --- real-time contract -----------------------------------------------------

#[test]
fn host_voice_lanes_do_not_allocate_after_prepare() {
    let mut e = engine();
    let mut l = vec![0.0f32; 256];
    let mut r = vec![0.0f32; 256];
    e.render(&mut l, &mut r);

    arm();
    for id in 0..MAX_VOICES as u32 {
        e.host_voice_start(id, 110.0 + 7.0 * id as f32, 0.8, Some(TE))
            .unwrap();
    }
    e.render(&mut l, &mut r);
    e.host_voice_start(99, 200.0, 0.8, None).unwrap(); // steals
    e.host_voice_set_expression_cents(3, 12.5).unwrap();
    e.host_voice_set_lattice(4, RE).unwrap();
    e.set_blue_axis(0.7).unwrap();
    e.set_arousal(0.3).unwrap();
    e.set_tuning_generator_cents(701.5).unwrap();
    e.set_tuning_period_cents(1199.0).unwrap();
    e.set_output_volume(0.6).unwrap();
    e.render(&mut l, &mut r);
    let _ = e.host_voice(3);
    let _ = e.host_voice_count();
    e.host_voice_release(3).unwrap();
    let _ = e.host_voice_release(1234); // NotFound, no allocation either
    e.host_voices_release_all();
    for _ in 0..8 {
        e.render(&mut l, &mut r);
    }
    e.all_voices_reset();
    e.render(&mut l, &mut r);
    let allocs = disarm();
    assert_eq!(
        allocs, 0,
        "host-voice lanes must not allocate after prepare"
    );
}

#[test]
fn set_instrument_rejects_unknown_names() {
    // A typo'd or stale instrument name used to be a silent no-op (the old
    // instrument kept sounding); it now errs like set_body_model does.
    let mut e = engine();
    assert!(matches!(
        e.set_instrument("no-such-sound"),
        Err(melo_sound::MeloSoundError::UnknownInstrument { ref name }) if name == "no-such-sound"
    ));
    assert_eq!(e.current_instrument(), "Harpsichord");
    assert!(e.set_instrument("Harpsichord").is_ok());
}

#[test]
fn master_and_sample_rate_setters_reject_out_of_range_values() {
    // These were the only two numeric setters bypassing the live_param
    // convention: a NaN master permanently poisoned every rendered sample
    // (clip() passes NaN through on this branch) and a zero sample rate
    // divided the vibrato math to NaN. Red-by-construction receipts: before
    // the guards these calls returned () and the poison reached the output.
    let mut e = engine();
    assert!(e.set_master(f32::NAN).is_err());
    assert!(matches!(
        e.set_master(-1.0),
        Err(melo_sound::MeloSoundError::MasterGainInvalid { value }) if value == -1.0
    ));
    assert!(
        e.set_master(3.0).is_ok(),
        "the widest shipped master gain must pass"
    );
    assert!(e.set_sample_rate(0.0).is_err());
    assert!(e.set_sample_rate(f32::INFINITY).is_err());
    assert!(matches!(
        e.set_sample_rate(7_999.0),
        Err(melo_sound::MeloSoundError::SampleRateOutOfRange { value, min, max })
            if value == 7_999.0 && min == 8_000.0 && max == 192_000.0
    ));
    assert!(e.set_sample_rate(192_000.0).is_ok());
    let (l, r) = render(&mut e, 256);
    assert!(l.iter().chain(r.iter()).all(|s| s.is_finite()));
}

#[test]
fn note_off_releases_the_voice_before_the_fallible_frequency_lookup() {
    // The release key is the note index alone; the informational
    // dtf0_frequency lookup must never gate it. No state reachable today
    // makes the lookup fail after a successful note_on (declared: no
    // automated red was practical), so this pins the guaranteed pieces:
    // an out-of-range note errs without panicking, and a normal off still
    // silences the voice.
    let mut e = engine();
    assert!(matches!(
        e.note_off_2032(u16::MAX),
        Err(melo_sound::MeloSoundError::NoteOutsideTable(dt_tuning::Dtf0NoteOutsideTable { note: u16::MAX }))
    ));
    e.note_on_2032(62, 1.0).expect("home note starts");
    let (l0, _) = render(&mut e, 2_048);
    assert!(rms(&l0) > 0.0);
    e.note_off_2032(62).expect("home note releases");
    for _ in 0..40 {
        render(&mut e, 2_048);
    }
    let (l1, r1) = render(&mut e, 2_048);
    assert!(
        rms(&l1) < 1.0e-4 && rms(&r1) < 1.0e-4,
        "voice must fall silent after note-off"
    );
}

#[test]
fn every_shipped_preset_passes_the_tightened_validation() {
    // The receipt for widening validate_melo_sound to the full field table:
    // all shipped presets must sit inside the documented ranges, so the
    // tightened validator binds only on malformed input.
    let dir = format!("{}/sounds", lib_dir());
    let mut checked = 0;
    for entry in std::fs::read_dir(dir).expect("sounds dir") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "melosound") {
            continue;
        }
        let sound = melo_sound::read_melo_sound_str(&std::fs::read_to_string(&path).expect("preset reads"))
            .expect("preset parses");
        let result = melo_sound::validate_melo_sound(&sound);
        assert!(
            result.is_ok(),
            "shipped preset {} fails tightened validation: {:?}",
            path.display(),
            result.err()
        );
        checked += 1;
    }
    assert!(
        checked >= 30,
        "expected the full shipped library, checked {checked}"
    );
}
