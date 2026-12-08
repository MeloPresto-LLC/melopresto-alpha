<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto legacy-synth presets

These product-maintained data files make receiver-specific MeloPresto expression mappings explicit. They are not adapter programs and do not sit between MeloPresto and the synthesizer while music is playing.

## JS80P 4

Import `js80p-melo-mpe.js80p` into JS80P 4 and select a lower MIDI Polyphonic Expression zone with 15 member channels in the JS80P interface. JS80P does not act on the MIDI Polyphonic Expression Configuration Message, so that zone selection is a required receiver setting.

Configure MeloPresto to use a 12-semitone member-channel pitch-bend range for this preset. MeloPresto still transmits the matching Registered Parameter Number setup and reset sequence; the preset maps the pitch wheel through two macros so the receiver's sounding pitch matches that declared range.

The preset maps arousal to channel-pressure-controlled distortion, Blue Axis to control 74-controlled wave folding, motion-vibrato intensity to per-note control 1, and tremolo intensity to per-note control 11. The last two controls change the depth of separate five-hertz pitch and six-hertz amplitude oscillators. MeloPresto sends a neutral value immediately after Note On so receiver defaults cannot introduce unrequested modulation.

The Phase 8 interoperability evidence records the exact JS80P source revision, raw event schedule, measured target pitch, modulation changes, and release silence.
