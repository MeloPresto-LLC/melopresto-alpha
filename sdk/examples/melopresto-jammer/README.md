<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto™ Jammer

This SDK example renders MeloPresto™ Jammer, a browser-hosted MeloPresto Wicki button field backed by `melo-api` and `melo-wasm`.

Do not open `index.html` directly as a `file://` URL. Chrome blocks local file pages from loading the shared `.wasm` file, so direct file open shows a localhost instruction instead of the button field.

Serve it from the repo root:

```sh
python3 -m http.server 8766
```

Then open:

```text
http://127.0.0.1:8766/sdk/examples/melopresto-jammer/index.html
```

The `button-field-pane` contains only the playable field. It is the future Android/Kotlin Multiplatform candidate surface. The `control-pane` is browser harness only: `Orientation` swaps the current test pane orientation and `Dimensions` cycles minimum-target device panes followed by representative phone/tablet pane buckets.

The dimension cycle starts with the actual minimum-target device resolutions from `Specs/Target_Hardware.md`: HOSM 480x854 (Safaricom Neon Kicka 4, Tecno F1, Tecno F2 LTE), A22 480x960 (itel A22), and Go 720x1440 (Infinix Smart 2 Go). The older representative buckets follow.

Defaults: the Pipes sound (this example's own choice, the same sound the Android app starts on) with that sound's own tuning (syntonic temperament, 700 cent generator, 1200 cent period, `293.660004` Hz Reference Pitch), the Kernel's default 18 mm fingertip width (the `fingertip_width_mm` entry of `universal_defaults_json`), from which the Kernel derives the canonical button outline, the centre spacing and the pane membership (a button belongs when its centre is on the pane), and Kicka 4 4in landscape on first load. A touch sounds each button the fingertip overlaps by at least 20% of the fingertip width, the same rule the Android app applies.

High-level wrapper services used or extended: note labels, octave numbers, diatonic styling, the jammer button-field layout and button outlines (`whobawi_pane_layout_json`), fingertip touch hits (`whobawi_touch_hits_json`), DTf0 lookup, bundled MeloPresto Sound catalog data, MeloPresto Synth modal playback, and shared generated WASM support.

If `melo-wasm` changes, rebuild the shared browser support from repo root:

```sh
python3 sdk/web/melo-sound/build_wasm.py
python3 sdk/web/melo-sound/build_prototype.py
```

This sample intentionally does not import patent renders, OCR outputs, local OCR environments, copied throwaway WASM, caches, temp server files, local source PDFs, private fixtures, credentials, or other restricted/private throwaway artifacts.
