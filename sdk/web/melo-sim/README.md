<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto Simulator

MeloPresto Simulator is a **generated, self-contained SDK demo deliverable**: a single HTML file that plays the MeloPresto keyboard with the full 2032 instrument-control suite, with all audio routed through the Rust `melo-wasm` / `melo-api` / `dt-synth` engine (no JavaScript synth fallback).

## What is source, what is generated

- **`src/MeloPresto_Simulator.base.html`** — the pristine base app (source). Edit this for base-app changes.
- **`dist/MeloPresto_Simulator.html`** — the generated deliverable (do not hand-edit). Built from `src/`, `../ui/MeloPresto_InstrumentPanel.html`, `../melo-sound/melo_library.js`, and the `../melo-sound/wasm/` bindings.
- There is **no root compatibility copy** — `dist/MeloPresto_Simulator.html` is the single canonical deliverable.

## Rebuild

```sh
cd GitHub/melopresto
python3 sdk/web/melo-sound/build_library.py
python3 sdk/web/melo-sound/build_prototype.py
```

`build_prototype.py` invokes the reproducible Rust→WASM build (`build_wasm.py`, needs the Rust toolchain + `wasm-bindgen`), embeds the bindings, inlines the MeloPresto Sound library, and writes `dist/MeloPresto_Simulator.html`. It is idempotent — it always rebuilds from `src/`, so re-running cannot double-inject.

## MeloPresto™ Jammer Debug Bridge

Use the repo launcher instead of hand-running adb setup:

```sh
tools/launch_melo_sim_jammer_bridge.sh
```

On macOS, `tools/Launch MeloPresto Simulator Jammer Bridge.command` does the same thing from Finder. The launcher selects the attached Android device, forwards `localhost:8787`, cold-starts `org.melopresto.jammer/.MainActivity` with the debug bridge extras, verifies that the forwarded WebSocket port is reachable, and opens `dist/MeloPresto_Simulator.html`.

Over the bridge the page sends MeloPresto™ Jammer the tuning (the whole tuning, or one of its numbers), the arousal and the three motion-axis switches, and nothing else. MeloPresto™ Jammer makes no synthesizer's sound itself, so a preset, the body model, the exciter mode and every sound number stay in MeloPresto Simulator. `tools/tests/test_simulator_jammer_bridge.py` runs the page's own bridge client and holds what it sends to what the phone's side takes.
