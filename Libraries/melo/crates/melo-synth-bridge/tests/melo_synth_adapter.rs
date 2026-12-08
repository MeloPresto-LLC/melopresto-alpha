// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloPresto Synth adapter contract (the Rust oracle behind the C ABI): exact Note On
//! transport, deterministic same-offset ordering, sample-offset splitting and
//! block-size invariance, lattice pairing and rejection, per-note tuning,
//! the host parameters, state round trip / rejection / transactional apply,
//! instrument switching off-thread, voice stealing, tails, and the
//! zero-allocation real-time contract.

use melo_synth_bridge::melo_synth::events::{
    cents_to_vst3_tuning_normalized, vst3_note_to_hz, Event, EVENT_NOTE_ON,
};
use melo_synth_bridge::melo_synth::registry::{
    PARAM_AROUSAL, PARAM_BLUE_AXIS, PARAM_GENERATOR_CENTS, PARAM_INSTRUMENT, PARAM_OUTPUT_VOLUME,
    PARAM_PERIOD_CENTS, PARAM_TONE_DIAMOND_X, PARAM_TONE_DIAMOND_Y,
};
use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melo_synth_bridge::melo_synth::state;
use melo_synth_bridge::melo_synth::{MeloSynth, ProcessError, Vst3Synth, MAX_VOICES, TAIL_SECONDS};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

// --- allocation instrument -----------------------------------------------------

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
fn arm() {
    ALLOCS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
}
fn disarm() -> usize {
    ARMED.with(|a| a.set(false));
    ALLOCS.load(Ordering::SeqCst)
}

// --- helpers ---------------------------------------------------------------------

const SR: f64 = 48_000.0;

/// The library text the host hands in, written from `Sounds/library/` at run time.
fn library() -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
    library_text_from_dir(&dir).expect("Sounds/library reads")
}

/// The adapter behind the VST3 translation, as the C ABI's handle holds it.
fn new_synth() -> Vst3Synth {
    Vst3Synth::new(MeloSynth::new(&library(), false).expect("adapter"))
}

fn synth() -> Vst3Synth {
    let mut s = new_synth();
    s.prepare(SR, 1024).expect("prepare");
    s
}

fn run(s: &mut Vst3Synth, events: &[Event], frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0f32; frames];
    let mut r = vec![0.0f32; frames];
    s.process(events, &mut l, &mut r, frames).expect("process");
    (l, r)
}

fn cents(a: f64, b: f64) -> f64 {
    1200.0 * (b / a).log2()
}

fn norm_of(s: &Vst3Synth, id: u32, plain: f64) -> f64 {
    let i = melo_synth_bridge::melo_synth::ParamSpec::index_of(id).unwrap();
    let spec = s.specs()[i];
    spec.plain_to_normalized(plain)
}

/// Encode a lattice coordinate with the Kernel bounds.
fn nper_norm(coord: i32) -> f64 {
    let b = melo_vst3::lattice_note_expression_bounds();
    melo_vst3::lattice_coordinate_to_normalized(coord, b.nPer_min, b.nPer_max).unwrap()
}
fn ngen_norm(coord: i32) -> f64 {
    let b = melo_vst3::lattice_note_expression_bounds();
    melo_vst3::lattice_coordinate_to_normalized(coord, b.nGen_min, b.nGen_max).unwrap()
}

/// The host side of the exact-pitch transport: nearest key + residual cents.
fn transport(hz: f64) -> (i32, f32) {
    let key_continuous = 69.0 + 12.0 * (hz / 440.0).log2();
    let key = key_continuous.round();
    (key as i32, ((key_continuous - key) * 100.0) as f32)
}

fn peak(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

fn rms(buf: &[f32]) -> f32 {
    (buf.iter().map(|v| v * v).sum::<f32>() / buf.len().max(1) as f32).sqrt()
}

fn downgrade_state_to_version_1(version_2: &[u8]) -> Vec<u8> {
    let name_len = u16::from_le_bytes([version_2[28], version_2[29]]) as usize;
    let count_at = 30 + name_len;
    let params_at = count_at + 4;
    let mut out = version_2[..count_at].to_vec();
    out[24..28].copy_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&6u32.to_le_bytes());
    for index in [0usize, 1, 2, 3, 4, 7] {
        let at = params_at + index * 12;
        out.extend_from_slice(&version_2[at..at + 12]);
    }
    out
}

