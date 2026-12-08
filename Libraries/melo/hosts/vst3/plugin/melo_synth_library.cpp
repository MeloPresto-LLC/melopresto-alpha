/* SPDX-FileCopyrightText: 2026 Jim Plamondon
 * SPDX-License-Identifier: Apache-2.0
 */

#include "melo_synth_library.h"

#include <dlfcn.h>

#include <fstream>
#include <iterator>
#include <string>

namespace melo {
namespace vst3 {

namespace {

/// The file name of the library text in Contents/Resources/.
constexpr const char* kLibraryFileName = "melo_sound_library.json";

/// Contents/Resources/<kLibraryFileName> of the bundle whose binary holds this
/// code: the binary is Contents/<platform folder>/<name>, so Resources is a
/// sibling of the binary's folder. Empty when the binary cannot be located.
std::string bundleLibraryPath()
{
    Dl_info info {};
    if (dladdr(reinterpret_cast<const void*>(&bundleLibraryPath), &info) == 0 || !info.dli_fname) {
        return {};
    }
    std::string path(info.dli_fname);
    for (int up = 0; up < 2; ++up) {
        const auto slash = path.find_last_of('/');
        if (slash == std::string::npos) {
            return {};
        }
        path.erase(slash);
    }
    return path + "/Resources/" + kLibraryFileName;
}

} // namespace

MeloSynth* createSynthFromBundleLibrary()
{
    const std::string path = bundleLibraryPath();
    if (path.empty()) {
        return nullptr;
    }
    std::ifstream file(path, std::ios::binary);
    if (!file) {
        return nullptr;
    }
    const std::string text((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
    if (file.bad() || text.empty()) {
        return nullptr;
    }
    return melo_synth_create(text.data(), text.size());
}

} // namespace vst3
} // namespace melo
