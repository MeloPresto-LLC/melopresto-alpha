<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# Physical iPhone acceptance

Record the iPhone model, iOS version, Jammer commit, audio route, connected MIDI receiver and matching Android device/build for each comparison. Measure physical latency and haptics on the phone.

On December 2, 2026, a signed debug build on an iPhone 13 Pro Max running iOS 27.0.1 reproduced silent playback. The operating system listed neither bundled instrument. With in-process registration of the same Singer and Synth implementations, both produced a signal on the speaker route. Two tests started at the Jammer menu and held the center note after confirming a quiet mixer. Play produced a mixer peak of 0.15639. Stage Play returned Home on Cancel, then on a second entry opened the field and produced a peak of 0.14597. This establishes that a field touch produced audio samples. Listening and touch-to-acoustic latency checks remain open. [Device test instructions](Tests/Touch_Sound_Smoke.md)

1. Select an Apple development team in Xcode, sign and install `MeloPrestoJammer.xcodeproj` on the iPhone, then confirm both bundled Audio Unit extensions are registered and Singer is selected on first launch.
2. Compare the menu, two-fingertip hand fitting, mirror choice, Play Mode field, solfa labels, chords, glissando, Shift hold and reference transpose against the current Android app. In both landscape orientations, photograph the camera cutout and tap the full visible Re₃ button: neither its label nor its touch target may lie behind the cutout. Swipe from every screen edge and invoke Back while playing: the app must keep the field visible and sounding, with SHIFT then Ti₀ as the intentional exit from the field. Stage Play should show its restoration instructions before returning Home. Verify the field keeps the display awake, and closing a synthesizer editor leaves the field visible. Lifting any finger, rotating the phone, and backgrounding the app must release held notes safely.
3. Record the same note and chord through bundled Singer and Synth on both phones. Confirm the Synth preset list and selection match Android, then verify that the selected preset and sound survive audio-service reset. Compare pitch, onset, sustain, release and continuous motion expression from captured audio and packet traces, then verify Blue Axis haptics at the Kernel's cue and silence away from it.
4. Connect a MIDI 1.0 byte receiver and a MIDI 2.0 UMP receiver in turn. Confirm destination discovery, receiver/route choice, exact ordered note and expression packets, after-note-on timing, disconnection recovery and simultaneous local instrument sound. Exercise a third-party AUv3 with an editor and confirm its controls remain usable above the live button field.
5. Measure touch-to-audible onset over at least 100 notes for built-in speaker and wired output separately, reporting median, 95th percentile, worst observation and audio underruns alongside comparable Android measurements. Repeat after route change, interruption, background/foreground and extended play; report Bluetooth/AirPlay separately if used. With Guided Access and Do Not Disturb configured, exercise a call and alarm on a test device and record any unavoidable iOS overlay or audio interruption and the app's recovery.

Jim's by-eye, by-ear and by-hand acceptance remains pending after these automated and device checks. A failed or unavailable item is recorded as a gap, not a pass.

## Automated physical run on December 2, 2026

These observations are from the iPhone 13 Pro Max on iOS 27.0.1. The Android comparison for layout used the same playable dimensions in an emulator. The audio comparison replayed the captured note messages through the Android instruments' Rust implementation on the Mac.