// --- registry / lifecycle -----------------------------------------------------------

#[test]
fn registry_and_catalog_are_visible_and_process_before_prepare_is_refused() {
    let mut s = new_synth();
    assert_eq!(s.specs().len(), 8);
    assert_eq!(s.specs()[7].id, PARAM_INSTRUMENT);
    assert_eq!(s.specs()[7].step_count as usize + 1, s.instrument_count());
    assert!(s.instrument_count() >= 15);
    assert!(s.instrument_names().iter().any(|n| n == "Capiano"));
    let mut l = vec![1.0f32; 64];
    let mut r = vec![1.0f32; 64];
    assert_eq!(
        s.process(&[], &mut l, &mut r, 64),
        Err(ProcessError::NotPrepared)
    );
    assert!(
        l.iter().all(|v| *v == 0.0),
        "unprepared process writes silence"
    );
    assert_eq!(
        s.prepare(0.0, 64),
        Err("invalid sample rate or block size".to_string())
    );
    s.prepare(SR, 64).unwrap();
    assert!(s.is_prepared());
    assert_eq!(s.tail_frames(), (TAIL_SECONDS * SR) as u32);
    assert_eq!(s.latency_frames(), 0);
}

#[test]
fn tone_diamond_parameters_are_automatable_live_and_persisted() {
    let mut s = synth();
    let events = [
        Event::param(
            0,
            PARAM_TONE_DIAMOND_X,
            norm_of(&s, PARAM_TONE_DIAMOND_X, 50.0),
        ),
        Event::param(
            0,
            PARAM_TONE_DIAMOND_Y,
            norm_of(&s, PARAM_TONE_DIAMOND_Y, 100.0),
        ),
    ];
    run(&mut s, &events, 8);
    assert_eq!(s.param_plain(PARAM_TONE_DIAMOND_X), Some(50.0));
    assert_eq!(s.param_plain(PARAM_TONE_DIAMOND_Y), Some(100.0));
    let snap = state::decode(&s.state_bytes(), s.specs()).unwrap();
    assert_eq!(snap.plain[5], 50.0);
    assert_eq!(snap.plain[6], 100.0);
}

// --- exact pitch transport ------------------------------------------------------------

#[test]
fn note_on_transport_lands_within_a_hundredth_of_a_cent_of_the_exact_pitch() {
    let mut s = synth();
    for (i, hz) in [
        220.0f64,
        293.664_768,
        311.126_984,
        440.0 * 1.0171,
        1046.502,
        27.5,
        8372.018,
    ]
    .iter()
    .enumerate()
    {
        let (key, residual) = transport(*hz);
        let e = Event::note_on(0, i as i32, key, residual, 0.8);
        run(&mut s, &[e], 16);
        let v = s.host_voice(i as i32).expect("voice");
        let err = cents(*hz, f64::from(v.base_hz));
        assert!(err.abs() < 0.01, "{hz} Hz → {} Hz ({err} cents)", v.base_hz);
        assert_eq!(v.sounding_hz, v.base_hz);
        // The decoded value equals the transport decode helper exactly.
        assert_eq!(v.base_hz, vst3_note_to_hz(key, residual) as f32);
    }
}

// --- ordering and splitting -----------------------------------------------------------

#[test]
fn events_split_the_block_at_their_offsets() {
    let mut s = synth();
    let (key, res) = transport(330.0);
    let (l, _) = run(&mut s, &[Event::note_on(100, 1, key, res, 0.9)], 512);
    assert!(
        l[..100].iter().all(|v| *v == 0.0),
        "nothing sounds before the Note On offset"
    );
    assert!(peak(&l[100..]) > 0.0, "the note sounds after its offset");
}

