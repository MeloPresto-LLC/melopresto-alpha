#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
#
# MeloPresto Synth VST3 — headless build / test / validate / sign / install harness
# Entry point: tools/test_melo_synth_vst3.sh.
#
# What it does, in order (each step prints a receipt; any failure stops):
#   1. resolve the pinned Steinberg VST3 SDK (clone into the ignored
#      Libraries/melo/target/melo-synth-vst3/sdk unless MELO_SYNTH_VST3_SDK_DIR
#      points at a checkout) and verify the pinned commits;
#   2. cargo build --release -p melo-synth-bridge and cargo test -p melo-synth-bridge
#      (Rust unit/component/state/real-time tests), write the MeloPresto Sound
#      library text from Sounds/library/ (melo_synth_library), run the oracle
#      over it;
#   3. configure + build the CMake project (C ABI harness, MeloPresto Synth.vst3
#      with the library text in Contents/Resources/, validator, moduleinfotool)
#      into Libraries/melo/target/melo-synth-vst3/build;
#   4. run the C++ harness against the Rust oracle (byte-identical output),
#      then the headless matrix (block sizes 1,16,64,257,1024 × 44.1/48/96/192 kHz,
#      lifecycle cycles, malformed state, long randomized sequences);
#   5. ad-hoc sign the bundle, verify signature + arm64 architecture + metadata;
#      then the headless host check, and copies of the bundle with the library
#      file removed and with it unreadable, which must refuse initialization;
#   6. run the official validator on the signed bundle (full report kept under
#      target/melo-synth-vst3/evidence/);
#   7. with --install: move any installed MeloPresto Synth.vst3 to a timestamped
#      backup, copy the new bundle in, verify, print rescan/rollback steps.
#
# Usage:
#   tools/test_melo_synth_vst3.sh [--install] [--skip-rust-tests] [--no-validator]
# Env:
#   MELO_SYNTH_VST3_SDK_DIR   existing SDK checkout (must be the pinned commit)
#   MELO_SYNTH_BUILD_DIR      override the build directory
#   MELO_SYNTH_JOBS           parallel jobs for ninja (default: nproc)
#
# Everything this script writes lives under Libraries/melo/target/ (ignored) or
# the user's VST3 folder (install mode only). Nothing is vendored.

set -euo pipefail

script_dir="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
repo_root="$(CDPATH= cd -- "${script_dir}/.." && pwd)"
workspace="${repo_root}/Libraries/melo"
hosts_dir="${workspace}/hosts/vst3"
target_dir="${workspace}/target/melo-synth-vst3"
build_dir="${MELO_SYNTH_BUILD_DIR:-${target_dir}/build}"
evidence_dir="${target_dir}/evidence"
jobs="${MELO_SYNTH_JOBS:-$(sysctl -n hw.ncpu 2>/dev/null || nproc 2>/dev/null || echo 4)}"

# The pin (LICENSE_ARCHITECTURE.md §4.1).
SDK_REPO="https://github.com/steinbergmedia/vst3sdk.git"
SDK_TAG="v3.8.1_build_84"
SDK_COMMIT="3cdf9ca5d1f5b1b21e0a86832aa4abe55607bd96"
SDK_SUBMODULES="base cmake pluginterfaces public.sdk"
sdk_submodule_commit() {
  case "$1" in
    base) echo "fcf9da0bd27a16f7f03773a3a39822f28f5c8477" ;;
    cmake) echo "054c9143cbb8d47fc4694e473f2ee3b4d951a8f5" ;;
    pluginterfaces) echo "4f547e8e102b47de4a8b8aaf343c73b700786372" ;;
    public.sdk) echo "586dc5e6c8012c3e4b01c79389375cbe96bdb1da" ;;
    *) echo "unknown" ;;
  esac
}

do_install=0
skip_rust_tests=0
run_validator=1
for arg in "$@"; do
  case "$arg" in
    --install) do_install=1 ;;
    --skip-rust-tests) skip_rust_tests=1 ;;
    --no-validator) run_validator=0 ;;
    -h|--help) sed -n '2,40p' "$0"; exit 0 ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done

say() { printf '\n== %s ==\n' "$*"; }
receipt() { printf 'RECEIPT: %s\n' "$*"; }

mkdir -p "${target_dir}" "${evidence_dir}"

