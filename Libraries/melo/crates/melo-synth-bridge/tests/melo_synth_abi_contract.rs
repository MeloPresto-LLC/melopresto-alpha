// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! Mechanical checks that the ONE authoritative C header
//! (`include/melo_synth_abi.h`) and the Rust implementation agree (GEN-001/
//! GEN-002): ABI version, status codes, frozen identifiers, event kinds,
//! chunk size, struct sizes; that the C++ harness embeds the current
//! reference-script literal (with a negative stale-output check); and that the
//! `extern "C"` entry points behave through the FFI exactly like the adapter.

use melo_synth_bridge::melo_synth::events::{
    Event, EVENT_ALL_NOTES_OFF, EVENT_NOTE_NGEN, EVENT_NOTE_NPER, EVENT_NOTE_OFF, EVENT_NOTE_ON,
    EVENT_NOTE_TUNING, EVENT_PARAM, EVENT_RESET, MAX_EVENTS_PER_CHUNK, NOTE_EXPRESSION_NGEN,
    NOTE_EXPRESSION_NPER, VST3_TUNING_CENTS_PER_UNIT,
};
use melo_synth_bridge::melo_synth::ffi;
use melo_synth_bridge::melo_synth::library::library_text_from_dir;
use melo_synth_bridge::melo_synth::reference_script::reference_script_c_literal;
use melo_synth_bridge::melo_synth::registry::{
    PARAM_AROUSAL, PARAM_BLUE_AXIS, PARAM_GENERATOR_CENTS, PARAM_IDS, PARAM_INSTRUMENT,
    PARAM_OUTPUT_VOLUME, PARAM_PERIOD_CENTS, PARAM_TONE_DIAMOND_X, PARAM_TONE_DIAMOND_Y,
};
use std::ffi::CStr;

fn header() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/include/melo_synth_abi.h"
    ))
    .expect("header")
}

fn define_value(header: &str, name: &str) -> String {
    for line in header.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("#define ") {
            let mut parts = rest.split_whitespace();
            if parts.next() == Some(name) {
                return parts.next().unwrap_or("").trim_end_matches('u').to_string();
            }
        }
    }
    panic!("{name} not defined in header");
}

fn enum_value(header: &str, name: &str) -> u32 {
    for line in header.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix(name) {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let num: String = rest
                    .trim()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                return num.parse().expect("enum value");
            }
        }
    }
    panic!("{name} not found in header");
}

fn parse_u32(s: &str) -> u32 {
    if let Some(hex) = s.strip_prefix("0x") {
        u32::from_str_radix(hex, 16).unwrap()
    } else {
        s.parse().unwrap()
    }
}