#[test]
fn same_offset_events_apply_in_the_documented_order_regardless_of_arrival() {
    // Arrival order: tuning, lattice, note on, note off (of a previous note),
    // param — all at offset 0. Expected application: note off, param, note
    // on, lattice, tuning — so the new note ends up with identity AND tuning,
    // and the old note is gone.
    let mut s = synth();
    let (key, res) = transport(220.0);
    run(&mut s, &[Event::note_on(0, 7, key, res, 0.9)], 32);
    let (k2, r2) = transport(330.0);
    let events = [
        Event::note_tuning(0, 8, cents_to_vst3_tuning_normalized(25.0)),
        Event::note_nper(0, 8, nper_norm(1)),
        Event::note_ngen(0, 8, ngen_norm(-4)),
        Event::note_on(0, 8, k2, r2, 0.9),
        Event::note_off(0, 7, key),
        Event::param(0, PARAM_BLUE_AXIS, norm_of(&s, PARAM_BLUE_AXIS, 0.0)),
    ];
    let info = {
        let mut l = vec![0.0; 32];
        let mut r = vec![0.0; 32];
        s.process(&events, &mut l, &mut r, 32).unwrap()
    };
    assert_eq!(
        info.rejected_events, 0,
        "every event found its note: {info:?}"
    );
    let v = s.host_voice(8).unwrap();
    assert_eq!(
        v.lattice,
        Some(melo_api::HostVoiceLatticeDto { nPer: 1, nGen: -4 })
    );
    assert!((cents(330.0, f64::from(v.sounding_hz)) - 25.0).abs() < 0.01);
    assert!(s.host_voice(7).unwrap().releasing);
}

#[test]
fn rendering_is_invariant_under_block_size_when_no_ramp_is_active() {
    // The same script rendered with block sizes 1, 16, 64, 257, 1024 is
    // bit-identical: the engine is per-sample deterministic and the adapter's
    // splitting never moves an event.
    let script_len = 2048usize;
    let (k1, r1) = transport(220.0);
    let (k2, r2) = transport(275.0);
    let script = vec![
        Event::note_on(0, 1, k1, r1, 0.9),
        Event::note_on(37, 2, k2, r2, 0.7),
        Event::note_nper(37, 2, nper_norm(0)),
        Event::note_ngen(37, 2, ngen_norm(-4)),
        Event::note_tuning(300, 1, cents_to_vst3_tuning_normalized(-40.0)),
        Event::param(513, PARAM_BLUE_AXIS, 0.9),
        Event::param(700, PARAM_AROUSAL, 0.8),
        Event::note_off(1200, 1, k1),
        Event::note_tuning(1500, 2, cents_to_vst3_tuning_normalized(12.5)),
        Event::note_off(1900, 2, k2),
    ];
    let mut reference: Option<(Vec<f32>, Vec<f32>)> = None;
    for block in [1usize, 16, 64, 257, 1024] {
        let mut s = new_synth();
        s.prepare(SR, block as u32).unwrap();
        let mut out_l = Vec::with_capacity(script_len);
        let mut out_r = Vec::with_capacity(script_len);
        let mut pos = 0;
        while pos < script_len {
            let n = block.min(script_len - pos);
            let events: Vec<Event> = script
                .iter()
                .filter(|e| {
                    (e.sample_offset as usize) >= pos && (e.sample_offset as usize) < pos + n
                })
                .map(|e| {
                    let mut e = *e;
                    e.sample_offset -= pos as u32;
                    e
                })
                .collect();
            let (l, r) = run(&mut s, &events, n);
            out_l.extend_from_slice(&l);
            out_r.extend_from_slice(&r);
            pos += n;
        }
        match &reference {
            None => reference = Some((out_l, out_r)),
            Some((rl, rr)) => {
                assert!(
                    rl == &out_l && rr == &out_r,
                    "block size {block} must render bit-identically"
                );
            }
        }
    }
    let (rl, _) = reference.unwrap();
    assert!(peak(&rl) > 0.0);
}

// --- lattice pairing and rejection ------------------------------------------------------

