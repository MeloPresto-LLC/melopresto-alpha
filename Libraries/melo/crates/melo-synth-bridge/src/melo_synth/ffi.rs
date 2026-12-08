// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! The `extern "C"` surface of `include/melo_synth_abi.h` (version 1).
//!
//! Every function: null-checks its pointers, never unwinds across the
//! boundary (`catch_unwind` → `MELO_SYNTH_E_INTERNAL`), and hands nothing
//! Rust-owned to the caller. The real-time functions touch no heap.
//!
//! # Safety
//!
//! The pointer-taking entry points are `unsafe` from Rust: the caller must
//! pass a handle from `melo_synth_create` that has not been destroyed, and
//! buffers valid for the stated lengths — the contract the header states for
//! every C caller. Null pointers are tolerated (status `E_NULL`). That one
//! contract covers every `unsafe fn` below, so the per-function `# Safety`
//! sections are not repeated; the explicit `unsafe { }` blocks inside mark each
//! dereference on purpose.
#![allow(clippy::missing_safety_doc, unused_unsafe)]

use super::adapter::{MeloSynth, ProcessError, ProcessInfo};
use super::vst3::Vst3Synth;
use super::events::Event;
use super::registry::{ParamSpec, PARAM_IDS};
use std::ffi::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};

pub const ABI_VERSION: u32 = 1;

/// Status codes (mirror `MeloSynthStatus`).
pub const STATUS_OK: u32 = 0;
pub const STATUS_E_NULL: u32 = 1;
pub const STATUS_E_INVALID_ARG: u32 = 2;
pub const STATUS_E_NOT_PREPARED: u32 = 3;
pub const STATUS_E_DUPLICATE_VOICE: u32 = 4;
pub const STATUS_E_VOICE_NOT_FOUND: u32 = 5;
pub const STATUS_E_LATTICE_OUT_OF_SCOPE: u32 = 6;
pub const STATUS_E_NO_INSTRUMENT: u32 = 7;
pub const STATUS_E_STATE_INVALID: u32 = 8;
pub const STATUS_E_BUFFER_TOO_SMALL: u32 = 9;
pub const STATUS_E_UNSUPPORTED_PARAM: u32 = 10;
pub const STATUS_E_INTERNAL: u32 = 11;

/// Mirror of `MeloSynthProcessInfo`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CProcessInfo {
    pub active_voices: u32,
    pub host_voices: u32,
    pub rejected_events: u32,
    pub chunked_events: u32,
    pub pending_applied: u32,
    pub silent: u32,
    pub peak: f32,
}

const _: () = assert!(std::mem::size_of::<CProcessInfo>() == 28);

/// Mirror of `MeloSynthParamInfo`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CParamInfo {
    pub id: u32,
    pub flags: u32,
    pub step_count: i32,
    pub state_version: u32,
    pub min_plain: f64,
    pub max_plain: f64,
    pub default_plain: f64,
    pub default_normalized: f64,
    pub title: [c_char; 64],
    pub short_title: [c_char; 16],
    pub units: [c_char; 16],
}

const _: () = assert!(std::mem::size_of::<CParamInfo>() == 16 + 32 + 64 + 16 + 16);
const _: () = assert!(std::mem::offset_of!(CParamInfo, min_plain) == 16);
const _: () = assert!(std::mem::offset_of!(CParamInfo, title) == 48);

/// Opaque handle type; the C side only ever sees `MeloSynth*`.
pub struct MeloSynthHandle {
    inner: Vst3Synth,
}

fn copy_cstr(dst: &mut [c_char], src: &str) {
    let bytes = src.as_bytes();
    let n = bytes.len().min(dst.len().saturating_sub(1));
    for (i, b) in bytes[..n].iter().enumerate() {
        dst[i] = *b as c_char;
    }
    if !dst.is_empty() {
        dst[n] = 0;
    }
}

/// Copy a UTF-8 string into a caller buffer with a NUL; buffer-too-small if
/// it does not fit.
fn write_cstr(buf: *mut c_char, cap: usize, src: &str) -> u32 {
    if buf.is_null() {
        return STATUS_E_NULL;
    }
    if src.len() + 1 > cap {
        return STATUS_E_BUFFER_TOO_SMALL;
    }
    // SAFETY: caller guarantees `buf` is writable for `cap` bytes.
    let dst = unsafe { std::slice::from_raw_parts_mut(buf, cap) };
    copy_cstr(dst, src);
    STATUS_OK
}

fn guard<F: FnOnce() -> u32>(f: F) -> u32 {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(STATUS_E_INTERNAL)
}

fn guard_val<T, F: FnOnce() -> T>(fallback: T, f: F) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

// --- version / lifecycle -----------------------------------------------------

#[no_mangle]
pub extern "C" fn melo_synth_abi_version() -> u32 {
    ABI_VERSION
}

