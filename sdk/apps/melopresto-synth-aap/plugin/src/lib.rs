// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
//! MeloPresto Synth as an AAP (Audio Plugins For Android) plug-in: the
//! native library `libmelopresto_synth_aap.so`, which ships inside
//! MeloPresto Jammer's package (`com.melopresto.jammer`). MeloPresto Jammer (and
//! its own tools signed with its certificate; the service is closed to other
//! apps) binds that package's `MeloPrestoSynthService`, the AAP library's
//! service, which runs in the package's own process `:synth`, opens this
//! library and calls the factory it exports.
//!
//! Layers: [`aap`] (the C layout mirrors of the AAP headers), [`wire`] (the
//! event buffer's Universal MIDI Packet words into
//! `melo_synth_bridge::melo_synth::SynthOp` operations), [`plugin`] (the
//! factory, the instance, its extensions) and [`metadata`] (the AAP
//! parameter list and `aap_metadata.xml` from MeloPresto Synth's own
//! registry). The sound is made by the Kernel's sound-production component
//! (`ModalEngine`) through `melo-synth-bridge`, the adapter the desktop
//! MeloPresto Synth VST3 instrument uses (`DEP-006`). The MeloPresto Sound
//! library reaches the library as data from the app's assets
//! (`KERN-014`), handed over by the app's ContentProvider through JNI (the
//! Java Native Interface).

pub mod aap;
pub mod engine;
pub mod kept;
pub mod metadata;
pub mod native;
pub mod plugin;
pub mod singer;
pub mod stage;
pub mod wire;

#[cfg(target_os = "android")]
mod android;

/// Write one line to the Android log (tag `MeloPrestoSynth`); nothing
/// elsewhere. Never called from `process`.
pub fn log(line: &str) {
    #[cfg(target_os = "android")]
    android::log(line);
    #[cfg(not(target_os = "android"))]
    let _ = line;
}