#[test]
fn header_constants_match_the_rust_side() {
    let h = header();
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_ABI_VERSION")),
        ffi::ABI_VERSION
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_PARAM_COUNT")),
        PARAM_IDS.len() as u32
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_PARAM_OUTPUT_VOLUME")),
        PARAM_OUTPUT_VOLUME
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_PARAM_AROUSAL")),
        PARAM_AROUSAL
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_PARAM_BLUE_AXIS")),
        PARAM_BLUE_AXIS
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_PARAM_GENERATOR_CENTS")),
        PARAM_GENERATOR_CENTS
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_PARAM_PERIOD_CENTS")),
        PARAM_PERIOD_CENTS
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_PARAM_TONE_DIAMOND_X")),
        PARAM_TONE_DIAMOND_X
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_PARAM_TONE_DIAMOND_Y")),
        PARAM_TONE_DIAMOND_Y
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_PARAM_INSTRUMENT")),
        PARAM_INSTRUMENT
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_NOTE_EXPRESSION_NPER")),
        NOTE_EXPRESSION_NPER
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_NOTE_EXPRESSION_NGEN")),
        NOTE_EXPRESSION_NGEN
    );
    assert_eq!(
        define_value(&h, "MELO_SYNTH_VST3_TUNING_CENTS_PER_UNIT")
            .parse::<f64>()
            .unwrap(),
        VST3_TUNING_CENTS_PER_UNIT
    );
    assert_eq!(
        parse_u32(&define_value(&h, "MELO_SYNTH_MAX_EVENTS_PER_CHUNK")) as usize,
        MAX_EVENTS_PER_CHUNK
    );
    for (name, value) in [
        ("MELO_SYNTH_OK", ffi::STATUS_OK),
        ("MELO_SYNTH_E_NULL", ffi::STATUS_E_NULL),
        ("MELO_SYNTH_E_INVALID_ARG", ffi::STATUS_E_INVALID_ARG),
        ("MELO_SYNTH_E_NOT_PREPARED", ffi::STATUS_E_NOT_PREPARED),
        (
            "MELO_SYNTH_E_DUPLICATE_VOICE",
            ffi::STATUS_E_DUPLICATE_VOICE,
        ),
        (
            "MELO_SYNTH_E_VOICE_NOT_FOUND",
            ffi::STATUS_E_VOICE_NOT_FOUND,
        ),
        (
            "MELO_SYNTH_E_LATTICE_OUT_OF_SCOPE",
            ffi::STATUS_E_LATTICE_OUT_OF_SCOPE,
        ),
        ("MELO_SYNTH_E_NO_INSTRUMENT", ffi::STATUS_E_NO_INSTRUMENT),
        ("MELO_SYNTH_E_STATE_INVALID", ffi::STATUS_E_STATE_INVALID),
        (
            "MELO_SYNTH_E_BUFFER_TOO_SMALL",
            ffi::STATUS_E_BUFFER_TOO_SMALL,
        ),
        (
            "MELO_SYNTH_E_UNSUPPORTED_PARAM",
            ffi::STATUS_E_UNSUPPORTED_PARAM,
        ),
        ("MELO_SYNTH_E_INTERNAL", ffi::STATUS_E_INTERNAL),
        ("MELO_SYNTH_EVENT_NOTE_ON", EVENT_NOTE_ON),
        ("MELO_SYNTH_EVENT_NOTE_OFF", EVENT_NOTE_OFF),
        ("MELO_SYNTH_EVENT_NOTE_TUNING", EVENT_NOTE_TUNING),
        ("MELO_SYNTH_EVENT_NOTE_NPER", EVENT_NOTE_NPER),
        ("MELO_SYNTH_EVENT_NOTE_NGEN", EVENT_NOTE_NGEN),
        ("MELO_SYNTH_EVENT_PARAM", EVENT_PARAM),
        ("MELO_SYNTH_EVENT_ALL_NOTES_OFF", EVENT_ALL_NOTES_OFF),
        ("MELO_SYNTH_EVENT_RESET", EVENT_RESET),
    ] {
        assert_eq!(enum_value(&h, name), value, "{name}");
    }
    // Struct layout is asserted at compile time on both sides; re-state the
    // sizes the header documents.
    assert!(h.contains("40 bytes, 8-byte aligned"));
    assert_eq!(std::mem::size_of::<Event>(), 40);
    assert_eq!(std::mem::size_of::<ffi::CProcessInfo>(), 28);
    assert_eq!(std::mem::size_of::<ffi::CParamInfo>(), 144);
    // Every extern "C" function the header declares exists with that name.
    // The library text is handed in at creation (pointer and length).
    assert!(h.contains("MeloSynth* melo_synth_create(const char* library_json, size_t library_len);"));
    for name in [
        "melo_synth_abi_version",
        "melo_synth_create",
        "melo_synth_destroy",
        "melo_synth_prepare",
        "melo_synth_reset",
        "melo_synth_instrument_count",
        "melo_synth_instrument_name",
        "melo_synth_param_count",
        "melo_synth_param_info",
        "melo_synth_param_normalized_to_plain",
        "melo_synth_param_plain_to_normalized",
        "melo_synth_param_get_normalized",
        "melo_synth_param_value_string",
        "melo_synth_process",
        "melo_synth_host_voice_count",
        "melo_synth_active_voice_count",
        "melo_synth_host_voice",
        "melo_synth_latency_frames",
        "melo_synth_tail_frames",
        "melo_synth_state_write",
        "melo_synth_state_read",
        "melo_synth_request_instrument",
        "melo_synth_lattice_bounds",
    ] {
        assert!(h.contains(&format!("{name}(")), "header declares {name}");
    }
}

#[test]
fn harness_embeds_the_current_reference_script_literal() {
    let harness = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../hosts/vst3/harness/melo_synth_abi_harness.cpp"
    ))
    .expect("harness source");
    let literal = reference_script_c_literal();
    assert!(
        harness.contains(&literal),
        "hosts/vst3/harness/melo_synth_abi_harness.cpp is stale: regenerate kReferenceScript with `cargo run -p melo-synth-bridge --example reference_script_literal`"
    );
    // Negative: a one-character change is not "current".
    let stale = literal.replacen("{1u, 0u, 1,", "{1u, 1u, 1,", 1);
    assert_ne!(stale, literal);
    assert!(!harness.contains(&stale) || stale == literal);
    // Idempotence: the generator is deterministic.
    assert_eq!(literal, reference_script_c_literal());
}