/// `library_json` points at `library_len` bytes of UTF-8 library text (the
/// form `library.rs` describes; no NUL needed). The text is read during the
/// call and not kept. Null, non-UTF-8 or unreadable text gives a null handle.
#[no_mangle]
pub unsafe extern "C" fn melo_synth_create(
    library_json: *const c_char,
    library_len: usize,
) -> *mut MeloSynthHandle {
    guard_val(std::ptr::null_mut(), || {
        if library_json.is_null() {
            return std::ptr::null_mut();
        }
        // SAFETY: the caller guarantees `library_len` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(library_json.cast::<u8>(), library_len) };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return std::ptr::null_mut();
        };
        match MeloSynth::new(text, true) {
            Ok(synth) => Box::into_raw(Box::new(MeloSynthHandle { inner: Vst3Synth::new(synth) })),
            Err(_) => std::ptr::null_mut(),
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_destroy(synth: *mut MeloSynthHandle) {
    if synth.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: created by melo_synth_create; destroyed exactly once.
        drop(unsafe { Box::from_raw(synth) });
    }));
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_prepare(
    synth: *mut MeloSynthHandle,
    sample_rate: f64,
    max_block_frames: u32,
) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_mut() }) else {
            return STATUS_E_NULL;
        };
        match h.inner.prepare(sample_rate, max_block_frames) {
            Ok(()) => STATUS_OK,
            Err(_) => STATUS_E_INVALID_ARG,
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_reset(synth: *mut MeloSynthHandle) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_mut() }) else {
            return STATUS_E_NULL;
        };
        h.inner.reset();
        STATUS_OK
    })
}

// --- instruments -------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn melo_synth_instrument_count(synth: *const MeloSynthHandle) -> u32 {
    guard_val(0, || {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return 0;
        };
        h.inner.instrument_count() as u32
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_instrument_name(
    synth: *const MeloSynthHandle,
    index: u32,
    buf: *mut c_char,
    cap: usize,
) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return STATUS_E_NULL;
        };
        let names = h.inner.instrument_names();
        match names.get(index as usize) {
            Some(name) => write_cstr(buf, cap, name),
            None => STATUS_E_INVALID_ARG,
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_request_instrument(
    synth: *mut MeloSynthHandle,
    index: u32,
) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_mut() }) else {
            return STATUS_E_NULL;
        };
        match h.inner.request_instrument(index) {
            Ok(()) => STATUS_OK,
            Err(_) => STATUS_E_INVALID_ARG,
        }
    })
}

// --- lattice transport -----------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn melo_synth_lattice_bounds(
    nper_min: *mut i32,
    nper_max: *mut i32,
    ngen_min: *mut i32,
    ngen_max: *mut i32,
) {
    // SAFETY: each out-pointer is either null or caller-owned.
    unsafe { crate::write_lattice_bounds(nper_min, nper_max, ngen_min, ngen_max) }
}

// --- parameters ----------------------------------------------------------------

#[no_mangle]
pub extern "C" fn melo_synth_param_count() -> u32 {
    PARAM_IDS.len() as u32
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_param_info(
    synth: *const MeloSynthHandle,
    index: u32,
    out: *mut CParamInfo,
) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return STATUS_E_NULL;
        };
        if out.is_null() {
            return STATUS_E_NULL;
        }
        let Some(spec) = h.inner.specs().get(index as usize) else {
            return STATUS_E_INVALID_ARG;
        };
        let mut info = CParamInfo {
            id: spec.id,
            flags: spec.flags,
            step_count: spec.step_count,
            state_version: spec.state_version,
            min_plain: spec.min,
            max_plain: spec.max,
            default_plain: spec.default,
            default_normalized: spec.default_normalized(),
            title: [0; 64],
            short_title: [0; 16],
            units: [0; 16],
        };
        copy_cstr(&mut info.title, spec.title);
        copy_cstr(&mut info.short_title, spec.short_title);
        copy_cstr(&mut info.units, spec.units);
        // SAFETY: caller-owned struct.
        unsafe { out.write(info) };
        STATUS_OK
    })
}

