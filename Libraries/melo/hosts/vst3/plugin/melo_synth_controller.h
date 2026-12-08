/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * MeloPresto Synth VST3 edit controller — declares the frozen parameters (read
 * from the Rust registry through the C ABI), the three note-expression types
 * (VST3 kTuningTypeID and the two frozen JiMS lattice types with the
 * Kernel-declared discrete-step bounds), and mirrors the processor's state.
 * On macOS it also offers the minimal diagnostic editor (melo_synth_editor.h);
 * elsewhere the host's generic controls apply.
 */

#pragma once

#include "melo_synth_abi.h"
#include "pluginterfaces/vst/ivstnoteexpression.h"
#include "public.sdk/source/vst/vsteditcontroller.h"

namespace melo {
namespace vst3 {

class Controller : public Steinberg::Vst::EditControllerEx1,
                   public Steinberg::Vst::INoteExpressionController
{
public:
    Controller() = default;
    ~Controller() override;

    static Steinberg::FUnknown* createInstance(void* /*context*/)
    {
        return static_cast<Steinberg::Vst::IEditController*>(new Controller());
    }

    // EditController
    Steinberg::tresult PLUGIN_API initialize(Steinberg::FUnknown* context) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API terminate() SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API setComponentState(Steinberg::IBStream* state) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API getParamStringByValue(Steinberg::Vst::ParamID tag,
                                                        Steinberg::Vst::ParamValue valueNormalized,
                                                        Steinberg::Vst::String128 string) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API getParamValueByString(Steinberg::Vst::ParamID tag,
                                                        Steinberg::Vst::TChar* string,
                                                        Steinberg::Vst::ParamValue& valueNormalized) SMTG_OVERRIDE;
    Steinberg::Vst::ParamValue PLUGIN_API normalizedParamToPlain(Steinberg::Vst::ParamID tag,
                                                                 Steinberg::Vst::ParamValue valueNormalized) SMTG_OVERRIDE;
    Steinberg::Vst::ParamValue PLUGIN_API plainParamToNormalized(Steinberg::Vst::ParamID tag,
                                                                 Steinberg::Vst::ParamValue plainValue) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API setParamNormalized(Steinberg::Vst::ParamID tag,
                                                     Steinberg::Vst::ParamValue value) SMTG_OVERRIDE;
    Steinberg::IPlugView* PLUGIN_API createView(Steinberg::FIDString name) SMTG_OVERRIDE;

    /// The attached diagnostic editor (raw, non-owning; the view sets/clears it).
    void setEditor(void* editor) { m_editor = editor; }
    void* editor() const { return m_editor; }

    // INoteExpressionController
    Steinberg::int32 PLUGIN_API getNoteExpressionCount(Steinberg::int32 busIndex,
                                                       Steinberg::int16 channel) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API getNoteExpressionInfo(Steinberg::int32 busIndex, Steinberg::int16 channel,
                                                        Steinberg::int32 noteExpressionIndex,
                                                        Steinberg::Vst::NoteExpressionTypeInfo& info) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API getNoteExpressionStringByValue(Steinberg::int32 busIndex, Steinberg::int16 channel,
                                                                 Steinberg::Vst::NoteExpressionTypeID id,
                                                                 Steinberg::Vst::NoteExpressionValue valueNormalized,
                                                                 Steinberg::Vst::String128 string) SMTG_OVERRIDE;
    Steinberg::tresult PLUGIN_API getNoteExpressionValueByString(Steinberg::int32 busIndex, Steinberg::int16 channel,
                                                                 Steinberg::Vst::NoteExpressionTypeID id,
                                                                 const Steinberg::Vst::TChar* string,
                                                                 Steinberg::Vst::NoteExpressionValue& valueNormalized) SMTG_OVERRIDE;

    OBJ_METHODS(Controller, EditControllerEx1)
    DEFINE_INTERFACES
        DEF_INTERFACE(Steinberg::Vst::INoteExpressionController)
    END_DEFINE_INTERFACES(EditControllerEx1)
    REFCOUNT_METHODS(EditControllerEx1)

private:
    /// A controller-side engine instance used only for registry metadata,
    /// value/string mapping and state decoding (never processes audio).
    MeloSynth* m_registry = nullptr;
    void* m_editor = nullptr;
};

} // namespace vst3
} // namespace melo
