/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 */

#include "melo_synth_processor.h"

#include "melo_synth_ids.h"
#include "melo_synth_library.h"

#include "base/source/fstreamer.h"
#include "pluginterfaces/base/ibstream.h"
#include "pluginterfaces/vst/ivstevents.h"
#include "pluginterfaces/vst/ivstnoteexpression.h"
#include "pluginterfaces/vst/ivstparameterchanges.h"
#include "pluginterfaces/vst/ivstaudioprocessor.h"

#include <algorithm>
#include <cstring>

using namespace Steinberg;
using namespace Steinberg::Vst;

namespace melo {
namespace vst3 {

namespace {

/// Reserved event capacity per block; the Rust side chunks longer lists and
/// the shell never grows the vector on the audio thread.
constexpr size_t kEventCapacity = 8192;

} // namespace

Processor::Processor()
{
    setControllerClass(kControllerUID);
}

Processor::~Processor()
{
    if (m_synth) {
        melo_synth_destroy(m_synth);
        m_synth = nullptr;
    }
}

tresult PLUGIN_API Processor::initialize(FUnknown* context)
{
    const tresult result = AudioEffect::initialize(context);
    if (result != kResultOk) {
        return result;
    }
    // Off the audio thread: reads Contents/Resources/melo_sound_library.json.
    m_synth = createSynthFromBundleLibrary();
    if (!m_synth) {
        return kResultFalse;
    }
    // One stereo main output, one event input; no audio input (instrument).
    addAudioOutput(STR16("Stereo Out"), SpeakerArr::kStereo);
    addEventInput(STR16("Event In"), 1);
    return kResultOk;
}

tresult PLUGIN_API Processor::terminate()
{
    if (m_synth) {
        melo_synth_destroy(m_synth);
        m_synth = nullptr;
    }
    return AudioEffect::terminate();
}

tresult PLUGIN_API Processor::setActive(TBool state)
{
    if (m_synth && !state) {
        // Deactivation: drop every voice (the host sequences this with processing).
        melo_synth_reset(m_synth);
    }
    return AudioEffect::setActive(state);
}

tresult PLUGIN_API Processor::setBusArrangements(SpeakerArrangement* inputs, int32 numIns,
                                                  SpeakerArrangement* outputs, int32 numOuts)
{
    // Stereo out only; no inputs.
    if (numIns != 0 || numOuts != 1) {
        return kResultFalse;
    }
    if (outputs[0] != SpeakerArr::kStereo) {
        return kResultFalse;
    }
    return AudioEffect::setBusArrangements(inputs, numIns, outputs, numOuts);
}

tresult PLUGIN_API Processor::canProcessSampleSize(int32 symbolicSampleSize)
{
    return symbolicSampleSize == kSample32 ? kResultTrue : kResultFalse;
}

tresult PLUGIN_API Processor::setupProcessing(ProcessSetup& setup)
{
    const tresult result = AudioEffect::setupProcessing(setup);
    if (result != kResultOk) {
        return result;
    }
    if (!m_synth) {
        return kResultFalse;
    }
    m_sampleRate = setup.sampleRate;
    m_maxBlock = static_cast<uint32>(std::max<int32>(setup.maxSamplesPerBlock, 1));
    if (melo_synth_prepare(m_synth, m_sampleRate, m_maxBlock) != MELO_SYNTH_OK) {
        m_prepared = false;
        return kResultFalse;
    }
    m_events.clear();
    m_events.reserve(kEventCapacity);
    m_overflowEvents = 0;
    m_prepared = true;
    return kResultOk;
}

uint32 PLUGIN_API Processor::getLatencySamples()
{
    return m_synth ? melo_synth_latency_frames(m_synth) : 0;
}

uint32 PLUGIN_API Processor::getTailSamples()
{
    return m_synth ? melo_synth_tail_frames(m_synth) : 0;
}

void Processor::pushEvent(const MeloSynthEvent& e)
{
    if (m_events.size() < m_events.capacity()) {
        m_events.push_back(e);
    } else {
        ++m_overflowEvents; // never allocate on the audio thread
    }
}

void Processor::gatherEvents(ProcessData& data, int32 frames)
{
    m_events.clear();
    const uint32 last = frames > 0 ? static_cast<uint32>(frames - 1) : 0u;

    // Parameter changes: every point of every queue, at its own offset.
    if (IParameterChanges* changes = data.inputParameterChanges) {
        const int32 n = changes->getParameterCount();
        for (int32 i = 0; i < n; ++i) {
            IParamValueQueue* q = changes->getParameterData(i);
            if (!q) {
                continue;
            }
            const ParamID id = q->getParameterId();
            const int32 points = q->getPointCount();
            for (int32 p = 0; p < points; ++p) {
                int32 offset = 0;
                ParamValue value = 0.0;
                if (q->getPoint(p, offset, value) != kResultOk) {
                    continue;
                }
                MeloSynthEvent e {};
                e.kind = MELO_SYNTH_EVENT_PARAM;
                e.sample_offset = static_cast<uint32>(std::clamp<int32>(offset, 0, static_cast<int32>(last)));
                e.note_id = -1;
                e.param_id = id;
                e.value = value;
                pushEvent(e);
            }
        }
    }

    // Note events and note expressions.
    if (IEventList* list = data.inputEvents) {
        const int32 n = list->getEventCount();
        for (int32 i = 0; i < n; ++i) {
            Event ev {};
            if (list->getEvent(i, ev) != kResultOk) {
                continue;
            }
            MeloSynthEvent e {};
            e.sample_offset = static_cast<uint32>(std::clamp<int32>(ev.sampleOffset, 0, static_cast<int32>(last)));
            switch (ev.type) {
            case Event::kNoteOnEvent:
                e.kind = MELO_SYNTH_EVENT_NOTE_ON;
                e.note_id = ev.noteOn.noteId;
                e.pitch = ev.noteOn.pitch;
                e.channel = ev.noteOn.channel;
                e.velocity = ev.noteOn.velocity;
                e.tuning_cents = ev.noteOn.tuning;
                pushEvent(e);
                break;
            case Event::kNoteOffEvent:
                e.kind = MELO_SYNTH_EVENT_NOTE_OFF;
                e.note_id = ev.noteOff.noteId;
                e.pitch = ev.noteOff.pitch;
                e.channel = ev.noteOff.channel;
                e.velocity = ev.noteOff.velocity;
                pushEvent(e);
                break;
            case Event::kNoteExpressionValueEvent:
                e.note_id = ev.noteExpressionValue.noteId;
                e.value = ev.noteExpressionValue.value;
                if (ev.noteExpressionValue.typeId == kTuningTypeID) {
                    e.kind = MELO_SYNTH_EVENT_NOTE_TUNING;
                } else if (ev.noteExpressionValue.typeId == MELO_SYNTH_NOTE_EXPRESSION_NPER) {
                    e.kind = MELO_SYNTH_EVENT_NOTE_NPER;
                } else if (ev.noteExpressionValue.typeId == MELO_SYNTH_NOTE_EXPRESSION_NGEN) {
                    e.kind = MELO_SYNTH_EVENT_NOTE_NGEN;
                } else {
                    break; // an expression MeloPresto Synth does not advertise: ignored
                }
                pushEvent(e);
                break;
            default:
                break;
            }
        }
    }
}

tresult PLUGIN_API Processor::process(ProcessData& data)
{
    if (!m_synth || !m_prepared) {
        return kResultFalse;
    }
    const int32 frames = data.numSamples;
    if (data.numOutputs < 1 || data.outputs[0].numChannels < 2 || frames <= 0) {
        // Nothing to render into (e.g. a parameter-only flush call): still
        // consume the events so parameters and notes stay in sync.
        gatherEvents(data, std::max<int32>(frames, 1));
        float scratchL[1] = {0.0f};
        float scratchR[1] = {0.0f};
        if (frames <= 0 && !m_events.empty()) {
            melo_synth_process(m_synth, m_events.data(), static_cast<uint32>(m_events.size()),
                               scratchL, scratchR, 1, nullptr);
        }
        return kResultOk;
    }

    gatherEvents(data, frames);

    float* left = data.outputs[0].channelBuffers32[0];
    float* right = data.outputs[0].channelBuffers32[1];
    if (!left || !right) {
        return kResultFalse;
    }
    MeloSynthProcessInfo info {};
    const MeloSynthStatus st = melo_synth_process(m_synth, m_events.empty() ? nullptr : m_events.data(),
                                                  static_cast<uint32>(m_events.size()), left, right,
                                                  static_cast<uint32>(frames), &info);
    if (st != MELO_SYNTH_OK) {
        std::memset(left, 0, sizeof(float) * static_cast<size_t>(frames));
        std::memset(right, 0, sizeof(float) * static_cast<size_t>(frames));
        data.outputs[0].silenceFlags = 0x3;
        return kResultOk;
    }
    data.outputs[0].silenceFlags = info.silent ? 0x3 : 0;
    // Any further output channels of the bus stay silent.
    for (int32 c = 2; c < data.outputs[0].numChannels; ++c) {
        if (float* extra = data.outputs[0].channelBuffers32[c]) {
            std::memset(extra, 0, sizeof(float) * static_cast<size_t>(frames));
        }
    }
    return kResultOk;
}

tresult PLUGIN_API Processor::setState(IBStream* state)
{
    if (!state || !m_synth) {
        return kResultFalse;
    }
    // Read the whole stream; the Rust side validates the versioned envelope
    // and stages it transactionally (applied at the next process).
    std::vector<uint8> bytes;
    uint8 chunk[512];
    int32 read = 0;
    while (state->read(chunk, static_cast<int32>(sizeof(chunk)), &read) == kResultOk && read > 0) {
        bytes.insert(bytes.end(), chunk, chunk + read);
        if (read < static_cast<int32>(sizeof(chunk))) {
            break;
        }
    }
    if (bytes.empty()) {
        return kResultFalse;
    }
    return melo_synth_state_read(m_synth, bytes.data(), bytes.size()) == MELO_SYNTH_OK ? kResultOk
                                                                                       : kResultFalse;
}

tresult PLUGIN_API Processor::getState(IBStream* state)
{
    if (!state || !m_synth) {
        return kResultFalse;
    }
    size_t size = 0;
    if (melo_synth_state_write(m_synth, nullptr, 0, &size) != MELO_SYNTH_OK || size == 0) {
        return kResultFalse;
    }
    std::vector<uint8> bytes(size);
    size_t written = 0;
    if (melo_synth_state_write(m_synth, bytes.data(), bytes.size(), &written) != MELO_SYNTH_OK) {
        return kResultFalse;
    }
    int32 done = 0;
    return state->write(bytes.data(), static_cast<int32>(written), &done) == kResultOk
                   && done == static_cast<int32>(written)
               ? kResultOk
               : kResultFalse;
}

} // namespace vst3
} // namespace melo
