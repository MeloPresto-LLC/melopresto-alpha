// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
// Isolated harness: replay timestamped MIDI 1.0 capture bytes into an unmodified VST3.
#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "pluginterfaces/vst/ivsteditcontroller.h"
#include "pluginterfaces/vst/ivstevents.h"
#include "pluginterfaces/vst/ivstmidicontrollers.h"
#include "pluginterfaces/vst/ivstprocesscontext.h"
#include "public.sdk/source/vst/hosting/eventlist.h"
#include "public.sdk/source/vst/hosting/hostclasses.h"
#include "public.sdk/source/vst/hosting/module.h"
#include "public.sdk/source/vst/hosting/parameterchanges.h"
#include "public.sdk/source/vst/hosting/plugprovider.h"
#include "public.sdk/source/vst/hosting/processdata.h"
#include "public.sdk/source/vst/utility/stringconvert.h"
#include "public.sdk/source/vst/vstpresetfile.h"
#include <CoreFoundation/CoreFoundation.h>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <deque>
#include <fstream>
#include <map>
#include <sstream>
#include <string>
#include <vector>
#include <set>
#include "input_receipts.h"

using namespace Steinberg;
using namespace Steinberg::Vst;

namespace {
constexpr double kRate = 48000.0;
constexpr int32 kBlock = 512;
struct Plugin {
    VST3::Hosting::Module::Ptr module;
    IPtr<PlugProvider> provider;
    IPtr<IComponent> component;
    IPtr<IAudioProcessor> processor;
    IPtr<IEditController> controller;
    VST3::Hosting::ClassInfo info;
};
struct RawMessage { double at; std::vector<uint8_t> bytes; };
struct Scheduled { int32 frame; Event event{}; std::vector<uint8_t> payload; std::vector<uint8_t> lattice; int controller = -1; int channel = -1; double value = 0.0; };
struct ParameterOverride { ParamID id; double normalized; };
struct Counts { size_t notes_on=0, notes_off=0, unmatched_note_on=0, unmatched_note_off=0, cc_mapped=0, cc_unmapped=0, sysex=0, ignored=0, adjusted_events=0, nonfinite_samples=0; int32 max_timing_adjustment_samples=0; };

struct AuditedEvents : EventList {
    InputReceipts receipts;
    int64_t frame=0;
    std::set<std::pair<int64_t,int32>> seen;
    AuditedEvents():EventList(512){}
    tresult PLUGIN_API getEvent(int32 index, Event& event) override {
        auto result=EventList::getEvent(index,event);
        if(result==kResultOk && seen.insert({frame,index}).second){
            if(event.type==Event::kDataEvent && event.data.type==DataEvent::kMidiSysEx)
                receipts.add({frame+event.sampleOffset,'S',-1,-1,-1,{event.data.bytes,event.data.bytes+event.data.size}});
            else if(event.type==Event::kNoteOnEvent)
                receipts.add({frame+event.sampleOffset,'N',event.noteOn.noteId,event.noteOn.channel,event.noteOn.pitch,{}});
            else if(event.type==Event::kNoteOffEvent)
                receipts.add({frame+event.sampleOffset,'F',event.noteOff.noteId,event.noteOff.channel,event.noteOff.pitch,{}});
        }
        return result;
    }
};

bool openPlugin(const std::string& path, int requested, Plugin& p) {
    std::string error;
    p.module = VST3::Hosting::Module::create(path, error);
    if (!p.module) { std::fprintf(stderr, "plugin load failed: %s\n", error.c_str()); return false; }
    auto factory = p.module->getFactory();
    int n = 0;
    for (const auto& ci : factory.classInfos()) {
        if (ci.category() != kVstAudioEffectClass) continue;
        if (n++ != requested) continue;
        p.info = ci;
        p.provider = owned(new PlugProvider(factory, ci, true));
        break;
    }
    if (!p.provider || !p.provider->initialize()) { std::fprintf(stderr, "plug provider initialize failed\n"); return false; }
    p.component = p.provider->getComponentPtr();
    p.controller = p.provider->getControllerPtr();
    p.processor = FUnknownPtr<IAudioProcessor>(p.component);
    return p.component && p.processor;
}

int dataSize(uint8_t status) {
    switch (status & 0xf0) { case 0xc0: case 0xd0: return 1; case 0x80: case 0x90: case 0xa0: case 0xb0: case 0xe0: return 2; default: return 0; }
}

std::vector<RawMessage> readCapture(const std::string& path, double lead, Counts& counts) {
    std::ifstream in(path);
    if (!in) throw std::runtime_error("cannot read capture file: " + path);
    std::vector<RawMessage> out;
    std::vector<std::pair<double, std::vector<uint8_t>>> raw;
    std::string line;
    uint8_t running = 0;
    double first = -1;
    while (std::getline(in, line)) {
        if (line.empty() || line[0] == '#') continue;
        std::istringstream row(line);
        double at; if (!(row >> at)) continue;
        if (first < 0) first = at;
        std::vector<uint8_t> bytes; std::string token;
        while (row >> token) bytes.push_back(static_cast<uint8_t>(std::stoul(token, nullptr, 16) & 0xff));
        for (size_t i = 0; i < bytes.size();) {
            uint8_t b = bytes[i];
            if (b >= 0xf8) { ++i; continue; }
            if (b == 0xf0) {
                size_t end = i; while (end < bytes.size() && bytes[end] != 0xf7) ++end;
                if (end < bytes.size()) ++end;
                std::vector<uint8_t> sx(bytes.begin()+i, bytes.begin()+end);
                raw.push_back({at, std::move(sx)}); ++counts.sysex; i=end; running=0; continue;
            }
            if (b & 0x80) { running=b; ++i; }
            else if (!running) { ++i; ++counts.ignored; continue; }
            const int n = dataSize(running);
            if (!n || i + n > bytes.size()) { ++counts.ignored; break; }
            std::vector<uint8_t> msg{running};
            for (int k=0; k<n; ++k) msg.push_back(bytes[i++]);
            raw.push_back({at, std::move(msg)});
        }
    }
    // usb_midi_capture writes nanoseconds; usb_midi_check's messages.txt uses seconds.
    const double scale = first > 1000000.0 ? 1e-9 : 1.0;
    out.reserve(raw.size());
    for (auto& event : raw) out.push_back({lead + (event.first-first)*scale, std::move(event.second)});
    std::stable_sort(out.begin(), out.end(), [](const auto& a, const auto& b){ return a.at < b.at; });
    return out;
}

std::vector<Scheduled> schedule(const std::vector<RawMessage>& messages, IMidiMapping* mapping, Counts& counts) {
    std::vector<Scheduled> out;
    std::map<std::pair<int,int>, std::deque<int32>> active;
    int32 nextId=1;
    for (const auto& m : messages) {
        if (m.bytes.empty()) continue;
        uint8_t s=m.bytes[0], kind=s&0xf0; int ch=s&0x0f;
        Scheduled e{}; e.frame=static_cast<int32>(std::llround(m.at*kRate));
        if (latticePayload(m.bytes)) {
            if(out.empty() || out.back().event.type!=Event::kNoteOnEvent || out.back().controller>=0 ||
               !out.back().lattice.empty() || m.bytes[14]!=0 ||
               m.bytes[15]!=out.back().event.noteOn.channel || m.bytes[16]!=out.back().event.noteOn.pitch ||
               e.frame!=out.back().frame) throw std::runtime_error("lattice metadata lacks its immediately preceding note-on");
            out.back().lattice=m.bytes;
            continue; // Co-timed metadata must not shift existing musical events.
        }
        if (s==0xf0) { e.event.type=Event::kDataEvent; e.payload=m.bytes; e.event.data={static_cast<uint32>(e.payload.size()), DataEvent::kMidiSysEx, e.payload.data()}; out.push_back(std::move(e)); continue; }
        if (kind==0x90 && m.bytes.size()==3 && m.bytes[2]) {
            const int key=m.bytes[1], vel=m.bytes[2]; const int32 id=nextId++;
            e.event.type=Event::kNoteOnEvent; e.event.noteOn.channel=ch; e.event.noteOn.pitch=key; e.event.noteOn.noteId=id;
            e.event.noteOn.tuning=0.f; e.event.noteOn.velocity=vel/127.f; e.event.noteOn.length=0;
            active[{ch,key}].push_back(id); ++counts.notes_on; out.push_back(e); continue;
        }
        if ((kind==0x80 || (kind==0x90 && m.bytes.size()==3 && !m.bytes[2])) && m.bytes.size()==3) {
            const int key=m.bytes[1]; auto& q=active[{ch,key}];
            e.event.type=Event::kNoteOffEvent; e.event.noteOff.channel=ch; e.event.noteOff.pitch=key;
            e.event.noteOff.velocity=(kind==0x80 ? m.bytes[2] : 0)/127.f; e.event.noteOff.tuning=0.f;
            e.event.noteOff.noteId=q.empty() ? -1 : q.front(); if (!q.empty()) q.pop_front(); else ++counts.unmatched_note_off;
            ++counts.notes_off; out.push_back(e); continue;
        }
        if (kind==0xa0 && m.bytes.size()==3) {
            e.event.type=Event::kPolyPressureEvent; e.event.polyPressure.channel=ch; e.event.polyPressure.pitch=m.bytes[1];
            e.event.polyPressure.pressure=m.bytes[2]/127.f; e.event.polyPressure.noteId=-1; out.push_back(e); continue;
        }
        int controller=-1; double value=0;
        if (kind==0xb0 && m.bytes.size()==3) { controller=m.bytes[1]; value=m.bytes[2]/127.0; }
        else if (kind==0xe0 && m.bytes.size()==3) { controller=kPitchBend; value=(m.bytes[1]+128.0*m.bytes[2])/16383.0; }
        else if (kind==0xc0 && m.bytes.size()==2) { controller=kCtrlProgramChange; value=m.bytes[1]/127.0; }
        else if (kind==0xd0 && m.bytes.size()==2) { controller=kAfterTouch; value=m.bytes[1]/127.0; }
        if (controller>=0 && mapping) {
            ParamID id=0;
            if (mapping->getMidiControllerAssignment(0, ch, controller, id)==kResultOk) {
                e.controller=controller; e.channel=ch; e.value=value; out.push_back(e); ++counts.cc_mapped;
            } else { ++counts.cc_unmapped; }
            continue;
        }
        ++counts.ignored;
    }
    std::stable_sort(out.begin(),out.end(),[](const auto& a,const auto& b){return a.frame<b.frame;});
    int32 previous=-1;
    for(auto& event:out){
        if(event.frame<=previous){
            const int32 original=event.frame;event.frame=previous+1;++counts.adjusted_events;
            counts.max_timing_adjustment_samples=std::max(counts.max_timing_adjustment_samples,event.frame-original);
        }
        previous=event.frame;
    }
    for (const auto& entry : active) counts.unmatched_note_on += entry.second.size();
    return out;
}

bool restorePreset(Plugin& p, const std::string& state) {
    if (state.empty()) return true;
    IPtr<IBStream> stream = owned(FileStream::open(state.c_str(), "rb"));
    if (!stream) { std::fprintf(stderr,"cannot open preset: %s\n",state.c_str()); return false; }
    const FUID classId = FUID::fromTUID(p.info.ID().data());
    if (!PresetFile::loadPreset(stream, classId, p.component, p.controller)) {
        std::fprintf(stderr,"preset load failed: %s\n",state.c_str()); return false;
    }
    return true;
}

bool render(Plugin& p, const std::vector<Scheduled>& events, double duration, const std::string& output, Counts& counts, const std::vector<ParameterOverride>& overrides) {
    ProcessSetup setup{}; setup.processMode=kOffline; setup.symbolicSampleSize=kSample32; setup.maxSamplesPerBlock=kBlock; setup.sampleRate=kRate;
    if (p.processor->setupProcessing(setup)!=kResultOk) return false;
    for (int i=0;i<p.component->getBusCount(kAudio,kOutput);++i) p.component->activateBus(kAudio,kOutput,i,i==0);
    for (int i=0;i<p.component->getBusCount(kAudio,kInput);++i) p.component->activateBus(kAudio,kInput,i,false);
    if (p.component->getBusCount(kEvent,kInput)>0) p.component->activateBus(kEvent,kInput,0,true);
    if (p.component->setActive(true)!=kResultOk) return false;
    if(p.processor->setProcessing(true)!=kResultOk){std::fprintf(stderr,"setProcessing(true) failed\n");return false;}
    HostProcessData data; data.prepare(*p.component,kBlock,kSample32);
    AuditedEvents ev; ParameterChanges changes; changes.setMaxParameters(256);
    ProcessContext ctx{}; ctx.sampleRate=kRate; ctx.tempo=120; ctx.timeSigNumerator=4; ctx.timeSigDenominator=4;
    ctx.state=ProcessContext::kPlaying|ProcessContext::kTempoValid|ProcessContext::kTimeSigValid;
    data.processContext=&ctx; data.inputEvents=&ev; data.inputParameterChanges=&changes; data.processMode=kOffline;
    FUnknownPtr<IMidiMapping> mapping(p.controller);
    const int32 frames=static_cast<int32>(std::ceil(duration*kRate)); std::vector<float> mono; mono.reserve(frames);
    size_t cursor=0; bool ok=true; bool overridesSent=false;
    for (int32 pos=0;pos<frames && ok;) {
        ev.clear(); ev.frame=pos; changes.clearQueue();
        if(pos==0&&!overridesSent){
            for(const auto& setting:overrides){int32 qi=0;auto* q=changes.addParameterData(setting.id,qi);if(!q){std::fprintf(stderr,"parameter override queue full\n");return false;}int32 pi=0;if(q->addPoint(0,setting.normalized,pi)!=kResultOk){std::fprintf(stderr,"parameter override queue rejected\n");return false;}}
            overridesSent=true;
        }
        if(cursor<events.size() && events[cursor].frame<pos){std::fprintf(stderr,"event scheduler moved behind render cursor\n");return false;}
        if(cursor<events.size() && events[cursor].frame==pos){
            const auto& src=events[cursor++]; const int32 offset=0;
            if(src.controller>=0 && mapping) {
                ParamID pid=0;
                if(mapping->getMidiControllerAssignment(0,src.channel,src.controller,pid)==kResultOk) {
                    int32 qi=0; if(auto* q=changes.addParameterData(pid,qi)){int32 pi=0;q->addPoint(offset,src.value,pi);}
                }
            } else { Event x=src.event; x.sampleOffset=offset; if(ev.addEvent(x)!=kResultOk)throw std::runtime_error("note input queue full");
                if(!src.lattice.empty()) { Event metadata{}; metadata.type=Event::kDataEvent; metadata.sampleOffset=offset;
                    metadata.data={static_cast<uint32>(src.lattice.size()),DataEvent::kMidiSysEx,src.lattice.data()}; if(ev.addEvent(metadata)!=kResultOk)throw std::runtime_error("metadata input queue full"); }
            }
        }
        int32 n=std::min(kBlock,frames-pos);
        if(cursor<events.size()){
            const int32 until=events[cursor].frame-pos;
            if(until<=0){std::fprintf(stderr,"non-increasing event schedule\n");return false;}
            n=std::min(n,until);
        }
        for(int b=0;b<data.numOutputs;++b) for(int c=0;c<data.outputs[b].numChannels;++c)
            if(data.outputs[b].channelBuffers32 && data.outputs[b].channelBuffers32[c]) std::fill_n(data.outputs[b].channelBuffers32[c],n,0.f);
        data.numSamples=n; ctx.projectTimeSamples=pos; ok=p.processor->process(data)==kResultOk;
        CFRunLoopRunInMode(kCFRunLoopDefaultMode,0,true);
        if(ok && data.numOutputs>0 && data.outputs[0].numChannels>0) {
            float* l=data.outputs[0].channelBuffers32[0]; float* r=data.outputs[0].numChannels>1?data.outputs[0].channelBuffers32[1]:l;
            for(int i=0;i<n;++i){if(!std::isfinite(l[i])||!std::isfinite(r[i])){++counts.nonfinite_samples;ok=false;break;}mono.push_back(.5f*(l[i]+r[i]));}
        } else if(ok) {std::fprintf(stderr,"plug-in returned no audio output channels\n");ok=false;}
        if(ok && data.outputs[0].channelBuffers32[0]==nullptr){std::fprintf(stderr,"plug-in returned a null audio buffer\n");ok=false;}
        pos+=n;
    }
    if(p.processor->setProcessing(false)!=kResultOk)std::fprintf(stderr,"setProcessing(false) failed\n");
    p.component->setActive(false); data.unprepare();
    std::ofstream f(output,std::ios::binary); f.write(reinterpret_cast<const char*>(mono.data()),mono.size()*sizeof(float));
    ev.receipts.write(output+".input-events.txt");
    return ok;
}
}

