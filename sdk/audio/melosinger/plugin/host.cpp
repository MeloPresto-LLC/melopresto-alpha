// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
// Loads the actual bundle; input uses the event fields observed in Score.
#include "pluginterfaces/base/funknown.h"
#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "pluginterfaces/vst/ivsteditcontroller.h"
#include "pluginterfaces/vst/ivstevents.h"
#include "pluginterfaces/vst/ivstnoteexpression.h"
#include "pluginterfaces/vst/ivstmidicontrollers.h"
#include "public.sdk/source/common/memorystream.h"
#include "public.sdk/source/vst/hosting/eventlist.h"
#include "public.sdk/source/vst/hosting/hostclasses.h"
#include "public.sdk/source/vst/hosting/module.h"
#include "public.sdk/source/vst/hosting/parameterchanges.h"
#include "public.sdk/source/vst/hosting/plugprovider.h"
#include "public.sdk/source/vst/hosting/processdata.h"
#include "public.sdk/source/vst/utility/stringconvert.h"
#include <cmath>
#include <fstream>
#include <iostream>
#include <vector>
#include <algorithm>
#include <stdexcept>
using namespace Steinberg;using namespace Steinberg::Vst;
void check(bool value,const char* message){if(!value)throw std::runtime_error(message);}
struct Row{double time;std::string kind;int id,key;double value;};
int main(int argc,char** argv){try{
 check(argc==8,"bundle events output sample-rate block-size mode duration");
 HostApplication host;PluginContextFactory::instance().setPluginContext(&host);
 std::string error;auto module=VST3::Hosting::Module::create(argv[1],error);check(bool(module),error.c_str());
 IPtr<PlugProvider> provider;
 for(const auto& info:module->getFactory().classInfos())if(info.category()==kVstAudioEffectClass){provider=owned(new PlugProvider(module->getFactory(),info,true));break;}
 check(provider&&provider->initialize(),"initialize bundle");
 auto component=provider->getComponentPtr();auto controller=provider->getControllerPtr();FUnknownPtr<IAudioProcessor> processor(component);
 check(component&&controller&&processor,"processor and separate controller");
 FUnknownPtr<INoteExpressionController> nec(controller);check(nec&&nec->getNoteExpressionCount(0,0)==2,"identity capability discovery");
 for(int i=0;i<2;++i){NoteExpressionTypeInfo info{};check(nec->getNoteExpressionInfo(0,0,i,info)==kResultOk,"expression description");check(info.typeId==100000u+i&&info.valueDesc.stepCount==(i?34:127),"Score identity identifiers and discrete domains");check(std::lround(info.valueDesc.defaultValue*info.valueDesc.stepCount)==(i?17:64),"Score derives correct coordinate minimum");}
 FUnknownPtr<IMidiMapping> midi(controller);ParamID pid=0;check(midi&&midi->getMidiControllerAssignment(0,0,kCtrlSustainOnOff,pid)==kResultTrue&&pid==64,"MuseScore sustain mapping");
 MemoryStream state;check(component->getState(&state)==kResultOk,"state save");state.seek(0,IBStream::kIBSeekSet,nullptr);check(controller->setComponentState(&state)==kResultOk,"state to controller");state.seek(0,IBStream::kIBSeekSet,nullptr);check(component->setState(&state)==kResultOk,"state restore");
 double sr=std::stod(argv[4]),duration=std::stod(argv[7]);int block=std::stoi(argv[5]),mode=std::stoi(argv[6]);
 ProcessSetup setup{};setup.processMode=mode;setup.symbolicSampleSize=kSample32;setup.maxSamplesPerBlock=block;setup.sampleRate=sr;
 SpeakerArrangement output=SpeakerArr::kStereo;check(processor->setBusArrangements(nullptr,0,&output,1)==kResultOk,"stereo instrument");
 check(processor->setupProcessing(setup)==kResultOk,"setupProcessing");component->activateBus(kAudio,kOutput,0,true);component->activateBus(kEvent,kInput,0,true);
 check(component->setActive(true)==kResultOk,"activate");processor->setProcessing(true);
 std::vector<Row> rows;std::ifstream input(argv[2]);Row row;while(input>>row.time>>row.kind>>row.id>>row.key>>row.value)rows.push_back(row);
 check(!rows.empty(),"fixture events");std::stable_sort(rows.begin(),rows.end(),[](auto&a,auto&b){return a.time<b.time;});
 HostProcessData data;data.prepare(*component,block,kSample32);data.processMode=mode;
 EventList events(256);ParameterChanges changes;changes.setMaxParameters(8);data.inputEvents=&events;data.inputParameterChanges=&changes;
 std::ofstream out(argv[3],std::ios::binary);check(bool(out),"output file");float peak=0;double energy=0;size_t cursor=0;double gain=1,tuning=0;
 for(int pos=0,frames=int(std::lround(duration*sr));pos<frames;){int n=std::min(block,frames-pos);events.clear();changes.clearQueue();std::vector<std::pair<int,double>> gains;
  while(cursor<rows.size()&&std::lround(rows[cursor].time*sr)<pos+n){auto r=rows[cursor++];int offset=int(std::lround(r.time*sr))-pos;check(offset>=0,"ordered timestamp");
   if(r.kind=="gain"){gains.push_back({offset,r.value});continue;}
   if(r.kind=="param"){int32 index=0,point=0;auto* q=changes.addParameterData(r.id,index);q->addPoint(offset,r.value,point);continue;}
   // A "tuning" row gives the tuning, in cents, of the NoteOn rows after it.
   if(r.kind=="tuning"){tuning=r.value;continue;}
   Event e{};e.sampleOffset=offset;e.flags=Event::kIsLive;
   if(r.kind=="on"){e.type=Event::kNoteOnEvent;e.noteOn.noteId=r.id;e.noteOn.pitch=r.key;e.noteOn.velocity=r.value;e.noteOn.length=0;e.noteOn.tuning=float(tuning);}
   else if(r.kind=="off"){e.type=Event::kNoteOffEvent;e.noteOff.noteId=r.id;e.noteOff.pitch=r.key;}
   else {e.type=Event::kNoteExpressionValueEvent;e.noteExpressionValue.noteId=r.id;e.noteExpressionValue.typeId=r.kind=="ngen"?100001:100000;e.noteExpressionValue.value=r.value;}
   events.addEvent(e);
  }
  data.numSamples=n;check(processor->process(data)==kResultOk,"process block");size_t g=0;
  for(int i=0;i<n;++i){while(g<gains.size()&&gains[g].first<=i)gain=gains[g++].second;float x=data.outputs[0].channelBuffers32[0][i]*gain;check(std::isfinite(x),"finite audio");check(data.outputs[0].channelBuffers32[0][i]==data.outputs[0].channelBuffers32[1][i],"identical stereo voice channels");out.write(reinterpret_cast<char*>(&x),4);peak=std::max(peak,std::fabs(x));energy+=x*x;}
  pos+=n;
 }
 processor->setProcessing(false);component->setActive(false);
 // A stop/restart must not leave a held vowel sounding.
 component->setActive(true);processor->setProcessing(true);events.clear();changes.clearQueue();data.numSamples=block;check(processor->process(data)==kResultOk,"restart process");for(int i=0;i<block;++i)check(data.outputs[0].channelBuffers32[0][i]==0,"restart silence");processor->setProcessing(false);component->setActive(false);data.unprepare();
 std::cout<<"PASS bundle, capabilities, state, sample offsets, stereo, restart; peak="<<peak<<" energy="<<energy<<" rate="<<sr<<" block="<<block<<" mode="<<mode<<"\n";
 return 0;
 }catch(const std::exception& e){std::cerr<<"FAIL "<<e.what()<<"\n";return 1;}}
