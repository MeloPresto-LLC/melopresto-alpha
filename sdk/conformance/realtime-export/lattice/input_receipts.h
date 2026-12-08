/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0 */
#pragma once
#include <cstdint>
#include <vector>
#include <fstream>
#include <iomanip>
#include <cstring>
#include <stdexcept>

// Offline host instrumentation. No plug-in code is changed. Record only
// events returned from the input-list callback invoked by the plug-in.
struct InputReceipt {
    int64_t frame;
    char kind;
    int noteId, channel, key;
    std::vector<uint8_t> data;
};
struct InputReceipts {
    std::vector<InputReceipt> rows;
    void add(InputReceipt row) {
        if(rows.size()>=65536) throw std::runtime_error("input receipt capacity exhausted");
        rows.push_back(std::move(row));
    }
    void write(const std::string& path) const {
        std::ofstream out(path);
        for(const auto& r:rows){
            out<<std::dec<<r.frame<<' '<<r.kind<<' '<<r.noteId<<' '<<r.channel<<' '<<r.key;
            for(auto b:r.data)out<<' '<<std::hex<<std::setw(2)<<std::setfill('0')<<unsigned(b);
            out<<'\n';
        }
        if(!out)throw std::runtime_error("cannot write input receipts");
    }
};
inline bool latticePayload(const std::vector<uint8_t>& b) {
    static const uint8_t prefix[]={0xf0,0x7d,'M','e','l','o','P','r','e','s','t','o','L',1};
    return b.size()==49 && std::memcmp(b.data(),prefix,sizeof(prefix))==0;
}
