/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * clap_midi2_replay: a headless CLAP (CLever Audio Plug-in) host that replays
 * two-word MIDI 2.0 Universal MIDI Packet (UMP) channel-voice messages as native
 * CLAP MIDI2 events. It writes raw mono float32 audio and probe.json.
 *
 * Usage: clap_lattice_replay <plugin.clap bundle> <output-directory> <plugin-index> <ump|bytes> <messages.txt> [parameter-id=value ...]
 * Each nonblank, non-comment input line is: seconds word0-hex word1-hex.
 */
#include <clap/clap.h>

#include <CoreFoundation/CoreFoundation.h>
#include <dlfcn.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>
#include <cerrno>
#include <cstdlib>
#include <limits>
#include <stdexcept>
#include <climits>
#include <filesystem>
#include <unordered_set>
#include "input_receipts.h"

namespace {

std::atomic<bool> g_wantCallback {false};

const void* hostGetExtension(const clap_host*, const char* id);
void hostRequestRestart(const clap_host*) {}
void hostRequestProcess(const clap_host*) {}
void hostRequestCallback(const clap_host*) { g_wantCallback = true; }

bool tcTrue(const clap_host*) { return true; }
const clap_host_thread_check kThreadCheck {tcTrue, tcTrue};

const void* hostGetExtension(const clap_host*, const char* id)
{
    if (std::strcmp(id, CLAP_EXT_THREAD_CHECK) == 0) { return &kThreadCheck; }
    return nullptr;
}

struct Ev { double seconds; int order; clap_event_note note; clap_event_note_expression expr; bool isExpr; clap_event_midi midi; bool isMidi; clap_event_midi2 midi2; bool isMidi2; clap_event_midi_sysex sysex; bool isSysex; std::vector<uint8_t> payload; };

Ev noteEv(double t, uint16_t type, int32_t id, int16_t key, int16_t ch = 0)
{
    Ev e {}; e.seconds = t; e.order = 0; e.isExpr = false;
    e.note.header.size = sizeof(clap_event_note); e.note.header.space_id = CLAP_CORE_EVENT_SPACE_ID; e.note.header.type = type; e.note.header.flags = 0;
    e.note.note_id = id; e.note.port_index = 0; e.note.channel = ch; e.note.key = key; e.note.velocity = type == CLAP_EVENT_NOTE_ON ? 0.8 : 0.0;
    return e;
}
Ev tuneEv(double t, int32_t id, int16_t key, double semitones, int16_t ch = 0)
{
    Ev e {}; e.seconds = t; e.order = 1; e.isExpr = true;
    e.expr.header.size = sizeof(clap_event_note_expression); e.expr.header.space_id = CLAP_CORE_EVENT_SPACE_ID; e.expr.header.type = CLAP_EVENT_NOTE_EXPRESSION; e.expr.header.flags = 0;
    e.expr.expression_id = CLAP_NOTE_EXPRESSION_TUNING; e.expr.note_id = id; e.expr.port_index = 0; e.expr.channel = ch; e.expr.key = key; e.expr.value = semitones;
    return e;
}

Ev midiEv(double t, int order, uint8_t status, uint8_t d1, uint8_t d2)
{
    Ev e {}; e.seconds = t; e.order = order; e.isMidi = true;
    e.midi.header.size = sizeof(clap_event_midi); e.midi.header.space_id = CLAP_CORE_EVENT_SPACE_ID; e.midi.header.type = CLAP_EVENT_MIDI; e.midi.header.flags = 0;
    e.midi.port_index = 0; e.midi.data[0] = status; e.midi.data[1] = d1; e.midi.data[2] = d2;
    return e;
}
Ev midi2Ev(double t, int order, uint32_t word0, uint32_t word1)
{
    Ev e {}; e.seconds = t; e.order = order; e.isMidi2 = true;
    e.midi2.header.size = sizeof(clap_event_midi2); e.midi2.header.space_id = CLAP_CORE_EVENT_SPACE_ID; e.midi2.header.type = CLAP_EVENT_MIDI2; e.midi2.header.flags = 0;
    e.midi2.port_index = 0; e.midi2.data[0] = word0; e.midi2.data[1] = word1; e.midi2.data[2] = 0; e.midi2.data[3] = 0;
    return e;
}
// A pitch bend of `cents` on a channel whose bend range is `rangeCents`.
Ev bendEv(double t, int order, uint8_t ch, double cents, double rangeCents)
{
    const double n = cents / rangeCents;
    const int v = 8192 + static_cast<int>(std::lround(n * (n >= 0 ? 8191.0 : 8192.0)));
    return midiEv(t, order, static_cast<uint8_t>(0xE0 | ch), static_cast<uint8_t>(v & 0x7F), static_cast<uint8_t>((v >> 7) & 0x7F));
}
// A registered parameter number message: select, then data entry, 24 samples apart.
void rpn(std::vector<Ev>& v, double t, uint8_t ch, uint8_t lsb, uint8_t value)
{
    v.push_back(midiEv(t, 0, static_cast<uint8_t>(0xB0 | ch), 101, 0));
    v.push_back(midiEv(t + 0.0005, 0, static_cast<uint8_t>(0xB0 | ch), 100, lsb));
    v.push_back(midiEv(t + 0.0010, 0, static_cast<uint8_t>(0xB0 | ch), 6, value));
}

struct Test { std::string name; std::string what; std::vector<Ev> events; double seconds = 2.5; };

// Mode "bytes <file>": MIDI 1.0 messages exactly as recorded elsewhere (for
// example arriving from a phone over USB), one per line: the time in seconds
// from the start of the render, then the message's bytes in hexadecimal. They
// are played as CLAP MIDI events at those times, in that order; the probe forms
// none of them. The render lasts until two seconds after the last message.
Test bytesTest(const std::string& path)
{
    Test t {"b0_recorded_bytes", "MIDI 1.0 messages read from " + path + ", played at their recorded times", {}};
    std::ifstream in(path);
    if (!in) throw std::runtime_error("cannot open MIDI input file: " + path);
    std::string line; int order = 0; double last = 0.0;
    while (std::getline(in, line)) {
        if (line.empty() || line[0] == '#') { continue; }
        std::istringstream fields(line);
        double at = 0.0; fields >> at;
        unsigned int value = 0; std::vector<uint8_t> bytes;
        while (fields >> std::hex >> value) { bytes.push_back(static_cast<uint8_t>(value)); }
        if (bytes.empty()) { continue; }
        if(bytes[0]==0xf0){
            if(bytes.size()<2 || bytes.back()!=0xf7 || std::any_of(bytes.begin()+1,bytes.end()-1,[](uint8_t b){return b>127;})) throw std::runtime_error("invalid SysEx7 input");
            Ev e{};e.seconds=at;e.order=order++;e.isSysex=true;e.payload=bytes;
            e.sysex.header.size=sizeof(clap_event_midi_sysex);e.sysex.header.space_id=CLAP_CORE_EVENT_SPACE_ID;e.sysex.header.type=CLAP_EVENT_MIDI_SYSEX;e.sysex.port_index=0;
            t.events.push_back(std::move(e));last=std::max(last,at);continue;
        }
        bytes.resize(3, 0);
        t.events.push_back(midiEv(at, order++, bytes[0], bytes[1], bytes[2]));
        last = std::max(last, at);
    }
    t.seconds = last + 2.0;
    return t;
}

bool parseHexWord(const std::string& token, uint32_t& out)
{
    const char* p = token.c_str();
    if (token.size() >= 2 && token[0] == '0' && (token[1] == 'x' || token[1] == 'X')) { p += 2; }
    const size_t digits = std::strlen(p);
    if (digits == 0 || digits > 8) { return false; }
    for (const char* q = p; *q; ++q) { if (!std::isxdigit(static_cast<unsigned char>(*q))) { return false; } }
    errno = 0;
    char* end = nullptr;
    const unsigned long value = std::strtoul(p, &end, 16);
    if (errno || !end || *end != '\0' || value > std::numeric_limits<uint32_t>::max()) { return false; }
    out = static_cast<uint32_t>(value);
    return true;
}

Test umpTest(const std::string& path)
{
    Test t {"midi2_ump_recording", "Native MIDI 2.0 UMP messages read from " + path + " and sent unchanged as CLAP MIDI2 events", {}};
    std::ifstream in(path);
    if (!in) { throw std::runtime_error("cannot open UMP input file: " + path); }
    std::string line; size_t lineNo = 0; double last = -1.0; int order = 0;
    while (std::getline(in, line)) {
        ++lineNo;
        std::istringstream fields(line);
        std::string timeToken, word0Token, word1Token, extra;
        if (!(fields >> timeToken)) { continue; }
        if (!timeToken.empty() && timeToken[0] == '#') { continue; }
        if (!(fields >> word0Token >> word1Token) || (fields >> extra)) {
            throw std::runtime_error("UMP line " + std::to_string(lineNo) + " must contain timestamp and exactly two 32-bit hex words");
        }
        errno = 0; char* end = nullptr;
        const double at = std::strtod(timeToken.c_str(), &end);
        if (errno || !end || *end != '\0' || !std::isfinite(at) || at < 0.0) {
            throw std::runtime_error("UMP line " + std::to_string(lineNo) + " has an invalid nonnegative finite timestamp");
        }
        if (at < last) { throw std::runtime_error("UMP line " + std::to_string(lineNo) + " is out of timestamp order"); }
        uint32_t w0 = 0, w1 = 0;
        if (!parseHexWord(word0Token, w0) || !parseHexWord(word1Token, w1)) {
            throw std::runtime_error("UMP line " + std::to_string(lineNo) + " has an invalid 32-bit hexadecimal word");
        }
        const uint32_t messageType = w0 >> 28;
        const uint32_t status = (w0 >> 20) & 0x0f;
        if (!((messageType == 0x4 && status != 0x7) || (messageType == 0x3 && status <= 3 && ((w0 >> 16) & 15) <= 6))) {
            throw std::runtime_error("UMP line " + std::to_string(lineNo) + " is not a MIDI 2.0 channel-voice or SysEx7 UMP message");
        }
        t.events.push_back(midi2Ev(at, order++, w0, w1));
        last = at;
    }
    if (!in.eof() && in.fail()) { throw std::runtime_error("error reading UMP input file: " + path); }
    if (t.events.empty()) { throw std::runtime_error("UMP input file contains no messages"); }
    if (last > static_cast<double>(std::numeric_limits<int64_t>::max() / 48000 - 2)) { throw std::runtime_error("UMP recording is too long to render"); }
    t.seconds = last + 2.0;
    return t;
}

// MPE as CLAP MIDI events: key 69 on member channel 1 bent +50 cents and key
// 69 on member channel 2 bent -31.2 cents, notes and bends all as MIDI bytes.
Test mpeTest(const std::string& name, const std::string& what, bool configure, double setRange, double sizedFor, bool bendAfter)
{
    Test t {name, what, {}};
    if (configure) { rpn(t.events, 0.010, 0, 6, 15); }
    if (setRange > 0) { rpn(t.events, 0.020, 1, 0, static_cast<uint8_t>(setRange / 100.0)); rpn(t.events, 0.024, 2, 0, static_cast<uint8_t>(setRange / 100.0)); }
    const double note = 0.05, bend = bendAfter ? note + 1.0 / 48000.0 : note - 0.005;
    t.events.push_back(bendEv(bend, bendAfter ? 1 : 0, 1, 50.0, sizedFor));
    t.events.push_back(bendEv(bend, bendAfter ? 1 : 0, 2, -31.2, sizedFor));
    t.events.push_back(midiEv(note, 0, 0x91, 69, 100));
    t.events.push_back(midiEv(note, 0, 0x92, 69, 100));
    t.events.push_back(midiEv(1.9, 0, 0x81, 69, 0));
    t.events.push_back(midiEv(1.9, 0, 0x82, 69, 0));
    // Leave both channels unbent for the next test.
    t.events.push_back(bendEv(2.3, 0, 1, 0.0, sizedFor));
    t.events.push_back(bendEv(2.3, 0, 2, 0.0, sizedFor));
    return t;
}

std::vector<Test> mpeTests()
{
    return {
        mpeTest("k0_midi_mpe_as_loaded_2400", "no MPE configuration message; bends one sample after the note-ons, sized for 2400 cents (+50 and -31.2 if MPE is on as loaded with that range; +100 and -62.4 if the range is 4800)", false, 0, 2400.0, true),
        mpeTest("k1_midi_mpe_bend_before", "MPE configuration message sent; bends 5 ms before the note-ons, sized for 4800 cents", true, 0, 4800.0, false),
        mpeTest("k2_midi_mpe_bend_after", "MPE on; bends one sample after the note-ons, sized for 4800 cents", false, 0, 4800.0, true),
        mpeTest("k3_midi_mpe_range_1200", "MPE on; bend range set to 1200 cents by message on both member channels; bends one sample after the note-ons, sized for 1200 cents", false, 1200.0, 1200.0, true),
    };
}

std::vector<Test> tests()
{
    const uint16_t ON = CLAP_EVENT_NOTE_ON, OFF = CLAP_EVENT_NOTE_OFF;
    std::vector<Test> t;
    t.push_back({"c0_key69_plain", "CLAP note-on key 69, no tuning expression", {noteEv(0.05, ON, 1, 69), noteEv(1.9, OFF, 1, 69)}});
    t.push_back({"c1_key69_expr_plus50_at_start", "CLAP note-on key 69, then tuning note expression +50 cents at the same instant, by note id", {noteEv(0.05, ON, 1, 69), tuneEv(0.05, 1, 69, 0.5), noteEv(1.9, OFF, 1, 69)}});
    t.push_back({"c2_key69_expr_minus31_at_start", "CLAP note-on key 69, then tuning note expression -31.2 cents at the same instant, by note id", {noteEv(0.05, ON, 1, 69), tuneEv(0.05, 1, 69, -0.312), noteEv(1.9, OFF, 1, 69)}});
    t.push_back({"c3_key69_expr_plus50_at_1s", "CLAP note-on key 69, tuning note expression +50 cents at 1.0 s, by note id (held-note retune)", {noteEv(0.05, ON, 1, 69), tuneEv(1.0, 1, 69, 0.5), noteEv(1.9, OFF, 1, 69)}});
    t.push_back({"c4_two_notes_same_key", "two CLAP note-ons on key 69 with note ids 1 and 2; tuning note expressions 0 and +50 cents by note id (same key, two pitches)",
                 {noteEv(0.05, ON, 1, 69), tuneEv(0.05, 1, 69, 0.0), noteEv(0.05, ON, 2, 69), tuneEv(0.05, 2, 69, 0.5), noteEv(1.9, OFF, 1, 69), noteEv(1.9, OFF, 2, 69)}});
    t.push_back({"c5_key69_expr_plus50_no_note_id", "CLAP note-on key 69 with note id -1, tuning note expression +50 cents addressed by key and channel only (note id -1)", {noteEv(0.05, ON, -1, 69), tuneEv(0.05, -1, 69, 0.5), noteEv(1.9, OFF, -1, 69)}});
    t.push_back({"c6_key60_plain", "CLAP note-on key 60, no tuning expression", {noteEv(0.05, ON, 1, 60), noteEv(1.9, OFF, 1, 60)}});
    return t;
}

std::vector<const clap_event_header*> g_blockEvents;
uint32_t inSize(const clap_input_events*) { return static_cast<uint32_t>(g_blockEvents.size()); }
InputReceipts g_receipts;
std::unordered_set<const clap_event_header*> g_seen;
int64_t g_frame=0;
const clap_event_header* inGet(const clap_input_events*, uint32_t i) {
    if(i>=g_blockEvents.size())return nullptr;
    const auto* h=g_blockEvents[i];
    if(g_seen.insert(h).second){
        if(h->type==CLAP_EVENT_MIDI_SYSEX){auto* e=reinterpret_cast<const clap_event_midi_sysex*>(h);g_receipts.add({g_frame+h->time,'S',-1,-1,-1,{e->buffer,e->buffer+e->size}});}
        else if(h->type==CLAP_EVENT_MIDI2){auto* e=reinterpret_cast<const clap_event_midi2*>(h);std::vector<uint8_t> b;for(int w=0;w<2;++w)for(int j=3;j>=0;--j)b.push_back(e->data[w]>>(j*8));g_receipts.add({g_frame+h->time,'U',-1,-1,-1,std::move(b)});}
        else if(h->type==CLAP_EVENT_MIDI){auto* e=reinterpret_cast<const clap_event_midi*>(h);g_receipts.add({g_frame+h->time,'M',-1,-1,-1,{e->data,e->data+3}});}
    }
    return h;
}
bool outPush(const clap_output_events*, const clap_event_header*) { return true; }

std::string esc(const std::string& s) { std::string o; for (char c : s) { if (c == '"' || c == '\\') { o += '\\'; } if (static_cast<unsigned char>(c) >= 0x20) { o += c; } } return o; }

} // namespace

