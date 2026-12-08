/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 * Reuses the SDK hosting path proven by melo_synth_vst3_host_check.cpp. */
#include "host.h"
#include "mts_master.h"
#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "pluginterfaces/vst/ivsteditcontroller.h"
#include "pluginterfaces/vst/ivstmidicontrollers.h"
#include "pluginterfaces/vst/ivstnoteexpression.h"
#include "pluginterfaces/vst/ivstprocesscontext.h"
#include "public.sdk/source/vst/hosting/eventlist.h"
#include "public.sdk/source/vst/hosting/hostclasses.h"
#include "public.sdk/source/vst/hosting/module.h"
#include "public.sdk/source/vst/hosting/parameterchanges.h"
#include "public.sdk/source/vst/hosting/plugprovider.h"
#include "public.sdk/source/vst/hosting/processdata.h"
#include "public.sdk/source/common/memorystream.h"
#include <algorithm>
#include <chrono>
#include <thread>
#if defined(__APPLE__)
#include <CoreFoundation/CoreFoundation.h>
#include <pthread.h>
#endif
#include <cmath>
#include <memory>
#include <mutex>
#include <stdexcept>
#include <string>
#include <vector>
using namespace Steinberg;
using namespace Steinberg::Vst;
namespace {
thread_local std::string error;
HostApplication application;
std::once_flag contextOnce;
void require(bool value,const char* message){if(!value)throw std::runtime_error(message);}
struct Host {
    VST3::Hosting::Module::Ptr module;
    IPtr<PlugProvider> provider;
    IPtr<IComponent> component;
    IPtr<IAudioProcessor> processor;
    IPtr<IEditController> controller;
    HostProcessData data;
    EventList events{4096};
    ParameterChanges parameters;
    ProcessContext context{};
    std::string name,version;
    std::vector<ParamID> midi; /* [channel][controller], filled at open */
    int32 block=0;
    int64 position=0;
    bool active=false;
    ~Host(){if(processor && active)processor->setProcessing(false);if(component && active)component->setActive(false);data.unprepare();}
};
constexpr int32 midiChannels=16,midiControllers=130;
Host& host(void* handle){require(handle!=nullptr,"Host is closed");return *static_cast<Host*>(handle);}
}
extern "C" {
const char* melo_host_error(){return error.c_str();}
void* melo_host_open(const char* path,double rate,int32_t block){
    try {
        error.clear();require(path && *path && std::isfinite(rate) && rate>=8000 && rate<=384000 && block>=1 && block<=8192,"Invalid host configuration");
        std::call_once(contextOnce,[]{PluginContextFactory::instance().setPluginContext(&application);});
        auto h=std::make_unique<Host>();std::string detail;
        h->module=VST3::Hosting::Module::create(path,detail);if(!h->module)throw std::runtime_error(detail);
        auto factory=h->module->getFactory();
        for(const auto& info:factory.classInfos())if(info.category()==kVstAudioEffectClass){h->provider=owned(new PlugProvider(factory,info,true));h->name=info.name();h->version=info.version();break;}
        require(h->provider && h->provider->initialize(),"Plug-in initialization failed");
        h->component=h->provider->getComponentPtr();h->controller=h->provider->getControllerPtr();h->processor=FUnknownPtr<IAudioProcessor>(h->component);
        require(h->component && h->processor,"Plug-in has no audio processor");
        require(h->component->getBusCount(kAudio,kOutput)>0,"Plug-in has no audio output");
        ProcessSetup setup{};setup.processMode=kOffline;setup.symbolicSampleSize=kSample32;setup.maxSamplesPerBlock=block;setup.sampleRate=rate;
        require(h->processor->canProcessSampleSize(kSample32)==kResultOk,"Plug-in cannot process 32-bit audio");
        require(h->processor->setupProcessing(setup)==kResultOk,"Plug-in rejected audio configuration");
        for(int32 i=0;i<h->component->getBusCount(kAudio,kOutput);++i)require(h->component->activateBus(kAudio,kOutput,i,i==0)==kResultOk,"Output activation failed");
        for(int32 i=0;i<h->component->getBusCount(kAudio,kInput);++i)h->component->activateBus(kAudio,kInput,i,true);
        for(int32 i=0;i<h->component->getBusCount(kEvent,kInput);++i)h->component->activateBus(kEvent,kInput,i,i==0);
        require(h->component->setActive(true)==kResultOk,"Plug-in activation failed");h->active=true;
        h->processor->setProcessing(true);h->block=block;
        h->data.prepare(*h->component,block,kSample32);
        require(h->data.numOutputs>0 && h->data.outputs[0].numChannels>0,"Plug-in output is empty");
        h->parameters.setMaxParameters(h->controller ? h->controller->getParameterCount() : 0);
        // Asked once here so that rendering never calls into the controller for a mapping.
        h->midi.assign(midiChannels*midiControllers,kNoParamId);
        if(auto mapping=FUnknownPtr<IMidiMapping>(h->controller)){
            for(int32 channel=0;channel<midiChannels;++channel)for(int32 number=0;number<midiControllers;++number){
                ParamID id=kNoParamId;
                if(mapping->getMidiControllerAssignment(0,static_cast<int16>(channel),static_cast<CtrlNumber>(number),id)==kResultTrue)h->midi[channel*midiControllers+number]=id;
            }
        }
        h->context.sampleRate=rate;h->context.state=ProcessContext::kPlaying;
        h->data.processContext=&h->context;h->data.inputEvents=&h->events;h->data.inputParameterChanges=&h->parameters;h->data.processMode=kOffline;
        return h.release();
    }catch(const std::exception& e){error=e.what();return nullptr;}
}
int32_t melo_host_parameter_count(void* handle){try {auto& h=host(handle);return h.controller?h.controller->getParameterCount():0;}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_input_channels(void* handle){try {auto& h=host(handle);return h.data.numInputs>0?h.data.inputs[0].numChannels:0;}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_parameter(void* handle,int32_t index,MeloHostParameter* out){try {
    auto& h=host(handle);require(out && h.controller,"No parameter controller");ParameterInfo info{};
    require(h.controller->getParameterInfo(index,info)==kResultOk,"Unknown parameter");
    *out={};out->id=info.id;out->steps=info.stepCount;out->flags=info.flags;
    std::copy_n(info.title,127,out->title);std::copy_n(info.units,127,out->units);
    out->value=h.controller->getParamNormalized(info.id);out->default_value=info.defaultNormalizedValue;
    require(std::isfinite(out->value) && out->value>=0 && out->value<=1,"Invalid parameter value");return 1;
}catch(const std::exception& e){error=e.what();return 0;}}
int32_t melo_host_restore(void* handle,const uint8_t* bytes,int32_t size){try {
    auto& h=host(handle);require(h.position==0 && bytes && size>=0 && size<=16*1024*1024,"Invalid or late plug-in state restoration");
    MemoryStream state(const_cast<uint8_t*>(bytes),size);
    h.processor->setProcessing(false);require(h.component->setActive(false)==kResultOk,"Cannot deactivate plug-in for restoration");h.active=false;
    require(h.component->setState(&state)==kResultOk,"Plug-in rejected saved state");
    if(h.controller){state.seek(0,IBStream::kIBSeekSet,nullptr);const auto result=h.controller->setComponentState(&state);require(result==kResultOk || result==kNotImplemented,"Controller rejected saved state");}
    require(h.component->setActive(true)==kResultOk,"Cannot reactivate restored plug-in");h.active=true;
    h.processor->setProcessing(true);return 1;
}catch(const std::exception& e){error=e.what();return 0;}}
int32_t melo_host_state(void* handle,uint8_t* bytes,int32_t capacity){try {auto& h=host(handle);MemoryStream state;require(capacity>=0 && h.component->getState(&state)==kResultOk,"Cannot read plug-in state");const auto size=state.getSize();require(size>=0 && size<=16*1024*1024,"Plug-in state exceeds bounds");if(bytes){require(capacity>=size,"Plug-in state buffer too small");std::copy_n(state.getData(),size,bytes);}return static_cast<int32_t>(size);}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_parameter_info(void* handle,int32_t index,uint32_t* id,int32_t* steps){try {auto& h=host(handle);require(id && steps && h.controller,"No parameter controller");ParameterInfo info{};require(h.controller->getParameterInfo(index,info)==kResultOk,"Unknown parameter");*id=info.id;*steps=info.stepCount;return 1;}catch(const std::exception& e){error=e.what();return 0;}}
int32_t melo_host_has_expression(void* handle,int32_t type){try {auto& h=host(handle);auto expression=FUnknownPtr<INoteExpressionController>(h.controller);if(!expression)return 0;for(int32 i=0;i<expression->getNoteExpressionCount(0,0);++i){NoteExpressionTypeInfo info{};if(expression->getNoteExpressionInfo(0,0,i,info)==kResultOk && info.typeId==static_cast<uint32>(type))return 1;}return 0;}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_note_dialects(void* handle){try {host(handle);return 1;}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_identity(void* handle,char* name,int32_t nameCapacity,char* version,int32_t versionCapacity){try {
    auto& h=host(handle);require(name && version && nameCapacity>0 && versionCapacity>0,"Invalid identity buffer");
    require(h.name.size()<static_cast<size_t>(nameCapacity) && h.version.size()<static_cast<size_t>(versionCapacity),"Identity buffer too small");
    std::copy_n(h.name.c_str(),h.name.size()+1,name);std::copy_n(h.version.c_str(),h.version.size()+1,version);return 1;
}catch(const std::exception& e){error=e.what();return 0;}}
int32_t melo_host_midi_parameter(void* handle,int32_t channel,int32_t controller,uint32_t* id){try {
    auto& h=host(handle);require(id && channel>=0 && channel<midiChannels && controller>=0 && controller<midiControllers,"Invalid MIDI channel or controller");
    const auto mapped=h.midi[channel*midiControllers+controller];if(mapped==kNoParamId)return 0;*id=mapped;return 1;
}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_process(void* handle,int32_t frames,const MeloHostEvent* incoming,int32_t count,const float* sourceAudio,float* output){
    try {
        auto& h=host(handle);require(frames>=0 && frames<=h.block && count>=0 && count<=4096 && output && (count==0 || incoming),"Invalid render block");
        h.events.clear();h.parameters.clearQueue();
        for(int32 i=0;i<count;++i){
            const auto& source=incoming[i];require(((frames==0 && source.kind==4 && source.offset==0) || (source.offset>=0 && source.offset<frames)) && std::isfinite(source.value) && std::isfinite(source.tuning_cents),"Invalid timed event");
            require(source.value>=0 && source.value<=1,"Event value outside normalized range");
            if(source.kind==7){melo_mts::setKey(source);continue;}
            if(source.kind==5){
                require(source.channel>=0 && source.channel<midiChannels && source.pitch_or_type>=0 && source.pitch_or_type<midiControllers,"Invalid MIDI channel or controller");
                const auto id=h.midi[source.channel*midiControllers+source.pitch_or_type];
                if(id==kNoParamId)throw std::runtime_error("Plug-in maps no parameter to MIDI controller "+std::to_string(source.pitch_or_type)+" on channel "+std::to_string(source.channel));
                int32 index=0;auto* queue=h.parameters.addParameterData(id,index);require(queue,"Parameter queue full");require(queue->addPoint(source.offset,source.value,index)==kResultOk,"Parameter point rejected");continue;
            }
            if(source.kind==4){int32 index=0;auto* queue=h.parameters.addParameterData(static_cast<uint32>(source.pitch_or_type),index);require(queue,"Parameter queue full");require(queue->addPoint(source.offset,source.value,index)==kResultOk,"Parameter point rejected");if(h.controller)h.controller->setParamNormalized(static_cast<uint32>(source.pitch_or_type),source.value);continue;}
            Event event{};event.sampleOffset=source.offset;event.busIndex=0;
            if(source.kind==1 || source.kind==2){
                require(source.pitch_or_type>=0 && source.pitch_or_type<=127 && source.note_id>=0 && source.channel>=0 && source.channel<midiChannels,"Invalid note projection");
                if(source.kind==1){event.type=Event::kNoteOnEvent;event.noteOn.channel=static_cast<int16>(source.channel);event.noteOn.noteId=source.note_id;event.noteOn.pitch=static_cast<int16>(source.pitch_or_type);event.noteOn.velocity=static_cast<float>(source.value);event.noteOn.tuning=static_cast<float>(source.tuning_cents);}
                else {event.type=Event::kNoteOffEvent;event.noteOff.channel=static_cast<int16>(source.channel);event.noteOff.noteId=source.note_id;event.noteOff.pitch=static_cast<int16>(source.pitch_or_type);}
            }else if(source.kind==3){event.type=Event::kNoteExpressionValueEvent;event.noteExpressionValue.noteId=source.note_id;event.noteExpressionValue.typeId=static_cast<uint32>(source.pitch_or_type);event.noteExpressionValue.value=source.value;}
            else if(source.kind==6)throw std::runtime_error("VST3 carries no MIDI bytes; write MIDI controllers (kind 5)");
            else throw std::runtime_error("Unknown host event kind");
            require(h.events.addEvent(event)==kResultOk,"Event queue full");
        }
        for(int32 bus=0;bus<h.data.numInputs;++bus){auto& input=h.data.inputs[bus];input.silenceFlags=~uint64(0);for(int32 channel=0;channel<input.numChannels;++channel)std::fill_n(input.channelBuffers32[channel],frames,0.f);}
        if(sourceAudio){
            require(h.data.numInputs>0 && h.data.inputs[0].numChannels>=1 && h.data.inputs[0].numChannels<=2,"Effect requires a mono or stereo main input");
            auto& input=h.data.inputs[0];input.silenceFlags=0;
            for(int32 i=0;i<frames;++i){const float left=sourceAudio[2*i],right=sourceAudio[2*i+1];require(std::isfinite(left) && std::isfinite(right),"Non-finite effect input");
                input.channelBuffers32[0][i]=input.numChannels==1?left*0.5f+right*0.5f:left;if(input.numChannels==2)input.channelBuffers32[1][i]=right;}
        }
        for(int32 bus=0;bus<h.data.numOutputs;++bus){auto& out=h.data.outputs[bus];out.silenceFlags=0;for(int32 channel=0;channel<out.numChannels;++channel)std::fill_n(out.channelBuffers32[channel],frames,0.f);}
        h.context.projectTimeSamples=h.position;h.context.continousTimeSamples=h.position;h.context.state|=ProcessContext::kContTimeValid;
        h.data.numSamples=frames;require(h.processor->process(h.data)==kResultOk,"Plug-in process failed");
        auto& bus=h.data.outputs[0];const float* left=bus.channelBuffers32[0];const float* right=bus.channelBuffers32[bus.numChannels>1?1:0];
        for(int32 i=0;i<frames;++i){if(!(std::isfinite(left[i]) && std::isfinite(right[i])))throw std::runtime_error("Plug-in produced non-finite audio at frame "+std::to_string(h.position+i));output[2*i]=left[i];output[2*i+1]=right[i];}
        h.position+=frames;return 1;
    }catch(const std::exception& e){error=e.what();return 0;}
}
int32_t melo_host_latency(void* handle){try{return static_cast<int32_t>(host(handle).processor->getLatencySamples());}catch(const std::exception& e){error=e.what();return -1;}}
void melo_host_idle(int32_t milliseconds){
    if(milliseconds<1 || milliseconds>10000)return;
#if defined(__APPLE__)
    if(pthread_main_np()){CFRunLoopRunInMode(kCFRunLoopDefaultMode,milliseconds/1000.0,false);return;}
#endif
    std::this_thread::sleep_for(std::chrono::milliseconds(milliseconds));
}
int32_t melo_host_mts_master_available(){return melo_mts::available()?1:0;}
int32_t melo_host_mts_master_register(int32_t channels){try{error.clear();melo_mts::registerMaster(channels);return 1;}catch(const std::exception& e){error=e.what();return 0;}}
void melo_host_mts_master_deregister(){melo_mts::deregisterMaster();}
void melo_host_close(void* handle){delete static_cast<Host*>(handle);}
}
