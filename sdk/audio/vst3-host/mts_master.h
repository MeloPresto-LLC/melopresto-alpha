/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 * The MTS-ESP master of a host library. MTS-ESP is ODDSound's shared tuning
 * table: one program, the master, sets the frequency of each MIDI 1.0 key
 * number, with a table per MIDI channel if it chooses, and client
 * synthesizers read it. The VST3 host and the CLAP host each include this
 * file once and compile ODDSound's master source (Master/libMTSMaster.cpp of
 * https://github.com/ODDSound/MTS-ESP, commit f214739) beside it; the source
 * is fetched by tools/build_shujaa_audio.sh and is not in this repository.
 *
 * A host never displaces a master that is already registered and never
 * resets ODDSound's library (MTS_Reinitialize is not called). Registering
 * and deregistering run off the audio thread; a table write reads two atomic
 * values and calls ODDSound's library. */
#pragma once
#include "host.h"
#include "libMTSMaster.h"
#include <atomic>
#include <cmath>
#include <mutex>
#include <stdexcept>
#if !defined(_WIN32)
#include <dlfcn.h>
#endif
namespace melo_mts {
namespace {
std::mutex lifecycle;
std::atomic<bool> registered{false};
std::atomic<int32_t> channels{0};
/* ODDSound's master and clients ask the loader for the library by these
 * paths. Its master source answers "no master is registered" when the
 * library is absent, so the absence is asked here. */
bool libraryInstalled(){
#if defined(_WIN32)
    return false; /* The hosts are built for the Mac and Linux. */
#else
    static const bool found=dlopen("/Library/Application Support/MTS-ESP/libMTS.dylib",RTLD_NOW)!=nullptr || dlopen("/usr/local/lib/libMTS.so",RTLD_NOW)!=nullptr;
    return found;
#endif
}
/* MTS-ESP states a key's pitch as a frequency: the key's 12-TET frequency
 * (key 69 is 440 Hz) moved by the offset in cents. */
double keyHz(int32_t key,double cents){return 440.0*std::pow(2.0,(key-69)/12.0+cents/1200.0);}
void setEqual(int32_t count){
    double table[128];for(int32_t key=0;key<128;++key)table[key]=keyHz(key,0.0);
    MTS_SetNoteTunings(table);
    for(int32_t channel=0;channel<count;++channel)MTS_SetMultiChannelNoteTunings(table,static_cast<signed char>(channel));
}
bool available(){return !registered.load() && libraryInstalled() && MTS_CanRegisterMaster();}
void registerMaster(int32_t count){
    std::lock_guard<std::mutex> guard(lifecycle);
    if(count<1 || count>16)throw std::runtime_error("An MTS-ESP master has 1 to 16 channel tables");
    if(registered.load())throw std::runtime_error("This host is already the MTS-ESP master");
    if(!libraryInstalled())throw std::runtime_error("ODDSound's MTS-ESP library is not installed");
    if(!MTS_CanRegisterMaster())throw std::runtime_error("Another MTS-ESP master is registered");
    MTS_RegisterMaster();
    if(MTS_CanRegisterMaster())throw std::runtime_error("ODDSound's MTS-ESP library did not register this host as master");
    /* Every table holds 12-TET before a client is told to read a table per channel. */
    setEqual(count);
    for(int32_t channel=0;channel<count;++channel)MTS_SetMultiChannel(true,static_cast<signed char>(channel));
    channels.store(count);registered.store(true);
}
void deregisterMaster(){
    std::lock_guard<std::mutex> guard(lifecycle);
    if(!registered.load())return;
    const int32_t count=channels.load();
    registered.store(false);channels.store(0);
    for(int32_t channel=0;channel<count;++channel)MTS_SetMultiChannel(false,static_cast<signed char>(channel));
    setEqual(count);
    MTS_DeregisterMaster();
}
/* Host event kind 7. */
void setKey(const MeloHostEvent& event){
    if(!registered.load())throw std::runtime_error("A key-table write needs this host to be the MTS-ESP master");
    if(event.offset!=0)throw std::runtime_error("A key-table write takes effect at the start of a block; split the block at its frame");
    if(event.channel<0 || event.channel>=channels.load() || event.pitch_or_type<0 || event.pitch_or_type>127 || !std::isfinite(event.tuning_cents))throw std::runtime_error("Invalid key-table write");
    MTS_SetMultiChannelNoteTuning(keyHz(event.pitch_or_type,event.tuning_cents),static_cast<char>(event.pitch_or_type),static_cast<signed char>(event.channel));
}
}
}
