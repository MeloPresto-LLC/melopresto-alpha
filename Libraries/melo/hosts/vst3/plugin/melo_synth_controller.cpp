/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 */

#include "melo_synth_controller.h"

#include "melo_synth_editor.h"
#include "melo_synth_ids.h"
#include "melo_synth_library.h"

#include "base/source/fstreamer.h"
#include "pluginterfaces/base/ibstream.h"
#include "pluginterfaces/base/ustring.h"
#include "pluginterfaces/vst/ivstunits.h"
#include "public.sdk/source/vst/vstparameters.h"

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

using namespace Steinberg;
using namespace Steinberg::Vst;

namespace melo {
namespace vst3 {

namespace {

void toString128(const char* ascii, String128 out)
{
    UString(out, 128).fromAscii(ascii ? ascii : "");
}

struct LatticeBounds {
    int32 nperMin = 0, nperMax = 0, ngenMin = 0, ngenMax = 0;
};

LatticeBounds latticeBounds()
{
    LatticeBounds b;
    melo_synth_lattice_bounds(&b.nperMin, &b.nperMax, &b.ngenMin, &b.ngenMax);
    return b;
}

double latticeDefault(int32 min, int32 max)
{
    return max > min ? static_cast<double>(0 - min) / static_cast<double>(max - min) : 0.0;
}

/// The three note expressions MeloPresto Synth advertises, in index order.
enum : int32 { kExprTuning = 0, kExprNPer = 1, kExprNGen = 2, kExprCount = 3 };

} // namespace

Controller::~Controller()
{
    if (m_registry) {
        melo_synth_destroy(m_registry);
        m_registry = nullptr;
    }
}

tresult PLUGIN_API Controller::initialize(FUnknown* context)
{
    const tresult result = EditControllerEx1::initialize(context);
    if (result != kResultOk) {
        return result;
    }
    // Off the audio thread: reads Contents/Resources/melo_sound_library.json.
    m_registry = createSynthFromBundleLibrary();
    if (!m_registry) {
        return kResultFalse;
    }

    // One root unit; every parameter lives in it.
    addUnit(new Unit(STR16("Root"), kRootUnitId, kNoParentUnitId));

    const uint32 count = melo_synth_param_count();
    for (uint32 i = 0; i < count; ++i) {
        MeloSynthParamInfo info;
        if (melo_synth_param_info(m_registry, i, &info) != MELO_SYNTH_OK) {
            continue;
        }
        String128 title, shortTitle, units;
        toString128(info.title, title);
        toString128(info.short_title, shortTitle);
        toString128(info.units, units);
        int32 flags = 0;
        if (info.flags & MELO_SYNTH_PARAM_FLAG_AUTOMATABLE) {
            flags |= ParameterInfo::kCanAutomate;
        }
        if (info.flags & MELO_SYNTH_PARAM_FLAG_LIST) {
            flags |= ParameterInfo::kIsList;
            auto* list = new StringListParameter(title, info.id, units, flags, kRootUnitId, shortTitle);
            const uint32 n = melo_synth_instrument_count(m_registry);
            char name[256];
            for (uint32 k = 0; k < n; ++k) {
                if (melo_synth_instrument_name(m_registry, k, name, sizeof(name)) == MELO_SYNTH_OK) {
                    String128 entry;
                    toString128(name, entry);
                    list->appendString(entry);
                }
            }
            list->setNormalized(info.default_normalized);
            parameters.addParameter(list);
        } else {
            auto* range = new RangeParameter(title, info.id, units, info.min_plain, info.max_plain,
                                             info.default_plain, info.step_count, flags, kRootUnitId,
                                             shortTitle);
            parameters.addParameter(range);
        }
    }
    return kResultOk;
}

tresult PLUGIN_API Controller::terminate()
{
    if (m_registry) {
        melo_synth_destroy(m_registry);
        m_registry = nullptr;
    }
    return EditControllerEx1::terminate();
}

tresult PLUGIN_API Controller::setComponentState(IBStream* state)
{
    if (!state || !m_registry) {
        return kResultFalse;
    }
    std::vector<uint8> bytes;
    uint8 chunk[512];
    int32 read = 0;
    while (state->read(chunk, static_cast<int32>(sizeof(chunk)), &read) == kResultOk && read > 0) {
        bytes.insert(bytes.end(), chunk, chunk + read);
        if (read < static_cast<int32>(sizeof(chunk))) {
            break;
        }
    }
    if (bytes.empty()) {
        return kResultFalse;
    }
    // The Rust side decodes/validates the envelope; the controller mirrors
    // the resulting values into its parameters (no parsing in C++).
    if (melo_synth_state_read(m_registry, bytes.data(), bytes.size()) != MELO_SYNTH_OK) {
        return kResultFalse;
    }
    const uint32 count = melo_synth_param_count();
    for (uint32 i = 0; i < count; ++i) {
        MeloSynthParamInfo info;
        if (melo_synth_param_info(m_registry, i, &info) == MELO_SYNTH_OK) {
            setParamNormalized(info.id, melo_synth_param_get_normalized(m_registry, info.id));
        }
    }
    return kResultOk;
}

tresult PLUGIN_API Controller::getParamStringByValue(ParamID tag, ParamValue valueNormalized, String128 string)
{
    if (m_registry) {
        char buf[256];
        if (melo_synth_param_value_string(m_registry, tag, valueNormalized, buf, sizeof(buf)) == MELO_SYNTH_OK) {
            toString128(buf, string);
            return kResultOk;
        }
    }
    return EditControllerEx1::getParamStringByValue(tag, valueNormalized, string);
}

tresult PLUGIN_API Controller::getParamValueByString(ParamID tag, TChar* string, ParamValue& valueNormalized)
{
    return EditControllerEx1::getParamValueByString(tag, string, valueNormalized);
}

ParamValue PLUGIN_API Controller::normalizedParamToPlain(ParamID tag, ParamValue valueNormalized)
{
    if (m_registry) {
        return melo_synth_param_normalized_to_plain(m_registry, tag, valueNormalized);
    }
    return EditControllerEx1::normalizedParamToPlain(tag, valueNormalized);
}

ParamValue PLUGIN_API Controller::plainParamToNormalized(ParamID tag, ParamValue plainValue)
{
    if (m_registry) {
        return melo_synth_param_plain_to_normalized(m_registry, tag, plainValue);
    }
    return EditControllerEx1::plainParamToNormalized(tag, plainValue);
}

// ---- note expressions ------------------------------------------------------------------

tresult PLUGIN_API Controller::setParamNormalized(ParamID tag, ParamValue value)
{
    const tresult result = EditControllerEx1::setParamNormalized(tag, value);
    if (result == kResultOk) {
        editorParameterChanged(*this, tag, value);
    }
    return result;
}

IPlugView* PLUGIN_API Controller::createView(FIDString name)
{
#if defined(__APPLE__)
    if (name && strcmp(name, ViewType::kEditor) == 0) {
        return createEditorView(*this);
    }
#else
    (void)name;
#endif
    return nullptr;
}

int32 PLUGIN_API Controller::getNoteExpressionCount(int32 busIndex, int16 /*channel*/)
{
    return busIndex == 0 ? kExprCount : 0;
}

tresult PLUGIN_API Controller::getNoteExpressionInfo(int32 busIndex, int16 /*channel*/, int32 noteExpressionIndex,
                                                     NoteExpressionTypeInfo& info)
{
    if (busIndex != 0) {
        return kResultFalse;
    }
    std::memset(&info, 0, sizeof(info));
    info.unitId = -1;
    info.associatedParameterId = 0;
    switch (noteExpressionIndex) {
    case kExprTuning:
        // The standard per-note tuning expression, full predefined range:
        // plain = 240 * (norm - 0.5) semitones, 0.5 = no change.
        info.typeId = kTuningTypeID;
        toString128("Tuning", info.title);
        toString128("Tun", info.shortTitle);
        toString128("Half Tone", info.units);
        info.valueDesc.defaultValue = 0.5;
        info.valueDesc.minimum = 0.0;
        info.valueDesc.maximum = 1.0;
        info.valueDesc.stepCount = 0;
        info.flags = NoteExpressionTypeInfo::kIsBipolar | NoteExpressionTypeInfo::kIsAbsolute;
        return kResultOk;
    case kExprNPer: {
        const LatticeBounds b = latticeBounds();
        info.typeId = MELO_SYNTH_NOTE_EXPRESSION_NPER;
        toString128("melo.note.nPer", info.title);
        toString128("nPer", info.shortTitle);
        toString128("period", info.units);
        info.valueDesc.defaultValue = latticeDefault(b.nperMin, b.nperMax);
        info.valueDesc.minimum = 0.0;
        info.valueDesc.maximum = 1.0;
        info.valueDesc.stepCount = b.nperMax - b.nperMin;
        info.flags = NoteExpressionTypeInfo::kIsOneShot | NoteExpressionTypeInfo::kIsAbsolute;
        return kResultOk;
    }
    case kExprNGen: {
        const LatticeBounds b = latticeBounds();
        info.typeId = MELO_SYNTH_NOTE_EXPRESSION_NGEN;
        toString128("melo.note.nGen", info.title);
        toString128("nGen", info.shortTitle);
        toString128("generator", info.units);
        info.valueDesc.defaultValue = latticeDefault(b.ngenMin, b.ngenMax);
        info.valueDesc.minimum = 0.0;
        info.valueDesc.maximum = 1.0;
        info.valueDesc.stepCount = b.ngenMax - b.ngenMin;
        info.flags = NoteExpressionTypeInfo::kIsOneShot | NoteExpressionTypeInfo::kIsAbsolute;
        return kResultOk;
    }
    default:
        return kResultFalse;
    }
}

tresult PLUGIN_API Controller::getNoteExpressionStringByValue(int32 busIndex, int16 /*channel*/,
                                                              NoteExpressionTypeID id,
                                                              NoteExpressionValue valueNormalized,
                                                              String128 string)
{
    if (busIndex != 0) {
        return kResultFalse;
    }
    char buf[64];
    if (id == kTuningTypeID) {
        std::snprintf(buf, sizeof(buf), "%.2f cents", (valueNormalized - 0.5) * MELO_SYNTH_VST3_TUNING_CENTS_PER_UNIT);
    } else if (id == MELO_SYNTH_NOTE_EXPRESSION_NPER || id == MELO_SYNTH_NOTE_EXPRESSION_NGEN) {
        const LatticeBounds b = latticeBounds();
        const int32 min = id == MELO_SYNTH_NOTE_EXPRESSION_NPER ? b.nperMin : b.ngenMin;
        const int32 max = id == MELO_SYNTH_NOTE_EXPRESSION_NPER ? b.nperMax : b.ngenMax;
        const int32 steps = max - min;
        const double raw = valueNormalized * steps;
        const long rounded = static_cast<long>(raw + (raw >= 0 ? 0.5 : -0.5));
        std::snprintf(buf, sizeof(buf), "%ld", static_cast<long>(min) + rounded);
    } else {
        return kResultFalse;
    }
    toString128(buf, string);
    return kResultOk;
}

tresult PLUGIN_API Controller::getNoteExpressionValueByString(int32 busIndex, int16 /*channel*/,
                                                              NoteExpressionTypeID id, const TChar* string,
                                                              NoteExpressionValue& valueNormalized)
{
    if (busIndex != 0 || !string) {
        return kResultFalse;
    }
    char ascii[64] = {0};
    UString(const_cast<TChar*>(string), 128).toAscii(ascii, sizeof(ascii) - 1);
    if (id == kTuningTypeID) {
        const double cents = std::atof(ascii);
        valueNormalized = 0.5 + cents / MELO_SYNTH_VST3_TUNING_CENTS_PER_UNIT;
        return kResultOk;
    }
    if (id == MELO_SYNTH_NOTE_EXPRESSION_NPER || id == MELO_SYNTH_NOTE_EXPRESSION_NGEN) {
        const LatticeBounds b = latticeBounds();
        const int32 min = id == MELO_SYNTH_NOTE_EXPRESSION_NPER ? b.nperMin : b.ngenMin;
        const int32 max = id == MELO_SYNTH_NOTE_EXPRESSION_NPER ? b.nperMax : b.ngenMax;
        const long coord = std::atol(ascii);
        if (coord < min || coord > max || max <= min) {
            return kResultFalse;
        }
        valueNormalized = static_cast<double>(coord - min) / static_cast<double>(max - min);
        return kResultOk;
    }
    return kResultFalse;
}

} // namespace vst3
} // namespace melo
