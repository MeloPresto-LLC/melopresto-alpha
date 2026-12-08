/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * MeloPresto Synth VST3 — frozen class identities, vendor strings and version.
 * The two class UIDs were generated once (2026-08-19) and never change: a
 * saved MuseScore score references them to find the instrument again.
 */

#pragma once

#include "pluginterfaces/base/funknown.h"
#include "pluginterfaces/vst/vsttypes.h"

namespace melo {
namespace vst3 {

// 71BBE337-6FCE-4B22-9922-A918F8FA2F5D
static const Steinberg::FUID kProcessorUID(0x71BBE337, 0x6FCE4B22, 0x9922A918, 0xF8FA2F5D);
// A850A6BD-9508-47FC-ADFC-D532A38C0730
static const Steinberg::FUID kControllerUID(0xA850A6BD, 0x950847FC, 0xADFCD532, 0xA38C0730);

#define MELO_SYNTH_VENDOR "MeloPresto"
#define MELO_SYNTH_URL "https://github.com/JimPlamondon/melopresto"
#define MELO_SYNTH_EMAIL "mailto:jim@MeloPresto.com"
#define MELO_SYNTH_NAME "MeloPresto Synth"
#define MELO_SYNTH_VERSION_STRING "0.1.0"

} // namespace vst3
} // namespace melo
