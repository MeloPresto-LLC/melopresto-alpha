<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto real-time export conformance kit

This public kit lets an instrument or synthesizer implementation compare its MIDI 1.0, MIDI 2.0, and Open Sound Control (OSC) bytes and receiver behavior with MeloPresto version 1. It contains examples, not a certification mark.

## Contents

- `wire-format.md` defines byte order, packet boundaries, field interpretation, precision, and the development-identity restriction.
- `fixtures/golden-v1.json` contains the canonical positive packets and their expected decoded state.
- `fixtures/negative-v1.json` contains ten required rejection cases and requires every failure to leave published receiver state unchanged.
- `examples/native-midi2-reference-receiver.json` and `examples/native-osc-reference-receiver.json` show the receiver state transitions expected for complete state, note identity, expression, note release, and reconnect.
- `probe/` holds the pitch probe and the end-to-end verifier for hosted synthesizer plug-ins, with its own `README.md`; `results/stage1-probe/`, `results/stage1-facts.json` and `results/stage1-e2e.json` are their stored results of 23 November 2026.
- `results/phase-6.json`, `results/phase-7.json`, and `results/phase-8.json` record the commands and outcomes for reference receivers, platform surfaces, and local FOSS interoperability.

## How to verify

Run the Rust test file `realtime_conformance_fixture` of `melo-api` (from `Libraries/melo`: `cargo test -p melo-api --test realtime_conformance_fixture`). Its first test regenerates every positive packet through the Kernel's encoders with the example program `melo-api/examples/realtime_conformance.rs` and compares the bytes with `golden-v1.json`; the same program rewrites the fixture (`cargo run -q -p melo-api --example realtime_conformance > ../../sdk/conformance/realtime-export/fixtures/golden-v1.json`). Its second test, `reference_receivers_reject_every_negative_fixture`, executes every negative case through the corresponding reference receiver or encoder boundary and compares the observed errors with `negative-v1.json`.

The MIDI 2 native vectors use the research-and-development identity `0x007D`. That identity is deliberately marked non-publishable. A shipping MeloPresto-native MIDI 2 product must use an organization identity owned by the MeloPresto publishing entity.

Reference-receiver self-consistency proves that the published sender and receiver examples agree. It does not prove that any third-party product understands MeloPresto-native tuning, note identity, or expression. Independent standard-envelope decoding and applied receiver/audio evidence are reported separately.
