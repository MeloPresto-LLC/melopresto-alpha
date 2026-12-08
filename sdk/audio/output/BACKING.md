<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Recorded backing preparation

The reusable Rust output library decodes WAV (Waveform Audio File Format) uncompressed audio and OGG/Vorbis recordings, verifies each canonical song asset by SHA-256 (Secure Hash Algorithm, 256 bits), prepares the requested speed, and mixes samples into the same file and device clock as synthesized accompaniment. Kotlin passes the selected song folder and manages preparation lifecycle; it does not decode, resample, stretch, mix, or pump audio.

## Situation and problem

Canonical songs already retained relative backing paths, checksums, offsets, rights, and associated part identities. Practice excerpts shift those offsets, sometimes below zero. The former renderer ignored this metadata and synthesized notes only. Playing a recording at a slower sample rate would lower its pitch, and independently timing its playback would break synchronization with the staff. Loading the complete decoded recording would also make memory grow with song duration.

## Alternatives and evidence

| Processing choice | Observed behavior | Consequence |
|---|---|---|
| Existing notes-only renderer | Does not read recorded assets | Cannot fulfill recorded-song playback. |
| Sample-rate playback alone | Changes pitch with tempo by construction | Unsuitable for pitch-correct Practice. |
| `wsola` 0.1.0 default windows | Preserved three test pitches but moved half-speed Gaussian pulse peaks by roughly 35–42 ms | Fails the 20 ms alignment control. |
| Shorter `wsola` windows | Improved transient placement; some settings moved the 82.406889 Hz bass peak to 83.496 Hz or much farther | Transient alignment alone does not establish musical correctness. |
| `timestretch` 0.15.0 default offline engine | Exact duration and preserved test pitches; some half-speed pulse peaks moved about 43 ms | Default processing is unsuitable for this alignment control. |
| Direct `timestretch` phase vocoder with bounded streaming | At 48 kHz, 1024-sample windows and 128-sample hops preserved the tested pitches and kept pulse peaks within 8 ms | Selected for preparation, with further sensory acceptance required. |

The selected phase vocoder uses a Hann window (smoothly tapered analysis), identity phase locking (nearby frequency bins follow spectral peaks), zero special sub-bass cutoff, and reversible mid/side stereo (channel sum and difference). Independent left/right processing produced larger polarity-dependent errors in the empirical controls. Mid/side processing reduced those errors; tests also check independent channel pitches and unwanted channel leakage. The algorithm is not claimed to reproduce every recording transparently: dense music and percussion still require listening acceptance.

## Ownership, bounds, and failure behavior

The source is copied to a private preparation file while computing its checksum; the decoder reads those verified bytes. Canonicalized paths must stay inside the selected song folder. Preparation accepts up to 32 assets of at most 512 MiB each and 24 hours of decoded audio. Mono becomes equal left/right channels; stereo retains two channels. Sample rates from 8 to 384 kHz are accepted when the conversion ratio is within the upstream resampler's supported anti-aliasing range, at most 4:1 reduction. The game's 48 kHz output therefore accepts source rates through 192 kHz. Unsupported layouts, changing formats, malformed packets, non-finite samples, mismatched declared frame counts, and checksum failures are visible preparation errors.

Library import streams each recording through a 64 KiB buffer into atomic staging while computing its checksum. Its dedicated constrained-heap test imports two 48 MiB assets with a 64 MiB heap and checks failed-import cleanup. Symphonia's packet decoder, the sample-rate resampler, and the stretch windows use bounded buffers. Decoded and stretched intermediates are temporary disk files, removed on success or failure. Disk use grows with recording length; memory does not hold the full decoded recording. Cancellation is checked during copying, decoding, and stretching. Device callbacks retain their existing bounded file/ring-buffer path and never invoke these preparation algorithms.

At 100% speed, decoded float samples bypass stretching bit-for-bit. At slower speeds, output frame count follows the rounded source duration. The file's declared duration includes any encoded padding; the four-second test source's native Vorbis encoder declares 48 additional source samples, independently confirmed using ffprobe. Playback trims negative offsets at the song's count-in boundary, so an excerpt cannot leak earlier backing into its count-in. Positive offsets remain silent until the asset starts.

An asset with an empty part list is the complete recording. Assets naming parts replace synthesized copies of those parts; uncovered parts remain available as synthesized accompaniment. Separately recorded stems containing only selected target parts follow the game’s Hear target notes switch; mixed stems containing accompaniment remain audible. The recording may contain the target performance, as the specification's full-mix mode allows. This metadata does not perform source separation or claim to mute an inseparable recorded lead. Missing or corrupt declared recordings fail preparation instead of silently changing the song's sound.

## Dependencies and distribution obligations

- `timestretch` 0.15.0: MIT license; upstream [repository](https://github.com/robmorgan/timestretch-rs), revision `2eab8a79d5fa998a13370ee6a6ba83afd60a20da`. The registry archive checksum is `381e42525f3f1239707c0e30f72d2fe8503bda3bb9dbdec1769332b9cb7344be`. The integration calls its public streaming phase-vocoder and sinc-resampler interfaces without modifying upstream files.
- `symphonia` 0.5.5 and its enabled PCM (Pulse-Code Modulation), WAV, OGG, and Vorbis components: MPL-2.0 (Mozilla Public License version 2.0); [upstream source](https://github.com/pdeljanov/Symphonia/tree/v0.5.5) and [versioned documentation](https://docs.rs/symphonia/0.5.5/symphonia/). Upstream files are unmodified. Distribution must include the license and notices and provide recipients the corresponding covered source.
- Cargo.lock pins the complete dependency graph and registry checksums. Release packaging must include dependency notices and corresponding-source access, including the MIT copyright notices and all transitive obligations. The private release now stages the covered Rust dependency source packages, original notices, and a component inventory with the application; see the game’s release recipe.

The empirical comparison and retained failing controls live in the one-shot evidence directory under `stretch-research`. Automated coverage includes exact normal-speed identity, short endings, pitch and channel checks, transient placement, OGG decoding and 44.1-to-48 kHz conversion, checksum failures, scratch cleanup, count-in clipping, and the actual Kotlin-to-Rust rendering boundary with the installed instrument. Human listening and physical timing acceptance remain final release gates.
