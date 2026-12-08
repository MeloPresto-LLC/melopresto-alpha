/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * MeloPresto Synth VST3 class factory: one instrument (processor) class and its
 * edit controller. Category "Instrument|Synth"; no "VST" mark in any name.
 */

#include "melo_synth_controller.h"
#include "melo_synth_ids.h"
#include "melo_synth_processor.h"

#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "public.sdk/source/main/pluginfactory.h"

using namespace Steinberg;
using namespace Steinberg::Vst;

BEGIN_FACTORY_DEF(MELO_SYNTH_VENDOR, MELO_SYNTH_URL, MELO_SYNTH_EMAIL)

DEF_CLASS2(INLINE_UID_FROM_FUID(melo::vst3::kProcessorUID),
           PClassInfo::kManyInstances,
           kVstAudioEffectClass,
           MELO_SYNTH_NAME,
           Vst::kDistributable,
           Vst::PlugType::kInstrumentSynth,
           MELO_SYNTH_VERSION_STRING,
           kVstVersionString,
           melo::vst3::Processor::createInstance)

DEF_CLASS2(INLINE_UID_FROM_FUID(melo::vst3::kControllerUID),
           PClassInfo::kManyInstances,
           kVstComponentControllerClass,
           MELO_SYNTH_NAME "Controller",
           0,
           "",
           MELO_SYNTH_VERSION_STRING,
           kVstVersionString,
           melo::vst3::Controller::createInstance)

END_FACTORY
