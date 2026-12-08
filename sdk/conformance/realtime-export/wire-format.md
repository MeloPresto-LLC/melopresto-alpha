<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# Real-time export wire format notes

## Shared example state

The version 1 examples use the 11-prime-limit Syntonic temperament, revision 1, effective event sequence 10, a 1200-cent period, a 700-cent generator, a 293.66-hertz reference tone, Tone Diamond horizontal value 50, and Tone Diamond vertical value 0. The temperament fingerprint is computed from the exact definition and does not depend on its informative name.

The played note has lattice position `(n_per=0,n_gen=0)`, strength 0.5, and wire voice slot 1. The continuous expression snapshot is arousal 0.25, Blue Axis -0.5, motion-vibrato intensity 0.75, and tremolo intensity 0.125.

## MIDI 1.0

Each `packets_hex` item is one complete MIDI 1.0 message in transmission order. Values are hexadecimal bytes. MIDI 1.0 basic mode is deliberately legacy and lossy: the example projects the lattice point to note number 62 and quantizes strength 0.5 to velocity 64. The matching Note Off uses the same note number.

## MIDI 2.0

Each `packets_hex` item is one complete Universal MIDI Packet. Every 32-bit word is written most-significant byte first so a file or network tool can reconstruct the words without relying on the computer's native byte order.

The complete tuning vector is seven System Exclusive 8 packets. Its payload identifies the development organization, MeloPresto family, structure kind, schema version, revision, effective sequence, 32-byte temperament fingerprint, five current tuning values, and integrity check. A receiver stages the packet sequence and publishes the tuning only after the final packet, length, identity, version, integrity check, definition fingerprint, and revision all pass.

The native note lifecycle first sends four System Exclusive 8 packets that identify the wire voice, event sequence, lattice point, tuning revision, final sounding frequency, and strength. It then sends per-note pitch, Note On, and matching Note Off Universal MIDI Packets. The five MeloPresto accidental banks are native-mode semantics only; they are not used by legacy MIDI 2 or MIDI Polyphonic Expression.

The identity `0x007D` is reserved for research and development and must not appear in a shipping MeloPresto-native stream. The published flag in the golden file makes that limitation machine-readable.

## Open Sound Control 1.0

Each `packets_hex` item is one complete OSC datagram. OSC integers and floating-point values use network byte order. OSC text and type strings end with a zero byte and are padded to a multiple of four bytes. The native examples use only the four OSC 1.0 required argument types: 32-bit integer, 32-bit floating-point number, string, and byte array.

`/melo/v1/tuning/state` is a whole-state message. It carries every exact definition field as canonical text, the current tuning as OSC 32-bit floating-point values, revision and effective sequence as canonical decimal strings, and the fingerprint as lowercase hexadecimal. The decoder declares the resulting floating-point precision and recomputes the exact fingerprint before publication.

Native note and expression addresses are scoped by two-digit player number. Note On carries the wire slot, lattice point, strength, tuning revision, and final sounding frequency. Note Off carries the same wire slot. Expression carries the tuning revision and all four continuous MeloPresto values together.

The SuperCollider legacy vector sends directly to `/s_new`, `/n_set`, and `/n_free`. It uses the final sounding frequency and the four product-maintained MeloPresto-to-SuperCollider control names. No separately installed adapter process is assumed.

## Failure rule

Every negative fixture must fail with the named error and must leave the last published tuning and active-voice state unchanged. A timeout means unknown or incomplete, never unsupported. Reconnect discards partial input, active wire voices, expression, and current tuning before discovery and state refresh start again.