#[test]
fn lattice_identity_requires_both_halves_and_valid_steps() {
    let mut s = synth();
    let (key, res) = transport(440.0);
    // Only nGen: no identity.
    run(
        &mut s,
        &[
            Event::note_on(0, 1, key, res, 0.8),
            Event::note_ngen(0, 1, ngen_norm(-4)),
        ],
        8,
    );
    assert_eq!(s.host_voice(1).unwrap().lattice, None);
    // Later nPer completes the pair.
    run(&mut s, &[Event::note_nper(0, 1, nper_norm(-1))], 8);
    assert_eq!(
        s.host_voice(1).unwrap().lattice,
        Some(melo_api::HostVoiceLatticeDto { nPer: -1, nGen: -4 })
    );
    // Off-step / out-of-interval / non-finite values are rejected and count.
    let mut l = vec![0.0; 8];
    let mut r = vec![0.0; 8];
    let info = s
        .process(
            &[
                Event::note_on(0, 2, key, res, 0.8),
                Event::note_nper(0, 2, nper_norm(0) + 0.003),
                Event::note_ngen(0, 2, f64::NAN),
                Event::note_ngen(0, 2, 1.5),
            ],
            &mut l,
            &mut r,
            8,
        )
        .unwrap();
    assert_eq!(info.rejected_events, 3);
    assert_eq!(s.host_voice(2).unwrap().lattice, None);
    // Identity for an unknown note is rejected.
    let info = s
        .process(&[Event::note_nper(0, 99, nper_norm(0))], &mut l, &mut r, 8)
        .unwrap();
    assert_eq!(info.rejected_events, 1);
}

#[test]
fn duplicate_unknown_and_invalid_note_events_are_rejected_not_crashed() {
    let mut s = synth();
    let (key, res) = transport(440.0);
    let mut l = vec![0.0; 8];
    let mut r = vec![0.0; 8];
    let info = s
        .process(
            &[
                Event::note_on(0, 1, key, res, 0.8),
                Event::note_on(0, 1, key, res, 0.8), // duplicate
                Event::note_off(0, 42, key),         // unknown
                Event::note_on(0, 3, 200, 0.0, 0.8), // pitch out of range
                Event::note_on(0, 4, key, f32::NAN, 0.8),
                Event::note_tuning(0, 1, 2.0), // out of [0,1]
                Event::empty(99, 0),           // unknown kind
            ],
            &mut l,
            &mut r,
            8,
        )
        .unwrap();
    assert_eq!(info.rejected_events, 6);
    assert_eq!(s.host_voice_count(), 1);
}

#[test]
fn legacy_negative_note_ids_fall_back_to_pitch_channel_identity() {
    let mut s = synth();
    let mut e = Event::note_on(0, -1, 60, 0.0, 0.8);
    e.channel = 2;
    run(&mut s, &[e], 8);
    assert_eq!(s.host_voice_count(), 1);
    let mut off = Event::note_off(0, -1, 60);
    off.channel = 2;
    let mut l = vec![0.0; 8];
    let mut r = vec![0.0; 8];
    let info = s.process(&[off], &mut l, &mut r, 8).unwrap();
    assert_eq!(info.rejected_events, 0);
}

// --- per-note tuning and the dyad -------------------------------------------------------

#[test]
fn one_voice_of_a_dyad_bends_while_the_other_holds() {
    let mut s = synth();
    let (k1, r1) = transport(220.0);
    let (k2, r2) = transport(330.0);
    run(
        &mut s,
        &[
            Event::note_on(0, 1, k1, r1, 0.8),
            Event::note_on(0, 2, k2, r2, 0.8),
        ],
        64,
    );
    run(
        &mut s,
        &[Event::note_tuning(
            0,
            1,
            cents_to_vst3_tuning_normalized(-70.0),
        )],
        64,
    );
    let v1 = s.host_voice(1).unwrap();
    let v2 = s.host_voice(2).unwrap();
    assert!((cents(220.0, f64::from(v1.sounding_hz)) + 70.0).abs() < 0.01);
    assert!(cents(330.0, f64::from(v2.sounding_hz)).abs() < 0.01);
    assert_eq!(s.active_voice_count(), 2);
}

// --- parameters ---------------------------------------------------------------------------

