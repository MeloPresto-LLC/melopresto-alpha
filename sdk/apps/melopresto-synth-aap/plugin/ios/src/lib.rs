// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

use std::ffi::CString;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::{ptr, slice, str};

use melopresto_synth_aap::aap::AndroidAudioPluginHost;
use melopresto_synth_aap::plugin::{Instance, MAX_BLOCK_FRAMES, MAX_WORDS_PER_BLOCK};
use melopresto_synth_aap::singer::SingerEngine;

enum Playback {
    Synth(Instance),
    Singer(Instance<SingerEngine>),
}

pub struct MeloPrestoInstrument {
    playback: Playback,
}

impl MeloPrestoInstrument {
    fn new(kind: u32, library: &str, sample_rate: f64, max_frames: u32) -> Option<Self> {
        // Instance's sound path uses no Android callbacks. Its Android facade
        // needs an identity and an optional host table, so leave the table empty.
        let host = AndroidAudioPluginHost {
            context: ptr::null_mut(),
            get_extension: None,
            request_process: None,
        };
        let playback = match kind {
            1 => {
                let instance =
                    Instance::new(library, CString::new("org.melopresto.synth").ok()?, host)
                        .ok()?;
                instance.prepare(sample_rate, max_frames).ok()?;
                instance.activate();
                Playback::Synth(instance)
            }
            2 => {
                let instance = Instance::new_singer(
                    library,
                    CString::new("org.melopresto.singer").ok()?,
                    host,
                )
                .ok()?;
                instance.prepare(sample_rate, max_frames).ok()?;
                instance.activate();
                Playback::Singer(instance)
            }
            _ => return None,
        };
        Some(Self { playback })
    }

    fn reset(&self) {
        match &self.playback {
            Playback::Synth(instance) => {
                instance.deactivate();
                instance.activate();
            }
            Playback::Singer(instance) => {
                instance.deactivate();
                instance.activate();
            }
        }
    }

    fn render(&self, words: &[u32], left: &mut [f32], right: &mut [f32], frames: usize) -> bool {
        match &self.playback {
            Playback::Synth(instance) => instance.render(words, &mut [left, right], frames),
            Playback::Singer(instance) => instance.render(words, &mut [left, right], frames),
        }
    }
}

/// # Safety
/// Handle must be live. Returned UTF-8 names are borrowed until destroy.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_instrument_preset_count(instrument: *const MeloPrestoInstrument) -> usize {
    match instrument.as_ref().map(|i| &i.playback) {
        Some(Playback::Synth(i)) => i.preset_names().len(),
        Some(Playback::Singer(i)) => i.preset_names().len(),
        None => 0,
    }
}

/// # Safety
/// Handle must be live; buffer must be writable for capacity bytes.
/// Returns required UTF-8 byte count, excluding terminator; zero for invalid index.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_instrument_preset_name(instrument: *const MeloPrestoInstrument, index: usize, buffer: *mut u8, capacity: usize) -> usize {
    let names = match instrument.as_ref().map(|i| &i.playback) {
        Some(Playback::Synth(i)) => i.preset_names(),
        Some(Playback::Singer(i)) => i.preset_names(),
        None => return 0,
    };
    let Some(name) = names.get(index) else { return 0; };
    if !buffer.is_null() && capacity > name.len() {
        ptr::copy_nonoverlapping(name.as_ptr(), buffer, name.len());
        *buffer.add(name.len()) = 0;
    }
    name.len()
}

/// # Safety
/// Call on a control thread with a live handle.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_instrument_select_preset(instrument: *const MeloPrestoInstrument, index: u32) -> bool {
    catch_unwind(AssertUnwindSafe(|| match instrument.as_ref().map(|i| &i.playback) {
        Some(Playback::Synth(i)) => i.request_preset(index).is_ok(),
        Some(Playback::Singer(i)) => i.request_preset(index).is_ok(),
        None => false,
    })).unwrap_or(false)
}

/// # Safety
/// Library must be readable for its stated byte count and live through this call.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_instrument_create(
    kind: u32,
    library: *const u8,
    library_length: usize,
    sample_rate: f64,
    max_frames: u32,
) -> *mut MeloPrestoInstrument {
    if library.is_null()
        || library_length == 0
        || library_length > isize::MAX as usize
        || !(1..=MAX_BLOCK_FRAMES as u32).contains(&max_frames)
    {
        return ptr::null_mut();
    }
    catch_unwind(|| {
        let library = str::from_utf8(slice::from_raw_parts(library, library_length)).ok()?;
        let instrument = MeloPrestoInstrument::new(kind, library, sample_rate, max_frames)?;
        Some(Box::into_raw(Box::new(instrument)))
    })
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}

