<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# iPhone touch and sound timing

The playing target is a consistently short interval from physical contact to sound. [Wessel and Wright](https://cnmat.berkeley.edu/sites/default/files/2002_problems-and-prospects-for-intimate-musical-control-of-computers.pdf#page=3) propose 10 ms with variation under 1 ms. [Jack and colleagues](https://doi.org/10.1525/mp.2018.36.1.109) found that variable delay hurt musicians' ratings even at a 10 ms average. These are design targets. Published numbers use different endpoints. For example, [GeoShred's developers](https://www.moforte.com/wp-content/uploads/2020/05/Music-Acoustica-Presentation.pdf#page=56) report 25–35 ms, and [MobileFaust](https://nime.org/proceedings/2015/nime2015_153.pdf#page=2) measured 36 ms on an iPhone 5 with an external recorder.

## Device measurements on December 3, 2026

XCTest pressed the center of the playing field on an iPhone 13 Pro Max running iOS 27.0.1. These are signed development builds on the speaker route at 48 kHz. Each row covers 110 measured presses. Synth LineOut also had five warmups. All measured starts and releases matched. The old Singer trace starts later than the old Synth trace, so compare each row using its own starting point.

| Interval to first mixer signal, milliseconds | Median | 95th percentile | Worst |
| --- | ---: | ---: | ---: |
| Original Synth, UIKit timestamp | 61.68 | 72.68 | 78.76 |
| Updated Synth, UIKit timestamp | 19.00 | 22.38 | 23.25 |
| Updated Synth, app delivery | 3.09 | 3.39 | 3.68 |
| Original Singer, shared field handler | 40.77 | 45.29 | 59.49 |
| Updated Singer, shared field handler | 2.87 | 3.19 | 3.51 |
| Updated Singer, UIKit timestamp | 19.15 | 22.94 | 23.63 |
| Updated Singer, app delivery | 2.93 | 3.26 | 3.58 |

The original Synth spent a median 35.62 ms between the shared handler and scheduling. In the updated build it takes about 0.3 ms. The remaining median interval before the app receives a simulated press is about 16 ms. The quiet subset included all 110 Singer presses and 18 Synth presses. The latter had a 19.88 ms median from the UIKit timestamp. The first Synth press before warmup took 23.90 ms. No instrument sample-time skips or mixer timeline gaps over one frame were detected in either updated run. The phone reported zero speaker volume during these internal captures. Physical action-to-sound under 10 ms remains unverified.

Short Synth trials separated the changes. Prepared geometry and direct input at 128 frames brought the median from 61.68 to 28.08 ms. At 64 frames it was 23.51 ms, then 20.28 ms with the faster display request. At 32 frames with measurement mode the time from delivery to mixer signal was 5.34 ms before moving event publication into the input call. These exploratory runs used 8–18 measured presses each. They are too small to rank rare delays.

## What changed

- [AudioKit Synth One](https://github.com/AudioKit/AudioKitSynthOne/blob/6466a3715c96b7ecf1dd255a218cbd571408a314/AudioKitSynthOne/Keyboard/UI%20Components/KeyboardView%2BTouches.swift#L67-L139), [AudioKit Keyboard](https://github.com/AudioKit/Keyboard/blob/3b1a7bfd6f2e49f23ee9fb317a8fde2c3152f371/Sources/Keyboard/MultitouchView.swift#L11-L49) and [Hexaphone](https://github.com/glenn-barnett/hexaphone/blob/8015d48a4cc73a9e9c82ec482e05178307d75179/Classes/KeysView.m#L152-L185) handle finger transitions directly. The Jammer now passes UIKit finger identity and position to Kotlin immediately. Drawing can follow. The shared SHIFT, overlapping fingers, note releases and Kernel spelling rules still apply. No predicted finger position triggers a note.
- The Kernel prepares the exact button outlines once per layout. Each press or slide supplies two coordinates and gets ordered lattice points back. The old path transferred and decoded the whole layout on every touch. The JSON interface still uses the same geometry algorithm.
- Android's render callback and the iPhone's serial input handler call the same Rust procedure to publish performance events. On iPhone the AU host can now schedule the projected packets in the same call as the touch. It previously waited for RemoteIO and a later timer. The timer still services background changes. RemoteIO owns the independent lesson click. The hosted instrument renders audio on its own audio thread.
- During active Play, including SHIFT, a display link requests the screen's highest refresh rate to shorten the interval between UIKit deliveries. Leaving Play or losing foreground activity releases the request. This costs power. [Apple allows the system to choose the rate](https://developer.apple.com/documentation/bundleresources/information-property-list/cadisableminimumframedurationonphone). Apple's [low-latency event dispatch](https://developer.apple.com/documentation/uikit/uiupdatelink/wantslowlatencyeventdispatch) applies to Pencil events.
- The app requests 32 frames at 48 kHz. The tested phone granted 32 even when asked for 16. Smaller buffers give third-party instruments less time per callback. [Apple recommends checking the negotiated values](https://developer.apple.com/library/archive/qa/qa1631/_index.html). The playback-only [measurement mode](https://developer.apple.com/documentation/avfaudio/avaudiosession/mode-swift.struct/measurement) reduced reported speaker presentation latency from 12.60 to 2.65 ms on the test phone. It can lower loudness. The Jammer does not boost gain to compensate.

## Improving delivery inside UIKit

A diagnostic build timed entry to the application event dispatcher. In two 20-press Synth runs, the median from that entry to the keyboard fell from 1.32 to 0.36 ms when a transparent native view received touches directly above the field. Entry to mixer signal fell from 4.37 to 3.28 ms. The median before application dispatch was 14.72 and 14.38 ms respectively, including any automation delay. The app uses the faster view during Play. It does not intercept application-wide dispatch. The 110-press table above predates this final change.

The signed revision before that change also passed a 400-chord diagnostic across Singer and all 19 Synth settings. All 3,200 starts and releases reached the instrument packets, with no detected render or mixer timeline gaps within each setting. In a separate isolated-note comparison the mixer signal followed the matched Android engine's intrinsic attack by 2.4–3.1 ms across the 20 settings. Bottles took about 23 ms including its own 20 ms attack. All 20 level envelopes were closest to their own reference. Darkbow's steady spectrum was slightly closer to Synth bass. Plucker had the weakest same-preset spectral similarity at 0.941. These tests leave listening and longer sets to the player.

## Reading the measurements

UIKit timestamps and audio host timestamps share the device uptime clock. The first interval includes any delay in automation and iOS event delivery. The second begins when the Jammer receives the touch. Both end at the host time of a mixer sample. That timestamp can be several milliseconds ahead of the render callback. Adding the reported presentation latency blindly risks counting overlapping time twice. Neither interval measures finger contact or the speaker.

The analyzer requires one matched press, release, schedule and render observation per trial. It searches both channels from the first eligible render for the first sample reaching the greater of 0.0001 full scale and three times the peak in the preceding 25 ms. It reports the quiet subset separately and rejects missing events, discontinuities and silence. A slow preset attack or a previous note's tail can affect this threshold. A continuous timeline alone cannot rule out every audible glitch.

## Repeating the tests

On the Mac, build the signed Debug scheme for the connected iPhone. Run the two latency capture cases in ParitySoundTests separately. After each case, copy the matching parity-touch or parity-touch-synth TSV and stereo Float32 files from the app Documents directory. Use Tests/analyze_latency.py in the project Python environment with 110 measured notes and zero warmups for Singer or five for Synth. The UI test runner skips its animation-idle wait where supported, following [WebDriverAgent](https://github.com/appium/WebDriverAgent/blob/master/WebDriverAgentLib/Categories/XCUIApplicationProcess%2BFBQuiescence.m). It still checks readiness and sends UIKit presses through the playing field.

For real fingers, on the Mac run Tests/measure_fingers.py in the project Python environment with the device identifier from Xcode. Follow the instructions in Terminal. It temporarily reopens the installed development app, records only its internal mix and restores ordinary launch. For physical latency, record contact and output together on one external clock, using a contact sensor and a microphone near the speaker or a wired output. Repeat with the performance audio route, chords, rapid slides and the heaviest instrument. Report the median, 95th percentile, worst case and any lost notes.
