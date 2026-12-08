// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
// VST3 transport only. Voice processing and semantic dispatch live in Rust.
#include "public.sdk/source/vst/vstaudioeffect.h"
#include "public.sdk/source/vst/vsteditcontroller.h"
#include "public.sdk/source/vst/vstparameters.h"
#include "public.sdk/source/main/pluginfactory.h"
#include "pluginterfaces/vst/ivstnoteexpression.h"
#include "pluginterfaces/vst/ivstmidicontrollers.h"
#include "pluginterfaces/vst/ivstparameterchanges.h"
#include "pluginterfaces/vst/ivstevents.h"
#include "base/source/fstreamer.h"
#include "pluginterfaces/base/ustring.h"
#include "names.h"
#include <array>
#include <atomic>
#include <algorithm>
#include <cmath>
#include <cstring>
using namespace Steinberg;using namespace Steinberg::Vst;
extern "C" {void* singer_new(double);void singer_free(void*);void singer_reset(void*);void singer_on(void*,int,int,double,float);void singer_off(void*,int,int);void singer_identity(void*,int,double);void singer_sustain(void*,bool);void singer_fallback(void*,int);float singer_next(void*);int singer_class_min();int singer_class_span();int singer_default_class();}
// The note-class parameter runs over the singer's classes, which the Rust side reads from the Kernel.
static int classOf(double normalized){return singer_class_min()+int(std::lround(normalized*singer_class_span()));}
static double normalizedOf(int g){return double(g-singer_class_min())/singer_class_span();}
static const FUID PROCESSOR(0x73B4CF12,0xA2EC4701,0xB5682CC0,0xEB7A9C34);
static const FUID CONTROLLER(0x741D0BE3,0x03A04FD1,0xAF3D9A16,0x5D9E6508);
constexpr ParamID VOLUME=1,FALLBACK=2,SUSTAIN=64;
class Controller:public EditControllerEx1,public INoteExpressionController,public IMidiMapping {
 public:
 static FUnknown* create(void*){return static_cast<IEditController*>(new Controller);}
 tresult PLUGIN_API initialize(FUnknown* c) override {
  auto r=EditControllerEx1::initialize(c);if(r!=kResultOk)return r;
  parameters.addParameter(STR16("Volume"),nullptr,0,.8,ParameterInfo::kCanAutomate,VOLUME);
  auto* p=new StringListParameter(STR16("Fallback syllable (no Score identity)"),FALLBACK,nullptr,ParameterInfo::kCanAutomate);
  for(auto name:NAMES)p->appendString(name);p->setNormalized(normalizedOf(singer_default_class()));parameters.addParameter(p);
  parameters.addParameter(STR16("Sustain pedal"),nullptr,1,0,ParameterInfo::kCanAutomate,SUSTAIN);return kResultOk;
 }
 tresult PLUGIN_API setComponentState(IBStream* state) override {IBStreamer s(state,kLittleEndian);double volume,syllable;if(!s.readDouble(volume)||!s.readDouble(syllable))return kResultFalse;setParamNormalized(VOLUME,volume);setParamNormalized(FALLBACK,syllable);return kResultOk;}
 tresult PLUGIN_API getMidiControllerAssignment(int32 bus,int16 channel,CtrlNumber cc,ParamID& id) override {if(bus==0&&channel==0&&cc==kCtrlSustainOnOff){id=SUSTAIN;return kResultTrue;}return kResultFalse;}
 int32 PLUGIN_API getNoteExpressionCount(int32 bus,int16 channel) override{return bus==0&&channel==0?2:0;}
 tresult PLUGIN_API getNoteExpressionInfo(int32 bus,int16 channel,int32 index,NoteExpressionTypeInfo& info) override {
  if(bus!=0||channel!=0||index<0||index>1)return kResultFalse;
  info={};info.typeId=100000+index;info.unitId=-1;
  UString(info.title,128).fromAscii(index?"melo.note.nGen":"melo.note.nPer");
  UString(info.shortTitle,128).fromAscii(index?"nGen":"nPer");
  info.valueDesc.minimum=0;info.valueDesc.maximum=1;info.valueDesc.stepCount=index?singer_class_span():127;
  info.valueDesc.defaultValue=index?.5:64.0/127.0;
  info.flags=NoteExpressionTypeInfo::kIsOneShot|NoteExpressionTypeInfo::kIsAbsolute;return kResultOk;
 }
 tresult PLUGIN_API getNoteExpressionStringByValue(int32 b,int16 c,NoteExpressionTypeID id,NoteExpressionValue val,String128 out) override {if(b||c||(id!=100000&&id!=100001)||!std::isfinite(val))return kResultFalse;UString(out,128).printInt(id==100001?classOf(val):-64+std::lround(val*127));return kResultOk;}
 tresult PLUGIN_API getNoteExpressionValueByString(int32 b,int16 c,NoteExpressionTypeID id,const TChar* text,NoteExpressionValue& val) override {if(b||c||(id!=100000&&id!=100001))return kResultFalse;int64 n;if(!UString(const_cast<TChar*>(text),128).scanInt(n))return kResultFalse;val=id==100001?normalizedOf(int(n)):double(n+64)/127;return val>=0&&val<=1?kResultOk:kResultFalse;}
 OBJ_METHODS(Controller,EditControllerEx1)
 DEFINE_INTERFACES
 DEF_INTERFACE(INoteExpressionController)
 DEF_INTERFACE(IMidiMapping)
 END_DEFINE_INTERFACES(EditControllerEx1)
 REFCOUNT_METHODS(EditControllerEx1)
};
class Processor:public AudioEffect {
 void* engine=nullptr;std::atomic<double> volume{.8},syllable{normalizedOf(singer_default_class())};
 struct Change{int32 offset;ParamID id;double value;};std::array<Change,4096> changes{};
 public:
 Processor(){setControllerClass(CONTROLLER);}
 ~Processor()override{if(engine)singer_free(engine);}
 static FUnknown* create(void*){return static_cast<IAudioProcessor*>(new Processor);}
 tresult PLUGIN_API initialize(FUnknown* c)override{auto r=AudioEffect::initialize(c);if(r!=kResultOk)return r;addEventInput(STR16("Score notes"),1);addAudioOutput(STR16("Stereo voice"),SpeakerArr::kStereo);return kResultOk;}
 tresult PLUGIN_API canProcessSampleSize(int32 size)override{return size==kSample32?kResultTrue:kResultFalse;}
 tresult PLUGIN_API setBusArrangements(SpeakerArrangement*,int32 ni,SpeakerArrangement* out,int32 no)override{if(ni!=0||no!=1||out[0]!=SpeakerArr::kStereo)return kResultFalse;return kResultOk;}
 tresult PLUGIN_API setupProcessing(ProcessSetup& setup)override {if(engine){singer_free(engine);engine=nullptr;}engine=singer_new(setup.sampleRate);if(!engine)return kResultFalse;singer_fallback(engine,classOf(syllable));return AudioEffect::setupProcessing(setup);}
 tresult PLUGIN_API setActive(TBool state)override{if(engine)singer_reset(engine);return AudioEffect::setActive(state);}
 tresult PLUGIN_API setProcessing(TBool state)override{if(!state&&engine)singer_reset(engine);return kResultOk;}
 uint32 PLUGIN_API getTailSamples()override{return uint32(processSetup.sampleRate*.080);}
 tresult PLUGIN_API getState(IBStream* state)override{IBStreamer s(state,kLittleEndian);return s.writeDouble(volume)&&s.writeDouble(syllable)?kResultOk:kResultFalse;}
 tresult PLUGIN_API setState(IBStream* state)override{IBStreamer s(state,kLittleEndian);double v,g;if(!s.readDouble(v)||!s.readDouble(g)||!std::isfinite(v)||!std::isfinite(g)||v<0||v>1||g<0||g>1)return kResultFalse;volume=v;syllable=g;return kResultOk;}
 void param(ParamID id,double value){if(!std::isfinite(value))return;value=std::clamp(value,0.0,1.0);if(id==VOLUME)volume=value;else if(id==FALLBACK){syllable=value;singer_fallback(engine,classOf(value));}else if(id==SUSTAIN)singer_sustain(engine,value>=.5);}
 void event(Event& e){if(e.busIndex!=0)return;switch(e.type){case Event::kNoteOnEvent:if(e.noteOn.channel==0)singer_on(engine,e.noteOn.noteId,e.noteOn.pitch,e.noteOn.tuning,e.noteOn.velocity);break;case Event::kNoteOffEvent:if(e.noteOff.channel==0)singer_off(engine,e.noteOff.noteId,e.noteOff.pitch);break;case Event::kNoteExpressionValueEvent:if(e.noteExpressionValue.typeId==100001)singer_identity(engine,e.noteExpressionValue.noteId,e.noteExpressionValue.value);break;default:break;}}
 tresult PLUGIN_API process(ProcessData& data)override {
  if(data.symbolicSampleSize!=kSample32||!engine)return kResultFalse;
  singer_fallback(engine,classOf(syllable.load()));
  size_t count=0;if(data.inputParameterChanges)for(int32 q=0;q<data.inputParameterChanges->getParameterCount();++q){auto* queue=data.inputParameterChanges->getParameterData(q);if(!queue)continue;for(int32 p=0;p<queue->getPointCount();++p){int32 offset;double value;if(queue->getPoint(p,offset,value)==kResultOk&&count<changes.size())changes[count++]={offset,queue->getParameterId(),value};}}
  std::sort(changes.begin(),changes.begin()+count,[](const auto&a,const auto&b){return a.offset<b.offset;});
  size_t cp=0;int32 ep=0,ne=data.inputEvents?data.inputEvents->getEventCount():0;Event e{};bool have=ne>0&&data.inputEvents->getEvent(0,e)==kResultOk;
  if(data.numSamples==0){for(size_t i=0;i<count;++i)param(changes[i].id,changes[i].value);return kResultOk;}
  for(int32 i=0;i<data.numSamples;++i){while(cp<count&&changes[cp].offset<=i){param(changes[cp].id,changes[cp].value);++cp;}while(have&&e.sampleOffset<=i){event(e);have=++ep<ne&&data.inputEvents->getEvent(ep,e)==kResultOk;}
   float x=singer_next(engine)*float(volume);
   if(data.numOutputs>0&&data.outputs[0].channelBuffers32)for(int c=0;c<data.outputs[0].numChannels;++c)if(data.outputs[0].channelBuffers32[c])data.outputs[0].channelBuffers32[c][i]=x;
  }
  if(data.numOutputs>0)data.outputs[0].silenceFlags=0;return kResultOk;
 }
};
BEGIN_FACTORY_DEF("MeloPresto","https://melopresto.org","")
DEF_CLASS2(INLINE_UID_FROM_FUID(PROCESSOR),PClassInfo::kManyInstances,kVstAudioEffectClass,"MeloSinger",Vst::kDistributable,Vst::PlugType::kInstrumentSynth,"0.3.1",kVstVersionString,Processor::create)
DEF_CLASS2(INLINE_UID_FROM_FUID(CONTROLLER),PClassInfo::kManyInstances,kVstComponentControllerClass,"MeloSinger Controller",0,"","0.3.1",kVstVersionString,Controller::create)
END_FACTORY