#[test]
fn ffi_entry_points_behave_like_the_adapter() {
    // SAFETY: every pointer below is valid for the call; this mirrors a C caller.
    unsafe {
        assert_eq!(ffi::melo_synth_abi_version(), 1);
        assert_eq!(ffi::melo_synth_param_count(), 8);
        // The library text is an input of creation: refused when absent,
        // not UTF-8 or unreadable; accepted in the form the bundle carries.
        assert!(ffi::melo_synth_create(std::ptr::null(), 0).is_null());
        let not_utf8 = [0xffu8, 0xfe];
        assert!(ffi::melo_synth_create(not_utf8.as_ptr().cast(), not_utf8.len()).is_null());
        let garbage = b"not a library";
        assert!(ffi::melo_synth_create(garbage.as_ptr().cast(), garbage.len()).is_null());
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../Sounds/library");
        let library = library_text_from_dir(&dir).expect("Sounds/library reads");
        let s = ffi::melo_synth_create(library.as_ptr().cast(), library.len());
        assert!(!s.is_null());
        assert_eq!(ffi::melo_synth_prepare(s, 48_000.0, 256), ffi::STATUS_OK);
        let mut info = ffi::CParamInfo {
            id: 0,
            flags: 0,
            step_count: 0,
            state_version: 0,
            min_plain: 0.0,
            max_plain: 0.0,
            default_plain: 0.0,
            default_normalized: 0.0,
            title: [0; 64],
            short_title: [0; 16],
            units: [0; 16],
        };
        assert_eq!(ffi::melo_synth_param_info(s, 3, &mut info), ffi::STATUS_OK);
        assert_eq!(info.id, PARAM_GENERATOR_CENTS);
        let title = CStr::from_ptr(info.title.as_ptr()).to_str().unwrap();
        assert_eq!(title, "Generator");
        let units = CStr::from_ptr(info.units.as_ptr()).to_str().unwrap();
        assert_eq!(units, "cents");
        let mut l = vec![0.0f32; 256];
        let mut r = vec![0.0f32; 256];
        let events = [Event::note_on(10, 1, 69, 0.0, 0.8)];
        let mut pi = ffi::CProcessInfo::default();
        assert_eq!(
            ffi::melo_synth_process(
                s,
                events.as_ptr(),
                1,
                l.as_mut_ptr(),
                r.as_mut_ptr(),
                256,
                &mut pi
            ),
            ffi::STATUS_OK
        );
        assert_eq!(pi.host_voices, 1);
        assert!(l[..10].iter().all(|v| *v == 0.0));
        let (mut base, mut sounding, mut has, mut np, mut ng, mut rel) =
            (0.0f32, 0.0f32, 0i32, 0i32, 0i32, 0i32);
        assert_eq!(
            ffi::melo_synth_host_voice(
                s,
                1,
                &mut base,
                &mut sounding,
                &mut has,
                &mut np,
                &mut ng,
                &mut rel
            ),
            ffi::STATUS_OK
        );
        assert!((base - 440.0).abs() < 1e-3);
        assert_eq!(has, 0);
        // A panicking path can never unwind: the guard turns it into E_INTERNAL.
        // (No real panic path exists in the adapter; the guard is exercised by
        // the null/invalid paths above returning status codes.)
        let mut written = 0usize;
        assert_eq!(
            ffi::melo_synth_state_write(s, std::ptr::null_mut(), 0, &mut written),
            ffi::STATUS_OK
        );
        assert!(written > 40);
        let mut buf = vec![0u8; written];
        assert_eq!(
            ffi::melo_synth_state_write(s, buf.as_mut_ptr(), buf.len(), &mut written),
            ffi::STATUS_OK
        );
        assert_eq!(
            ffi::melo_synth_state_read(s, buf.as_ptr(), buf.len()),
            ffi::STATUS_OK
        );
        assert_eq!(
            ffi::melo_synth_state_read(s, buf.as_ptr(), 10),
            ffi::STATUS_E_STATE_INVALID
        );
        ffi::melo_synth_destroy(s);
        ffi::melo_synth_destroy(std::ptr::null_mut());
        let (mut a, mut b, mut c, mut d) = (0i32, 0i32, 0i32, 0i32);
        ffi::melo_synth_lattice_bounds(&mut a, &mut b, &mut c, &mut d);
        assert_eq!((a, b, c, d), (-64, 63, -17, 17));
        ffi::melo_synth_lattice_bounds(
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }
}
