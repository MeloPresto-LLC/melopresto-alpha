<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto browser real-time output

This adapter owns browser-only handles while the MeloPresto WebAssembly session owns note lifecycle, bounded queue policy, route changes, and latest-value motion coalescing.

Web MIDI destinations advertise MIDI 1 modes only because the browser API does not expose MIDI 2 Universal MIDI Packets. Native and mapped OSC use binary WebSocket messages. Permission denial and unavailable modes are reported to the caller instead of silently falling back.
