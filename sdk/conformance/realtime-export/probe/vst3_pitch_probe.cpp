/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * vst3_pitch_probe: a headless VST3 host that measures what a synthesizer
 * plug-in does with each form of per-note pitch. It is a measuring tool, not
 * the product host; the product host is sdk/audio/vst3-host.
 *
 * Loads one unmodified VST3 instrument and renders single notes under several
 * pitch-delivery methods, writing raw mono float32 audio per test plus a JSON
 * description of what the plug-in advertises. A separate script measures the
 * sounding fundamental of each render.
 *
 * Usage: vst3_pitch_probe <plugin.vst3> <output-directory> [class-index] [all|mpe|delay] [bend-range-cents] [mcm]
 *   all:   every test on one instance (default).
 *   mpe:   only the MPE (MIDI Polyphonic Expression) tests, on a just-loaded instance.
 *   mts:   MTS-ESP (ODDSound's shared tuning table). This program registers as the
 *          master, sets the table and plays key 69: with no table, with every key
 *          50 cents sharp, with the table changed under a held note, and with two
 *          channels given two tunings of one key. Needs a build with the MTS-ESP
 *          sources and libMTS installed where its clients look for it.
 *   delay: one note per test with its pitch bend 0, 1, 16, 64, 256 and 960 samples
 *          after the note-on, sized for bend-range-cents; "mcm" sends the MPE
 *          configuration message first.
 */
#include "pluginterfaces/base/funknown.h"
#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "pluginterfaces/vst/ivsteditcontroller.h"
#include "pluginterfaces/vst/ivstevents.h"
#include "pluginterfaces/vst/ivstnoteexpression.h"
#include "pluginterfaces/vst/ivstmidicontrollers.h"
#include "pluginterfaces/vst/ivstprocesscontext.h"
#include "public.sdk/source/vst/hosting/eventlist.h"
#include "public.sdk/source/vst/hosting/hostclasses.h"
#include "public.sdk/source/vst/hosting/module.h"
#include "public.sdk/source/vst/hosting/parameterchanges.h"
#include "public.sdk/source/vst/hosting/plugprovider.h"
#include "public.sdk/source/vst/hosting/processdata.h"
#include "public.sdk/source/vst/utility/stringconvert.h"

#include <dlfcn.h>
#include <CoreFoundation/CoreFoundation.h>
#if defined(MELO_WITH_MTS_ESP)
#include "libMTSMaster.h"
#endif
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <string>
#include <vector>

using namespace Steinberg;
using namespace Steinberg::Vst;

namespace {

struct Plug {
    VST3::Hosting::Module::Ptr module;
    IPtr<PlugProvider> provider;
    IPtr<IComponent> component;
    IPtr<IAudioProcessor> processor;
    IPtr<IEditController> controller;
    std::string name, vendor, subcats, sdk;
};

bool load(const std::string& path, Plug& plug, int wantIndex)
{
    std::string error;
    plug.module = VST3::Hosting::Module::create(path, error);
    if (!plug.module) { std::fprintf(stderr, "module load failed: %s\n", error.c_str()); return false; }
    const auto factory = plug.module->getFactory();
    int idx = 0;
    for (const auto& info : factory.classInfos()) {
        if (info.category() == kVstAudioEffectClass) {
            if (idx++ != wantIndex) { continue; }
            plug.provider = owned(new PlugProvider(factory, info, true));
            plug.name = info.name(); plug.vendor = info.vendor();
            plug.subcats = info.subCategoriesString(); plug.sdk = info.sdkVersion();
            break;
        }
    }
    if (!plug.provider || !plug.provider->initialize()) { std::fprintf(stderr, "plug provider initialize failed\n"); return false; }
    plug.component = plug.provider->getComponentPtr();
    plug.controller = plug.provider->getControllerPtr();
    plug.processor = FUnknownPtr<IAudioProcessor>(plug.component);
    return plug.component && plug.processor;
}

struct TimedEvent { double seconds; Event e; };

Event noteOn(int32 id, int16 pitch, float tuning)
{
    Event e {}; e.type = Event::kNoteOnEvent; e.noteOn.noteId = id; e.noteOn.pitch = pitch;
    e.noteOn.tuning = tuning; e.noteOn.velocity = 0.8f; e.noteOn.channel = 0; e.noteOn.length = 0; return e;
}
Event noteOff(int32 id, int16 pitch)
{
    Event e {}; e.type = Event::kNoteOffEvent; e.noteOff.noteId = id; e.noteOff.pitch = pitch;
    e.noteOff.channel = 0; e.noteOff.velocity = 0.0f; return e;
}
Event expression(int32 id, NoteExpressionTypeID type, double value)
{
    Event e {}; e.type = Event::kNoteExpressionValueEvent; e.noteExpressionValue.noteId = id;
    e.noteExpressionValue.typeId = type; e.noteExpressionValue.value = value; return e;
}

struct TimedBend { double seconds; int16 channel; double value; int16 ctrl = kPitchBend; };
// One MIDI registered-parameter write on a channel: CC 101, CC 100, CC 6, a few samples apart so their order is kept.
void rpn(std::vector<TimedBend>& v, double t, int16 ch, int lsb, int value) { v.push_back({t, ch, 0.0, 101}); v.push_back({t + 0.0005, ch, lsb / 127.0, 100}); v.push_back({t + 0.0010, ch, value / 127.0, 6}); }
double bendFor(double cents, double rangeCents) { return 0.5 + cents / (2.0 * rangeCents); }
// One change to the MTS-ESP table at a time in the render. kind 0: every key
// `cents` from its 12-TET pitch; 1: one key; 2: one key on one MIDI channel.
struct TableAction { double seconds; int kind; double cents; int key; int channel; };
struct Test { std::string name; std::string what; std::vector<TimedEvent> events; std::vector<TimedBend> bends; std::vector<TableAction> tables; };
double keyHz(int key, double cents) { return 440.0 * std::pow(2.0, (key - 69) / 12.0 + cents / 1200.0); }
void applyTable(const TableAction& a)
{
#if defined(MELO_WITH_MTS_ESP)
    if (a.kind == 0) { double all[128]; for (int k = 0; k < 128; ++k) { all[k] = keyHz(k, a.cents); } MTS_SetNoteTunings(all); }
    else if (a.kind == 1) { MTS_SetNoteTuning(keyHz(a.key, a.cents), static_cast<char>(a.key)); }
    else if (a.kind == 2) { MTS_SetMultiChannel(true, static_cast<signed char>(a.channel)); MTS_SetMultiChannelNoteTuning(keyHz(a.key, a.cents), static_cast<char>(a.key), static_cast<signed char>(a.channel)); }
#else
    (void)a;
#endif
}
Event onCh(Event e, int16 ch) { if (e.type == Event::kNoteOnEvent) { e.noteOn.channel = ch; } else { e.noteOff.channel = ch; } return e; }

double tuningNorm(double cents) { return 0.5 + cents / 24000.0; }

std::vector<Test> delayTests(double rangeCents, bool sendConfiguration);
std::vector<Test> mtsTests();

std::vector<Test> tests()
{
    std::vector<Test> t;
    t.push_back({"t0_key69_plain", "note-on key 69, tuning field 0", {{0.05, noteOn(1, 69, 0.f)}, {1.9, noteOff(1, 69)}}});
    t.push_back({"t1_key69_noteon_tuning_plus50", "note-on key 69, tuning field +50 cents", {{0.05, noteOn(1, 69, 50.f)}, {1.9, noteOff(1, 69)}}});
    t.push_back({"t2_key69_noteon_tuning_minus31", "note-on key 69, tuning field -31.2 cents", {{0.05, noteOn(1, 69, -31.2f)}, {1.9, noteOff(1, 69)}}});
    t.push_back({"t3_key69_expr_plus50_at_start", "note-on key 69, tuning 0, tuning note expression +50 cents at the note-on offset",
                 {{0.05, noteOn(1, 69, 0.f)}, {0.05, expression(1, kTuningTypeID, tuningNorm(50))}, {1.9, noteOff(1, 69)}}});
    t.push_back({"t4_key69_expr_plus50_at_1s", "note-on key 69, tuning 0, tuning note expression +50 cents at 1.0 s (held-note retune)",
                 {{0.05, noteOn(1, 69, 0.f)}, {1.0, expression(1, kTuningTypeID, tuningNorm(50))}, {1.9, noteOff(1, 69)}}});
    t.push_back({"t5_key69_both_plus50_plus20", "note-on key 69, tuning field +50, plus tuning note expression +20 at the note-on offset",
                 {{0.05, noteOn(1, 69, 50.f)}, {0.05, expression(1, kTuningTypeID, tuningNorm(20))}, {1.9, noteOff(1, 69)}}});
    t.push_back({"t6_key60_plain", "note-on key 60, tuning field 0", {{0.05, noteOn(1, 60, 0.f)}, {1.9, noteOff(1, 60)}}});
    t.push_back({"t7_two_notes_same_key", "two note-ons on key 69 with different note ids: tuning 0 and +50 cents (same key, two pitches)",
                 {{0.05, noteOn(1, 69, 0.f)}, {0.05, noteOn(2, 69, 50.f)}, {1.9, noteOff(1, 69)}, {1.9, noteOff(2, 69)}}});
    t.push_back({"t8_key69_pitchbend_0p75", "note-on key 69 channel 0, MIDI pitch bend at three quarters (via the plug-in's MIDI mapping) from 0.02 s",
                 {{0.05, noteOn(1, 69, 0.f)}, {1.9, noteOff(1, 69)}}, {{0.02, 0, 0.75}}});
    t.push_back({"t9_two_channels_two_bends", "key 69 on channel 1 with bend 0.5 (none) and key 69 on channel 2 with bend 0.75, both held (per-channel pitch test)",
                 {{0.05, onCh(noteOn(1, 69, 0.f), 1)}, {0.05, onCh(noteOn(2, 69, 0.f), 2)}, {1.9, onCh(noteOff(1, 69), 1)}, {1.9, onCh(noteOff(2, 69), 2)}},
                 {{0.02, 1, 0.5}, {0.02, 2, 0.75}}});
    {
        // MPE: the MPE configuration message (registered parameter 6 on the master channel, 15 member channels),
        // a per-note bend range of 4800 cents on two member channels, then one note per member channel.
        Test m0 {"m0_mpe_no_range_message", "MPE switched on by message, NO bend-range message; key 69 on member channel 1 and on member channel 2, bends sent before the note-ons sized for a 4800-cent range (+50 and -31.2 cents if the range is 4800; +25 and -15.6 if it is 2400)", {}, {}};
        for (int16 ch = 0; ch < 4; ++ch) { m0.bends.push_back({0.0, ch, 0.5}); }
        rpn(m0.bends, 0.010, 0, 6, 15);
        m0.bends.push_back({0.035, 1, bendFor(50.0, 4800.0)});
        m0.bends.push_back({0.035, 2, bendFor(-31.2, 4800.0)});
        m0.events = {{0.06, onCh(noteOn(1, 69, 0.f), 1)}, {0.06, onCh(noteOn(2, 69, 0.f), 2)}, {1.9, onCh(noteOff(1, 69), 1)}, {1.9, onCh(noteOff(2, 69), 2)}};
        t.push_back(m0);
        Test m1 {"m1_mpe_bend_before_note", "MPE switched on by message; key 69 on member channel 1 bent +50 cents and key 69 on member channel 2 bent -31.2 cents, bends sent BEFORE the note-ons", {}, {}};
        for (int16 ch = 0; ch < 4; ++ch) { m1.bends.push_back({0.0, ch, 0.5}); }
        rpn(m1.bends, 0.010, 0, 6, 15);
        rpn(m1.bends, 0.020, 1, 0, 48);
        rpn(m1.bends, 0.024, 2, 0, 48);
        m1.bends.push_back({0.035, 1, bendFor(50.0, 4800.0)});
        m1.bends.push_back({0.035, 2, bendFor(-31.2, 4800.0)});
        m1.events = {{0.06, onCh(noteOn(1, 69, 0.f), 1)}, {0.06, onCh(noteOn(2, 69, 0.f), 2)}, {1.9, onCh(noteOff(1, 69), 1)}, {1.9, onCh(noteOff(2, 69), 2)}};
        t.push_back(m1);
        Test m2 {"m2_mpe_bend_after_note", "MPE still on; same two notes, bends reset first, then sent 20 ms AFTER the note-ons", {}, {}};
        for (int16 ch = 0; ch < 4; ++ch) { m2.bends.push_back({0.0, ch, 0.5}); }
        m2.events = m1.events;
        m2.bends.push_back({0.08, 1, bendFor(50.0, 4800.0)});
        m2.bends.push_back({0.08, 2, bendFor(-31.2, 4800.0)});
        t.push_back(m2);
        Test m3 {"m3_mpe_range_set_to_1200", "MPE on; bend range set by message to 1200 cents on both member channels; same two notes, bends sized for 1200 cents and sent 20 ms after the note-ons (+50 and -31.2 if the range message is obeyed; +200 and -124.8 if the range stayed 4800)", {}, {}};
        for (int16_t ch = 0; ch < 4; ++ch) { m3.bends.push_back({0.0, ch, 0.5}); }
        rpn(m3.bends, 0.010, 1, 0, 12);
        rpn(m3.bends, 0.014, 2, 0, 12);
        m3.events = m1.events;
        m3.bends.push_back({0.08, 1, bendFor(50.0, 1200.0)});
        m3.bends.push_back({0.08, 2, bendFor(-31.2, 1200.0)});
        t.push_back(m3);
    }
    return t;
}

// Bend-after-note-on timing: one note on member channel 1, bend of +50 cents sent d samples after the note-on.
std::vector<Test> mtsTests()
{
    std::vector<Test> t;
    const TableAction equal {0.0, 0, 0.0, 0, 0};
    t.push_back({"s0_mts_equal_table", "MTS-ESP master registered, table at 12-TET; note-on key 69 (the reference)", {{0.05, noteOn(1, 69, 0.f)}, {1.9, noteOff(1, 69)}}, {}, {equal}});
    t.push_back({"s1_mts_all_keys_plus50", "table set to every key 50 cents sharp before the note; note-on key 69 (+50 if the plug-in reads the table when a note starts)", {{0.05, noteOn(1, 69, 0.f)}, {1.9, noteOff(1, 69)}}, {}, {{0.0, 0, 50.0, 0, 0}}});
    t.push_back({"s2_mts_held_note_retuned", "table at 12-TET; note-on key 69; at 1.0 s key 69 alone is set 50 cents sharp while the note is held (late window +50 if a held note follows the table)", {{0.05, noteOn(1, 69, 0.f)}, {1.9, noteOff(1, 69)}}, {}, {equal, {1.0, 1, 50.0, 69, 0}}});
    t.push_back({"s3_mts_one_key_minus31", "table at 12-TET but key 69 alone 31.2 cents flat; note-on key 69", {{0.05, noteOn(1, 69, 0.f)}, {1.9, noteOff(1, 69)}}, {}, {equal, {0.0, 1, -31.2, 69, 0}}});
    t.push_back({"s4_mts_two_channels_two_tunings", "per-channel tables: key 69 is 50 cents sharp on channel 1 and 31.2 cents flat on channel 2; key 69 held on both channels (two pitches if the plug-in reads per-channel tables)",
                 {{0.05, onCh(noteOn(1, 69, 0.f), 1)}, {0.05, onCh(noteOn(2, 69, 0.f), 2)}, {1.9, onCh(noteOff(1, 69), 1)}, {1.9, onCh(noteOff(2, 69), 2)}}, {}, {equal, {0.0, 2, 50.0, 69, 1}, {0.0, 2, -31.2, 69, 2}}});
    t.push_back({"s6_mts_neighbour_key_carries_second_pitch", "table at 12-TET but key 70 alone set to the pitch of key 69 less 31.2 cents; keys 69 and 70 held together (0 and -31.2 if a neighbouring key can carry a second pitch close to the first)",
                 {{0.05, noteOn(1, 69, 0.f)}, {0.05, noteOn(2, 70, 0.f)}, {1.9, noteOff(1, 69)}, {1.9, noteOff(2, 70)}}, {}, {equal, {0.0, 1, -131.2, 70, 0}}});
    t.push_back({"s8_mts_neighbour_key_alone", "table at 12-TET but key 70 alone set to the pitch of key 69; note-on key 70 only (0, and a spectrum to compare with s0: what else the plug-in ties to the key number)",
                 {{0.05, noteOn(1, 70, 0.f)}, {1.9, noteOff(1, 70)}}, {}, {equal, {0.0, 1, -100.0, 70, 0}}});
    t.push_back({"s7_mts_one_channel_table", "per-channel table: key 69 is 50 cents sharp on channel 1 only, the main table at 12-TET; one note, key 69 on channel 1 (+50 if the plug-in reads per-channel tables)",
                 {{0.05, onCh(noteOn(1, 69, 0.f), 1)}, {1.9, onCh(noteOff(1, 69), 1)}}, {}, {equal, {0.0, 2, 50.0, 69, 1}}});
    t.push_back({"s5_mts_equal_again", "table back at 12-TET; note-on key 69 (0 if the plug-in follows the table back)", {{0.05, noteOn(1, 69, 0.f)}, {1.9, noteOff(1, 69)}}, {}, {equal}});
    return t;
}

std::vector<Test> delayTests(double rangeCents, bool sendConfiguration)
{
    std::vector<Test> t;
    const int delays[] = {0, 1, 16, 64, 256, 960};
    const double noteSample = 2880.0; // 0.06 s at 48 kHz
    for (int d : delays) {
        Test x {"d" + std::to_string(d) + "_bend_" + std::to_string(d) + "_samples_after_note_on",
                "key 69 on member channel 1; pitch bend of +50 cents sent " + std::to_string(d) + " samples after the note-on (0 = same sample offset)", {}, {}};
        x.bends.push_back({0.0, 1, 0.5});
        if (sendConfiguration) { rpn(x.bends, 0.010, 0, 6, 15); }
        x.events = {{(noteSample + 0.5) / 48000.0, onCh(noteOn(1, 69, 0.f), 1)}, {1.9, onCh(noteOff(1, 69), 1)}};
        x.bends.push_back({(noteSample + d + 0.5) / 48000.0, 1, bendFor(50.0, rangeCents)});
        t.push_back(x);
    }
    return t;
}

bool render(Plug& plug, const Test& test, double sr, int32 block, const std::string& outPath, float& peak)
{
    ProcessSetup setup {};
    setup.processMode = kOffline; setup.symbolicSampleSize = kSample32; setup.maxSamplesPerBlock = block; setup.sampleRate = sr;
    if (plug.processor->setupProcessing(setup) != kResultOk) { std::fprintf(stderr, "setupProcessing failed\n"); return false; }
    const int32 nOut = plug.component->getBusCount(kAudio, kOutput);
    const int32 nIn = plug.component->getBusCount(kAudio, kInput);
    for (int32 i = 0; i < nOut; ++i) { plug.component->activateBus(kAudio, kOutput, i, i == 0); }
    for (int32 i = 0; i < nIn; ++i) { plug.component->activateBus(kAudio, kInput, i, false); }
    plug.component->activateBus(kEvent, kInput, 0, true);
    if (plug.component->setActive(true) != kResultOk) { std::fprintf(stderr, "setActive failed\n"); return false; }
    plug.processor->setProcessing(true);

    HostProcessData data;
    data.prepare(*plug.component, block, kSample32);
    EventList events(64);
    ParameterChanges changes; changes.setMaxParameters(64);
    ProcessContext ctx {};
    ctx.sampleRate = sr; ctx.tempo = 120.0; ctx.timeSigNumerator = 4; ctx.timeSigDenominator = 4;
    ctx.state = ProcessContext::kPlaying | ProcessContext::kTempoValid | ProcessContext::kTimeSigValid;
    data.processContext = &ctx; data.inputEvents = &events; data.inputParameterChanges = &changes; data.processMode = kOffline;

    const int32 frames = static_cast<int32>(sr * 2.5);
    std::vector<float> mono; mono.reserve(frames);
    peak = 0.f; bool ok = true;
    for (int32 pos = 0; pos < frames && ok;) {
        const int32 n = std::min(block, frames - pos);
        events.clear(); changes.clearQueue();
        // The table changes at the start of the block that holds its time.
        for (const TableAction& a : test.tables) {
            const int32 at = static_cast<int32>(a.seconds * sr);
            if (at >= pos && at < pos + n) { applyTable(a); }
        }
        for (const TimedEvent& t : test.events) {
            const int32 at = static_cast<int32>(t.seconds * sr);
            if (at >= pos && at < pos + n) { Event e = t.e; e.sampleOffset = at - pos; events.addEvent(e); }
        }
        FUnknownPtr<IMidiMapping> mm(plug.controller);
        for (const TimedBend& b : test.bends) {
            const int32 at = static_cast<int32>(b.seconds * sr);
            ParamID pid = 0;
            if (at >= pos && at < pos + n && mm && mm->getMidiControllerAssignment(0, b.channel, b.ctrl, pid) == kResultOk) {
                int32 idx = 0;
                if (IParamValueQueue* q = changes.addParameterData(pid, idx)) { int32 pidx = 0; q->addPoint(at - pos, b.value, pidx); }
            }
        }
        for (int32 b = 0; b < data.numOutputs; ++b) {
            for (int32 c = 0; c < data.outputs[b].numChannels; ++c) {
                if (data.outputs[b].channelBuffers32 && data.outputs[b].channelBuffers32[c]) {
                    std::memset(data.outputs[b].channelBuffers32[c], 0, sizeof(float) * static_cast<size_t>(n));
                }
            }
        }
        data.numSamples = n;
        ctx.projectTimeSamples = pos;
        ok = plug.processor->process(data) == kResultOk;
        // Let the plug-in's main-thread callbacks run, as they would in a real host with an event loop.
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0, true);
        if (ok && data.numOutputs > 0 && data.outputs[0].numChannels > 0) {
            float* l = data.outputs[0].channelBuffers32[0];
            float* r = data.outputs[0].numChannels > 1 ? data.outputs[0].channelBuffers32[1] : l;
            for (int32 i = 0; i < n; ++i) {
                const float v = 0.5f * (l[i] + r[i]);
                mono.push_back(std::isfinite(v) ? v : 0.f);
                peak = std::max(peak, std::fabs(v));
            }
        }
        pos += n;
    }
    plug.processor->setProcessing(false);
    plug.component->setActive(false);
    data.unprepare();
    std::ofstream f(outPath, std::ios::binary);
    f.write(reinterpret_cast<const char*>(mono.data()), static_cast<std::streamsize>(mono.size() * sizeof(float)));
    return ok;
}

std::string esc(const std::string& s)
{
    std::string o; for (char c : s) { if (c == '"' || c == '\\') { o += '\\'; } if (static_cast<unsigned char>(c) >= 0x20) { o += c; } } return o;
}

} // namespace

