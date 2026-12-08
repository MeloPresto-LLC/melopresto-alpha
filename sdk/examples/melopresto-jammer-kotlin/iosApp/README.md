<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# iOS Jammer build

Run `./build_ios.sh simulator` from this directory to generate the sound library, receiver profiles, notices and Xcode project, then build the iOS simulator app with its Singer and Synth Audio Unit extensions; use `./build_ios.sh device` for an unsigned iPhone build. Full Xcode, XcodeGen, the project Gradle dependencies, and the Rust `aarch64-apple-ios` and `aarch64-apple-ios-sim` targets are required. The generated Xcode project and DerivedData are ignored; edit `Project.yml` and source files instead.

The Kotlin Multiplatform framework shares the Jammer menu, button-field UI, touch state and Rust Kernel interface with Android where portable. Swift and Objective-C++ implement Apple's audio unit hosting, Core MIDI and OS lifecycle. The app registers Singer and Synth directly for standalone playback. It shares their Objective-C++ Audio Unit class and Rust instruments with the bundled extensions. Their AUv3 receiver profiles live beside the Android profiles in `sdk/realtime-export/profiles`. The app requires the [physical-iPhone checks](DEVICE_ACCEPTANCE.md) for touch latency, actual audio output, haptics and device MIDI routes before parity can be claimed.

See [iPhone touch and sound timing](LATENCY.md) for measurements, trade-offs and the real-finger test.

## Stage setup

On the Jammer Home screen, **Play** opens the field immediately. **Stage Play** shows preparation steps for Guided Access, Do Not Disturb and Clock alarms before opening the same field. Leaving Stage Play through SHIFT and Ti₀ brings up the restoration steps. The app defers system-edge gestures and keeps the display awake in either mode. See Apple’s instructions for [Guided Access](https://support.apple.com/en-us/111795) and [Do Not Disturb](https://support.apple.com/en-us/105112).

On the iPhone button-field, hold **Volume Up**, **Volume Down**, or both to enter SHIFT. **SHIFT** appears in the upper left. Release the last held button to leave SHIFT. To return to Jammer Home, hold a volume button, tap Ti₀, then release the volume button.

Both iPhone build configurations use a non-public UIKit interface for volume-button presses and releases. These builds are for private installation. iOS can briefly change the output volume. Jammer remembers the level at the first press and requests that level during the hold and after the last release. It discards the saved level if the audio route changes. [Button tests](Tests/Touch_Sound_Smoke.md)

**Exit** is the third button on Jammer Home. On an iPhone with the privately installed Debug build, tapping it returns to the iPhone Home Screen. Distribution builds ask iOS to close the window on devices that support multiple windows. On an iPhone with one window, Exit explains the Home gesture or Home button. Leaving the app suspends audio through the normal app lifecycle. Reopening Jammer returns to its menu.

## Write a MeloPresto staff from the iPhone

1. On the Mac, open a version of MeloPresto Score with native Jammer input. Select a rest on the target MeloPresto staff and enable metronome real-time note entry.
2. On the iPhone, open the Jammer Home screen. Under **MIDI destination**, choose **MeloPresto Score (native MIDI 2.0)**. In **Mac running MeloPresto Score**, enter the Mac’s local hostname or IP address. The default UDP port is 5504.
3. On the iPhone, tap **Connect to Score**. If iOS asks to find devices on your local network, tap **Allow**. Wait for **Connected to MeloPresto Score. The selected staff is ready.**, then tap **Play**.
4. On the Mac, the staff records the spelling of each button you play. To end the connection, return to Jammer Home on the iPhone and select **None** under **MIDI destination**.

The original Play tuning adopts the reference frequency of the factory Score staff for this connection. The native route is available in Debug builds and private development builds compiled with `MELO_PRIVATE_SCORE_DEVELOPMENT`. Public builds require a shipping organization identity before this route can be offered. [Native wire format](../../../conformance/realtime-export/wire-format.md)