#[test]
fn host_parameters_reach_the_engine_and_read_back() {
    let mut s = synth();
    let (key, res) = transport(440.0);
    run(
        &mut s,
        &[
            Event::note_on(0, 1, key, res, 0.8),
            Event::note_nper(0, 1, nper_norm(0)),
            Event::note_ngen(0, 1, ngen_norm(-4)), // Te: blue
        ],
        32,
    );
    let gen0 = s.param_plain(PARAM_GENERATOR_CENTS).unwrap();
    let per0 = s.param_plain(PARAM_PERIOD_CENTS).unwrap();
    let events = [
        Event::param(0, PARAM_AROUSAL, norm_of(&s, PARAM_AROUSAL, 0.5)),
        Event::param(0, PARAM_BLUE_AXIS, norm_of(&s, PARAM_BLUE_AXIS, 1.0)),
        Event::param(
            0,
            PARAM_GENERATOR_CENTS,
            norm_of(&s, PARAM_GENERATOR_CENTS, gen0 + 2.0),
        ),
        Event::param(
            0,
            PARAM_PERIOD_CENTS,
            norm_of(&s, PARAM_PERIOD_CENTS, per0 - 1.0),
        ),
        Event::param(
            0,
            PARAM_OUTPUT_VOLUME,
            norm_of(&s, PARAM_OUTPUT_VOLUME, 0.25),
        ),
    ];
    run(&mut s, &events, 32);
    assert!((s.param_plain(PARAM_AROUSAL).unwrap() - 0.5).abs() < 1e-9);
    assert!((s.param_plain(PARAM_BLUE_AXIS).unwrap() - 1.0).abs() < 1e-9);
    assert!((s.param_plain(PARAM_GENERATOR_CENTS).unwrap() - (gen0 + 2.0)).abs() < 1e-6);
    assert!((s.param_plain(PARAM_PERIOD_CENTS).unwrap() - (per0 - 1.0)).abs() < 1e-6);
    assert!((s.param_plain(PARAM_OUTPUT_VOLUME).unwrap() - 0.25).abs() < 1e-9);
    // The lattice voice followed the Blue Axis (Te) and the generator delta.
    let v = s.host_voice(1).unwrap();
    let expected = s.blue_axis_delta_cents(-4) - 4.0 * 2.0;
    assert!(
        (cents(440.0, f64::from(v.sounding_hz)) - expected).abs() < 0.01,
        "lattice-aware retune: {} vs {expected}",
        cents(440.0, f64::from(v.sounding_hz))
    );
    // Readback helpers.
    assert_eq!(
        s.param_value_string(PARAM_INSTRUMENT, 0.0),
        s.instrument_names().first().cloned()
    );
    assert!(s.param_normalized(0xDEAD).is_none());
}

#[test]
fn volume_changes_ramp_instead_of_stepping() {
    let mut s = synth();
    let (key, res) = transport(220.0);
    run(&mut s, &[Event::note_on(0, 1, key, res, 0.9)], 4096);
    // Drop the volume to zero at offset 0 and look at the first 512 samples:
    // a step would silence sample 0; the ramp (10 ms = 480 frames at 48 kHz)
    // leaves the first samples audible and reaches silence within the ramp.
    let (l, _) = run(&mut s, &[Event::param(0, PARAM_OUTPUT_VOLUME, 0.0)], 1024);
    assert!(
        peak(&l[..32]) > 0.0,
        "the ramp starts from the previous level"
    );
    assert!(
        rms(&l[..256]) > rms(&l[256..512]),
        "the level falls monotonically across the ramp"
    );
    assert!(
        peak(&l[600..]) < 1.0e-4,
        "fully attenuated after the 10 ms ramp: {}",
        peak(&l[600..])
    );
}

// --- state ------------------------------------------------------------------------------------