# --- 1. SDK ------------------------------------------------------------------------
say "1. pinned VST3 SDK (${SDK_TAG} ${SDK_COMMIT})"
if [ -n "${MELO_SYNTH_VST3_SDK_DIR:-}" ]; then
  sdk_dir="${MELO_SYNTH_VST3_SDK_DIR}"
else
  sdk_dir="${target_dir}/sdk/vst3sdk"
  if [ ! -d "${sdk_dir}/.git" ]; then
    mkdir -p "$(dirname "${sdk_dir}")"
    git clone --quiet --branch "${SDK_TAG}" --depth 1 "${SDK_REPO}" "${sdk_dir}"
  fi
  # shellcheck disable=SC2086
  git -C "${sdk_dir}" submodule update --init --depth 1 ${SDK_SUBMODULES} >/dev/null
fi
actual_commit="$(git -C "${sdk_dir}" rev-parse HEAD)"
if [ "${actual_commit}" != "${SDK_COMMIT}" ]; then
  echo "SDK checkout at ${sdk_dir} is ${actual_commit}, expected ${SDK_COMMIT}" >&2
  exit 1
fi
for sub in ${SDK_SUBMODULES}; do
  got="$(git -C "${sdk_dir}/${sub}" rev-parse HEAD)"
  want="$(sdk_submodule_commit "${sub}")"
  if [ "${got}" != "${want}" ]; then
    echo "SDK submodule ${sub} is ${got}, expected ${want}" >&2
    exit 1
  fi
done
for f in LICENSE.txt base/LICENSE.txt cmake/LICENSE.txt pluginterfaces/LICENSE.txt public.sdk/LICENSE.txt; do
  head -1 "${sdk_dir}/${f}" | grep -q "MIT License" || { echo "SDK ${f} is not the MIT text" >&2; exit 1; }
done
receipt "SDK ${SDK_TAG} at ${sdk_dir}, commit ${actual_commit}, submodules pinned, MIT in every folder used"

# --- 2. Rust ------------------------------------------------------------------------
say "2. Rust engine library + tests"
( cd "${workspace}" && cargo build --release -p melo-synth-bridge )
rust_lib="${workspace}/target/release/libmelo_synth_bridge.a"
[ -f "${rust_lib}" ] || { echo "missing ${rust_lib}" >&2; exit 1; }
if [ "${skip_rust_tests}" -eq 0 ]; then
  ( cd "${workspace}" && cargo test -p melo-synth-bridge 2>&1 | tee "${evidence_dir}/cargo_test_melo_synth_bridge.log" | grep -E "^test result|FAILED|panicked" )
  if grep -q "FAILED" "${evidence_dir}/cargo_test_melo_synth_bridge.log"; then
    echo "cargo test -p melo-synth-bridge failed" >&2; exit 1
  fi
  receipt "cargo test -p melo-synth-bridge: $(grep -c '^test result: ok' "${evidence_dir}/cargo_test_melo_synth_bridge.log") suites ok"
fi
library_text="${evidence_dir}/melo_sound_library.json"
( cd "${workspace}" && cargo run -q --release -p melo-synth-bridge --bin melo_synth_library -- "${repo_root}/Sounds/library" "${library_text}" ) > "${evidence_dir}/library.txt"
receipt "library text: $(cat "${evidence_dir}/library.txt")"
( cd "${workspace}" && cargo run -q --release -p melo-synth-bridge --bin melo_synth_oracle -- "${library_text}" "${evidence_dir}/oracle.f32" ) | tee "${evidence_dir}/oracle.txt"
receipt "Rust oracle: $(cat "${evidence_dir}/oracle.txt")"

# --- 3. CMake ----------------------------------------------------------------------
say "3. configure + build (harness, MeloPresto Synth.vst3, validator)"
# The SDK's CMake wants Xcode; the Command Line Tools clang/ninja work when
# XCODE_VERSION and SDKROOT are supplied (its own documented escape hatch).
export XCODE_VERSION="${XCODE_VERSION:-15.0}"
export SDKROOT="${SDKROOT:-$(xcrun --sdk macosx --show-sdk-path)}"
mkdir -p "${build_dir}"
cmake -S "${hosts_dir}" -B "${build_dir}" -G Ninja \
  -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0 \
  -DXCODE_VERSION="${XCODE_VERSION}" \
  -DCMAKE_C_COMPILER="${CC:-/usr/bin/clang}" \
  -DCMAKE_CXX_COMPILER="${CXX:-/usr/bin/clang++}" \
  -DMELO_SYNTH_BRIDGE_LIB="${rust_lib}" \
  -DMELO_SOUND_LIBRARY_TEXT="${library_text}" \
  -DMELO_SYNTH_BUILD_PLUGIN=ON \
  -DMELO_SYNTH_VST3_SDK_DIR="${sdk_dir}" \
  > "${evidence_dir}/cmake_configure.log" 2>&1 || { tail -30 "${evidence_dir}/cmake_configure.log" >&2; exit 1; }
