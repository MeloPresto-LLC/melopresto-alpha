<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# Live Score field test

This test checks whether three presses on a physical iPhone become three sustained D4 notes in a saved MeloPresto Score document. It requires macOS, Xcode, a signed Jammer build for testing, a paired iPhone, and a disposable blank conventional five-line score. Recording a MeloPresto staff with this conventional key-number route is a separate acceptance case.

1. In Xcode on the Mac, build the Jammer scheme for testing on the iPhone. Locate the resulting `Build/Products` directory containing the device `.xctestrun` file and the signed app.
2. On the Mac, run `run_field_test.py` with the project Python environment. Supply the Products directory, device UDID and a new path ending in `.mscx` or `.mscz`. The helper clones the build, enables background audio only in the test copy so iOS permits a virtual MIDI destination, and signs it with the same development identity.
3. In Score on the Mac, select **Jammer field test** for MIDI input. Select the first rest on the blank staff, choose metronome real-time note entry and use a 750 ms quarter-note interval. Return to the terminal and press Return to start the test.
4. On the iPhone, XCTest opens **Play** and holds the center note three times for 1.6 seconds each. An observer receives the Jammer's projected MIDI through Core MIDI. On the Mac, the test forwards each new note message from that observer into Score. This relay uses the Xcode device connection and adds variable delay. Use independent audio and transport measurements for latency.
5. In Score on the Mac, save the performance to the specified path. Press Return in the terminal. The verifier checks the three phone Note On/Off pairs and three written attacks of two quarter beats each, combining segments tied across a barline. The helper reinstalls the original signed app when it exits. Restore your previous Score MIDI input and note-entry settings.

For a direct external test, set the XCTest runner variables `MELO_QA_SCORE_TOUCH=1` and `MELO_QA_DESTINATION` to a unique substring of the iPhone's connected Core MIDI destination label. Run `PlaySoundTests/testExternalScoreFieldPresses` from the ordinary signed build. In this mode the diagnostic selects the same destination and receiver profile as the app menu. For the verified wired setup, enable the connected iPhone in Audio MIDI Setup on the Mac and use the destination `IDAM MIDI Host` in the runner. In Score select the source **iPhone**. Connect and arm a separate real receiver on the Mac. Read the captured MIDI at that receiver and inspect the saved score.

The standalone `verify_capture.py` accepts a phone trace and a saved score. It compares attacks and chord membership, checks releases, and handles incoming and outgoing ties. Pass `--quarters-per-attack 2` for the sustained center-note fixture. The exact two-dimensional Score protocol has separate receiver conformance tests in the Score repository.

## Native MeloPresto staff

On the Mac, open a new copy of the Score repository's `src/engraving/tests/melostaff_data/native-live-melody-blank.mscx` in a Score build with its native receiver. Select the first quarter rest and use metronome real-time note entry with the quarter-note grid at 750 ms. This staff uses the factory D4 reference, a 1200-cent period and a 700-cent generator.

On the Mac, set `MELO_QA_NATIVE_SCORE_HOST` in the **test runner** environment to the Mac's LAN hostname or IPv4 address and UDP port 5504. Run `NativeScoreTests/testRealFieldPreservesTwoNamesForOnePitch` on an iPhone 13 Pro Max with the standard right-handed 18 mm field. The test uses the Jammer's visible destination menu and waits for the staff to accept the native session. It plays Re₀, Ri₀ and Me₀ through the physical device's landscape touchscreen.

In Score on the Mac, save the take. Run `verify_native_field.py` with the saved score path using the project Python environment. The check reads the written lattice coordinates, MIDI keys, conventional spellings and duration after combining ties. Ri₀ and Me₀ must both use key 63 and retain their distinct coordinates and D-sharp/E-flat spellings.