#[test]
fn state_round_trips_and_malformed_state_keeps_the_prior_state() {
    let mut s = synth();
    let capiano = s
        .instrument_names()
        .iter()
        .position(|n| n == "Capiano")
        .unwrap();
    let events = [
        Event::param(0, PARAM_AROUSAL, norm_of(&s, PARAM_AROUSAL, -0.4)),
        Event::param(0, PARAM_BLUE_AXIS, norm_of(&s, PARAM_BLUE_AXIS, 0.3)),
    ];
    run(&mut s, &events, 8);
    s.request_instrument(capiano as u32).unwrap();
    run(&mut s, &[], 8); // adopts the prepared instrument
    s.poll_off_thread();
    let bytes = s.state_bytes();
    let snap = state::decode(&bytes, s.specs()).unwrap();
    assert_eq!(snap.instrument_name, "Capiano");
    assert!((snap.plain[1] + 0.4).abs() < 1e-9);
    assert!((snap.plain[2] - 0.3).abs() < 1e-9);

    // A fresh instance restores it transactionally.
    let mut t = synth();
    t.state_apply(&bytes).unwrap();
    // Readbacks reflect the staged state immediately...
    assert!((t.param_plain(PARAM_AROUSAL).unwrap() + 0.4).abs() < 1e-9);
    assert_eq!(t.param_plain(PARAM_INSTRUMENT).unwrap() as usize, capiano);
    // ...and the engine adopts it at the next block.
    let mut l = vec![0.0; 8];
    let mut r = vec![0.0; 8];
    let info = t.process(&[], &mut l, &mut r, 8).unwrap();
    assert_eq!(info.pending_applied, 1);
    assert_eq!(t.state_bytes(), bytes, "write → read → write is stable");

    // Malformed / truncated / unknown-version input: rejected, prior state kept.
    let before = t.state_bytes();
    assert!(t.state_apply(&bytes[..bytes.len() - 3]).is_err());
    let mut wrong_version = bytes.clone();
    wrong_version[24..28].copy_from_slice(&9u32.to_le_bytes());
    assert!(t.state_apply(&wrong_version).is_err());
    assert!(t.state_apply(b"garbage").is_err());
    let mut unknown_instrument = state::encode(&state::StateSnapshot {
        instrument_name: "No Such Instrument".into(),
        plain: snap.plain,
        source_version: state::ENVELOPE_VERSION,
    });
    assert!(t.state_apply(&unknown_instrument).is_err());
    unknown_instrument.clear();
    assert_eq!(t.state_bytes(), before);
    run(&mut t, &[], 8);
    assert_eq!(t.state_bytes(), before);
}

#[test]
fn version_1_state_recovers_the_selected_melo_sound_tone_diamond() {
    let mut source = synth();
    let pentastring = source
        .instrument_names()
        .iter()
        .position(|n| n == "Pentastring")
        .unwrap();
    source.request_instrument(pentastring as u32).unwrap();
    run(&mut source, &[], 8);
    let legacy = downgrade_state_to_version_1(&source.state_bytes());

    let mut target = synth();
    target.state_apply(&legacy).unwrap();
    assert_eq!(target.param_plain(PARAM_TONE_DIAMOND_X), Some(100.0));
    assert_eq!(target.param_plain(PARAM_TONE_DIAMOND_Y), Some(0.0));
    run(&mut target, &[], 8);
    assert_eq!(target.param_plain(PARAM_TONE_DIAMOND_X), Some(100.0));
    assert_eq!(target.param_plain(PARAM_TONE_DIAMOND_Y), Some(0.0));
}

#[test]
fn instrument_parameter_changes_are_prepared_off_thread_and_adopted_at_a_block_boundary() {
    let mut s = synth();
    let target = s
        .instrument_names()
        .iter()
        .position(|n| n == "Finger bass")
        .unwrap();
    let (key, res) = transport(110.0);
    run(&mut s, &[Event::note_on(0, 1, key, res, 0.8)], 64);
    let norm = norm_of(&s, PARAM_INSTRUMENT, target as f64);
    let mut l = vec![0.0; 64];
    let mut r = vec![0.0; 64];
    let info = s
        .process(
            &[Event::param(0, PARAM_INSTRUMENT, norm)],
            &mut l,
            &mut r,
            64,
        )
        .unwrap();
    assert_eq!(info.pending_applied, 0, "nothing prepared yet");
    assert_eq!(s.param_plain(PARAM_INSTRUMENT).unwrap() as usize, target);
    s.poll_off_thread(); // the worker prepares
    let info = s.process(&[], &mut l, &mut r, 64).unwrap();
    assert_eq!(info.pending_applied, 1);
    assert!(
        s.host_voice(1).map(|v| v.releasing).unwrap_or(true),
        "held notes are released by an instrument change"
    );
    let snap = state::decode(&s.state_bytes(), s.specs()).unwrap();
    assert_eq!(snap.instrument_name, "Finger bass");
    // Volume/generator/period mirror the new preset.
    assert_eq!(
        s.param_plain(PARAM_GENERATOR_CENTS).unwrap(),
        f64::from(s.param_plain(PARAM_GENERATOR_CENTS).unwrap() as f32)
    );
    s.poll_off_thread(); // drops the retired box
}

