#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

test_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
binary="$(mktemp "${TMPDIR:-/tmp}/melo-midi-smoke.XXXXXX")"
trap 'rm -f "$binary"' EXIT
for configuration in DEBUG RELEASE; do
  swiftc -D "$configuration" -parse-as-library -o "$binary" \
    "$test_dir/../Sources/MeloPrestoMidiOutput.swift" \
    "$test_dir/../Sources/MeloPrestoMidiRouting.swift" \
    "$test_dir/MeloPrestoMidiTransportSmoke.swift"
  "$binary"
done
