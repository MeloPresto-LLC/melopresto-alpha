/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 * The CLAP host carries each event kind of ../vst3-host/host.h into a CLAP
 * plug-in. Run against melo-clap-fixture.clap. */
#include "../vst3-host/host.h"
#include <cmath>
#include <cstdio>
#include <cstring>
#include <vector>
int main(int argc,char** argv){
    if(argc!=2)return 2;
    auto fail=[](const char* message){std::fprintf(stderr,"%s: %s\n",message,melo_host_error());return 1;};
    auto near=[](float a,float b){return std::fabs(a-b)<1e-6f;};
    if(melo_host_open("/missing.clap",48000,256)!=nullptr)return fail("a missing bundle opened");
    void* h=melo_host_open(argv[1],48000,256);if(!h)return fail("open");
    char name[64]={},version[32]={};
    if(melo_host_identity(h,name,sizeof name,version,sizeof version)!=1 || std::strcmp(name,"MeloPresto CLAP fixture")!=0 || std::strcmp(version,"1.2.3")!=0)return fail("identity");
    if(melo_host_note_dialects(h)!=3)return fail("the note port's two dialects are not reported");
    if(melo_host_has_expression(h,2)!=1 || melo_host_has_expression(h,100000)!=0)return fail("expression report");
    uint32_t id=0;if(melo_host_midi_parameter(h,1,129,&id)!=0)return fail("a MIDI mapping was reported");
    MeloHostParameter level{};
    if(melo_host_parameter_count(h)!=1 || !melo_host_parameter(h,0,&level) || level.id!=7 || !near(static_cast<float>(level.value),0.2f) || level.title[0]!='L')return fail("parameter description: plain 2 of 0 to 10 is 0.2");
    std::vector<float> block(512);
    /* A control value flushed with no audio: plain 2.5 from normalized 0.25. */
    MeloHostEvent set{};set.kind=4;set.pitch_or_type=7;set.value=0.25;
    if(!melo_host_process(h,0,&set,1,nullptr,block.data()))return fail("zero-frame parameter flush");
    if(!melo_host_process(h,256,nullptr,0,nullptr,block.data()))return fail("silent block");
    if(!near(block[0],0.025f) || !near(block[1],0))return fail("the flushed parameter did not arrive in plain units");
    /* A CLAP note on channel 3 at sample 10 with its tuning expression of -31.2 cents. */
    MeloHostEvent events[3]={};
    events[0].kind=1;events[0].offset=10;events[0].note_id=7;events[0].pitch_or_type=69;events[0].value=0.8;events[0].channel=3;
    events[1].kind=3;events[1].offset=10;events[1].note_id=7;events[1].pitch_or_type=2;events[1].value=0.5-31.2/24000.0;events[1].tuning_cents=-31.2;
    events[2].kind=3;events[2].offset=200;events[2].note_id=7;events[2].pitch_or_type=2;events[2].tuning_cents=50.0;
    if(!melo_host_process(h,256,events,3,nullptr,block.data()))return fail("note and tuning expression");
    if(!near(block[2*9],0.025f))return fail("sound before the note-on");
    if(!near(block[2*10+1],4/32.f+0.001f))return fail("the note-on did not arrive on channel 3, or the main-thread call was not made");
    if(!near(block[2*10],-0.312f))return fail("the tuning expression is not cents / 100 at the note's sample");
    if(!near(block[2*200],0.5f))return fail("a held note was not retuned");
    MeloHostEvent off{};off.kind=2;off.note_id=7;off.pitch_or_type=69;off.channel=3;
    /* The same instant: note-off, then a note as MIDI bytes on channel 2 (status 0x91) and its bend one sample later. */
    MeloHostEvent midi[3]={off,{},{}};
    midi[1].kind=6;midi[1].offset=5;midi[1].pitch_or_type=0x91|(69<<8)|(102<<16);
    midi[2].kind=6;midi[2].offset=6;midi[2].pitch_or_type=0xE1|(43<<8)|(65<<16);
    if(!melo_host_process(h,256,midi,3,nullptr,block.data()))return fail("MIDI bytes");
    if(!near(block[2*4+1],0))return fail("the note-off did not arrive");
    if(!near(block[2*5+1],2/32.f+0.5f+0.001f))return fail("the MIDI note-on did not arrive on channel 2");
    if(!near(block[2*5],8192/16383.f) || !near(block[2*6],8363/16383.f))return fail("the MIDI pitch bend did not arrive one sample after the note-on");
    /* State round trip. */
    const int size=melo_host_state(h,nullptr,0);if(size<=0)return fail("save state");
    std::vector<uint8_t> state(size);if(melo_host_state(h,state.data(),size)!=size)return fail("copy state");
    /* Refusals are whole and name the cause. */
    MeloHostEvent controller{};controller.kind=5;controller.pitch_or_type=129;controller.value=0.5;controller.channel=1;
    if(melo_host_process(h,256,&controller,1,nullptr,block.data())!=0 || std::strstr(melo_host_error(),"MIDI bytes")==nullptr)return fail("a MIDI controller write was accepted");
    MeloHostEvent lattice{};lattice.kind=3;lattice.note_id=7;lattice.pitch_or_type=100000;lattice.value=0.5;
    if(melo_host_process(h,256,&lattice,1,nullptr,block.data())!=0)return fail("an expression CLAP cannot carry was accepted");
    MeloHostEvent stray{};stray.kind=3;stray.note_id=99;stray.pitch_or_type=2;
    if(melo_host_process(h,256,&stray,1,nullptr,block.data())!=0)return fail("a tuning expression for an unknown note was accepted");
    if(melo_host_process(h,257,nullptr,0,nullptr,block.data())!=0)return fail("an oversized block was accepted");
    melo_host_close(h);
    h=melo_host_open(argv[1],48000,256);if(!h || !melo_host_restore(h,state.data(),size))return fail("restore state");
    if(!melo_host_process(h,256,nullptr,0,nullptr,block.data()) || !near(block[0],0.025f))return fail("the restored parameter value");
    melo_host_idle(10);
    melo_host_close(h);
    std::printf("PASS CLAP notes, tuning expression in cents, MIDI bytes, plain-range parameters, zero-frame flush, state, identity %s %s\n",name,version);
    return 0;
}
