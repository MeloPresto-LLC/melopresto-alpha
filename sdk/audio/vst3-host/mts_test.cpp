/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 * A host can be the MTS-ESP master. MTS-ESP is ODDSound's shared tuning
 * table: one program, the master, sets the pitch of each MIDI 1.0 key number,
 * with a table per MIDI channel if it chooses, and client synthesizers read
 * it. This check is built once against each host library and run with that
 * host's fixture plug-in. It reads the table back as a client does, through
 * ODDSound's own client code, so it proves what a client would be given.
 * Where ODDSound's library is not installed it proves that the host answers
 * that it cannot register. */
#include "host.h"
#include "libMTSClient.h"
#include <cmath>
#include <cstdio>
#include <cstring>
#include <dlfcn.h>
#include <vector>
int main(int argc,char** argv){
    if(argc!=2)return 2;
    auto fail=[](const char* message){std::fprintf(stderr,"%s: %s\n",message,melo_host_error());return 1;};
    void* h=melo_host_open(argv[1],48000,256);if(!h)return fail("open");
    std::vector<float> block(512);
    MeloHostEvent write{};write.kind=7;write.channel=2;write.pitch_or_type=68;write.tuning_cents=-20.5;
    const bool installed=dlopen("/Library/Application Support/MTS-ESP/libMTS.dylib",RTLD_NOW)!=nullptr || dlopen("/usr/local/lib/libMTS.so",RTLD_NOW)!=nullptr;
    if(!installed){
        if(melo_host_mts_master_available()!=0)return fail("the host could register with no library installed");
        if(melo_host_mts_master_register(5)!=0 || std::strstr(melo_host_error(),"not installed")==nullptr)return fail("registration without the library was not refused by name");
        if(melo_host_process(h,256,&write,1,nullptr,block.data())!=0)return fail("a key-table write was accepted with no master");
        melo_host_mts_master_deregister();melo_host_close(h);
        std::printf("PASS without ODDSound's MTS-ESP library: the host answers that it cannot register, and refuses a key-table write\n");
        return 0;
    }
    MTSClient* client=MTS_RegisterClient();
    if(MTS_HasMaster(client)){
        if(melo_host_mts_master_available()!=0)return fail("the host could register while another master is registered");
        std::fprintf(stderr,"Another MTS-ESP master is registered on this machine, so this check cannot run. Close it and run again.\n");return 1;
    }
    auto hz=[](int key,double cents){return 440.0*std::pow(2.0,(key-69)/12.0+cents/1200.0);};
    auto reads=[&](int key,int channel,double expected){return std::fabs(MTS_NoteToFrequency(client,static_cast<char>(key),static_cast<signed char>(channel))/expected-1.0)<1e-9;};
    if(melo_host_mts_master_available()!=1)return fail("the library is installed and no master is registered, yet the host cannot register");
    if(melo_host_process(h,256,&write,1,nullptr,block.data())!=0 || std::strstr(melo_host_error(),"master")==nullptr)return fail("a key-table write was accepted before registration");
    if(melo_host_mts_master_register(0)!=0 || melo_host_mts_master_register(17)!=0)return fail("a channel count outside 1 to 16 was accepted");
    if(melo_host_mts_master_register(5)!=1)return fail("register");
    if(!MTS_HasMaster(client))return fail("a client sees no master after registration");
    if(melo_host_mts_master_available()!=0)return fail("a second master could register");
    if(melo_host_mts_master_register(5)!=0)return fail("a second registration was accepted");
    /* Every table starts at 12-TET, for a client that names a channel and for one that names none. */
    for(int channel=-1;channel<5;++channel)for(int key=0;key<128;++key)if(!reads(key,channel,hz(key,0)))return fail("a table does not start at 12-TET");
    /* One key of one channel: the write comes with its note-on, at the start of a block. */
    MeloHostEvent on{};on.kind=1;on.note_id=1;on.pitch_or_type=68;on.value=0.8;on.channel=2;
    MeloHostEvent pair[2]={write,on};
    if(!melo_host_process(h,256,pair,2,nullptr,block.data()))return fail("a key-table write with its note-on");
    if(!reads(68,2,hz(68,-20.5)))return fail("key 68 on channel index 2 is not 20.5 cents below its 12-TET pitch");
    if(!reads(68,1,hz(68,0)) || !reads(68,-1,hz(68,0)) || !reads(69,2,hz(69,0)))return fail("the write reached another channel, another key, or the table for clients that name no channel");
    MeloHostEvent flat=write;flat.channel=1;flat.tuning_cents=20.5;
    if(!melo_host_process(h,256,&flat,1,nullptr,block.data()) || !reads(68,1,hz(68,20.5)) || !reads(68,2,hz(68,-20.5)))return fail("one key does not hold two pitches on two channels");
    /* Refusals are whole and name the cause. */
    MeloHostEvent late=write;late.offset=10;
    if(melo_host_process(h,256,&late,1,nullptr,block.data())!=0 || std::strstr(melo_host_error(),"start of a block")==nullptr)return fail("a key-table write inside a block was accepted");
    MeloHostEvent wide=write;wide.channel=5;
    if(melo_host_process(h,256,&wide,1,nullptr,block.data())!=0)return fail("a channel without a table was accepted");
    MeloHostEvent high=write;high.pitch_or_type=128;
    if(melo_host_process(h,256,&high,1,nullptr,block.data())!=0)return fail("key 128 was accepted");
    if(!reads(68,2,hz(68,-20.5)))return fail("a refused write changed the table");
    melo_host_mts_master_deregister();
    if(MTS_HasMaster(client))return fail("the master is still registered");
    if(melo_host_mts_master_available()!=1)return fail("the host cannot register again after deregistering");
    if(melo_host_process(h,256,&write,1,nullptr,block.data())!=0)return fail("a key-table write was accepted after deregistration");
    melo_host_mts_master_deregister();
    /* A second registration starts from 12-TET again. */
    if(melo_host_mts_master_register(5)!=1 || !reads(68,2,hz(68,0)) || !reads(68,1,hz(68,0)))return fail("a second registration does not start at 12-TET");
    melo_host_mts_master_deregister();
    MTS_DeregisterClient(client);melo_host_close(h);
    std::printf("PASS MTS-ESP master: registers only when no master is registered, sets five channel tables to 12-TET, writes one key of one channel at a block start, deregisters\n");
    return 0;
}