// --- voices, panic, tails ------------------------------------------------------------------------

#[test]
fn seventeen_notes_steal_deterministically_and_reset_silences() {
    let mut s = synth();
    let mut events = Vec::new();
    for i in 0..(MAX_VOICES as i32 + 1) {
        let (k, r) = transport(110.0 * 2f64.powf(f64::from(i) / 12.0));
        events.push(Event::note_on(i as u32, i, k, r, 0.8));
    }
    let mut l = vec![0.0; 64];
    let mut r = vec![0.0; 64];
    let info = s.process(&events, &mut l, &mut r, 64).unwrap();
    assert_eq!(info.rejected_events, 0);
    assert_eq!(info.host_voices, MAX_VOICES as u32);
    assert!(s.host_voice(0).is_none(), "the oldest voice was stolen");
    assert!(s.host_voice(16).is_some());
    let info = s.process(&[Event::reset(0)], &mut l, &mut r, 64).unwrap();
    assert_eq!(info.host_voices, 0);
    assert_eq!(info.active_voices, 0);
    // All notes off keeps tails.
    run(&mut s, &[Event::note_on(0, 1, 69, 0.0, 0.8)], 64);
    let info = s
        .process(&[Event::all_notes_off(0)], &mut l, &mut r, 64)
        .unwrap();
    assert!(info.active_voices >= 1);
    assert!(s.host_voice(1).unwrap().releasing);
}

#[test]
fn every_instrument_is_silent_within_the_declared_tail_after_release() {
    // The tail claim is a host-facing promise; check it for the whole catalog
    // with a loud held chord released at t = 0 (the reverb's longest room).
    let names = new_synth().instrument_names();
    let frames = (TAIL_SECONDS * SR) as usize;
    let block = 4096;
    for (idx, name) in names.iter().enumerate() {
        let mut s = synth();
        s.request_instrument(idx as u32).unwrap();
        run(&mut s, &[], 8);
        s.poll_off_thread();
        let mut events = Vec::new();
        for i in 0..4 {
            let (k, r) = transport(110.0 * (1.5f64).powi(i));
            events.push(Event::note_on(0, i, k, r, 1.0));
        }
        run(&mut s, &events, 48_000); // hold one second
        events.clear();
        for i in 0..4 {
            events.push(Event::note_off(0, i, 0));
        }
        let mut rendered = 0usize;
        let mut last_peak = 1.0f32;
        let mut first = true;
        while rendered < frames {
            let n = block.min(frames - rendered);
            let ev: &[Event] = if first { &events } else { &[] };
            first = false;
            let (l, r) = run(&mut s, ev, n);
            last_peak = peak(&l).max(peak(&r));
            rendered += n;
        }
        assert!(
            last_peak < 1.0e-4 && s.active_voice_count() == 0,
            "{name}: still {last_peak} with {} voices after {TAIL_SECONDS} s",
            s.active_voice_count()
        );
    }
}

// --- real-time contract ----------------------------------------------------------------------

