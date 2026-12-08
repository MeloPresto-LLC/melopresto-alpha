/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * Non-macOS stub: no diagnostic editor; the host's generic controls apply.
 */

#include "melo_synth_editor.h"

namespace melo {
namespace vst3 {

Steinberg::IPlugView* createEditorView(Controller&)
{
    return nullptr;
}

void editorParameterChanged(Controller&, Steinberg::Vst::ParamID, Steinberg::Vst::ParamValue)
{
}

} // namespace vst3
} // namespace melo