int main(int argc, char** argv)
{
    if (argc < 6) { std::fprintf(stderr, "usage: clap_lattice_replay <plugin.clap> <out-dir> <plugin-index> <ump|bytes> <messages.txt> [parameter-id=value ...]\n"); return 2; }
    const std::string bundle = argv[1], outDir = argv[2];
    const uint32_t wantIndex = argc > 3 ? static_cast<uint32_t>(std::atoi(argv[3])) : 0;
    const std::string mode = argc > 4 ? argv[4] : "all";
    if (mode != "ump" && mode != "bytes") { std::fprintf(stderr, "supported modes: ump, bytes\n"); return 2; }
    std::error_code fsError;
    std::filesystem::create_directories(outDir, fsError);
    if (fsError) { std::fprintf(stderr, "cannot create output directory: %s\n", fsError.message().c_str()); return 2; }

    // A .clap on macOS is a bundle; its binary is Contents/MacOS/<bundle name without extension>.
    std::string base = bundle.substr(bundle.find_last_of('/') + 1); base = base.substr(0, base.rfind(".clap"));
    std::string binary = bundle + "/Contents/MacOS/" + base;
    CFURLRef bundleUrl = CFURLCreateFromFileSystemRepresentation(kCFAllocatorDefault, reinterpret_cast<const UInt8*>(bundle.c_str()), bundle.size(), true);
    if (bundleUrl) {
        CFBundleRef cfBundle = CFBundleCreate(kCFAllocatorDefault, bundleUrl);
        if (cfBundle) {
            CFURLRef executableUrl = CFBundleCopyExecutableURL(cfBundle);
            if (executableUrl) {
                char path[PATH_MAX];
                if (CFURLGetFileSystemRepresentation(executableUrl, true, reinterpret_cast<UInt8*>(path), sizeof(path))) { binary = path; }
                CFRelease(executableUrl);
            }
            CFRelease(cfBundle);
        }
        CFRelease(bundleUrl);
    }
    void* lib = dlopen(binary.c_str(), RTLD_NOW | RTLD_LOCAL);
    if (!lib) { std::fprintf(stderr, "dlopen failed: %s\n", dlerror()); return 1; }
    const auto* entry = static_cast<const clap_plugin_entry*>(dlsym(lib, "clap_entry"));
    if (!entry || !entry->init(bundle.c_str())) { std::fprintf(stderr, "clap_entry missing or init failed\n"); return 1; }
    const auto* factory = static_cast<const clap_plugin_factory*>(entry->get_factory(CLAP_PLUGIN_FACTORY_ID));
    if (!factory || factory->get_plugin_count(factory) <= wantIndex) { std::fprintf(stderr, "no plug-in in factory\n"); return 1; }
    const clap_plugin_descriptor* desc = factory->get_plugin_descriptor(factory, wantIndex);

    clap_host host {};
    host.clap_version = CLAP_VERSION; host.name = "clap_pitch_probe"; host.vendor = "MeloPresto"; host.url = ""; host.version = "0";
    host.get_extension = hostGetExtension; host.request_restart = hostRequestRestart; host.request_process = hostRequestProcess; host.request_callback = hostRequestCallback;

    const clap_plugin* plugin = factory->create_plugin(factory, &host, desc->id);
    if (!plugin || !plugin->init(plugin)) { std::fprintf(stderr, "create or init failed\n"); return 1; }

    // Optional normal patch controls: <parameter-id>=<plain-value> after the messages path.
    const auto* params = static_cast<const clap_plugin_params*>(plugin->get_extension(plugin, CLAP_EXT_PARAMS));
    std::vector<clap_event_param_value> paramEvents;
    for (int a = 6; a < argc; ++a) {
        const std::string arg = argv[a]; const size_t eq = arg.find('=');
        if (!params || eq == std::string::npos) return 2;
        const clap_id id = static_cast<clap_id>(std::stoul(arg.substr(0, eq)));
        const double value = std::stod(arg.substr(eq + 1));
        bool found = false; clap_param_info info {};
        for (uint32_t i = 0; i < params->count(plugin); ++i) {
            if (params->get_info(plugin, i, &info) && info.id == id) { found = true; break; }
        }
        if (!found || value < info.min_value || value > info.max_value) {
            for (uint32_t i = 0; i < params->count(plugin); ++i) { clap_param_info pi {}; if (params->get_info(plugin, i, &pi)) std::fprintf(stderr, "%u %s %.6f %.6f\n", pi.id, pi.name, pi.min_value, pi.max_value); }
            return 2;
        }
        clap_event_param_value e {}; e.header.size = sizeof(e); e.header.space_id = CLAP_CORE_EVENT_SPACE_ID;
        e.header.type = CLAP_EVENT_PARAM_VALUE; e.param_id = id; e.cookie = info.cookie;
        e.note_id = -1; e.port_index = -1; e.channel = -1; e.key = -1; e.value = value;
        paramEvents.push_back(e);
        std::fprintf(stderr, "patch parameter %u (%s) = %.9g\n", id, info.name, value);
    }
    if (!paramEvents.empty()) {
        g_blockEvents.clear(); for (auto& e : paramEvents) g_blockEvents.push_back(&e.header);
        clap_input_events input {nullptr, inSize, inGet}; clap_output_events output {nullptr, outPush};
        params->flush(plugin, &input, &output); g_blockEvents.clear();
    }
    const double sr = 48000.0; const uint32_t block = 512;
    const auto* ports = static_cast<const clap_plugin_audio_ports*>(plugin->get_extension(plugin, CLAP_EXT_AUDIO_PORTS));
    std::vector<uint32_t> inCh, outCh;
    if (ports) {
        for (uint32_t i = 0; i < ports->count(plugin, true); ++i) { clap_audio_port_info info {}; ports->get(plugin, i, true, &info); inCh.push_back(info.channel_count); }
        for (uint32_t i = 0; i < ports->count(plugin, false); ++i) { clap_audio_port_info info {}; ports->get(plugin, i, false, &info); outCh.push_back(info.channel_count); }
    }
    if (outCh.empty()) { outCh.push_back(2); }
    const auto* notePorts = static_cast<const clap_plugin_note_ports*>(plugin->get_extension(plugin, CLAP_EXT_NOTE_PORTS));
    uint32_t dialects = 0, preferred = 0;
    if (notePorts && notePorts->count(plugin, true) > 0) { clap_note_port_info info {}; notePorts->get(plugin, 0, true, &info); dialects = info.supported_dialects; preferred = info.preferred_dialect; }

    auto makeBuffers = [block](const std::vector<uint32_t>& ch, std::vector<std::vector<std::vector<float>>>& store, std::vector<std::vector<float*>>& ptrs, std::vector<clap_audio_buffer>& bufs) {
        store.resize(ch.size()); ptrs.resize(ch.size()); bufs.resize(ch.size());
        for (size_t p = 0; p < ch.size(); ++p) {
            store[p].assign(ch[p], std::vector<float>(block, 0.f)); ptrs[p].resize(ch[p]);
            for (uint32_t c = 0; c < ch[p]; ++c) { ptrs[p][c] = store[p][c].data(); }
            bufs[p] = clap_audio_buffer {}; bufs[p].data32 = ptrs[p].data(); bufs[p].channel_count = ch[p];
        }
    };
    std::vector<std::vector<std::vector<float>>> inStore, outStore; std::vector<std::vector<float*>> inPtrs, outPtrs; std::vector<clap_audio_buffer> inBufs, outBufs;
    makeBuffers(inCh, inStore, inPtrs, inBufs); makeBuffers(outCh, outStore, outPtrs, outBufs);

    clap_input_events inEvents {nullptr, inSize, inGet};
    clap_output_events outEvents {nullptr, outPush};

    std::string json = "{\n \"plugin_path\": \"" + esc(bundle) + "\",\n \"format\": \"CLAP\",\n \"name\": \"" + esc(desc->name ? desc->name : "") + "\",\n \"vendor\": \"" + esc(desc->vendor ? desc->vendor : "")
                       + "\",\n \"version\": \"" + esc(desc->version ? desc->version : "") + "\",\n \"note_dialects_supported\": " + std::to_string(dialects) + ",\n \"note_dialect_preferred\": " + std::to_string(preferred)
                       + ",\n \"sample_rate\": 48000,\n \"tests\": [";
    bool first = true; int rc = 0;
    std::vector<Test> all = mode == "mpe" || mode == "bytes" || mode == "ump" ? std::vector<Test> {} : tests();
    if (mode == "bytes") {
        if (argc < 6) { std::fprintf(stderr, "usage: clap_pitch_probe <plugin.clap> <out-dir> <plugin-index> bytes <messages file>\n"); return 2; }
        try { all.push_back(bytesTest(argv[5])); }
        catch (const std::exception& e) { std::fprintf(stderr, "%s\n", e.what()); return 2; }
    }
    if (mode == "ump") {
        try { all.push_back(umpTest(argv[5])); }
        catch (const std::exception& e) { std::fprintf(stderr, "%s\n", e.what()); return 2; }
        if ((dialects & CLAP_NOTE_DIALECT_MIDI2) == 0) {
            std::fprintf(stderr, "plug-in input dialects do not include MIDI 2.0 (mask=%u)\n", dialects);
            return 2;
        }
    }
    // CLAP MIDI events are sent only to a plug-in whose note port takes the MIDI or the MPE dialect.
    if (mode != "bytes" && mode != "ump" && (dialects & (CLAP_NOTE_DIALECT_MIDI | CLAP_NOTE_DIALECT_MIDI_MPE)) != 0) { for (const Test& t : mpeTests()) { all.push_back(t); } }
    for (const Test& t : all) {
        if (!plugin->activate(plugin, sr, 1, block)) { std::fprintf(stderr, "activate failed\n"); return 1; }
        for (int i = 0; i < 10; ++i) { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.005, false); if (g_wantCallback.exchange(false)) { plugin->on_main_thread(plugin); } }
        if (!plugin->start_processing(plugin)) return 3;
        std::vector<Ev> evs = t.events;
        std::stable_sort(evs.begin(), evs.end(), [](const Ev& a, const Ev& b) { return a.seconds < b.seconds || (a.seconds == b.seconds && a.order < b.order); });
        const int64_t frames = static_cast<int64_t>(sr * t.seconds);
        std::vector<float> mono; mono.reserve(static_cast<size_t>(frames)); float peak = 0.f; bool ok = true;
        g_receipts.rows.clear();g_seen.clear();
        for (int64_t pos = 0; pos < frames && ok; pos += block) {
            const uint32_t n = static_cast<uint32_t>(std::min<int64_t>(block, frames - pos));
            g_blockEvents.clear();g_frame=pos;
            for (Ev& e : evs) {
                const int64_t at = static_cast<int64_t>(e.seconds * sr);
                if (at >= pos && at < pos + n) {
                    if(e.isSysex){e.sysex.buffer=e.payload.data();e.sysex.size=static_cast<uint32_t>(e.payload.size());}
                    clap_event_header* h = e.isSysex ? &e.sysex.header : e.isMidi2 ? &e.midi2.header : e.isMidi ? &e.midi.header : e.isExpr ? &e.expr.header : &e.note.header;
                    h->time = static_cast<uint32_t>(at - pos); g_blockEvents.push_back(h);
                }
            }
            for (auto& p : outStore) { for (auto& c : p) { std::fill(c.begin(), c.end(), 0.f); } }
            clap_process proc {}; proc.steady_time = pos; proc.frames_count = n; proc.transport = nullptr;
            proc.audio_inputs = inBufs.empty() ? nullptr : inBufs.data(); proc.audio_inputs_count = static_cast<uint32_t>(inBufs.size());
            proc.audio_outputs = outBufs.data(); proc.audio_outputs_count = static_cast<uint32_t>(outBufs.size());
            proc.in_events = &inEvents; proc.out_events = &outEvents;
            const clap_process_status processStatus = plugin->process(plugin, &proc);
            if (processStatus == CLAP_PROCESS_ERROR) { std::fprintf(stderr, "CLAP process error at frame %lld\n", static_cast<long long>(pos)); ok = false; break; }
            const float* l = outStore[0][0].data(); const float* r = outCh[0] > 1 ? outStore[0][1].data() : l;
            for (uint32_t i = 0; i < n; ++i) { const float v = 0.5f * (l[i] + r[i]); if (!std::isfinite(l[i]) || !std::isfinite(r[i]) || !std::isfinite(v)) { std::fprintf(stderr, "nonfinite audio sample\n"); ok = false; } mono.push_back(v); peak = std::max(peak, std::fabs(v)); }
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0, true);
            if (g_wantCallback.exchange(false)) { plugin->on_main_thread(plugin); }
        }
        g_receipts.write(outDir+"/"+t.name+".input-events.txt");
        plugin->stop_processing(plugin);
        plugin->deactivate(plugin);
        std::ofstream f(outDir + "/" + t.name + ".f32", std::ios::binary);
        f.write(reinterpret_cast<const char*>(mono.data()), static_cast<std::streamsize>(mono.size() * sizeof(float)));
        if (!f) { std::fprintf(stderr, "failed to write audio output\n"); rc = 3; ok = false; }
        json += std::string(first ? "" : ",") + "\n  {\"name\": \"" + t.name + "\", \"what\": \"" + esc(t.what) + "\", \"ok\": " + (ok ? "true" : "false") + ", \"peak\": " + std::to_string(peak) + "}";
        first = false;
        std::fprintf(stderr, "%s ok=%d peak=%g\n", t.name.c_str(), ok ? 1 : 0, peak);
        if (!ok) { rc = 3; }
    }
    json += "]\n}\n";
    std::ofstream probe(outDir + "/probe.json"); probe << json;
    if (!probe) { std::fprintf(stderr, "failed to write probe.json\n"); rc = 3; }
    plugin->destroy(plugin);
    entry->deinit();
    return rc;
}
