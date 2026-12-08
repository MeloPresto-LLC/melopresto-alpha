/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * MeloPresto Synth VST3 audio processor — a thin VST3 shell over the JiMS Rust engine
 * through the typed C ABI (melo_synth_abi.h). It marshals VST3 events and
 * parameter changes into MeloSynthEvent records and hands the block to Rust;
 * it computes no pitch, tuning, lattice or timbre fact (Code_Architecture_Rules
 * ARCH-001, API-006). Real-time path: no allocation after setupProcessing
 * (the event buffer is reserved there), no locks, no logging.
 */

#pragma once

#include "melo_synth_abi.h"
#include "public.sdk/source/vst/vstaudioeffect.h"

#include <vector>

namespace melo {
namespace vst3 {

class Processor : public Steinberg::Vst::AudioEffect
{
public:
    Processor();
    ~Processor() override;

    static Steinberg::FUnknown* createInstance(void* /*context*/)
    {
        return static_cast<Steinberg::Vst::IAudioProcessor*>(new Processor());
    }

    // AudioEffect / IComponent
    Steinberg::tresult PLUGIN_API initialize(Steinberg::FUnknown* context) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API terminate() SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API setActive(Steinberg::TBool state) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API setState(Steinberg::IBStream* state) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API getState(Steinberg::IBStream* state) SMTG_OVERRIDE;

    // IAudioProcessor
    Steinberg::tresult PLUGIN_API setBusArrangements(Steinberg::Vst::SpeakerArrangement* inputs,
                                                     Steinberg::int32 numIns,
                                                     Steinberg::Vst::SpeakerArrangement* outputs,
                                                     Steinberg::int32 numOuts) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API canProcessSampleSize(Steinberg::int32 symbolicSampleSize) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API setupProcessing(Steinberg::Vst::ProcessSetup& setup) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API process(Steinberg::Vst::ProcessData& data) SMTG_OVERRIDE;
    Steinberg::uint32 PLUGIN_API getLatencySamples() SMTG_OVERRIDE;
    Steinberg::uint32 PLUGIN_API getTailSamples() SMTG_OVERRIDE;

private:
    void gatherEvents(Steinberg::Vst::ProcessData& data, Steinberg::int32 frames);
    void pushEvent(const MeloSynthEvent& e);

    MeloSynth* m_synth = nullptr;
    std::vector<MeloSynthEvent> m_events;   // reserved in setupProcessing
    Steinberg::uint32 m_maxBlock = 0;
    double m_sampleRate = 48000.0;
    bool m_prepared = false;
    Steinberg::uint32 m_overflowEvents = 0; // events beyond the reserved capacity (counted, never allocated for)
};

} // namespace vst3
} // namespace melo