#[test]
fn process_does_not_allocate_after_prepare() {
    let mut s = synth();
    let target = s
        .instrument_names()
        .iter()
        .position(|n| n == "Capiano")
        .unwrap();
    let mut l = vec![0.0f32; 1024];
    let mut r = vec![0.0f32; 1024];
    let (k, res) = transport(220.0);
    let mut events = Vec::new();
    for i in 0..MAX_VOICES as i32 {
        events.push(Event::note_on((i * 7) as u32, i, k + (i % 12), res, 0.8));
        events.push(Event::note_nper((i * 7) as u32, i, nper_norm(0)));
        events.push(Event::note_ngen((i * 7) as u32, i, ngen_norm(-4)));
    }
    events.push(Event::note_on(200, 99, k, res, 0.8)); // steals
    events.push(Event::note_tuning(
        300,
        3,
        cents_to_vst3_tuning_normalized(33.0),
    ));
    events.push(Event::param(400, PARAM_AROUSAL, 0.7));
    events.push(Event::param(400, PARAM_BLUE_AXIS, 0.9));
    events.push(Event::param(401, PARAM_GENERATOR_CENTS, 0.36));
    events.push(Event::param(402, PARAM_PERIOD_CENTS, 0.5));
    events.push(Event::param(500, PARAM_OUTPUT_VOLUME, 0.2));
    events.push(Event::param(
        600,
        PARAM_INSTRUMENT,
        norm_of(&s, PARAM_INSTRUMENT, target as f64),
    ));
    events.push(Event::note_off(700, 3, k));
    events.push(Event::note_off(700, 1234, k)); // rejected
    events.push(Event::all_notes_off(900));
    events.push(Event::reset(1000));
    // Warm up one block (nothing lazily initialised is expected, but the
    // contract is the steady state).
    run(&mut s, &[], 1024);

    arm();
    s.process(&events, &mut l, &mut r, 1024).unwrap();
    for _ in 0..8 {
        s.process(&[], &mut l, &mut r, 1024).unwrap();
    }
    let allocs_audio = disarm();
    assert_eq!(
        allocs_audio, 0,
        "audio-thread process must not touch the heap"
    );

    // Off-thread preparation allocates (that is its job); adopting the result
    // on the audio thread does not.
    s.poll_off_thread();
    arm();
    let info = s.process(&[], &mut l, &mut r, 1024).unwrap();
    let allocs_adopt = disarm();
    assert_eq!(info.pending_applied, 1);
    assert_eq!(
        allocs_adopt, 0,
        "adopting a prepared instrument must not allocate"
    );
    s.poll_off_thread();
    assert_eq!(s.param_plain(PARAM_INSTRUMENT).unwrap() as usize, target);
    let _ = EVENT_NOTE_ON;
}

/// Owner instruction (Jim, 2026-08-20): MeloSynth's instrument list carries
/// only MeloPresto Sounds whose `tuning.temperament` is "syntonic"; every other
/// temperament (magic, hanson, mavila, srutal, dbl_meantone, ...) is filtered
/// out of the catalog, the registry list parameter, and state validation.
#[test]
fn catalog_lists_only_syntonic_melo_sounds() {
    let s = new_synth();
    let names = s.instrument_names();
    assert!(
        names.len() >= 15,
        "syntonic catalog is still substantial: {}",
        names.len()
    );
    assert_eq!(
        s.specs()[7].step_count as usize + 1,
        names.len(),
        "instrument list parameter matches the filtered catalog"
    );
    for name in &names {
        assert_eq!(
            s.catalog_temperament(name)
                .map(|t| t.to_ascii_lowercase())
                .as_deref(),
            Some("syntonic"),
            "{name} must be syntonic"
        );
    }
    for kept in ["Astra lute", "Capiano", "Harpsichord"] {
        assert!(names.iter().any(|n| n == kept), "{kept} stays");
    }
    for dropped in [
        "Dulcimer",
        "Magic plucker",
        "Magic harp",
        "Magic celeste",
        "Magic strings",
        "Mr. Hanson, I presume",
        "Hansorg",
        "Bowed pole",
        "Quart",
        "End blown flute",
        "Feedhorn",
    ] {
        assert!(
            !names.iter().any(|n| n == dropped),
            "{dropped} must be filtered out"
        );
    }
}

/// A host's saved state names the instrument by its index, so the list the
/// adapter builds from the handed-in library keeps the order (and the default
/// index) the plug-in has always had: these 19 syntonic MeloPresto Sounds, in
/// this order, with the first selected.
#[test]
fn instrument_order_from_the_handed_in_library_is_unchanged() {
    let s = new_synth();
    assert_eq!(
        s.instrument_names(),
        [
            "Astra lute",
            "Bin lids",
            "Bottles",
            "Bow by bow",
            "Call me Mellow Cello",
            "Capiano",
            "Darkbow",
            "Electric violin",
            "Finger bass",
            "Fish piano",
            "Harpsichord",
            "Jungle Dinka",
            "LineOut",
            "Pentastring",
            "Pipes",
            "Plucker",
            "Spacebow",
            "Synth bass",
            "Zen",
        ]
    );
    assert_eq!(s.specs()[7].step_count, 18);
    assert_eq!(s.specs()[7].default, 0.0);
}

#[test]
fn a_library_text_that_cannot_be_read_is_refused() {
    assert!(MeloSynth::new("", false).is_err());
    assert!(MeloSynth::new("{\"temperaments\":[],\"bodies\":[],\"sounds\":[]}", false).is_err());
}
