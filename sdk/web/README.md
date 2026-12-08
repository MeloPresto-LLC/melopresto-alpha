<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto SDK — Web

The browser adoption surface. All playback here routes through Rust MeloPresto Synth via `melo-wasm` / `melo-api`; there is no JavaScript synthesis fallback. The default browser audio host is AudioWorklet with WASM bytes supplied through `processorOptions`; `ScriptProcessorNode` is retained only for legacy or forced-fallback testing.

- **`ui/`** — browser UI components (`MeloPresto_InstrumentPanel.html` and the per-section panels). `MeloPresto_InstrumentPanel.html` is the source of truth for the control suite that MeloPresto Simulator embeds.
- **`melo-sound/`** — browser MeloPresto Sound support: the build scripts (`build_library.py`, `build_wasm.py`, `build_prototype.py`), the generated `melo_library.js` catalog bundle, and the generated `wasm/` bindings.
- **`melo-sim/`** — the MeloPresto Simulator demo: pristine base in `src/`, generated self-contained deliverable in `dist/MeloPresto_Simulator.html`. See `melo-sim/README.md`.

Rebuild from `GitHub/melopresto`:

```sh
python3 sdk/web/melo-sound/build_library.py
python3 sdk/web/melo-sound/build_prototype.py
```
