/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * melo_synth_vst3_host_check — a headless VST3 host that loads the built
 * MeloPresto Synth.vst3 bundle through the SDK hosting classes (exactly what MuseScore
 * does) and drives it with real VST3 events:
 *
 *  - the controller advertises the eight frozen parameters and the three note
 *    expression types (kTuningTypeID + melo.note.nPer/nGen with the
 *    Kernel-declared discrete-step bounds);
 *  - processing at every (sample rate × block size) of the matrix renders
 *    finite, non-silent audio from a Note On with tuning, lattice identity and
 *    a per-note tuning expression, and the output is bit-identical across
 *    block sizes and across real-time / offline process modes;
 *  - setActive(false)/setActive(true) and setupProcessing cycles;
 *  - component getState → controller setComponentState → component setState
 *    round trip (parameters survive).
 *
 * Usage: melo_synth_vst3_host_check <MeloPresto Synth.vst3> [report.txt]
 *        melo_synth_vst3_host_check --expect-refusal <MeloPresto Synth.vst3>
 *
 * --expect-refusal checks a bundle whose Contents/Resources/melo_sound_library.json
 * is missing or unreadable: the plug-in must refuse initialization cleanly
 * (the provider's initialize fails; the module loads and unloads).
 */

#include "pluginterfaces/base/funknown.h"
#include "pluginterfaces/vst/ivstaudioprocessor.h"
#include "pluginterfaces/vst/ivsteditcontroller.h"
#include "pluginterfaces/vst/ivstevents.h"
#include "pluginterfaces/vst/ivstnoteexpression.h"
#include "pluginterfaces/vst/ivstprocesscontext.h"
#include "public.sdk/source/common/memorystream.h"
#include "public.sdk/source/vst/hosting/eventlist.h"
#include "public.sdk/source/vst/hosting/hostclasses.h"
#include "public.sdk/source/vst/hosting/module.h"
#include "public.sdk/source/vst/hosting/parameterchanges.h"
#include "public.sdk/source/vst/hosting/pluginterfacesupport.h"
#include "public.sdk/source/vst/hosting/plugprovider.h"
#include "public.sdk/source/vst/hosting/processdata.h"
#include "public.sdk/source/vst/utility/stringconvert.h"

#include "pluginterfaces/gui/iplugview.h"

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <string>
#include <vector>

using namespace Steinberg;
using namespace Steinberg::Vst;

#if defined(__APPLE__)
extern "C" void* melo_host_check_make_nsview(int width, int height);
extern "C" int melo_host_check_nsview_subview_count(void* view);
extern "C" void melo_host_check_nsview_controls(void* view, int* sliders, int* popups);
extern "C" int melo_host_check_nsview_drive_first_slider(void* view, double value, unsigned* tag);
extern "C" void melo_host_check_release_nsview(void* view);
#endif

namespace {

int g_failures = 0;
std::ofstream g_report;

void check(bool ok, const std::string& what)
{
    if (!ok) {
        ++g_failures;
        std::fprintf(stderr, "FAIL: %s\n", what.c_str());
    } else {
        std::printf("ok: %s\n", what.c_str());
    }
    if (g_report.is_open()) {
        g_report << (ok ? "ok: " : "FAIL: ") << what << "\n";
    }
}

constexpr ParamID kParamVolume = 0x4A530001u;
constexpr ParamID kParamArousal = 0x4A530010u;
constexpr ParamID kParamBlue = 0x4A530011u;
constexpr ParamID kParamGen = 0x4A530020u;
constexpr ParamID kParamPer = 0x4A530021u;
constexpr ParamID kParamToneX = 0x4A530022u;
constexpr ParamID kParamToneY = 0x4A530023u;
constexpr ParamID kParamInstrument = 0x4A530030u;
constexpr NoteExpressionTypeID kNPer = 100000u;
constexpr NoteExpressionTypeID kNGen = 100001u;

struct Plug {
    VST3::Hosting::Module::Ptr module;
    IPtr<PlugProvider> provider;
    IPtr<IComponent> component;
    IPtr<IAudioProcessor> processor;
    IPtr<IEditController> controller;
};

bool load(const std::string& path, Plug& plug)
{
    std::string error;
    plug.module = VST3::Hosting::Module::create(path, error);
    if (!plug.module) {
        std::fprintf(stderr, "module load failed: %s\n", error.c_str());
        return false;
    }
    const auto factory = plug.module->getFactory();
    for (const auto& info : factory.classInfos()) {
        if (info.category() == kVstAudioEffectClass) {
            plug.provider = owned(new PlugProvider(factory, info, true));
            break;
        }
    }
    if (!plug.provider || !plug.provider->initialize()) {
        std::fprintf(stderr, "plug provider initialize failed\n");
        return false;
    }
    plug.component = plug.provider->getComponentPtr();
    plug.controller = plug.provider->getControllerPtr();
    plug.processor = FUnknownPtr<IAudioProcessor>(plug.component);
    return plug.component && plug.controller && plug.processor;
}

Event noteOn(int32 offset, int32 id, int16 pitch, float tuning, float vel)
{
    Event e {};
    e.type = Event::kNoteOnEvent;
    e.sampleOffset = offset;
    e.noteOn.noteId = id;
    e.noteOn.pitch = pitch;
    e.noteOn.tuning = tuning;
    e.noteOn.velocity = vel;
    e.noteOn.channel = 0;
    e.noteOn.length = 0;
    return e;
}

Event noteOff(int32 offset, int32 id, int16 pitch)
{
    Event e {};
    e.type = Event::kNoteOffEvent;
    e.sampleOffset = offset;
    e.noteOff.noteId = id;
    e.noteOff.pitch = pitch;
    e.noteOff.channel = 0;
    e.noteOff.velocity = 0.0f;
    return e;
}

Event expression(int32 offset, int32 id, NoteExpressionTypeID type, double value)
{
    Event e {};
    e.type = Event::kNoteExpressionValueEvent;
    e.sampleOffset = offset;
    e.noteExpressionValue.noteId = id;
    e.noteExpressionValue.typeId = type;
    e.noteExpressionValue.value = value;
    return e;
}

struct TimedEvent { double seconds; Event e; ParamID param = 0; double paramValue = 0; bool isParam = false; };

std::vector<TimedEvent> script()
{
    std::vector<TimedEvent> s;
    s.push_back({0.000, noteOn(0, 1, 57, 20.0f, 0.9f)});
    s.push_back({0.000, expression(0, 1, kNPer, 64.0 / 127.0)});
    s.push_back({0.000, expression(0, 1, kNGen, 13.0 / 34.0)});
    s.push_back({0.050, noteOn(0, 2, 64, -12.5f, 0.7f)});
    s.push_back({0.200, expression(0, 1, kTuningTypeID, 0.5 - 40.0 / 24000.0)});
    TimedEvent p; p.seconds = 0.300; p.isParam = true; p.param = kParamBlue; p.paramValue = 0.9;
    s.push_back(p);
    TimedEvent a; a.seconds = 0.350; a.isParam = true; a.param = kParamArousal; a.paramValue = 0.8;
    s.push_back(a);
    s.push_back({0.500, noteOff(0, 1, 57)});
    s.push_back({0.650, noteOff(0, 2, 64)});
    return s;
}

MemoryStream g_initialState;

// Render one second at (sr, block, mode) and return interleaved bytes + peak.
// The initial component state is restored first so every render starts from
// the same parameters (setState is exercised on every run).
bool render(Plug& plug, double sr, int32 block, int32 mode, std::vector<uint8_t>& out, float& peak)
{
    g_initialState.seek(0, IBStream::kIBSeekSet, nullptr);
    if (plug.component->setState(&g_initialState) != kResultOk) { return false; }
    ProcessSetup setup {};
    setup.processMode = mode;
    setup.symbolicSampleSize = kSample32;
    setup.maxSamplesPerBlock = block;
    setup.sampleRate = sr;
    if (plug.processor->setupProcessing(setup) != kResultOk) { return false; }
    if (plug.component->activateBus(kAudio, kOutput, 0, true) != kResultOk) { return false; }
    plug.component->activateBus(kEvent, kInput, 0, true);
    if (plug.component->setActive(true) != kResultOk) { return false; }
    if (plug.processor->setProcessing(true) != kResultOk) { /* optional */ }

    HostProcessData data;
    data.prepare(*plug.component, block, kSample32);
    EventList events(64);
    ParameterChanges changes;
    changes.setMaxParameters(8);
    ProcessContext ctx {};
    ctx.sampleRate = sr;
    ctx.state = ProcessContext::kPlaying;
    data.processContext = &ctx;
    data.inputEvents = &events;
    data.inputParameterChanges = &changes;
    data.processMode = mode;

    const std::vector<TimedEvent> s = script();
    const int32 frames = static_cast<int32>(sr);
    out.clear(); out.reserve(static_cast<size_t>(frames) * 8u);
    peak = 0.0f;
    bool ok = true;
    for (int32 pos = 0; pos < frames && ok;) {
        const int32 n = std::min(block, frames - pos);
        events.clear();
        changes.clearQueue();
        for (const TimedEvent& t : s) {
            const int32 at = static_cast<int32>(t.seconds * sr);
            if (at >= pos && at < pos + n) {
                if (t.isParam) {
                    int32 idx = 0;
                    if (IParamValueQueue* q = changes.addParameterData(t.param, idx)) {
                        int32 pidx = 0;
                        q->addPoint(at - pos, t.paramValue, pidx);
                    }
                } else {
                    Event e = t.e;
                    e.sampleOffset = at - pos;
                    events.addEvent(e);
                }
            }
        }
        data.numSamples = n;
        ok = plug.processor->process(data) == kResultOk;
        float* l = data.outputs[0].channelBuffers32[0];
        float* r = data.outputs[0].channelBuffers32[1];
        for (int32 i = 0; i < n && ok; ++i) {
            if (!std::isfinite(l[i]) || !std::isfinite(r[i])) { ok = false; break; }
            peak = std::max(peak, std::max(std::fabs(l[i]), std::fabs(r[i])));
            uint8_t b[8]; std::memcpy(b, &l[i], 4); std::memcpy(b + 4, &r[i], 4); out.insert(out.end(), b, b + 8);
        }
        pos += n;
    }
    plug.processor->setProcessing(false);
    plug.component->setActive(false);
    data.unprepare();
    return ok;
}

} // namespace

int main(int argc, char** argv)
{
    std::setvbuf(stdout, nullptr, _IONBF, 0);
    if (argc >= 3 && std::string(argv[1]) == "--expect-refusal") {
        HostApplication host;
        PluginContextFactory::instance().setPluginContext(&host);
        bool refused = false;
        {
            Plug plug;
            refused = !load(argv[2], plug) && plug.module;
        }
        PluginContextFactory::instance().setPluginContext(nullptr);
        check(refused, std::string("bundle without a readable library refuses initialization: ") + argv[2]);
        return g_failures ? 1 : 0;
    }
    if (argc < 2) {
        std::fprintf(stderr, "usage: %s <MeloPresto Synth.vst3> [report.txt]\n", argv[0]);
        return 2;
    }
    if (argc >= 3) {
        g_report.open(argv[2]);
    }
    // Host context (what MuseScore provides too).
    HostApplication host;
    PluginContextFactory::instance().setPluginContext(&host);

    Plug plug;
    check(load(argv[1], plug), std::string("load ") + argv[1] + " through the SDK module loader");
    if (g_failures) { return 1; }

    // Parameters.
    const int32 paramCount = plug.controller->getParameterCount();
    check(paramCount == 8, "controller exposes exactly eight parameters");
    bool haveIds[8] = {false, false, false, false, false, false, false, false};
    for (int32 i = 0; i < paramCount; ++i) {
        ParameterInfo info {};
        if (plug.controller->getParameterInfo(i, info) != kResultOk) continue;
        switch (info.id) {
        case kParamVolume: haveIds[0] = true; break;
        case kParamArousal: haveIds[1] = true; break;
        case kParamBlue: haveIds[2] = true; break;
        case kParamGen: haveIds[3] = true; break;
        case kParamPer: haveIds[4] = true; break;
        case kParamToneX: haveIds[5] = true; break;
        case kParamToneY: haveIds[6] = true; break;
        case kParamInstrument:
            haveIds[7] = true;
            check((info.flags & ParameterInfo::kIsList) && info.stepCount >= 14 && info.stepCount < 29,
                  "instrument parameter lists only the syntonic MeloPresto Sounds (19 at pin time)");
            break;
        default: break;
        }
        check((info.flags & ParameterInfo::kCanAutomate) != 0, std::string("parameter is automatable: ") + VST3::StringConvert::convert(info.title));
    }
    check(haveIds[0] && haveIds[1] && haveIds[2] && haveIds[3] && haveIds[4] && haveIds[5] && haveIds[6] && haveIds[7], "the eight frozen parameter ids are all present");
    String128 str;
    check(plug.controller->getParamStringByValue(kParamInstrument, 0.0, str) == kResultOk && str[0] != 0, "instrument 0 has a display name");
    check(std::fabs(plug.controller->normalizedParamToPlain(kParamGen, 0.5) - 1000.0) < 1e-9, "generator 0.5 → 1000 cents through the controller");

    // Note expressions (capability discovery as a host does it).
    FUnknownPtr<INoteExpressionController> nec(plug.controller);
    check(nec != nullptr, "controller implements INoteExpressionController");
    if (nec) {
        const int32 n = nec->getNoteExpressionCount(0, 0);
        check(n == 3, "three note expression types on bus 0 / channel 0");
        bool tuning = false, nper = false, ngen = false;
        for (int32 i = 0; i < n; ++i) {
            NoteExpressionTypeInfo info {};
            if (nec->getNoteExpressionInfo(0, 0, i, info) != kResultOk) continue;
            if (info.typeId == kTuningTypeID) {
                tuning = true;
                check(info.valueDesc.defaultValue == 0.5 && info.valueDesc.stepCount == 0, "kTuningTypeID: continuous, default 0.5");
            } else if (info.typeId == kNPer) {
                nper = true;
                check(info.valueDesc.stepCount == 127 && std::fabs(info.valueDesc.defaultValue - 64.0 / 127.0) < 1e-12
                      && (info.flags & NoteExpressionTypeInfo::kIsOneShot) && (info.flags & NoteExpressionTypeInfo::kIsAbsolute)
                      && info.valueDesc.minimum == 0.0 && info.valueDesc.maximum == 1.0 && info.unitId == -1,
                      "melo.note.nPer: stepCount 127 ([-64, +63]), default encodes 0, one-shot + absolute");
            } else if (info.typeId == kNGen) {
                ngen = true;
                check(info.valueDesc.stepCount == 34 && info.valueDesc.defaultValue == 0.5
                      && (info.flags & NoteExpressionTypeInfo::kIsOneShot) && (info.flags & NoteExpressionTypeInfo::kIsAbsolute),
                      "melo.note.nGen: stepCount 34 ([-17, +17]), default 0.5, one-shot + absolute");
            }
        }
        check(tuning && nper && ngen, "kTuningTypeID, melo.note.nPer and melo.note.nGen are all advertised");
        NoteExpressionValue v = 0;
        check(nec->getNoteExpressionValueByString(0, 0, kNGen, STR16("-4"), v) == kResultOk && std::fabs(v - 13.0 / 34.0) < 1e-12, "nGen \"-4\" → 13/34");
        check(nec->getNoteExpressionStringByValue(0, 0, kNPer, 64.0 / 127.0, str) == kResultOk && VST3::StringConvert::convert(str) == "0", "nPer 64/127 → \"0\"");
    }

    // Capture the initial state once (restored before every render).
    check(plug.component->getState(&g_initialState) == kResultOk && g_initialState.getSize() > 40, "initial component state captured");

    // Matrix.
    const double rates[] = {44100.0, 48000.0, 96000.0, 192000.0};
    const int32 blocks[] = {1, 16, 64, 257, 1024};
    for (double sr : rates) {
        std::vector<uint8_t> reference;
        for (int32 block : blocks) {
            std::vector<uint8_t> out; float peak = 0;
            const bool ok = render(plug, sr, block, kRealtime, out, peak);
            char what[160];
            std::snprintf(what, sizeof(what), "bundle renders at %.0f Hz, block %d: finite, peak %.3f > 0", sr, block, peak);
            check(ok && peak > 1e-4f, what);
            if (reference.empty()) reference = out;
            std::snprintf(what, sizeof(what), "bundle output at %.0f Hz, block %d is bit-identical to block 1", sr, block);
            check(out == reference, what);
        }
        // Offline mode at block 512 equals realtime mode.
        std::vector<uint8_t> rt, off; float p1 = 0, p2 = 0;
        check(render(plug, sr, 512, kRealtime, rt, p1) && render(plug, sr, 512, kOffline, off, p2) && rt == off,
              "offline rendering is bit-identical to real-time rendering at " + std::to_string(static_cast<int>(sr)) + " Hz");
    }

    // State round trip: component → controller → component.
    {
        ProcessSetup setup {};
        setup.processMode = kRealtime; setup.symbolicSampleSize = kSample32; setup.maxSamplesPerBlock = 256; setup.sampleRate = 48000.0;
        plug.processor->setupProcessing(setup);
        plug.component->setActive(true);
        HostProcessData data; data.prepare(*plug.component, 256, kSample32);
        ParameterChanges changes; changes.setMaxParameters(8);
        int32 idx = 0, pidx = 0;
        changes.addParameterData(kParamArousal, idx)->addPoint(0, 0.25, pidx);
        changes.addParameterData(kParamBlue, idx)->addPoint(0, 0.75, pidx);
        data.inputParameterChanges = &changes; data.numSamples = 256;
        check(plug.processor->process(data) == kResultOk, "parameter changes processed");
        MemoryStream stream;
        check(plug.component->getState(&stream) == kResultOk && stream.getSize() > 40, "component getState");
        stream.seek(0, IBStream::kIBSeekSet, nullptr);
        check(plug.controller->setComponentState(&stream) == kResultOk, "controller setComponentState accepts the component state");
        check(std::fabs(plug.controller->getParamNormalized(kParamArousal) - 0.25) < 1e-9 && std::fabs(plug.controller->getParamNormalized(kParamBlue) - 0.75) < 1e-9,
              "controller mirrors arousal 0.25 / Blue Axis 0.75 from the state");
        stream.seek(0, IBStream::kIBSeekSet, nullptr);
        check(plug.component->setState(&stream) == kResultOk, "component setState accepts its own state");
        MemoryStream bad; const char junk[] = "not a state"; int32 w = 0; bad.write(const_cast<char*>(junk), sizeof(junk), &w); bad.seek(0, IBStream::kIBSeekSet, nullptr);
        check(plug.component->setState(&bad) != kResultOk, "component setState rejects garbage");
        plug.component->setActive(false);
        data.unprepare();
    }

#if defined(__APPLE__)
    // The minimal diagnostic editor (macOS): created, NSView-capable, sized,
    // attachable to an offscreen NSView, mirrors host parameter changes and
    // routes a slider edit back through the controller, and detaches cleanly.
    {
        IPtr<IPlugView> view = owned(plug.controller->createView(ViewType::kEditor));
        check(view != nullptr, "controller creates the diagnostic editor view");
        if (view) {
            check(view->isPlatformTypeSupported(kPlatformTypeNSView) == kResultTrue, "editor supports kPlatformTypeNSView");
            ViewRect size;
            check(view->getSize(&size) == kResultOk && size.getWidth() > 200 && size.getHeight() > 100, "editor reports a usable size");
            void* parent = melo_host_check_make_nsview(size.getWidth(), size.getHeight());
            check(view->attached(parent, kPlatformTypeNSView) == kResultOk, "editor attaches to an NSView");
            int sliders = 0, popups = 0;
            melo_host_check_nsview_controls(parent, &sliders, &popups);
            check(sliders == 7 && popups == 1, "editor shows seven sliders and the instrument popup (got "
                  + std::to_string(sliders) + " sliders, " + std::to_string(popups) + " popups)");
            // Host → editor: the controller's setParamNormalized reaches the widgets without crashing.
            check(plug.controller->setParamNormalized(kParamBlue, 0.25) == kResultOk, "host sets Blue Axis 0.25 while the editor is attached");
            // Editor → host: a slider drag ends in the controller's value.
            unsigned tag = 0;
            const bool drove = melo_host_check_nsview_drive_first_slider(parent, 0.125, &tag) == 1;
            check(drove, "a slider action fires");
            const double after = drove ? plug.controller->getParamNormalized(static_cast<ParamID>(tag)) : -1.0;
            check(drove && std::fabs(after - 0.125) < 1e-9,
                  "the slider edit reaches the controller (param 0x" + [&] { char b[16]; std::snprintf(b, sizeof(b), "%08X", tag); return std::string(b); }()
                  + " → " + std::to_string(after) + ")");
            check(view->removed() == kResultOk, "editor detaches");
            check(melo_host_check_nsview_subview_count(parent) == 0, "editor removed its NSView from the parent");
            melo_host_check_release_nsview(parent);
        }
    }
#endif

    // getComponentPtr()/getControllerPtr() hand out IPtrs (self-counted), so
    // dropping them and the provider terminates the plug-in cleanly.
    plug.processor = nullptr; plug.component = nullptr; plug.controller = nullptr; plug.provider = nullptr;
    PluginContextFactory::instance().setPluginContext(nullptr);

    if (g_failures) {
        std::fprintf(stderr, "%d host check(s) FAILED\n", g_failures);
        return 1;
    }
    std::printf("host check: all checks passed\n");
    return 0;
}
