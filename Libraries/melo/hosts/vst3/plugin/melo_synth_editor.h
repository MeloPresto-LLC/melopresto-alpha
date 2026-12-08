/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 *
 * MeloPresto Synth minimal diagnostic editor (macOS only): a plain Cocoa view with
 * the instrument popup and one slider per continuous parameter, so all
 * frozen parameters can be moved by hand inside hosts that offer no generic
 * parameter panel (MuseScore's VST dialog shows only the plug-in's own
 * view). Every edit goes through the controller's beginEdit/performEdit/
 * endEdit; host-side changes arrive through Controller::setParamNormalized
 * and are mirrored back into the widgets. No audio, no engine access: the
 * controller owns the parameter facts.
 */

#pragma once

#include "pluginterfaces/gui/iplugview.h"
#include "pluginterfaces/vst/vsttypes.h"
#include "public.sdk/source/common/pluginview.h"

namespace melo {
namespace vst3 {

class Controller;

/// Creates the macOS editor view (nullptr on other platforms).
Steinberg::IPlugView* createEditorView(Controller& controller);

/// Mirror a parameter value into an attached editor (no-op when none).
void editorParameterChanged(Controller& controller, Steinberg::Vst::ParamID id, Steinberg::Vst::ParamValue normalized);

} // namespace vst3
} // namespace melo
