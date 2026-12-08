/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * The MeloPresto Sound library the plug-in hands to the Rust engine. The
 * bundle carries it as Contents/Resources/melo_sound_library.json (the CMake
 * build writes it from Sounds/library/ with the melo_synth_library tool); the
 * processor and the controller read it when they are initialized, never on
 * the audio thread.
 */

#pragma once

#include "melo_synth_abi.h"

namespace melo {
namespace vst3 {

/// Read the library file from this plug-in's own bundle and create an engine
/// over it. NULL when the file is missing or unreadable, or when the engine
/// refuses its text; the caller fails initialization.
MeloSynth* createSynthFromBundleLibrary();

} // namespace vst3
} // namespace melo