| Test | Observation |
| --- | --- |
| Singer and all 19 Synth factory presets | Each produced a sustained note and a three-note chord. Each setting's measured spectrum matched its own reference most closely. The worst difference in active RMS level was 0.70 dB. |
| Singer response on the speaker route | 110 field touches and 110 releases. From the Compose touch handler to first mixer signal, the median was 40.8 ms, the 95th percentile was 45.3 ms and the worst was 59.5 ms. |
| Synth response with LineOut | After five warm-ups, 110 field touches produced 110 onsets. From the UIKit event timestamp to first mixer signal, the median was 61.7 ms, the 95th percentile was 72.7 ms and the worst was 78.8 ms. From the Compose handler the corresponding times were 41.4, 45.0 and 58.8 ms. |
| Synth recovery | A diagnostic posted the audio-service reset notification. The iPhone reopened its speaker route, restored Zen preset 18 and produced mixer output again. A system-initiated restart remains a separate test. |
| Landscape field | All 37 matched note centers aligned with the Android Kernel layout to within 0.00001 px. Both landscape orientations preserved the 2496 × 1224 px playing area and the first inward edge swipe kept it open. Re₃ falls outside the default 18 mm field on this iPhone. The current build uses the volume buttons for SHIFT. [Verify physical presses, holds and overlapping releases](Tests/Touch_Sound_Smoke.md) |
| External MIDI | The physical iPhone delivered MIDI 1.0 and MIDI 2.0 to diagnostic Core MIDI receivers. The key-number, MPE and MIDI 2.0 streams were captured separately. Receivers still require individual pitch and compatibility tests. |
| Live conventional input to Score | The installed Mac Score saved D4, F♯4, A4 and their chord on a conventional five-line staff. In metronome real-time mode at 750 ms, three 1.6-second iPhone field presses became three two-quarter-beat D4 attacks including a tie across a barline. Both passed over direct USB, with the iPhone as the selected Core MIDI input, and also in a separate development-relay run. An independent RTP-MIDI receiver on Wi-Fi also delivered the full triad fixture. |
| MeloPresto staff | The direct USB stream reached the Mac with six attacks and releases and wrote zero notes. In the relay run the cursor advanced without entering notes. A separate Mac fixture driving the merged native Network MIDI 2.0 receiver saved all 15 exact lattice-note occurrences, with pitch spelling, rhythm and ties matching after allowing one trailing empty measure. The iPhone app needs its own native Score sender for that path. |

These December 2 measurements describe the original build. See [the subsequent latency work](LATENCY.md) for the new input path and measurements. The original iPhone run reported 48 kHz with a 128-frame hardware buffer. These timings end at mixer samples. Acoustic speaker latency, wired-output latency, and a like-for-like latency comparison on the Z Fold remain open. [Reproducible live Score checks](Tests/Score/README.md)

Captured iPhone MIDI was also replayed into the named Mac receivers. With the Syntonic generator set to 696.578 cents, Ri and Me share MIDI key 63 but differ by 41.064 cents. Generic MPE preserved both pitches through Surge XT in CLAP and VST3 within 0.072 cents of the captured targets. The plain MIDI and FluidSynth tests produced the expected unison. Generic OB-Xf MPE, named Surge XT MPE and named JS80P MPE missed the test's one-cent pitch tolerance on at least one note. JS80P's offered plain route emitted no notes because its per-note vibrato mapping requires MPE. The receiver audio was measured on the Mac by replaying the iPhone's captured packets.

In the direct USB test, standalone Surge XT and Dexed on the Mac subscribed to the actual iPhone Core MIDI source. Each had its own Core Audio recording. Surge XT passed on the equal-tempered plain, quarter-comma plain, generic MPE and named Surge MPE routes. Its worst pitch error was 0.008 cents. Dexed passed both plain tests and missed the one-cent tolerance under MPE by up to 12 cents. Both receivers released to silence. These measurements are separate from the Mac plug-in replay above.

## Native spelling on a MeloPresto staff

The December 2 key-number test above established the failing case. A subsequent physical-device test selected **MeloPresto Score (native MIDI 2.0)** on the same iPhone 13 Pro Max, connected to the installed Score on the Mac over the local network, entered **Play**, and held three different buttons. Score saved exactly these attacks in metronome real-time mode at a 750 ms quarter-note grid.

| iPhone button | Kernel period, generator | Saved note | Saved length |
| --- | --- | --- | --- |
| Re₀ | 0, 0 | D4 (key 62) | 2 quarter beats |
| Ri₀ | −4, +7 | D♯4 (key 63) | 2 quarter beats |
| Me₀ | +3, −5 | E♭4 (key 63) | 2 quarter beats |

The independent file check read each note’s lattice coordinates, key, spelling and tied duration from the saved Score document. A shared Rust transport test also exercised simultaneous equal-pitch voices with independent releases. The staff-confirmation and fixed-tuning checks run before the sender delivers notes. This device acceptance covers the private development build and native network route. The previous direct USB results apply to the separate conventional MIDI route. [Reproduce the field test](Tests/Score/README.md)
