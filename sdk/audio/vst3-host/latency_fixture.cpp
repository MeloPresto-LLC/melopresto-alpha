/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 * Acceptance fixture: exactly 17 frames of declared processing latency. */
#include "public.sdk/source/vst/vstaudioeffect.h"
#include "public.sdk/source/vst/vsteditcontroller.h"
#include "pluginterfaces/base/ibstream.h"
#include "public.sdk/source/main/pluginfactory.h"
#include <array>
using namespace Steinberg;
using namespace Steinberg::Vst;
static const FUID controllerId(0xB11E2C34,0xF29E4321,0xAD3A04BC,0x821EC387);
class FixtureController final:public EditController {
public:static FUnknown* create(void*){return static_cast<IEditController*>(new FixtureController);}
};
class LatencyFixture final:public AudioEffect {
    std::array<std::array<float,17>,2> delay{};
    int cursor=0;
public:
    LatencyFixture(){setControllerClass(controllerId);}
    static FUnknown* create(void*){return static_cast<IAudioProcessor*>(new LatencyFixture);}
    tresult PLUGIN_API initialize(FUnknown* context) override {
        const auto result=AudioEffect::initialize(context);
        if(result==kResultOk){addAudioInput(STR("Input"),SpeakerArr::kStereo);addAudioOutput(STR("Output"),SpeakerArr::kStereo);}return result;
    }
    tresult PLUGIN_API canProcessSampleSize(int32 size) override{return size==kSample32?kResultOk:kResultFalse;}
    uint32 PLUGIN_API getLatencySamples() override{return 17;}
    tresult PLUGIN_API getState(IBStream* stream) override{int32 value=1;return stream?stream->write(&value,sizeof(value),nullptr):kInvalidArgument;}
    tresult PLUGIN_API setState(IBStream* stream) override{int32 value=0;return stream && stream->read(&value,sizeof(value),nullptr)==kResultOk && value==1?kResultOk:kInvalidArgument;}
    tresult PLUGIN_API setActive(TBool active) override{delay={};cursor=0;return AudioEffect::setActive(active);}
    tresult PLUGIN_API process(ProcessData& data) override {
        if(data.numSamples==0)return kResultOk;
        if(data.numInputs<1 || data.numOutputs<1 || data.inputs[0].numChannels<1 || data.inputs[0].numChannels>2 || data.outputs[0].numChannels!=data.inputs[0].numChannels)return kResultFalse;
        for(int i=0;i<data.numSamples;++i){for(int c=0;c<data.inputs[0].numChannels;++c){const auto input=data.inputs[0].channelBuffers32[c][i];data.outputs[0].channelBuffers32[c][i]=delay[c][cursor];delay[c][cursor]=input;}cursor=(cursor+1)%17;}
        data.outputs[0].silenceFlags=0;return kResultOk;
    }
};
BEGIN_FACTORY_DEF("MeloPresto","https://github.com/JimPlamondon/melopresto","")
DEF_CLASS2(INLINE_UID(0xF4A8BE1D,0xA7354D20,0xBD71B2C1,0xD30945A6),PClassInfo::kManyInstances,kVstAudioEffectClass,"MeloPresto latency fixture",0,"Fx","1.0.0",kVstVersionString,LatencyFixture::create)
DEF_CLASS2(INLINE_UID_FROM_FUID(controllerId),PClassInfo::kManyInstances,kVstComponentControllerClass,"MeloPresto latency fixture controller",0,"","1.0.0",kVstVersionString,FixtureController::create)
END_FACTORY
