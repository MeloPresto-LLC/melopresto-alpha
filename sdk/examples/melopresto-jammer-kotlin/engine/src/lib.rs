// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

//! The MeloPresto Jammer Android app's own engine.
//!
//! This is app code over `melo-api`, not a language binding: the Oboe audio output, the JNI
//! entry points, the stated tuning state, the records of the notes played, the outputs to a hosted
//! synthesizer and to a MIDI port, and the performance ring live here, beside the app.
//!
//! The engine makes no synthesizer's sound. A note is sounded by the chosen synthesizer, which runs in
//! another process (MeloPresto Synth, the plug-in in MeloPresto Jammer's own package, or a third-party
//! one); the output stream plays the frames that synthesizer renders, and silence when none does. The
//! one sound made here is the lesson click (`lesson_click`).
//! The app loads one shared library, `libmelopresto_jammer_engine.so`; the line below makes
//! that library also export every `uniffi_melo_uniffi_*` and `ffi_melo_uniffi_*` symbol of the
//! mechanical `melo-uniffi` binding, so the generated Kotlin binding loads the same library.

#![allow(non_snake_case)]

mod continuous_state;
mod hosted_audio;
mod hosted_synth;
#[cfg(any(target_os = "ios", test))]
mod ios_kernel_ffi;
mod jammer_audio;
#[cfg(feature = "jammer-debug-param-bridge")]
mod latency_tap;
mod lesson_click;
mod midi_port;
mod performance_ring;
mod reference_identity;
mod sound_library;
mod stated_tuning;

melo_uniffi::uniffi_reexport_scaffolding!();