fn spec_for(h: &MeloSynthHandle, id: u32) -> Option<&ParamSpec> {
    ParamSpec::index_of(id).map(|i| &h.inner.specs()[i])
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_param_normalized_to_plain(
    synth: *const MeloSynthHandle,
    id: u32,
    normalized: f64,
) -> f64 {
    guard_val(0.0, || {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return 0.0;
        };
        spec_for(h, id)
            .map(|s| s.normalized_to_plain(normalized))
            .unwrap_or(0.0)
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_param_plain_to_normalized(
    synth: *const MeloSynthHandle,
    id: u32,
    plain: f64,
) -> f64 {
    guard_val(0.0, || {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return 0.0;
        };
        spec_for(h, id)
            .map(|s| s.plain_to_normalized(plain))
            .unwrap_or(0.0)
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_param_get_normalized(
    synth: *const MeloSynthHandle,
    id: u32,
) -> f64 {
    guard_val(0.0, || {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return 0.0;
        };
        h.inner.param_normalized(id).unwrap_or(0.0)
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_param_value_string(
    synth: *const MeloSynthHandle,
    id: u32,
    normalized: f64,
    buf: *mut c_char,
    cap: usize,
) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return STATUS_E_NULL;
        };
        match h.inner.param_value_string(id, normalized) {
            Some(s) => write_cstr(buf, cap, &s),
            None => STATUS_E_UNSUPPORTED_PARAM,
        }
    })
}

// --- processing ----------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn melo_synth_process(
    synth: *mut MeloSynthHandle,
    events: *const Event,
    count: u32,
    left: *mut f32,
    right: *mut f32,
    frames: u32,
    info: *mut CProcessInfo,
) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_mut() }) else {
            return STATUS_E_NULL;
        };
        if left.is_null() || right.is_null() || (events.is_null() && count > 0) {
            return STATUS_E_NULL;
        }
        let frames = frames as usize;
        // SAFETY: caller guarantees `frames` writable floats per channel and
        // `count` readable events.
        let l = unsafe { std::slice::from_raw_parts_mut(left, frames) };
        let r = unsafe { std::slice::from_raw_parts_mut(right, frames) };
        let ev: &[Event] = if count == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(events, count as usize) }
        };
        match h.inner.process(ev, l, r, frames) {
            Ok(pi) => {
                if !info.is_null() {
                    unsafe { info.write(to_c_info(pi)) };
                }
                STATUS_OK
            }
            Err(ProcessError::NotPrepared) => STATUS_E_NOT_PREPARED,
            Err(ProcessError::BufferTooSmall) => STATUS_E_BUFFER_TOO_SMALL,
        }
    })
}

fn to_c_info(p: ProcessInfo) -> CProcessInfo {
    CProcessInfo {
        active_voices: p.active_voices,
        host_voices: p.host_voices,
        rejected_events: p.rejected_events,
        chunked_events: p.chunked_events,
        pending_applied: p.pending_applied,
        silent: p.silent,
        peak: p.peak,
    }
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_host_voice_count(synth: *const MeloSynthHandle) -> u32 {
    guard_val(0, || {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return 0;
        };
        h.inner.host_voice_count() as u32
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_active_voice_count(synth: *const MeloSynthHandle) -> u32 {
    guard_val(0, || {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return 0;
        };
        h.inner.active_voice_count() as u32
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_host_voice(
    synth: *const MeloSynthHandle,
    note_id: i32,
    base_hz: *mut f32,
    sounding_hz: *mut f32,
    has_lattice: *mut i32,
    n_per: *mut i32,
    n_gen: *mut i32,
    releasing: *mut i32,
) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return STATUS_E_NULL;
        };
        let Some(v) = h.inner.host_voice(note_id) else {
            return STATUS_E_VOICE_NOT_FOUND;
        };
        // SAFETY: each out-pointer is either null or caller-owned.
        unsafe {
            if !base_hz.is_null() {
                base_hz.write(v.base_hz);
            }
            if !sounding_hz.is_null() {
                sounding_hz.write(v.sounding_hz);
            }
            if !has_lattice.is_null() {
                has_lattice.write(i32::from(v.lattice.is_some()));
            }
            if let Some(l) = v.lattice {
                if !n_per.is_null() {
                    n_per.write(l.nPer);
                }
                if !n_gen.is_null() {
                    n_gen.write(l.nGen);
                }
            }
            if !releasing.is_null() {
                releasing.write(i32::from(v.releasing));
            }
        }
        STATUS_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_latency_frames(synth: *const MeloSynthHandle) -> u32 {
    guard_val(0, || {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return 0;
        };
        h.inner.latency_frames()
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_tail_frames(synth: *const MeloSynthHandle) -> u32 {
    guard_val(0, || {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return 0;
        };
        h.inner.tail_frames()
    })
}

// --- state -------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn melo_synth_state_write(
    synth: *const MeloSynthHandle,
    buf: *mut u8,
    cap: usize,
    written: *mut usize,
) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_ref() }) else {
            return STATUS_E_NULL;
        };
        let bytes = h.inner.state_bytes();
        if !written.is_null() {
            unsafe { written.write(bytes.len()) };
        }
        if buf.is_null() {
            return if cap == 0 { STATUS_OK } else { STATUS_E_NULL };
        }
        if cap < bytes.len() {
            return STATUS_E_BUFFER_TOO_SMALL;
        }
        // SAFETY: caller guarantees `cap` writable bytes.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len()) };
        STATUS_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn melo_synth_state_read(
    synth: *mut MeloSynthHandle,
    buf: *const u8,
    len: usize,
) -> u32 {
    guard(|| {
        let Some(h) = (unsafe { synth.as_mut() }) else {
            return STATUS_E_NULL;
        };
        if buf.is_null() {
            return STATUS_E_NULL;
        }
        // SAFETY: caller guarantees `len` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(buf, len) };
        match h.inner.state_apply(bytes) {
            Ok(()) => STATUS_OK,
            Err(_) => STATUS_E_STATE_INVALID,
        }
    })
}
