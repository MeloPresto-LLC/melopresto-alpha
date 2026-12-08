<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto SDK — Conformance

SDK-facing conformance **examples and fixtures**: small public inputs plus their expected `melo-api` / `melo-wasm` outputs, so adopters can confirm their integration matches canonical behavior.

## Relationship to the standalone RESPECT testkit

This is **not** the certification harness. The independently versioned [RESPECT_testkit](https://github.com/JimPlamondon/RESPECT_testkit) repository owns the public harness code, Matrix, schemas, and public fixtures. Hidden scoring inputs and anti-gaming assets are JiMS Licensing trade secrets and live in the private repository, never here.

Keep the split clear:

- `sdk/conformance/` — public, illustrative SDK conformance examples.
- `JimPlamondon/RESPECT_testkit` — the standalone public Test Suite and Kit authority pinned by `migration/cutover_receipt.json`.

The real-time export kit lives under `realtime-export/`. It contains public golden wire bytes, negative receiver fixtures, wire documentation, reference-receiver transcripts, and machine-readable verification results. These are integration aids and MeloPresto self-conformance evidence; they are not MIDI Association certification, OSC certification, or proof that an unrelated receiver has adopted the MeloPresto-native data model.
