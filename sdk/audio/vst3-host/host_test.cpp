/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0 */
#include "host.h"
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <vector>
int main(int argc,char** argv){
    if(argc!=2)return 2;
    if(melo_host_open("/missing.vst3",48000,256)!=nullptr)return 3;
    void* host=melo_host_open(argv[1],48000,256);
    if(!host){std::fprintf(stderr,"%s\n",melo_host_error());return 4;}
    std::vector<float> block(512);double energy=0;float peak=0;
    for(int at=0;at<96000;at+=256){
        const int size=std::min(256,96000-at);
        MeloHostEvent event{at==0?1:2,0,1,60,0.8,0};
        const int count=(at==0 || at==48128)?1:0;
        if(!melo_host_process(host,size,&event,count,nullptr,block.data())){std::fprintf(stderr,"%s\n",melo_host_error());melo_host_close(host);return 5;}
        for(int i=0;i<size*2;++i){if(!std::isfinite(block[i]))return 6;energy+=block[i]*block[i];peak=std::max(peak,std::abs(block[i]));}
    }
    if(melo_host_process(host,257,nullptr,0,nullptr,block.data())!=0)return 7;
    std::printf("plugin=%s energy=%.8f peak=%.8f latency=%d parameters=%d\n",argv[1],energy,peak,melo_host_latency(host),melo_host_parameter_count(host));
    melo_host_close(host);
    return energy>1e-8?0:8;
}
