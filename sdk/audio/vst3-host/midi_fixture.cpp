/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 * Acceptance fixture: an instrument that maps MIDI pitch bend and controller
 * 74 to one parameter per channel (IMidiMapping) and writes what it received
 * into its output. While a note is held, the left sample is the pitch-bend
 * parameter of that note's channel and the right sample is (channel + 1) / 32. */
#include "public.sdk/source/vst/vstaudioeffect.h"
#include "public.sdk/source/vst/vsteditcontroller.h"
#include "pluginterfaces/vst/ivstevents.h"
#include "pluginterfaces/vst/ivstmidicontrollers.h"
#include "pluginterfaces/vst/ivstparameterchanges.h"
#include "public.sdk/source/main/pluginfactory.h"
#include <array>
using namespace Steinberg;
using namespace Steinberg::Vst;
static const FUID controllerId(0x5D0E7A11,0x3C0B4F6E,0x9A2D71C4,0x0E55B3A9);
static const ParamID bendBase=2000,timbreBase=3000;
class MidiFixtureController final:public EditController,public IMidiMapping {
public:
    static FUnknown* create(void*){return static_cast<IEditController*>(new MidiFixtureController);}
    tresult PLUGIN_API initialize(FUnknown* context) override {
        const auto result=EditController::initialize(context);
        if(result==kResultOk)for(int32 channel=0;channel<16;++channel){
            parameters.addParameter(STR16("Bend"),nullptr,0,0.5,ParameterInfo::kCanAutomate,bendBase+channel);
            parameters.addParameter(STR16("Timbre"),nullptr,0,0,ParameterInfo::kCanAutomate,timbreBase+channel);
        }
        return result;
    }
    tresult PLUGIN_API getMidiControllerAssignment(int32 bus,int16 channel,CtrlNumber controller,ParamID& id) override {
        if(bus!=0 || channel<0 || channel>15)return kResultFalse;
        if(controller==kPitchBend){id=bendBase+channel;return kResultTrue;}
        if(controller==74){id=timbreBase+channel;return kResultTrue;}
        return kResultFalse;
    }
    OBJ_METHODS(MidiFixtureController,EditController)
    DEFINE_INTERFACES
        DEF_INTERFACE(IMidiMapping)
    END_DEFINE_INTERFACES(EditController)
    REFCOUNT_METHODS(EditController)
};
class MidiFixture final:public AudioEffect {
    std::array<double,16> bend{};
    int channel=-1;
public:
    MidiFixture(){setControllerClass(controllerId);bend.fill(0.5);}
    static FUnknown* create(void*){return static_cast<IAudioProcessor*>(new MidiFixture);}
    tresult PLUGIN_API initialize(FUnknown* context) override {
        const auto result=AudioEffect::initialize(context);
        if(result==kResultOk){addEventInput(STR16("Notes"),16);addAudioOutput(STR16("Output"),SpeakerArr::kStereo);}return result;
    }
    tresult PLUGIN_API canProcessSampleSize(int32 size) override{return size==kSample32?kResultOk:kResultFalse;}
    tresult PLUGIN_API process(ProcessData& data) override {
        struct Point{int32 offset;int32 channel;double value;};
        std::array<Point,256> points{};int32 count=0;
        if(data.inputParameterChanges)for(int32 q=0;q<data.inputParameterChanges->getParameterCount();++q){
            auto* queue=data.inputParameterChanges->getParameterData(q);if(!queue)continue;
            const auto id=queue->getParameterId();if(id<bendBase || id>=bendBase+16)continue;
            for(int32 p=0;p<queue->getPointCount() && count<256;++p){int32 offset=0;ParamValue value=0;if(queue->getPoint(p,offset,value)==kResultOk)points[count++]={offset,static_cast<int32>(id-bendBase),value};}
        }
        if(data.numSamples==0){for(int32 p=0;p<count;++p)bend[points[p].channel]=points[p].value;return kResultOk;}
        // A host may process with the output bus off; the events still count.
        const bool audible=data.numOutputs>0 && data.outputs[0].numChannels==2 && data.outputs[0].channelBuffers32 && data.outputs[0].channelBuffers32[0] && data.outputs[0].channelBuffers32[1];
        const int32 events=data.inputEvents?data.inputEvents->getEventCount():0;
        for(int32 i=0;i<data.numSamples;++i){
            for(int32 p=0;p<count;++p)if(points[p].offset==i)bend[points[p].channel]=points[p].value;
            for(int32 e=0;e<events;++e){Event event{};if(data.inputEvents->getEvent(e,event)!=kResultOk || event.sampleOffset!=i)continue;
                if(event.type==Event::kNoteOnEvent)channel=event.noteOn.channel;else if(event.type==Event::kNoteOffEvent && event.noteOff.channel==channel)channel=-1;}
            if(!audible)continue;
            data.outputs[0].channelBuffers32[0][i]=channel>=0?static_cast<float>(bend[channel]):0.f;
            data.outputs[0].channelBuffers32[1][i]=channel>=0?(channel+1)/32.f:0.f;
        }
        if(audible)data.outputs[0].silenceFlags=0;
        return kResultOk;
    }
};
BEGIN_FACTORY_DEF("MeloPresto","https://github.com/JimPlamondon/melopresto","")
DEF_CLASS2(INLINE_UID(0x2B6F0C8E,0x74A14D93,0x8E1F5A60,0xC7D2914B),PClassInfo::kManyInstances,kVstAudioEffectClass,"MeloPresto MIDI fixture",0,"Instrument|Synth","1.2.3",kVstVersionString,MidiFixture::create)
DEF_CLASS2(INLINE_UID_FROM_FUID(controllerId),PClassInfo::kManyInstances,kVstComponentControllerClass,"MeloPresto MIDI fixture controller",0,"","1.2.3",kVstVersionString,MidiFixtureController::create)
END_FACTORY