int main(int argc,char**argv){
    if(argc==3&&std::string(argv[1])=="--list-params"){
        HostApplication host;PluginContextFactory::instance().setPluginContext(&host);Plugin p;
        if(!openPlugin(argv[2],0,p)){PluginContextFactory::instance().setPluginContext(nullptr);return 1;}
        for(int32 i=0;i<p.controller->getParameterCount();++i){ParameterInfo info{};if(p.controller->getParameterInfo(i,info)==kResultOk)std::printf("%u\t%s\t%.9f\n",info.id,StringConvert::convert(info.title).c_str(),info.defaultNormalizedValue);}
        p.processor=nullptr;p.component=nullptr;p.controller=nullptr;p.provider=nullptr;p.module=nullptr;PluginContextFactory::instance().setPluginContext(nullptr);return 0;
    }
    if(argc<4){std::fprintf(stderr,"usage: vst3_capture_render <plugin.vst3> <capture.txt> <out.f32> [--class N] [--state preset.vstpreset] [--set-param ID=NORMALIZED] [--lead SEC] [--tail SEC]\nCapture format: one timestamp in seconds or nanoseconds followed by MIDI bytes in hex per line; running status is accepted.\n");return 2;}
    std::string plugin=argv[1],capture=argv[2],output=argv[3],state; int cls=0; double lead=.5,tail=2.0;
    std::vector<ParameterOverride> overrides;
    for(int i=4;i<argc;++i){std::string a=argv[i];if(a=="--class"&&i+1<argc)cls=std::stoi(argv[++i]);else if(a=="--state"&&i+1<argc)state=argv[++i];else if(a=="--lead"&&i+1<argc)lead=std::stod(argv[++i]);else if(a=="--tail"&&i+1<argc)tail=std::stod(argv[++i]);else if(a=="--set-param"&&i+1<argc){std::string spec=argv[++i];auto eq=spec.find('=');if(eq==std::string::npos){std::fprintf(stderr,"--set-param expects ID=NORMALIZED\n");return 2;}ParamID id=static_cast<ParamID>(std::stoul(spec.substr(0,eq)));double value=std::stod(spec.substr(eq+1));if(value<0||value>1){std::fprintf(stderr,"normalized parameter must be between 0 and 1\n");return 2;}overrides.push_back({id,value});}else{std::fprintf(stderr,"unknown or incomplete option: %s\n",a.c_str());return 2;}}
    try {
        Counts counts; auto messages=readCapture(capture,lead,counts); if(messages.empty()){std::fprintf(stderr,"capture contains no supported MIDI messages\n");return 2;}
        HostApplication host; PluginContextFactory::instance().setPluginContext(&host); Plugin p;
        if(!openPlugin(plugin,cls,p)||!restorePreset(p,state)){PluginContextFactory::instance().setPluginContext(nullptr);return 1;}
        for(const auto& setting:overrides){bool found=false;for(int32 idx=0;idx<p.controller->getParameterCount();++idx){ParameterInfo info{};if(p.controller->getParameterInfo(idx,info)==kResultOk&&info.id==setting.id){found=true;break;}}if(!found){std::fprintf(stderr,"plug-in exposes no parameter ID %u\n",setting.id);return 2;}if(p.controller->setParamNormalized(setting.id,setting.normalized)!=kResultOk){std::fprintf(stderr,"plug-in rejected parameter ID %u\n",setting.id);return 2;}}
        FUnknownPtr<IMidiMapping> mapping(p.controller); auto events=schedule(messages,mapping,counts);
        const double duration=std::max(lead,messages.back().at)+tail;
        const bool ok=render(p,events,duration,output,counts,overrides);
        std::fprintf(stderr,"plugin=%s vendor=%s frames=%.0f notes_on=%zu notes_off=%zu unmatched_note_on=%zu unmatched_note_off=%zu mapped_controllers=%zu unmapped_controllers=%zu sysex=%zu ignored=%zu adjusted_events=%zu max_adjust_samples=%d nonfinite_samples=%zu\n",p.info.name().c_str(),p.info.vendor().c_str(),duration*kRate,counts.notes_on,counts.notes_off,counts.unmatched_note_on,counts.unmatched_note_off,counts.cc_mapped,counts.cc_unmapped,counts.sysex,counts.ignored,counts.adjusted_events,counts.max_timing_adjustment_samples,counts.nonfinite_samples);
        std::ofstream meta(output+".json");
        meta << "{\n  \"plugin\": \"" << p.info.name() << "\",\n  \"plugin_version\": \"" << p.info.version()
             << "\",\n  \"capture\": \"" << capture << "\",\n  \"state\": \"" << state
             << "\",\n  \"sample_rate\": 48000,\n  \"frames\": " << static_cast<int64>(std::ceil(duration*kRate))
             << ",\n  \"notes_on\": " << counts.notes_on << ",\n  \"notes_off\": " << counts.notes_off
             << ",\n  \"unmatched_note_on\": " << counts.unmatched_note_on << ",\n  \"unmatched_note_off\": " << counts.unmatched_note_off
             << ",\n  \"mapped_controllers\": " << counts.cc_mapped << ",\n  \"unmapped_controllers\": " << counts.cc_unmapped
             << ",\n  \"sysex_messages\": " << counts.sysex << ",\n  \"ignored_messages\": " << counts.ignored
             << ",\n  \"adjusted_events\": " << counts.adjusted_events << ",\n  \"max_timing_adjustment_samples\": " << counts.max_timing_adjustment_samples
             << ",\n  \"nonfinite_samples\": " << counts.nonfinite_samples << ",\n  \"parameter_overrides\": [";
        for(size_t i=0;i<overrides.size();++i){if(i)meta<<",";meta<<"{\"id\":"<<overrides[i].id<<",\"normalized\":"<<overrides[i].normalized<<"}";}
        meta << "],\n  \"render_ok\": " << (ok?"true":"false") << "\n}\n";
        p.processor=nullptr;p.component=nullptr;p.controller=nullptr;p.provider=nullptr;p.module=nullptr;PluginContextFactory::instance().setPluginContext(nullptr);
        return ok?0:3;
    } catch(const std::exception&e){std::fprintf(stderr,"error: %s\n",e.what());return 2;}
}
