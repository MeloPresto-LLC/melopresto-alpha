#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

app_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
project_dir="$(cd "$app_dir/.." && pwd)"
sdk_kind="${1:-simulator}"
case "$sdk_kind" in
  simulator) destination='generic/platform=iOS Simulator' ;;
  device) destination='generic/platform=iOS' ;;
  *) echo "Usage: $0 [simulator|device]" >&2; exit 2 ;;
esac

: "${JAVA_HOME:?Set JAVA_HOME to the root of your JDK first}"
export JAVA_HOME
export PATH="$JAVA_HOME/bin:$PATH"
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
if [[ ! -d "$ANDROID_HOME" ]]; then
  echo "Android SDK not found at $ANDROID_HOME; set ANDROID_HOME to the installed SDK" >&2
  exit 1
fi

for required_tool in cargo xcodegen xcodebuild; do
  command -v "$required_tool" >/dev/null || { echo "Missing $required_tool" >&2; exit 1; }
done

repo_dir="$(cd "$app_dir/../../../.." && pwd)"
# Both plugins use a separate Cargo lockfile from the shared Kotlin inputs.
cargo fetch --locked --manifest-path "$repo_dir/Libraries/melo/Cargo.toml"
cargo fetch --locked --manifest-path "$repo_dir/sdk/apps/melopresto-synth-aap/plugin/ios/Cargo.toml"

cd "$project_dir"
./gradlew :app:writeMeloSoundLibraryAsset :app:writeMeloReceiverProfilesAsset :app:copyAapNotices :app:copyMeloSingerNotices
cd "$app_dir"
xcodegen generate --spec Project.yml
xcodebuild -project MeloPrestoJammer.xcodeproj -scheme MeloPrestoJammer -configuration Debug -destination "$destination" -derivedDataPath "$app_dir/DerivedData" ARCHS=arm64 ONLY_ACTIVE_ARCH=YES CODE_SIGNING_ALLOWED=NO build
