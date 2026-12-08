#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
if [[ $# != 2 ]]; then
  printf 'Usage: %s /absolute/path/to/vst3sdk /absolute/path/to/build-root\n' "$0" >&2
  exit 2
fi
singer_root="$(cd "$(dirname "$0")" && pwd)"
singer_sdk="$1"
singer_build="$2"
[[ "$singer_sdk" = /* && "$singer_build" = /* ]] || { printf 'Both paths must be absolute.\n' >&2; exit 2; }
[[ "$(uname -s)" = Darwin ]] || { printf 'This packaging is validated on macOS only.\n' >&2; exit 2; }
python3 "$singer_root/verify_assets.py"
export CARGO_TARGET_DIR="$singer_build/rust"
cargo test --manifest-path "$singer_root/Cargo.toml" --locked
cargo build --manifest-path "$singer_root/Cargo.toml" --release --locked
# The SDK accepts this cache value when only Apple command-line tools are present.
export XCODE_VERSION="${XCODE_VERSION:-15.0}"
cmake -S "$singer_root" -B "$singer_build/cmake" -G Ninja \
  -DCMAKE_BUILD_TYPE=Release -DXCODE_VERSION="$XCODE_VERSION" \
  -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0 -DVST3_SDK="$singer_sdk" \
  -DRUST_LIBRARY="$CARGO_TARGET_DIR/release/libmelosinger.a"
cmake --build "$singer_build/cmake" --target MeloSinger singer_host validator --parallel 5
"$singer_build/cmake/bin/Release/validator" "$singer_build/cmake/VST3/Release/MeloSinger.vst3"
# The built bundle, as a host plays it: the pitch of notes beyond the recorded
# range and off 12-edo, and silence for a pitch out of reach.
python3 "$singer_root/verify_plugin_notes.py" "$singer_build/cmake/bin/Release/singer_host" \
  "$singer_build/cmake/VST3/Release/MeloSinger.vst3" "$singer_build/plugin-notes"
