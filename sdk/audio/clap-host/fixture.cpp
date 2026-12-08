/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 * Acceptance fixture: a CLAP instrument that writes what it received into its
 * output. While a note is held, the right sample is (channel + 1) / 32, plus
 * 0.5 when the note came as MIDI bytes; the left sample is the note's tuning
 * expression in CLAP units (cents / 100) or, for a MIDI note, its channel's
 * pitch bend as a 14-bit value over 16383. With no note held, the left sample
 * is the parameter "Level" (plain range 0 to 10) divided by 100. It asks for
 * a main-thread call when it is activated and adds 0.001 to the right sample
 * of a held note once that call has been made. */
#include <clap/clap.h>
#include <cstdio>
#include <cstring>
namespace {
struct Fixture {
    clap_plugin plugin{};
    const clap_host* host=nullptr;
    double level=2.0,bend[16],tuning=0;
    int channel=-1;
    bool midiNote=false,called=false;
};
Fixture& of(const clap_plugin* plugin){return *static_cast<Fixture*>(plugin->plugin_data);}
const char* const features[]={CLAP_PLUGIN_FEATURE_INSTRUMENT,nullptr};
const clap_plugin_descriptor descriptor{CLAP_VERSION,"org.melopresto.clap-fixture","MeloPresto CLAP fixture","MeloPresto","","","","1.2.3","Host acceptance fixture",features};
bool init(const clap_plugin*){return true;}
void destroy(const clap_plugin* plugin){delete &of(plugin);}
bool activate(const clap_plugin* plugin,double,uint32_t,uint32_t){auto& f=of(plugin);f.host->request_callback(f.host);return true;}
void deactivate(const clap_plugin*){}
bool startProcessing(const clap_plugin*){return true;}
void stopProcessing(const clap_plugin*){}
void reset(const clap_plugin*){}
void onMainThread(const clap_plugin* plugin){of(plugin).called=true;}
void handle(Fixture& f,const clap_event_header* header){
    if(header->space_id!=CLAP_CORE_EVENT_SPACE_ID)return;
    if(header->type==CLAP_EVENT_NOTE_ON){const auto* e=reinterpret_cast<const clap_event_note*>(header);f.channel=e->channel;f.midiNote=false;f.tuning=0;}
    else if(header->type==CLAP_EVENT_NOTE_OFF){f.channel=-1;}
    else if(header->type==CLAP_EVENT_NOTE_EXPRESSION){const auto* e=reinterpret_cast<const clap_event_note_expression*>(header);if(e->expression_id==CLAP_NOTE_EXPRESSION_TUNING && e->key==69)f.tuning=e->value;}
    else if(header->type==CLAP_EVENT_PARAM_VALUE){const auto* e=reinterpret_cast<const clap_event_param_value*>(header);if(e->param_id==7)f.level=e->value;}
    else if(header->type==CLAP_EVENT_MIDI){
        const auto* e=reinterpret_cast<const clap_event_midi*>(header);const int status=e->data[0]&0xF0,channel=e->data[0]&0x0F;
        if(status==0x90 && e->data[2]>0){f.channel=channel;f.midiNote=true;}
        else if(status==0x80 || status==0x90){if(f.channel==channel)f.channel=-1;}
        else if(status==0xE0)f.bend[channel]=(e->data[1]|(e->data[2]<<7))/16383.0;
    }
}
clap_process_status process(const clap_plugin* plugin,const clap_process* p){
    auto& f=of(plugin);const uint32_t count=p->in_events->size(p->in_events);uint32_t next=0;
    for(uint32_t i=0;i<p->frames_count;++i){
        while(next<count){const auto* header=p->in_events->get(p->in_events,next);if(header->time>i)break;handle(f,header);++next;}
        if(p->audio_outputs_count==0 || p->audio_outputs[0].channel_count<2)continue;
        const bool held=f.channel>=0;
        p->audio_outputs[0].data32[0][i]=static_cast<float>(held?(f.midiNote?f.bend[f.channel]:f.tuning):f.level/100.0);
        p->audio_outputs[0].data32[1][i]=held?(f.channel+1)/32.f+(f.midiNote?0.5f:0.f)+(f.called?0.001f:0.f):0.f;
    }
    return CLAP_PROCESS_CONTINUE;
}
uint32_t audioCount(const clap_plugin*,bool isInput){return isInput?0:1;}
bool audioGet(const clap_plugin*,uint32_t index,bool isInput,clap_audio_port_info* info){if(isInput || index!=0)return false;*info={};info->id=0;std::snprintf(info->name,sizeof info->name,"Output");info->flags=CLAP_AUDIO_PORT_IS_MAIN;info->channel_count=2;info->port_type=CLAP_PORT_STEREO;info->in_place_pair=CLAP_INVALID_ID;return true;}
const clap_plugin_audio_ports audioPorts{audioCount,audioGet};
uint32_t noteCount(const clap_plugin*,bool isInput){return isInput?1:0;}
bool noteGet(const clap_plugin*,uint32_t index,bool isInput,clap_note_port_info* info){if(!isInput || index!=0)return false;*info={};info->id=0;info->supported_dialects=CLAP_NOTE_DIALECT_CLAP|CLAP_NOTE_DIALECT_MIDI;info->preferred_dialect=CLAP_NOTE_DIALECT_CLAP;std::snprintf(info->name,sizeof info->name,"Notes");return true;}
const clap_plugin_note_ports notePorts{noteCount,noteGet};
uint32_t paramCount(const clap_plugin*){return 1;}
bool paramInfo(const clap_plugin*,uint32_t index,clap_param_info* info){if(index!=0)return false;*info={};info->id=7;info->flags=CLAP_PARAM_IS_AUTOMATABLE;std::snprintf(info->name,sizeof info->name,"Level");info->min_value=0;info->max_value=10;info->default_value=2;return true;}
bool paramValue(const clap_plugin* plugin,clap_id id,double* value){if(id!=7)return false;*value=of(plugin).level;return true;}
bool paramText(const clap_plugin*,clap_id,double value,char* out,uint32_t size){std::snprintf(out,size,"%g",value);return true;}
bool paramParse(const clap_plugin*,clap_id,const char*,double*){return false;}
void paramFlush(const clap_plugin* plugin,const clap_input_events* in,const clap_output_events*){for(uint32_t i=0;i<in->size(in);++i)handle(of(plugin),in->get(in,i));}
const clap_plugin_params params{paramCount,paramInfo,paramValue,paramText,paramParse,paramFlush};
bool stateSave(const clap_plugin* plugin,const clap_ostream* stream){const double level=of(plugin).level;return stream->write(stream,&level,sizeof level)==sizeof level;}
bool stateLoad(const clap_plugin* plugin,const clap_istream* stream){double level=0;if(stream->read(stream,&level,sizeof level)!=sizeof level)return false;of(plugin).level=level;return true;}
const clap_plugin_state state{stateSave,stateLoad};
const void* extension(const clap_plugin*,const char* id){
    if(std::strcmp(id,CLAP_EXT_AUDIO_PORTS)==0)return &audioPorts;
    if(std::strcmp(id,CLAP_EXT_NOTE_PORTS)==0)return &notePorts;
    if(std::strcmp(id,CLAP_EXT_PARAMS)==0)return &params;
    if(std::strcmp(id,CLAP_EXT_STATE)==0)return &state;
    return nullptr;
}
uint32_t pluginCount(const clap_plugin_factory*){return 1;}
const clap_plugin_descriptor* pluginDescriptor(const clap_plugin_factory*,uint32_t index){return index==0?&descriptor:nullptr;}
const clap_plugin* create(const clap_plugin_factory*,const clap_host* host,const char* id){
    if(std::strcmp(id,descriptor.id)!=0)return nullptr;
    auto* f=new Fixture;f->host=host;for(double& bend:f->bend)bend=8192/16383.0;
    f->plugin.desc=&descriptor;f->plugin.plugin_data=f;f->plugin.init=init;f->plugin.destroy=destroy;f->plugin.activate=activate;f->plugin.deactivate=deactivate;
    f->plugin.start_processing=startProcessing;f->plugin.stop_processing=stopProcessing;f->plugin.reset=reset;f->plugin.process=process;f->plugin.get_extension=extension;f->plugin.on_main_thread=onMainThread;
    return &f->plugin;
}
const clap_plugin_factory factory{pluginCount,pluginDescriptor,create};
bool entryInit(const char*){return true;}
void entryDeinit(){}
const void* entryFactory(const char* id){return std::strcmp(id,CLAP_PLUGIN_FACTORY_ID)==0?&factory:nullptr;}
}
extern "C" CLAP_EXPORT const clap_plugin_entry clap_entry{CLAP_VERSION,entryInit,entryDeinit,entryFactory};
