<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto SDK

This is the **SDK** — the Apache-2.0 *adoption surface* of MeloPresto. It is the front door for makers and external clients who want to embed, play, tune, or build on MeloPresto in a browser or other host.

## SDK vs. Kernel — the one rule to remember

- The **Kernel** (the Rust crates under `Libraries/melo/crates/`) owns the canonical musical, tuning, syntonic-geometry, MeloPresto Sound, and MeloPresto Synth semantics. It is the single source of sonic truth and is licensed **MPL-2.0**.
- The **SDK** (this tree) is the **Apache-2.0** adoption layer. It **consumes** the Kernel through the stable maker-facing API crate **`melo-api`** and its browser binding **`melo-wasm`**. The SDK must **not** re-implement Kernel semantics, and there is **no JavaScript synthesis fallback** — all playback routes through Rust MeloPresto Synth via `melo-wasm` / `melo-api`.
- Note-label packs under `notation/note-labels/` are SDK display data. They map Kernel `CanonicalNoteClassName` identifiers to app-facing labels without changing interchange identity.

Normative rules live in `../Code_Architecture_Rules.md` (the single rulebook). This README applies and points to those rules; it does not restate them.

## Layout

```text
sdk/
  notation/
    note-labels/ # schemas, packs, and validator for display labels
  web/
    ui/        # browser UI components (instrument panel, exciter, resonator, …)
    melo-sound/  # browser MeloPresto Sound support: build scripts + generated melo_library.js, melo_sound_library_text.js + wasm/
    melo-sim/
      src/   MeloPresto_Simulator.base.html               # pristine base app (source)
      dist/  MeloPresto_Simulator.html                    # generated, self-contained demo deliverable
  examples/    # SDK usage examples (melo-api / melo-wasm)
  conformance/ # SDK-facing examples; certification uses the standalone RESPECT_testkit repository
  tools/       # SDK-specific tooling notes
```

The Rust **API/binding layer** the SDK depends on is **not** copied here; it stays in the workspace:

- `Libraries/melo/crates/melo-api` — stable maker-facing API (Apache-2.0).
- `Libraries/melo/crates/melo-wasm` — browser/WASM binding (Apache-2.0).

## Giving the web binding the sound library

`melo-wasm` holds no sounds of its own (`KERN-014`: content is loaded, not compiled in). A page hands it the library as one JSON text and passes that text to the engine and to the catalog functions:

```js
const engine = new W.WasmModalEngine(globalThis.MELO_SOUND_LIBRARY_JSON);
const entries = JSON.parse(W.melo_sound_catalog_entries_json(globalThis.MELO_SOUND_LIBRARY_JSON));
```

- **The text's form:** `{"temperaments": [text, …], "bodies": [text, …], "sounds": [{"file_name": name, "text": text}, …]}`, where each `text` is the whole text of one file from `Sounds/library/`, unchanged.
- **The SDK's copy:** `web/melo-sound/build_library.py` writes `web/melo-sound/melo_sound_library_text.js`, which sets `globalThis.MELO_SOUND_LIBRARY_JSON`. A page loads it with a script tag before it creates an engine; the Simulator build inlines it.
- **Audio worklets:** an engine created inside an audio worklet needs the text too. The pages pass it as `processorOptions.libraryJson`.
- **The Android MeloPresto Jammer app's copy:** the app's Gradle task `writeMeloSoundLibraryAsset` runs `melo_synth_library` (in `melo-synth-bridge`) to write the same text into the generated APK (Android application package) asset `melo_sound_library.json`. The app reads that asset at start-up and hands its text to its engine crate, which reads it for facts alone (the temperaments a stated tuning may belong to, and the tuning free play starts in) and makes no sound from it; the engine compiles no sound in. MeloPresto Synth's plug-in, which ships in the same package and runs in its own process, reads the same asset and builds the Kernel's sound-production component (`ModalEngine`) from that text with `ModalEngine::from_library_text`.
- **Reading the text:** `melo-api` reads the text (`melo_api::read_sound_library_text`, which returns the three lists). Text that is not JSON is refused with `sound.library_text.unreadable`; a missing list or a member that is not text with `sound.library_text.member_invalid`, whose field `name` is `temperaments`, `bodies`, `sounds`, or a sound's `file_name` or `text`.
- **A page's own library:** a page may build the same form from any temperament, body and sound files; the Kernel refuses text it cannot read. The Kernel also refuses a library in which a sound names a temperament or a body that the library does not hold (`sound.temperament.unknown`, `sound.body.unknown`, whose `path` field is `sounds[i].tuning.temperament` or `sounds[i].body.model` for the sound at position `i` of `sounds`), and `set_live_melo_sound_json` refuses an imported sound that does so (`path` is `tuning.temperament` or `body.model`). A sound whose body is `(none)` has no body.