ninja -C "${build_dir}" -j "${jobs}" melo_synth_abi_harness MeloPrestoSynth validator moduleinfotool melo_synth_vst3_host_check \
  > "${evidence_dir}/ninja_build.log" 2>&1 || { tail -40 "${evidence_dir}/ninja_build.log" >&2; exit 1; }
bundle="${build_dir}/VST3/Release/MeloPresto Synth.vst3"
validator="${build_dir}/bin/Release/validator"
[ -d "${bundle}" ] || { echo "bundle not found at ${bundle}" >&2; ls -R "${build_dir}/VST3" >&2 || true; exit 1; }
receipt "built ${bundle}"
bundle_library="${bundle}/Contents/Resources/melo_sound_library.json"
cmp "${bundle_library}" "${library_text}" || { echo "the bundle's library text differs from ${library_text}" >&2; exit 1; }
receipt "bundle carries Contents/Resources/melo_sound_library.json ($(wc -c < "${bundle_library}" | tr -d ' ') bytes, identical to the library text)"

# --- 4. harness + matrix ------------------------------------------------------------
say "4. C ABI harness vs Rust oracle, then the headless matrix"
"${build_dir}/melo_synth_abi_harness" "${library_text}" "${evidence_dir}/harness.f32" "${evidence_dir}/oracle.f32" \
  > "${evidence_dir}/harness.log" 2>&1 || { tail -20 "${evidence_dir}/harness.log" >&2; exit 1; }
cmp "${evidence_dir}/harness.f32" "${evidence_dir}/oracle.f32"
receipt "harness: $(grep -c '^ok:' "${evidence_dir}/harness.log") checks ok; output byte-identical to the oracle ($(tail -2 "${evidence_dir}/harness.log" | head -1))"
"${build_dir}/melo_synth_abi_harness" "${library_text}" --matrix "${evidence_dir}/matrix.log" \
  > "${evidence_dir}/matrix_stdout.log" 2>&1 || { tail -20 "${evidence_dir}/matrix_stdout.log" >&2; exit 1; }
receipt "matrix: $(grep -c '^ok:' "${evidence_dir}/matrix_stdout.log") checks ok (report ${evidence_dir}/matrix.log)"
"${build_dir}/melo_synth_abi_harness" "${library_text}" --stress "${evidence_dir}/stress.log" \
  > "${evidence_dir}/stress_stdout.log" 2>&1 || { tail -20 "${evidence_dir}/stress_stdout.log" >&2; exit 1; }
receipt "stress: $(grep -E '^stress: worst callback' "${evidence_dir}/stress_stdout.log")"

# --- 5. sign + verify ------------------------------------------------------------------
say "5. ad-hoc signature, architecture, metadata"
codesign --force --deep --sign - "${bundle}" >/dev/null 2>&1
codesign --verify --deep --strict "${bundle}"
binary="${bundle}/Contents/MacOS/MeloPresto Synth"
[ -f "${binary}" ] || { echo "missing ${binary}" >&2; exit 1; }
arch_line="$(lipo -info "${binary}")"
case "${arch_line}" in *arm64*) ;; *) echo "not an arm64 binary: ${arch_line}" >&2; exit 1 ;; esac
bundle_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "${bundle}/Contents/Info.plist")"
bundle_ver="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "${bundle}/Contents/Info.plist")"
[ -f "${bundle}/Contents/Resources/moduleinfo.json" ] || { echo "missing moduleinfo.json" >&2; exit 1; }
sig="$(codesign -dv "${bundle}" 2>&1 | grep -E '^Signature=' || true)"
receipt "signature: ${sig:-adhoc}; ${arch_line#*: }; CFBundleIdentifier=${bundle_id}; version=${bundle_ver}; moduleinfo.json present"
grep -q '"Name": "MeloPresto Synth"' "${bundle}/Contents/Resources/moduleinfo.json" && receipt "moduleinfo.json names the class MeloPresto Synth"

