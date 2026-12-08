/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 * The CLAP (CLever Audio Plug-in) host behind the interface of
 * ../vst3-host/host.h. Events are already projected by the musical Kernel;
 * this file only carries them. */
#include "../vst3-host/host.h"
#include "../vst3-host/mts_master.h"
#include <clap/clap.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstring>
#include <memory>
#include <mutex>
#include <stdexcept>
#include <string>
#include <thread>
#include <unordered_map>
#include <vector>
#include <dlfcn.h>
#if defined(__APPLE__)
#include <CoreFoundation/CoreFoundation.h>
#include <pthread.h>
#endif
namespace {
thread_local std::string error;
void require(bool value,const char* message){if(!value)throw std::runtime_error(message);}
struct Host;
std::mutex registryLock;
std::vector<Host*> registry;
struct HeldNote {int16_t key,channel;};
union Stored {clap_event_header header;clap_event_note note;clap_event_note_expression expression;clap_event_param_value parameter;clap_event_midi midi;};
struct Host {
    void* library=nullptr;
    const clap_plugin_entry* entry=nullptr;
    const clap_plugin* plugin=nullptr;
    clap_host self{};
    const clap_plugin_params* params=nullptr;
    const clap_plugin_state* state=nullptr;
    const clap_plugin_latency* latency=nullptr;
    std::string name,version;
    std::vector<clap_param_info> parameters;
    std::vector<std::vector<std::vector<float>>> inputStore,outputStore;
    std::vector<std::vector<float*>> inputPointers,outputPointers;
    std::vector<clap_audio_buffer> inputs,outputs;
    std::vector<Stored> events;
    std::unordered_map<int32_t,HeldNote> held;
    std::atomic<bool> wantsCallback{false};
    uint32_t dialects=0;
    int32_t block=0;
    int64_t position=0;
    bool active=false,processing=false;
    void serviceCallback(){if(plugin && wantsCallback.exchange(false))plugin->on_main_thread(plugin);}
    ~Host(){
        {std::lock_guard<std::mutex> guard(registryLock);registry.erase(std::remove(registry.begin(),registry.end(),this),registry.end());}
        if(plugin){if(processing)plugin->stop_processing(plugin);if(active)plugin->deactivate(plugin);plugin->destroy(plugin);}
        if(entry)entry->deinit();
    }
};
Host& host(void* handle){require(handle!=nullptr,"Host is closed");return *static_cast<Host*>(handle);}
// One thread drives a handle, so it is both the main and the audio thread.
bool always(const clap_host*){return true;}
const clap_host_thread_check threadCheck{always,always};
void nothing(const clap_host*){}
void rescanParams(const clap_host*,clap_param_rescan_flags){}
void clearParam(const clap_host*,clap_id,clap_param_clear_flags){}
const clap_host_params hostParams{rescanParams,clearParam,nothing};
const clap_host_state hostState{nothing};
const clap_host_latency hostLatency{nothing};
const void* extension(const clap_host*,const char* id){
    if(std::strcmp(id,CLAP_EXT_THREAD_CHECK)==0)return &threadCheck;
    if(std::strcmp(id,CLAP_EXT_PARAMS)==0)return &hostParams;
    if(std::strcmp(id,CLAP_EXT_STATE)==0)return &hostState;
    if(std::strcmp(id,CLAP_EXT_LATENCY)==0)return &hostLatency;
    return nullptr;
}
void requestCallback(const clap_host* self){static_cast<Host*>(self->host_data)->wantsCallback=true;}
// The bundle states its own executable; its file name need not match the bundle's.
std::string executableOf(const std::string& bundle){
#if defined(__APPLE__)
    std::string result;
    if(CFURLRef url=CFURLCreateFromFileSystemRepresentation(nullptr,reinterpret_cast<const UInt8*>(bundle.c_str()),static_cast<CFIndex>(bundle.size()),true)){
        if(CFBundleRef opened=CFBundleCreate(nullptr,url)){
            if(CFURLRef executable=CFBundleCopyExecutableURL(opened)){
                char path[4096];if(CFURLGetFileSystemRepresentation(executable,true,reinterpret_cast<UInt8*>(path),sizeof path))result=path;
                CFRelease(executable);
            }
            CFRelease(opened);
        }
        CFRelease(url);
    }
    require(!result.empty(),"CLAP bundle names no executable");return result;
#else
    return bundle;
#endif
}
void prepare(const clap_plugin* plugin,const clap_plugin_audio_ports* ports,bool isInput,int32_t block,std::vector<std::vector<std::vector<float>>>& store,std::vector<std::vector<float*>>& pointers,std::vector<clap_audio_buffer>& buffers){
    const uint32_t count=ports?ports->count(plugin,isInput):0;
    store.resize(count);pointers.resize(count);buffers.resize(count);
    for(uint32_t port=0;port<count;++port){
        clap_audio_port_info info{};require(ports->get(plugin,port,isInput,&info),"Unreadable CLAP audio port");
        require(info.channel_count<=64,"CLAP audio port exceeds bounds");
        store[port].assign(info.channel_count,std::vector<float>(static_cast<size_t>(block),0.f));pointers[port].resize(info.channel_count);
        for(uint32_t channel=0;channel<info.channel_count;++channel)pointers[port][channel]=store[port][channel].data();
        buffers[port]=clap_audio_buffer{};buffers[port].data32=pointers[port].data();buffers[port].channel_count=info.channel_count;
    }
}
const clap_param_info& parameter(Host& h,uint32_t id){
    const auto found=std::find_if(h.parameters.begin(),h.parameters.end(),[id](const clap_param_info& info){return info.id==id;});
    require(found!=h.parameters.end(),"Unknown parameter");return *found;
}
double normalized(const clap_param_info& info,double plain){return info.max_value>info.min_value?std::clamp((plain-info.min_value)/(info.max_value-info.min_value),0.0,1.0):0.0;}
struct EventList {const std::vector<Stored>* events;};
uint32_t eventCount(const clap_input_events* list){return static_cast<uint32_t>(static_cast<const EventList*>(list->ctx)->events->size());}
const clap_event_header* eventAt(const clap_input_events* list,uint32_t index){return &(*static_cast<const EventList*>(list->ctx)->events)[index].header;}
bool discard(const clap_output_events*,const clap_event_header*){return true;}
struct Memory {std::vector<uint8_t> bytes;size_t cursor=0;};
int64_t memoryWrite(const clap_ostream* stream,const void* data,uint64_t size){auto& memory=*static_cast<Memory*>(stream->ctx);if(memory.bytes.size()+size>16u*1024u*1024u)return -1;const auto* bytes=static_cast<const uint8_t*>(data);memory.bytes.insert(memory.bytes.end(),bytes,bytes+size);return static_cast<int64_t>(size);}
int64_t memoryRead(const clap_istream* stream,void* data,uint64_t size){auto& memory=*static_cast<Memory*>(stream->ctx);const size_t available=std::min<size_t>(size,memory.bytes.size()-memory.cursor);std::copy_n(memory.bytes.data()+memory.cursor,available,static_cast<uint8_t*>(data));memory.cursor+=available;return static_cast<int64_t>(available);}
// The CLAP events of one block from the interface's events; refuses what CLAP cannot carry.
void translate(Host& h,int32_t frames,const MeloHostEvent* incoming,int32_t count){
    h.events.clear();
    for(int32_t i=0;i<count;++i){
        const auto& source=incoming[i];
        require(((frames==0 && source.kind==4 && source.offset==0) || (source.offset>=0 && source.offset<frames)) && std::isfinite(source.value) && std::isfinite(source.tuning_cents),"Invalid timed event");
        require(i==0 || source.offset>=incoming[i-1].offset,"Events are not in time order");
        if(source.kind==7){melo_mts::setKey(source);continue;}
        Stored stored{};auto& header=stored.header;header.time=static_cast<uint32_t>(source.offset);header.space_id=CLAP_CORE_EVENT_SPACE_ID;header.flags=0;
        if(source.kind==1 || source.kind==2){
            require(source.pitch_or_type>=0 && source.pitch_or_type<=127 && source.note_id>=0 && source.channel>=0 && source.channel<16 && source.value>=0 && source.value<=1,"Invalid note projection");
            require((h.dialects&CLAP_NOTE_DIALECT_CLAP)!=0,"Plug-in takes notes only as MIDI bytes");
            header.size=sizeof(clap_event_note);header.type=source.kind==1?CLAP_EVENT_NOTE_ON:CLAP_EVENT_NOTE_OFF;
            stored.note.note_id=source.note_id;stored.note.port_index=0;stored.note.channel=static_cast<int16_t>(source.channel);stored.note.key=static_cast<int16_t>(source.pitch_or_type);stored.note.velocity=source.kind==1?source.value:0.0;
            if(source.kind==1)h.held[source.note_id]={stored.note.key,stored.note.channel};else h.held.erase(source.note_id);
        }else if(source.kind==3){
            require(source.pitch_or_type==2,"CLAP carries only the tuning note expression");
            const auto note=h.held.find(source.note_id);require(note!=h.held.end(),"Tuning expression for a note that is not held");
            require(std::abs(source.tuning_cents)<=12000.0,"Tuning expression outside CLAP's range");
            header.size=sizeof(clap_event_note_expression);header.type=CLAP_EVENT_NOTE_EXPRESSION;
            stored.expression.expression_id=CLAP_NOTE_EXPRESSION_TUNING;stored.expression.note_id=source.note_id;stored.expression.port_index=0;stored.expression.channel=note->second.channel;stored.expression.key=note->second.key;
            stored.expression.value=source.tuning_cents/100.0; // CLAP states tuning in 12-TET steps of 100 cents
        }else if(source.kind==4){
            require(source.value>=0 && source.value<=1,"Event value outside normalized range");
            const auto& info=parameter(h,static_cast<uint32_t>(source.pitch_or_type));
            header.size=sizeof(clap_event_param_value);header.type=CLAP_EVENT_PARAM_VALUE;
            stored.parameter.param_id=info.id;stored.parameter.cookie=info.cookie;stored.parameter.note_id=-1;stored.parameter.port_index=-1;stored.parameter.channel=-1;stored.parameter.key=-1;
            stored.parameter.value=info.min_value+source.value*(info.max_value-info.min_value);
        }else if(source.kind==6){
            require((h.dialects&(CLAP_NOTE_DIALECT_MIDI|CLAP_NOTE_DIALECT_MIDI_MPE))!=0,"Plug-in takes no MIDI bytes");
            const auto status=static_cast<uint8_t>(source.pitch_or_type&0xFF),first=static_cast<uint8_t>((source.pitch_or_type>>8)&0xFF),second=static_cast<uint8_t>((source.pitch_or_type>>16)&0xFF);
            require(status>=0x80 && status<0xF0 && first<128 && second<128 && (source.pitch_or_type>>24)==0,"Invalid MIDI bytes");
            header.size=sizeof(clap_event_midi);header.type=CLAP_EVENT_MIDI;stored.midi.port_index=0;stored.midi.data[0]=status;stored.midi.data[1]=first;stored.midi.data[2]=second;
        }else if(source.kind==5)throw std::runtime_error("CLAP maps no parameter to a MIDI controller; send MIDI bytes");
        else throw std::runtime_error("Unknown host event kind");
        h.events.push_back(stored);
    }
}
void idle(int32_t milliseconds){
#if defined(__APPLE__)
    if(pthread_main_np()){CFRunLoopRunInMode(kCFRunLoopDefaultMode,milliseconds/1000.0,false);return;}
#endif
    std::this_thread::sleep_for(std::chrono::milliseconds(milliseconds));
}
}
extern "C" {
const char* melo_host_error(){return error.c_str();}
void* melo_host_open(const char* path,double rate,int32_t block){
    try {
        error.clear();require(path && *path && std::isfinite(rate) && rate>=8000 && rate<=384000 && block>=1 && block<=8192,"Invalid host configuration");
        auto h=std::make_unique<Host>();const std::string bundle=path;
        h->library=dlopen(executableOf(bundle).c_str(),RTLD_NOW|RTLD_LOCAL);if(!h->library)throw std::runtime_error(dlerror());
        const auto* entry=static_cast<const clap_plugin_entry*>(dlsym(h->library,"clap_entry"));
        require(entry && clap_version_is_compatible(entry->clap_version),"Not a CLAP plug-in this host can load");
        require(entry->init(bundle.c_str()),"CLAP plug-in initialization failed");h->entry=entry;
        const auto* factory=static_cast<const clap_plugin_factory*>(entry->get_factory(CLAP_PLUGIN_FACTORY_ID));
        require(factory && factory->get_plugin_count(factory)>0,"CLAP bundle holds no plug-in");
        const clap_plugin_descriptor* descriptor=factory->get_plugin_descriptor(factory,0);require(descriptor && descriptor->id,"CLAP plug-in has no descriptor");
        h->name=descriptor->name?descriptor->name:"";h->version=descriptor->version?descriptor->version:"";
        h->self.clap_version=CLAP_VERSION;h->self.host_data=h.get();h->self.name="MeloPresto CLAP host";h->self.vendor="MeloPresto";h->self.url="";h->self.version="1.0.0";
        h->self.get_extension=extension;h->self.request_restart=nothing;h->self.request_process=nothing;h->self.request_callback=requestCallback;
        h->plugin=factory->create_plugin(factory,&h->self,descriptor->id);require(h->plugin && h->plugin->init(h->plugin),"CLAP plug-in initialization failed");
        h->params=static_cast<const clap_plugin_params*>(h->plugin->get_extension(h->plugin,CLAP_EXT_PARAMS));
        h->state=static_cast<const clap_plugin_state*>(h->plugin->get_extension(h->plugin,CLAP_EXT_STATE));
        h->latency=static_cast<const clap_plugin_latency*>(h->plugin->get_extension(h->plugin,CLAP_EXT_LATENCY));
        if(h->params){const uint32_t count=h->params->count(h->plugin);require(count<=65536,"Invalid plug-in parameter count");h->parameters.resize(count);for(uint32_t i=0;i<count;++i)require(h->params->get_info(h->plugin,i,&h->parameters[i]),"Unknown parameter");}
        const auto* ports=static_cast<const clap_plugin_audio_ports*>(h->plugin->get_extension(h->plugin,CLAP_EXT_AUDIO_PORTS));
        prepare(h->plugin,ports,true,block,h->inputStore,h->inputPointers,h->inputs);prepare(h->plugin,ports,false,block,h->outputStore,h->outputPointers,h->outputs);
        require(!h->outputs.empty() && h->outputs[0].channel_count>0,"Plug-in has no audio output");
        if(const auto* notes=static_cast<const clap_plugin_note_ports*>(h->plugin->get_extension(h->plugin,CLAP_EXT_NOTE_PORTS))){
            if(notes->count(h->plugin,true)>0){clap_note_port_info info{};if(notes->get(h->plugin,0,true,&info))h->dialects=info.supported_dialects;}
        }
        require(h->plugin->activate(h->plugin,rate,1,static_cast<uint32_t>(block)),"Plug-in activation failed");h->active=true;h->block=block;
        h->events.reserve(4096);
        {std::lock_guard<std::mutex> guard(registryLock);registry.push_back(h.get());}
        h->serviceCallback();
        return h.release();
    }catch(const std::exception& e){error=e.what();return nullptr;}
}
int32_t melo_host_parameter_count(void* handle){try {return static_cast<int32_t>(host(handle).parameters.size());}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_input_channels(void* handle){try {auto& h=host(handle);return h.inputs.empty()?0:static_cast<int32_t>(h.inputs[0].channel_count);}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_parameter(void* handle,int32_t index,MeloHostParameter* out){try {
    auto& h=host(handle);require(out && h.params && index>=0 && static_cast<size_t>(index)<h.parameters.size(),"Unknown parameter");const auto& info=h.parameters[static_cast<size_t>(index)];
    *out={};out->id=info.id;out->steps=(info.flags&CLAP_PARAM_IS_STEPPED)?static_cast<int32_t>(std::lround(info.max_value-info.min_value)):0;
    out->flags=((info.flags&CLAP_PARAM_IS_AUTOMATABLE)?1:0)|((info.flags&CLAP_PARAM_IS_READONLY)?2:0);
    for(size_t i=0;i<127 && info.name[i];++i)out->title[i]=static_cast<uint16_t>(static_cast<unsigned char>(info.name[i]));
    double plain=info.default_value;require(h.params->get_value(h.plugin,info.id,&plain) && std::isfinite(plain),"Invalid parameter value");
    out->value=normalized(info,plain);out->default_value=normalized(info,info.default_value);return 1;
}catch(const std::exception& e){error=e.what();return 0;}}
int32_t melo_host_parameter_info(void* handle,int32_t index,uint32_t* id,int32_t* steps){try {MeloHostParameter parameter{};require(id && steps,"No parameter controller");if(!melo_host_parameter(handle,index,&parameter))return 0;*id=parameter.id;*steps=parameter.steps;return 1;}catch(const std::exception& e){error=e.what();return 0;}}
int32_t melo_host_has_expression(void* handle,int32_t type){try {auto& h=host(handle);return type==2 && (h.dialects&CLAP_NOTE_DIALECT_CLAP)!=0?1:0;}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_note_dialects(void* handle){try {auto& h=host(handle);return ((h.dialects&CLAP_NOTE_DIALECT_CLAP)?1:0)|((h.dialects&(CLAP_NOTE_DIALECT_MIDI|CLAP_NOTE_DIALECT_MIDI_MPE))?2:0);}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_identity(void* handle,char* name,int32_t nameCapacity,char* version,int32_t versionCapacity){try {
    auto& h=host(handle);require(name && version && nameCapacity>0 && versionCapacity>0,"Invalid identity buffer");
    require(h.name.size()<static_cast<size_t>(nameCapacity) && h.version.size()<static_cast<size_t>(versionCapacity),"Identity buffer too small");
    std::copy_n(h.name.c_str(),h.name.size()+1,name);std::copy_n(h.version.c_str(),h.version.size()+1,version);return 1;
}catch(const std::exception& e){error=e.what();return 0;}}
int32_t melo_host_midi_parameter(void* handle,int32_t channel,int32_t controller,uint32_t* id){try {host(handle);require(id && channel>=0 && channel<16 && controller>=0 && controller<130,"Invalid MIDI channel or controller");return 0;}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_state(void* handle,uint8_t* bytes,int32_t capacity){try {
    auto& h=host(handle);require(capacity>=0 && h.state,"Cannot read plug-in state");Memory memory;clap_ostream stream{&memory,memoryWrite};
    require(h.state->save(h.plugin,&stream),"Cannot read plug-in state");
    if(bytes){require(static_cast<size_t>(capacity)>=memory.bytes.size(),"Plug-in state buffer too small");std::copy(memory.bytes.begin(),memory.bytes.end(),bytes);}
    return static_cast<int32_t>(memory.bytes.size());
}catch(const std::exception& e){error=e.what();return -1;}}
int32_t melo_host_restore(void* handle,const uint8_t* bytes,int32_t size){try {
    auto& h=host(handle);require(h.position==0 && !h.processing && bytes && size>=0 && size<=16*1024*1024 && h.state,"Invalid or late plug-in state restoration");
    Memory memory;memory.bytes.assign(bytes,bytes+size);clap_istream stream{&memory,memoryRead};
    require(h.state->load(h.plugin,&stream),"Plug-in rejected saved state");h.serviceCallback();return 1;
}catch(const std::exception& e){error=e.what();return 0;}}
int32_t melo_host_process(void* handle,int32_t frames,const MeloHostEvent* incoming,int32_t count,const float* sourceAudio,float* output){
    try {
        auto& h=host(handle);require(frames>=0 && frames<=h.block && count>=0 && count<=4096 && output && (count==0 || incoming),"Invalid render block");
        translate(h,frames,incoming,count);
        EventList list{&h.events};clap_input_events in{&list,eventCount,eventAt};clap_output_events out{nullptr,discard};
        if(frames==0){
            // CLAP audio processing is never called with zero frames: control values go through the parameter flush.
            if(!h.events.empty()){require(h.params,"No parameter controller");h.params->flush(h.plugin,&in,&out);}
            return 1;
        }
        if(!h.processing){require(h.plugin->start_processing(h.plugin),"Plug-in refused to start processing");h.processing=true;}
        for(auto& port:h.inputStore)for(auto& channel:port)std::fill_n(channel.data(),frames,0.f);
        if(sourceAudio){
            require(!h.inputs.empty() && h.inputs[0].channel_count>=1 && h.inputs[0].channel_count<=2,"Effect requires a mono or stereo main input");
            for(int32_t i=0;i<frames;++i){const float left=sourceAudio[2*i],right=sourceAudio[2*i+1];require(std::isfinite(left) && std::isfinite(right),"Non-finite effect input");
                h.inputStore[0][0][i]=h.inputs[0].channel_count==1?left*0.5f+right*0.5f:left;if(h.inputs[0].channel_count==2)h.inputStore[0][1][i]=right;}
        }
        for(auto& port:h.outputStore)for(auto& channel:port)std::fill_n(channel.data(),frames,0.f);
        clap_process process{};process.steady_time=h.position;process.frames_count=static_cast<uint32_t>(frames);process.transport=nullptr;
        process.audio_inputs=h.inputs.empty()?nullptr:h.inputs.data();process.audio_inputs_count=static_cast<uint32_t>(h.inputs.size());
        process.audio_outputs=h.outputs.data();process.audio_outputs_count=static_cast<uint32_t>(h.outputs.size());process.in_events=&in;process.out_events=&out;
        require(h.plugin->process(h.plugin,&process)!=CLAP_PROCESS_ERROR,"Plug-in process failed");
        const float* left=h.outputStore[0][0].data();const float* right=h.outputStore[0][h.outputs[0].channel_count>1?1:0].data();
        for(int32_t i=0;i<frames;++i){if(!(std::isfinite(left[i]) && std::isfinite(right[i])))throw std::runtime_error("Plug-in produced non-finite audio at frame "+std::to_string(h.position+i));output[2*i]=left[i];output[2*i+1]=right[i];}
        h.position+=frames;h.serviceCallback();return 1;
    }catch(const std::exception& e){error=e.what();return 0;}
}
int32_t melo_host_latency(void* handle){try{auto& h=host(handle);return h.latency?static_cast<int32_t>(h.latency->get(h.plugin)):0;}catch(const std::exception& e){error=e.what();return -1;}}
void melo_host_idle(int32_t milliseconds){
    if(milliseconds<1 || milliseconds>10000)return;
    // A plug-in may ask for a main-thread call more than once while it settles.
    const auto end=std::chrono::steady_clock::now()+std::chrono::milliseconds(milliseconds);
    do {
        idle(std::min(milliseconds,5));
        std::lock_guard<std::mutex> guard(registryLock);for(Host* open:registry)open->serviceCallback();
    }while(std::chrono::steady_clock::now()<end);
}
int32_t melo_host_mts_master_available(){return melo_mts::available()?1:0;}
int32_t melo_host_mts_master_register(int32_t channels){try{error.clear();melo_mts::registerMaster(channels);return 1;}catch(const std::exception& e){error=e.what();return 0;}}
void melo_host_mts_master_deregister(){melo_mts::deregisterMaster();}
void melo_host_close(void* handle){delete static_cast<Host*>(handle);}
}