## Setting a live control

A live control is a number that can change while notes sound, such as the period, a sound's brightness, Arousal or the Blue Axis. A single live control set outside its range is refused, like a file, a library or a whole tuning that states a value outside its range. An app limits its own controls before it calls.

- **The ranges:** the Kernel states each control's range once, in its live-parameter schema: `melo_api::live_param_schema_json()`, which the web binding returns as `engine.param_schema_json()` (the Simulator's `paramSchema()`). Each row carries `id`, `min` and `max`. An app reads the range from there and never writes the numbers a second time.
- **The refusal:** a value outside `min..=max` is refused with the code `sound.value.out_of_range`, whose fields are `path` (the control's identifier), `value`, `min` and `max`; a value that is not a number is refused with `sound.value.not_finite`. Each limit itself is accepted. A refused call changes nothing, and `set_tuning_snapshot` checks all of its numbers before it sets any.
- **Values from outside:** where an app receives values from a controller, a network message, phone motion or a plug-in host, limiting them to the Kernel's range is that app's job. The web instrument panel (`web/ui/MeloPresto_InstrumentPanel.html`) limits each value it hands the engine with the schema's range; the Android MeloPresto Jammer engine's debug bridge limits each received value the same way; the plug-in adapter in `melo-synth-bridge` limits each host value to the range its parameter registry read from the schema.

## Source vs. generated

| Kind | Examples | Committed? |
|---|---|---|
| Source | `web/ui/*.html`, `web/melo-sim/src/MeloPresto_Simulator.base.html`, `web/melo-sound/build_*.py` | yes |
| Generated (labelled, intentional) | `web/melo-sim/dist/MeloPresto_Simulator.html`, `web/melo-sound/melo_library.js`, `web/melo-sound/melo_sound_library_text.js`, `web/melo-sound/wasm/*` | yes — carry source + rebuild labels |
| Generated (ordinary build output) | Rust `target/`, `__pycache__/`, Android Gradle `build/` (including the Jammer app's `melo_sound_library.json` asset) | no — gitignored |

Never hand-edit a generated file; edit its source/generator and rebuild.

## Rebuild MeloPresto Simulator

```sh
cd GitHub/melopresto
python3 sdk/web/melo-sound/build_library.py      # catalog  -> melo_library.js
python3 sdk/web/melo-sound/build_prototype.py     # assemble -> sdk/web/melo-sim/dist/MeloPresto_Simulator.html
```

`build_prototype.py` runs the reproducible Rust→WASM step (`build_wasm.py`, which needs the Rust toolchain + `wasm-bindgen`) and embeds the result, so the deliverable is a single double-clickable file with **no external runtime dependencies**.

## Single deliverable

`sdk/web/melo-sim/dist/MeloPresto_Simulator.html` is the one canonical, double-clickable MeloPresto Simulator deliverable. It is generated from `sdk/web/melo-sim/src/MeloPresto_Simulator.base.html` by `build_prototype.py`; there is no root compatibility copy.