# --- 5b. headless bundle host --------------------------------------------------------------
say "5b. headless VST3 host over the signed bundle (matrix, modes, state, discovery)"
"${build_dir}/bin/Release/melo_synth_vst3_host_check" "${bundle}" "${evidence_dir}/host_check.log" \
  > "${evidence_dir}/host_check_stdout.log" 2>&1 || { tail -20 "${evidence_dir}/host_check_stdout.log" >&2; exit 1; }
receipt "host check: $(grep -c '^ok:' "${evidence_dir}/host_check_stdout.log") checks ok (report ${evidence_dir}/host_check.log)"
# A bundle whose library file is missing, then unreadable, must refuse
# initialization through the plug-in's own error path.
refusal_dir="${target_dir}/refusal"
rm -rf "${refusal_dir}"
mkdir -p "${refusal_dir}"
cp -R "${bundle}" "${refusal_dir}/"
refusal_bundle="${refusal_dir}/MeloPresto Synth.vst3"
rm "${refusal_bundle}/Contents/Resources/melo_sound_library.json"
"${build_dir}/bin/Release/melo_synth_vst3_host_check" --expect-refusal "${refusal_bundle}" \
  > "${evidence_dir}/refusal_missing.log" 2>&1 || { tail -20 "${evidence_dir}/refusal_missing.log" >&2; exit 1; }
printf 'not a library' > "${refusal_bundle}/Contents/Resources/melo_sound_library.json"
"${build_dir}/bin/Release/melo_synth_vst3_host_check" --expect-refusal "${refusal_bundle}" \
  > "${evidence_dir}/refusal_unreadable.log" 2>&1 || { tail -20 "${evidence_dir}/refusal_unreadable.log" >&2; exit 1; }
rm -rf "${refusal_dir}"
receipt "refusal: a bundle without its library file and one with an unreadable library file both refuse initialization"

# --- 6. validator -------------------------------------------------------------------------
if [ "${run_validator}" -eq 1 ]; then
  say "6. official VST3 validator on the signed bundle"
  [ -x "${validator}" ] || { echo "validator not built at ${validator}" >&2; exit 1; }
  "${validator}" "${bundle}" > "${evidence_dir}/validator_report.txt" 2>&1 || true
  result_line="$(grep -E '^Result:' "${evidence_dir}/validator_report.txt" || true)"
  if ! echo "${result_line}" | grep -q ' 0 tests failed'; then
    echo "validator did not pass: ${result_line}" >&2
    tail -40 "${evidence_dir}/validator_report.txt" >&2
    exit 1
  fi
  receipt "validator ($("${validator}" -version 2>/dev/null | head -1)): ${result_line} — report ${evidence_dir}/validator_report.txt"
fi

# --- 7. install ---------------------------------------------------------------------------
if [ "${do_install}" -eq 1 ]; then
  say "7. install to ~/Library/Audio/Plug-Ins/VST3/MeloPresto Synth.vst3"
  dest_dir="${HOME}/Library/Audio/Plug-Ins/VST3"
  dest="${dest_dir}/MeloPresto Synth.vst3"
  mkdir -p "${dest_dir}"
  stamp="$(date +%Y%m%d-%H%M%S)"
  if [ -e "${dest}" ]; then
    backup="${dest_dir}/MeloPresto Synth.vst3.prev-${stamp}"
    mv "${dest}" "${backup}"
    receipt "previous bundle moved to ${backup} (never deleted)"
  fi
  cp -R "${bundle}" "${dest}"
  codesign --verify --deep --strict "${dest}"
  installed_arch="$(lipo -info "${dest}/Contents/MacOS/MeloPresto Synth")"
  receipt "installed ${dest}; ${installed_arch#*: }; $(codesign -dv "${dest}" 2>&1 | grep -E '^Signature=' || echo 'Signature=adhoc')"
  cat <<EOF
Next:
  - Rescan in MuseScore: Preferences ▸ Audio & MIDI ▸ VST3 (or restart MuseScore); the instrument is "MeloPresto Synth".
  - Rollback: rm -rf "${dest}" && mv "${dest_dir}/MeloPresto Synth.vst3.prev-<stamp>" "${dest}"
  - Re-sign with the MeloPresto Dev identity when Jim is at the keyboard:
      codesign --force --deep --sign "MeloPresto Dev" "${dest}"
EOF
fi

say "done"
printf 'bundle: %s\n' "${bundle}"