int main(int argc, char** argv)
{
    if (argc < 3) { std::fprintf(stderr, "usage: vst3_pitch_probe <plugin.vst3> <out-dir> [class-index]\n"); return 2; }
    const std::string path = argv[1], outDir = argv[2];
    const int classIndex = argc > 3 ? std::atoi(argv[3]) : 0;
    const std::string mode = argc > 4 ? argv[4] : "all"; // "mpe": only the MPE tests, on a just-loaded instance
    HostApplication host;
    PluginContextFactory::instance().setPluginContext(&host);
    int rc = 0;
    {
        Plug plug;
        if (!load(path, plug, classIndex)) { PluginContextFactory::instance().setPluginContext(nullptr); return 1; }
        std::string json = "{\n";
        json += " \"plugin_path\": \"" + esc(path) + "\",\n \"name\": \"" + esc(plug.name) + "\",\n \"vendor\": \"" + esc(plug.vendor) + "\",\n";
        json += " \"subcategories\": \"" + esc(plug.subcats) + "\",\n \"sdk_version\": \"" + esc(plug.sdk) + "\",\n";
        json += " \"event_input_buses\": " + std::to_string(plug.component->getBusCount(kEvent, kInput)) + ",\n";
        json += " \"audio_output_buses\": " + std::to_string(plug.component->getBusCount(kAudio, kOutput)) + ",\n";
        json += " \"parameter_count\": " + std::to_string(plug.controller ? plug.controller->getParameterCount() : -1) + ",\n";
        FUnknownPtr<INoteExpressionController> nec(plug.controller);
        json += std::string(" \"has_note_expression_controller\": ") + (nec ? "true" : "false") + ",\n \"note_expressions\": [";
        if (nec) {
            const int32 count = nec->getNoteExpressionCount(0, 0);
            for (int32 i = 0; i < count; ++i) {
                NoteExpressionTypeInfo info {};
                if (nec->getNoteExpressionInfo(0, 0, i, info) != kResultOk) { continue; }
                json += std::string(i ? "," : "") + "\n  {\"type_id\": " + std::to_string(info.typeId) + ", \"title\": \""
                        + esc(Vst::StringConvert::convert(info.title)) + "\", \"min\": " + std::to_string(info.valueDesc.minimum)
                        + ", \"max\": " + std::to_string(info.valueDesc.maximum) + ", \"steps\": " + std::to_string(info.valueDesc.stepCount) + "}";
            }
        }
        json += "],\n";
        FUnknownPtr<IMidiMapping> mm(plug.controller);
        json += std::string(" \"has_midi_mapping\": ") + (mm ? "true" : "false") + ",\n";
        if (mm) {
            ParamID pid = 0;
            const bool pb = mm->getMidiControllerAssignment(0, 0, kPitchBend, pid) == kResultOk;
            json += std::string(" \"pitch_bend_mapped_to_parameter\": ") + (pb ? std::to_string(pid) : "null") + ",\n";
            ParamID q = 0;
            const bool pb2 = mm->getMidiControllerAssignment(0, 2, kPitchBend, q) == kResultOk;
            const bool c101 = mm->getMidiControllerAssignment(0, 0, 101, q) == kResultOk;
            const bool c6 = mm->getMidiControllerAssignment(0, 0, 6, q) == kResultOk;
            json += std::string(" \"pitch_bend_mapped_on_channel_2\": ") + (pb2 ? "true" : "false") + ",\n \"cc101_mapped\": " + (c101 ? "true" : "false") + ",\n \"cc6_mapped\": " + (c6 ? "true" : "false") + ",\n";
        }
        json += " \"sample_rate\": 48000,\n \"tests\": [";
        bool first = true;
        for (int i = 0; i < 20; ++i) { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.005, false); }
        const double delayRange = argc > 5 ? std::atof(argv[5]) : 4800.0;
        const bool delayConfig = argc > 6 && std::string(argv[6]) == "mcm";
        // Ask the loader, as ODDSound's client and master code do, so that a library found through DYLD_LIBRARY_PATH counts.
        void* const mtsHandle = dlopen("/Library/Application Support/MTS-ESP/libMTS.dylib", RTLD_NOW);
        const bool mtsLibrary = mtsHandle != nullptr;
        bool mtsMaster = false;
        if (mode == "mts") {
#if defined(MELO_WITH_MTS_ESP)
            // Never displace a master that is already registered.
            if (mtsLibrary && MTS_CanRegisterMaster()) { MTS_RegisterMaster(); mtsMaster = true; }
#endif
            std::fprintf(stderr, "MTS-ESP library present=%d master registered=%d\n", mtsLibrary ? 1 : 0, mtsMaster ? 1 : 0);
        }
        const std::vector<Test> all = mode == "delay" ? delayTests(delayRange, delayConfig) : mode == "mts" ? mtsTests() : tests();
        for (const Test& t : all) {
            if (mode == "mpe" && t.name[0] != 'm') { continue; }
            float peak = 0.f;
            const std::string raw = outDir + "/" + t.name + ".f32";
            const bool ok = render(plug, t, 48000.0, 512, raw, peak);
            json += std::string(first ? "" : ",") + "\n  {\"name\": \"" + t.name + "\", \"what\": \"" + esc(t.what) + "\", \"ok\": "
                    + (ok ? "true" : "false") + ", \"peak\": " + std::to_string(peak) + "}";
            first = false;
            std::fprintf(stderr, "%s ok=%d peak=%g\n", t.name.c_str(), ok ? 1 : 0, peak);
            if (!ok) { rc = 3; }
        }
        json += "]";
        if (mode == "mts") {
            int clients = -1;
#if defined(MELO_WITH_MTS_ESP)
            if (mtsMaster) { clients = MTS_GetNumClients(); MTS_DeregisterMaster(); }
#endif
            json += std::string(",\n \"mts_library_present\": ") + (mtsLibrary ? "true" : "false") + ",\n \"mts_master_registered\": "
                    + (mtsMaster ? "true" : "false") + ",\n \"mts_clients\": " + std::to_string(clients);
        }
        json += "\n}\n";
        std::ofstream(outDir + "/probe.json") << json;
        plug.processor = nullptr; plug.component = nullptr; plug.controller = nullptr; plug.provider = nullptr; plug.module = nullptr;
    }
    PluginContextFactory::instance().setPluginContext(nullptr);
    return rc;
}
