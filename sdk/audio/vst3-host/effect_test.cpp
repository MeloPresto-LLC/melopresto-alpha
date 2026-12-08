/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0 */
#include "host.h"
#include <array>
#include <cmath>
#include <cstdio>
#include <vector>
int main(int argc,char** argv) {
    if(argc!=2)return 2;
    auto fail=[](const char* message){std::fprintf(stderr,"%s: %s\n",message,melo_host_error());return 1;};
    void* h=melo_host_open(argv[1],48000,256);
    if(!h)return fail("open gain");
    uint32_t gain=0;bool found=false;
    for(int i=0;i<melo_host_parameter_count(h);++i){
        MeloHostParameter p{};
        if(!melo_host_parameter(h,i,&p))return fail("parameter description");
        if(p.title[0]=='G'){gain=p.id;found=true;}
    }
    if(!found)return fail("gain parameter missing");
    std::array<float,512> input,output;
    for(int i=0;i<256;++i){input[2*i]=0.6f;input[2*i+1]=-0.2f;}
    MeloHostEvent set{4,0,0,static_cast<int32_t>(gain),0.25,0};
    if(!melo_host_process(h,256,&set,1,input.data(),output.data()))return fail("process gain");
    if(!melo_host_process(h,256,nullptr,0,input.data(),output.data()))return fail("settled gain");
    for(int i=0;i<256;++i)if(std::abs(output[2*i]-0.15f)>1e-6f || std::abs(output[2*i+1]+0.05f)>1e-6f)return fail("gain/stereo mismatch");
    const int size=melo_host_state(h,nullptr,0);if(size<=0)return fail("save state");
    std::vector<uint8_t> state(size);if(melo_host_state(h,state.data(),size)!=size)return fail("copy state");
    melo_host_close(h);h=melo_host_open(argv[1],48000,256);
    if(!h || !melo_host_restore(h,state.data(),size))return fail("restore state");
    if(!melo_host_process(h,256,nullptr,0,input.data(),output.data()))return fail("restored process");
    for(int i=0;i<256;++i)if(std::abs(output[2*i]-0.15f)>1e-6f || std::abs(output[2*i+1]+0.05f)>1e-6f)return fail("restored gain mismatch");
    if(melo_host_restore(h,state.data(),size))return fail("late state restoration accepted");
    input[0]=NAN;
    if(melo_host_process(h,256,nullptr,0,input.data(),output.data()))return fail("non-finite input accepted");
    melo_host_close(h);
    std::puts("PASS: upstream gain processes stereo input, parameter editing, opaque state restoration, invalid input rejection");return 0;
}
