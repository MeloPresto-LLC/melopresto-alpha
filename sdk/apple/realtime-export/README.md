<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto Apple real-time output

This Swift package owns CoreMIDI and UDP socket handles. A generated MeloPresto UniFFI session supplies ordered packet groups and owns held-note, route-switch, bounded-queue, and stale-motion policy.

CoreMIDI destinations expose their protocol identifier, so MIDI 1 byte packets and MIDI 2 Universal MIDI Packet words use their corresponding send APIs. OSC packets are sent unchanged over UDP.