/// # Safety
/// A non-null handle must have come from create and must not be destroyed.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_instrument_reset(instrument: *const MeloPrestoInstrument) {
    if let Some(instrument) = instrument.as_ref() {
        instrument.reset();
    }
}

/// # Safety
/// A non-null handle must have come from create. No other call may be in flight.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_instrument_destroy(instrument: *mut MeloPrestoInstrument) {
    if !instrument.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(instrument))));
    }
}

/// # Safety
/// A non-null handle must have come from create and remain alive. Output buffers
/// must be writable for frames floats and exclusive to this call.
/// Input words must be initialized, readable, and separate from the outputs.
#[no_mangle]
pub unsafe extern "C" fn melo_ios_instrument_render(
    instrument: *const MeloPrestoInstrument,
    words: *const u32,
    word_count: usize,
    left: *mut f32,
    right: *mut f32,
    frames: u32,
) -> bool {
    let frames = frames as usize;
    if frames == 0
        || frames > MAX_BLOCK_FRAMES
        || left.is_null()
        || right.is_null()
        || !left.is_aligned()
        || !right.is_aligned()
    {
        return false;
    }
    let output_bytes = frames * std::mem::size_of::<f32>();
    if left.addr().abs_diff(right.addr()) < output_bytes {
        return false;
    }
    ptr::write_bytes(left, 0, frames);
    ptr::write_bytes(right, 0, frames);
    let left = slice::from_raw_parts_mut(left, frames);
    let right = slice::from_raw_parts_mut(right, frames);
    let rendered = match instrument.as_ref() {
        Some(instrument)
            if word_count <= MAX_WORDS_PER_BLOCK
                && (word_count == 0 || (!words.is_null() && words.is_aligned())) =>
        {
            let words = if word_count == 0 {
                &[]
            } else {
                slice::from_raw_parts(words, word_count)
            };
            catch_unwind(AssertUnwindSafe(|| {
                instrument.render(words, left, right, frames)
            }))
            .unwrap_or(false)
        }
        _ => false,
    };
    if !rendered {
        left.fill(0.0);
        right.fill(0.0);
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_synth_and_singer_engines_render_a_midi_note() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../Sounds/library");
        let library =
            melo_synth_bridge::melo_synth::library::syntonic_library_text_from_dir(&dir).unwrap();

        for kind in [1, 2] {
            let instrument = unsafe {
                melo_ios_instrument_create(kind, library.as_ptr(), library.len(), 48_000.0, 256)
            };
            assert!(
                !instrument.is_null(),
                "instrument {kind} did not initialize"
            );
            let expected = match &unsafe { &*instrument }.playback {
                Playback::Synth(i) => i.preset_names(),
                Playback::Singer(i) => i.preset_names(),
            };
            let count = unsafe { melo_ios_instrument_preset_count(instrument) };
            assert_eq!(count, expected.len());
            assert_eq!(count == 0, kind == 2, "Singer must match Android's empty catalog");
            for (index, expected_name) in expected.iter().enumerate() {
                let length = unsafe { melo_ios_instrument_preset_name(instrument, index, ptr::null_mut(), 0) };
                let mut name = vec![0u8; length + 1];
                assert_eq!(unsafe { melo_ios_instrument_preset_name(instrument, index, name.as_mut_ptr(), name.len()) }, expected_name.len());
                assert_eq!(&name[..length], expected_name.as_bytes());
                assert_eq!(name[length], 0);
            }
            assert!(!unsafe { melo_ios_instrument_select_preset(instrument, count as u32) });
            if count > 0 { assert!(unsafe { melo_ios_instrument_select_preset(instrument, (count - 1) as u32) }); }
            let mut left = [0.0f32; 256];
            let mut right = [0.0f32; 256];
            let note_on = [0x2090_4564u32];
            let mut peak = 0.0f32;
            for block in 0..96 {
                let words: &[u32] = if block == 0 { &note_on } else { &[] };
                assert!(unsafe {
                    melo_ios_instrument_render(
                        instrument,
                        words.as_ptr(),
                        words.len(),
                        left.as_mut_ptr(),
                        right.as_mut_ptr(),
                        256,
                    )
                });
                for sample in left.iter().chain(&right) {
                    assert!(sample.is_finite());
                    peak = peak.max(sample.abs());
                }
            }
            assert!(peak > 1e-4, "instrument {kind} was silent");
            unsafe {
                melo_ios_instrument_reset(instrument);
                assert!(melo_ios_instrument_render(
                    instrument,
                    ptr::null(),
                    0,
                    left.as_mut_ptr(),
                    right.as_mut_ptr(),
                    256,
                ));
                melo_ios_instrument_destroy(instrument);
            }
            assert!(left.iter().chain(&right).all(|sample| sample.abs() < 1e-6));
        }
    }
}
