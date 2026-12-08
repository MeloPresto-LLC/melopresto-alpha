/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 * The host delivers a note's MIDI channel and writes MIDI controllers to the
 * parameters the plug-in maps them to. Run against melo-midi-fixture.vst3. */
#include "host.h"
#include <cmath>
#include <cstdio>
#include <cstring>
#include <vector>
int main(int argc,char** argv){
    if(argc!=2)return 2;
    auto fail=[](const char* message){std::fprintf(stderr,"%s: %s\n",message,melo_host_error());return 1;};
    void* h=melo_host_open(argv[1],48000,256);if(!h)return fail("open");
    char name[64]={},version[32]={};
    if(melo_host_identity(h,name,sizeof name,version,sizeof version)!=1)return fail("identity");
    if(std::strcmp(name,"MeloPresto MIDI fixture")!=0 || std::strcmp(version,"1.2.3")!=0)return fail("identity text");
    char tiny[4]={};if(melo_host_identity(h,tiny,sizeof tiny,version,sizeof version)!=0)return fail("short identity buffer accepted");
    uint32_t id=0;
    if(melo_host_midi_parameter(h,3,129,&id)!=1 || id!=2003)return fail("pitch-bend mapping on channel 3");
    if(melo_host_midi_parameter(h,15,74,&id)!=1 || id!=3015)return fail("controller 74 mapping on channel 15");
    if(melo_host_midi_parameter(h,3,1,&id)!=0)return fail("unmapped controller reported as mapped");
    if(melo_host_midi_parameter(h,16,129,&id)!=-1)return fail("channel 16 accepted");
    std::vector<float> block(512);
    /* Note-on on channel 3 at sample 10; its bend one sample later. */
    MeloHostEvent events[2]={};
    events[0].kind=1;events[0].offset=10;events[0].note_id=7;events[0].pitch_or_type=69;events[0].value=0.8;events[0].channel=3;
    events[1].kind=5;events[1].offset=11;events[1].pitch_or_type=129;events[1].value=0.75;events[1].channel=3;
    if(!melo_host_process(h,256,events,2,nullptr,block.data()))return fail("process note and bend");
    auto near=[](float a,float b){return std::fabs(a-b)<1e-6f;};
    if(!near(block[2*9],0) || !near(block[2*9+1],0))return fail("sound before the note-on");
    if(!near(block[2*10+1],4/32.f))return fail("the note-on did not arrive on channel 3");
    if(!near(block[2*10],0.5f))return fail("the bend arrived before its sample");
    if(!near(block[2*11],0.75f))return fail("the bend did not arrive one sample after the note-on");
    /* A note-on at the last sample of a block; its bend opens the next block. */
    MeloHostEvent off={};off.kind=2;off.offset=0;off.note_id=7;off.pitch_or_type=69;off.channel=3;
    MeloHostEvent last={};last.kind=1;last.offset=255;last.note_id=8;last.pitch_or_type=60;last.value=0.8;last.channel=5;
    MeloHostEvent tail[2]={off,last};
    if(!melo_host_process(h,256,tail,2,nullptr,block.data()))return fail("process the block edge");
    if(!near(block[2*254+1],0) || !near(block[2*255+1],6/32.f))return fail("the note-off or the channel 5 note-on is wrong");
    MeloHostEvent bend={};bend.kind=5;bend.offset=0;bend.pitch_or_type=129;bend.value=0.25;bend.channel=5;
    if(!melo_host_process(h,256,&bend,1,nullptr,block.data()))return fail("process the following bend");
    if(!near(block[0],0.25f))return fail("the bend did not open the next block");
    /* Faults are refused whole, and name the cause. */
    MeloHostEvent unmapped={};unmapped.kind=5;unmapped.pitch_or_type=1;unmapped.value=0.5;unmapped.channel=3;
    if(melo_host_process(h,256,&unmapped,1,nullptr,block.data())!=0)return fail("an unmapped controller was accepted");
    if(std::strstr(melo_host_error(),"controller 1")==nullptr || std::strstr(melo_host_error(),"channel 3")==nullptr)return fail("the refusal does not name the controller and channel");
    MeloHostEvent wide={};wide.kind=1;wide.pitch_or_type=60;wide.value=0.5;wide.channel=16;
    if(melo_host_process(h,256,&wide,1,nullptr,block.data())!=0)return fail("channel 16 accepted for a note");
    MeloHostEvent bytes={};bytes.kind=6;bytes.pitch_or_type=0x91|(69<<8)|(100<<16);
    if(melo_host_process(h,256,&bytes,1,nullptr,block.data())!=0 || std::strstr(melo_host_error(),"MIDI bytes")==nullptr)return fail("MIDI bytes were accepted by the VST3 host");
    if(melo_host_note_dialects(h)!=1)return fail("a VST3 plug-in takes its own note events only");
    melo_host_close(h);
    std::printf("PASS note channel, MIDI controller writes through IMidiMapping, identity %s %s\n",name,version);
    return 0;
}
