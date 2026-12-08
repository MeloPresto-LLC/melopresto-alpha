<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# Play and Stage Play touch sound on iPhone

Use an unlocked iPhone with Developer Mode enabled. In Xcode on the Mac, set your development team for the app, extensions and UI test runner. One test taps **Play** and holds the center note. The other taps **Stage Play**, verifies that **Cancel** returns to Home, then reopens **Stage Play**, taps **Start Stage Play** and holds the center note. The debug-only probe measures the Jammer mixer without generating notes.

In Terminal on the Mac, run the UI test from `iosApp` after generating the project with `build_ios.sh device`.

```sh
xcodebuild test -project MeloPrestoJammer.xcodeproj -scheme MeloPrestoJammer \
  -configuration Debug -destination 'platform=iOS,id=<iPhone ID>' \
  -parallel-testing-enabled NO -allowProvisioningUpdates \
  DEVELOPMENT_TEAM=<team ID> \
  -only-testing:MeloPrestoJammerUITests/PlaySoundTests
```

Record the result with the Jammer commit, iPhone model, iOS version and audio route. The test checks the host mixer signal. Speaker and external-output listening checks are part of [physical iPhone acceptance](../DEVICE_ACCEPTANCE.md).

## Volume buttons and SHIFT on iPhone

On your iPhone, unlock the device and set the volume somewhere in the middle of its range before starting. Keep the audio route fixed during the run. Use the private Debug build. The tests read the app's native volume button callbacks and compare measured output volume with the initial volume at each checkpoint, including a short settle. Each successful checkpoint attaches a screenshot and probe samples to the result bundle.

In Terminal on your Mac, build the signed test bundle from `iosApp`.

```sh
xcodebuild build-for-testing -project MeloPrestoJammer.xcodeproj -scheme MeloPrestoJammer \
  -configuration Debug -destination 'platform=iOS,id=<iPhone ID>' \
  -derivedDataPath DerivedData -allowProvisioningUpdates DEVELOPMENT_TEAM='<team ID>'

# Substitute the generated filename under DerivedData/Build/Products.
cp 'DerivedData/Build/Products/<generated>.xctestrun' DerivedData/Build/Products/VolumeButtons.xctestrun
runner=DerivedData/Build/Products/VolumeButtons.xctestrun
/usr/libexec/PlistBuddy -c 'Add :MeloPrestoJammerUITests:EnvironmentVariables:MELO_QA_VOLUME_KEYS string taps' "$runner"
```

In Terminal on your Mac, run the simulated tap check. XCTest simulates one tap on each volume button. The check requires both native phases for each tap, balanced counts afterward, and no SHIFT label after release.

```sh
xcodebuild test-without-building -xctestrun "$runner" \
  -destination 'platform=iOS,id=<iPhone ID>' -parallel-testing-enabled NO \
  -only-testing:MeloPrestoJammerUITests/PlaySoundTests/testSimulatedVolumeTapsDeliverNativePhasesWithoutChangingVolume \
  -resultBundlePath /tmp/jammer-volume-taps.xcresult
```

In Terminal on your Mac, run the physical hold check when someone is ready at the iPhone.

```sh
/usr/libexec/PlistBuddy -c 'Set :MeloPrestoJammerUITests:EnvironmentVariables:MELO_QA_VOLUME_KEYS physical' "$runner"

xcodebuild test-without-building -xctestrun "$runner" \
  -destination 'platform=iOS,id=<iPhone ID>' -parallel-testing-enabled NO \
  -only-testing:MeloPrestoJammerUITests/PlaySoundTests/testPhysicalVolumeButtonsHoldAndOverlapOnIPhone \
  -resultBundlePath /tmp/jammer-volume-physical.xcresult
```

On your iPhone, wait for **Play** to open in portrait. Follow the hold and release instructions printed in Terminal on your Mac, one at a time. Keep each button in the instructed position until Terminal prints the next instruction. Allow up to 30 seconds per instruction. The sequence checks each button alone and both release orders when the buttons overlap. Each held checkpoint requires a single **SHIFT** label in the upper-left. Each fully released checkpoint requires the label to disappear.

In Xcode on your Mac, open the result bundle to review the screenshots and native probe values. Record the build commit, iPhone model, iOS version and audio route with the result.

### SHIFT display timing

The Debug UI test `testSharedShiftTransitionsShowOneUpperLeftLabelThenHideIt` drives the shared controller directly. It checks screenshots for one upper-left label followed by its disappearance. Its simulated holds provide no evidence of physical overlap.

With the volume probe enabled, the app writes `Documents/shift-timing.log` alongside the volume trace. Both use system uptime. Compare the UIKit action timestamp, callback arrival, label visibility change, next display callback, and any scene or Play transitions. The display callback is a scheduling observation. Only an external recording of the finger and screen can establish the full mechanical press to visible response interval. The software timing sequence runs only when the separate `MELO_SHIFT_TIMING` flag is also set to 1.

### Returning Home with Volume Down held

On the standard portrait iPhone 13 Pro Max field, run `testVolumeReleaseAfterReturningHome` with the same private tap configuration. Its Debug driver starts a simulated hold. XCTest taps Ti₀, verifies the Home menu, then sends a Volume Down repeat and release. The probe must receive the release, keep SHIFT off and report the original level. This checks the transition even though XCTest cannot keep a real button depressed across a touch.

For physical acceptance, on the iPhone hold Volume Down in Play, tap Ti₀, wait for Home, then release Volume Down. Check that the level settles at its starting value. A fresh volume press on Home should adjust the level normally. Repeat with Volume Up. Brief changes can still occur during a hold.
