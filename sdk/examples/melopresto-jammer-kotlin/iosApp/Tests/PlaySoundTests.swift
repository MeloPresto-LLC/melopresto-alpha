// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import XCTest
import Vision

final class PlaySoundTests: XCTestCase {
    func testHomeExitLeavesJammerAndReopensOnHome() throws {
        let app = launchJammer()
        try tapButton("Exit", in: app, capture: "Home with Exit")
        #if !DEBUG
        // On iPhone, distribution builds leave the system Home gesture to the player.
        let instructions = app.alerts["Exit Jammer"]
        XCTAssertTrue(instructions.waitForExistence(timeout: 5))
        instructions.buttons["Cancel"].tap()
        try tapButton("Exit", in: app)
        XCTAssertTrue(instructions.waitForExistence(timeout: 5))
        XCUIDevice.shared.press(.home)
        #endif
        let leftJammer = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
            [.runningBackground, .runningBackgroundSuspended].contains(app.state)
        }, object: nil)
        XCTAssertEqual(XCTWaiter.wait(for: [leftJammer], timeout: 8), .completed)
        save(XCTAttachment(screenshot: XCUIScreen.main.screenshot()), as: "After Exit")
        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
        let deadline = Date().addingTimeInterval(10)
        while try buttonCoordinate("Play", in: app) == nil && Date() < deadline {
            Thread.sleep(forTimeInterval: 0.2)
        }
        XCTAssertNotNil(try buttonCoordinate("Play", in: app, capture: "Reopened Home"))
        XCTAssertNotNil(try buttonCoordinate("Stage Play", in: app))
        XCTAssertNotNil(try buttonCoordinate("Exit", in: app))
    }

    func testPlayCenterNoteProducesMixerSignal() throws {
        let app = launchJammer()
        try tapButton("Play", in: app)
        try verifyCenterNote(in: app, mode: "Play")
    }

    func testSimulatedVolumeTapsDeliverNativePhasesWithoutChangingVolume() throws {
        #if targetEnvironment(simulator)
        throw XCTSkip("The XCTest volume keys require an iPhone device.")
        #else
        let (app, probe) = try launchVolumeButtonCheck(mode: "taps")
        try verifyVolumeCheckpoint("Before simulated taps", in: app, probe: probe, up: "0/0", down: "0/0")
        XCUIDevice.shared.press(.volumeUp)
        try verifyVolumeCheckpoint("After simulated Volume Up tap", in: app, probe: probe, up: "1/1", down: "0/0")
        XCUIDevice.shared.press(.volumeDown)
        try verifyVolumeCheckpoint("After simulated Volume Down tap", in: app, probe: probe, up: "1/1", down: "1/1")
        #endif
    }

    func testSharedShiftTransitionsShowOneUpperLeftLabelThenHideIt() throws {
        let app = XCUIApplication()
        app.launchEnvironment["MELO_IOS_FIELD_PROBE"] = "1"
        app.launchEnvironment["MELO_IOS_VOLUME_BUTTON_PROBE"] = "1"
        app.launchEnvironment["MELO_SHIFT_TIMING"] = "1"
        app.launch()
        // Watch the actual screen while the Debug driver alternates the shared
        // controller. No synthetic press is counted as physical button evidence.
        var sawHeld = false
        let deadline = Date().addingTimeInterval(12)
        while Date() < deadline {
            let shot = XCUIScreen.main.screenshot()
            let request = VNRecognizeTextRequest()
            request.usesLanguageCorrection = false
            request.recognitionLevel = .fast
            request.minimumTextHeight = 0.006
            let image = try XCTUnwrap(shot.image.cgImage)
            try VNImageRequestHandler(cgImage: image).perform([request])
            let labels = (request.results ?? []).filter { $0.topCandidates(1).first?.string == "SHIFT" }
            XCTAssertLessThanOrEqual(labels.count, 1)
            if let label = labels.first {
                XCTAssertLessThan(label.boundingBox.midX, 0.25)
                XCTAssertGreaterThan(label.boundingBox.midY, 0.75)
                if !sawHeld { save(XCTAttachment(screenshot: shot), as: "SHIFT held") }
                sawHeld = true
            } else if sawHeld {
                save(XCTAttachment(screenshot: shot), as: "SHIFT released")
                return
            }
        }
        XCTFail("Did not see SHIFT appear in the upper left and disappear.")
    }

    func testVolumeReleaseAfterReturningHome() throws {
        #if targetEnvironment(simulator)
        throw XCTSkip("The XCTest volume keys require an iPhone device.")
        #else
        try XCTSkipUnless(ProcessInfo.processInfo.environment["MELO_QA_VOLUME_KEYS"] == "taps",
                          "Requires the private iPhone and the standard portrait field.")
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .portrait
        let app = XCUIApplication()
        app.launchEnvironment["MELO_IOS_FIELD_PROBE"] = "1"
        app.launchEnvironment["MELO_IOS_VOLUME_BUTTON_PROBE"] = "1"
        app.launchEnvironment["MELO_SHIFT_HOME_RELEASE"] = "1"
        app.launch()
        let probe = app.descendants(matching: .any)["jammer.volumeButtonProbe"]
        XCTAssertTrue(probe.waitForExistence(timeout: 10))
        let held = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value BEGINSWITH 'up=0/0 down=1/0 shift=1 '"), object: probe)
        XCTAssertEqual(XCTWaiter.wait(for: [held], timeout: 10), .completed)
        // The Debug driver began a hold. Tap Ti₀ on the standard iPhone 13 Pro Max
        // field, then let XCTest supply a repeat and a real release on Home.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.884, dy: 0.431)).tap()
        XCTAssertNotNil(try buttonCoordinate("Play", in: app, capture: "Returned Home during hold"))
        XCUIDevice.shared.press(.volumeDown)
        try verifyVolumeCheckpoint("Release on Home", in: app, probe: probe, up: "0/0", down: "2/1", expectedShift: false)
        #endif
    }

    func testPhysicalVolumeButtonsHoldAndOverlapOnIPhone() throws {
        let (app, probe) = try launchVolumeButtonCheck(mode: "physical")
        try verifyVolumeCheckpoint("Keep both buttons released", in: app, probe: probe, up: "0/0", down: "0/0")
        try verifyVolumeCheckpoint("Hold Volume Up", in: app, probe: probe, up: "1/0", down: "0/0")
        try verifyVolumeCheckpoint("Release Volume Up", in: app, probe: probe, up: "1/1", down: "0/0")
        try verifyVolumeCheckpoint("Hold Volume Down", in: app, probe: probe, up: "1/1", down: "1/0")
        try verifyVolumeCheckpoint("Release Volume Down", in: app, probe: probe, up: "1/1", down: "1/1")
        try verifyVolumeCheckpoint("Hold Volume Up", in: app, probe: probe, up: "2/1", down: "1/1")
        try verifyVolumeCheckpoint("Keep holding Volume Up and also hold Volume Down", in: app, probe: probe, up: "2/1", down: "2/1")
        try verifyVolumeCheckpoint("Release Volume Up only", in: app, probe: probe, up: "2/2", down: "2/1")
        try verifyVolumeCheckpoint("Release Volume Down", in: app, probe: probe, up: "2/2", down: "2/2")
        try verifyVolumeCheckpoint("Hold Volume Down", in: app, probe: probe, up: "2/2", down: "3/2")
        try verifyVolumeCheckpoint("Keep holding Volume Down and also hold Volume Up", in: app, probe: probe, up: "3/2", down: "3/2")
        try verifyVolumeCheckpoint("Release Volume Down only", in: app, probe: probe, up: "3/2", down: "3/3")
        try verifyVolumeCheckpoint("Release Volume Up", in: app, probe: probe, up: "3/3", down: "3/3")
    }

    func testStagePlayCanCancelSetupAndStartSoundingField() throws {
        let app = launchJammer()
        try tapButton("Stage Play", in: app, capture: "Home")
        try tapButton("Cancel", in: app, capture: "Stage Play setup")
        XCTAssertNotNil(try buttonCoordinate("Play", in: app), "Cancel should return to Home.")
        try tapButton("Stage Play", in: app)
        try tapButton("Start Stage Play", in: app)
        try verifyCenterNote(in: app, mode: "Stage Play")
    }

    func testExternalScoreFieldPresses() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["MELO_QA_SCORE_TOUCH"] == "1",
                          "Requires an armed Score receiver on the Mac and the virtual MIDI test build.")
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["MELO_IOS_TOUCH_SOUND_PROBE"] = "1"
        let destination = ProcessInfo.processInfo.environment["MELO_QA_DESTINATION"]
        app.launchEnvironment["MELO_IOS_EXTERNAL_PROBE"] = destination == nil ? "field" : "direct-field"
        app.launchEnvironment["MELO_QA_DESTINATION"] = destination
        for key in ["MELO_QA_RTP_HOST", "MELO_QA_RTP_PORT"] {
            app.launchEnvironment[key] = ProcessInfo.processInfo.environment[key]
        }
        app.launchEnvironment["MELO_QA_TRACE_ID"] = ProcessInfo.processInfo.environment["MELO_QA_TRACE_ID"]
        app.launch()
        XCUIDevice.shared.orientation = .portrait
        try tapButton("Play", in: app)
        let field = app.descendants(matching: .any)["jammer.touchSoundProbe"]
        XCTAssertTrue(field.waitForExistence(timeout: 15))
        if ProcessInfo.processInfo.environment["MELO_QA_RTP_HOST"] != nil {
            Thread.sleep(forTimeInterval: 18)
        }
        for _ in 0..<3 {
            field.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 1.6)
            Thread.sleep(forTimeInterval: 0.85)
        }
    }

    private func launchVolumeButtonCheck(mode: String) throws -> (XCUIApplication, XCUIElement) {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["MELO_QA_VOLUME_KEYS"] == mode,
                          "Requires an explicitly armed private iPhone build.")
        #if targetEnvironment(simulator)
        throw XCTSkip("This check requires a physical iPhone.")
        #else
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["MELO_IOS_VOLUME_BUTTON_PROBE"] = "1"
        app.launchEnvironment["MELO_IOS_TOUCH_SOUND_PROBE"] = "1"
        app.launch()
        XCUIDevice.shared.orientation = .portrait
        try tapButton("Play", in: app)
        let probe = app.descendants(matching: .any)["jammer.volumeButtonProbe"]
        XCTAssertTrue(probe.waitForExistence(timeout: 15), "Jammer did not expose its native volume button probe in Play.")
        return (app, probe)
        #endif
    }

    private func verifyVolumeCheckpoint(_ instruction: String, in app: XCUIApplication, probe: XCUIElement,
                                        up: String, down: String, expectedShift: Bool? = nil) throws {
        let held = [up, down].contains { counts in
            let phases = counts.split(separator: "/")
            return phases.first != phases.last
        }
        let shifted = expectedShift ?? held
        let expected = "up=\(up) down=\(down) shift=\(shifted ? 1 : 0)"
        try XCTContext.runActivity(named: "\(instruction) [\(expected)]") { _ in
            let match = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value BEGINSWITH %@", expected + " "), object: probe)
            let reached = XCTWaiter.wait(for: [match], timeout: 30)
            let immediate = try XCTUnwrap(probe.value as? String)
            save(XCTAttachment(string: immediate), as: "Native probe at checkpoint – \(expected)")
            if reached != .completed {
                save(XCTAttachment(screenshot: XCUIScreen.main.screenshot()), as: "Missed volume button checkpoint")
            }
            XCTAssertEqual(reached, .completed, "Expected \(expected). Last native probe value: \(immediate)")

            // Continue sampling briefly so a delayed system volume adjustment can surface.
            var samples = [immediate]
            for _ in 0..<4 {
                Thread.sleep(forTimeInterval: 0.15)
                samples.append(try XCTUnwrap(probe.value as? String))
            }
            let screenshot = app.screenshot()
            save(XCTAttachment(screenshot: screenshot), as: "Volume button checkpoint – \(expected)")
            save(XCTAttachment(string: samples.joined(separator: "\n")), as: "Native probe samples – \(expected)")
            for value in samples {
                XCTAssertTrue(value.hasPrefix(expected + " "), "Volume button state changed before capture: \(value)")
                let fields = value.split(separator: " ")
                XCTAssertEqual(fields.count, 5, "Invalid native probe value: \(value)")
                XCTAssertTrue(fields[3].hasPrefix("volume="), "Invalid native probe value: \(value)")
                XCTAssertTrue(fields[4].hasPrefix("initial="), "Invalid native probe value: \(value)")
                let volume = try XCTUnwrap(Double(fields[3].dropFirst("volume=".count)))
                let initial = try XCTUnwrap(Double(fields[4].dropFirst("initial=".count)))
                XCTAssertEqual(volume, initial, "The Jammer volume modifier changed system output volume. Samples: \(samples)")
            }
            let request = VNRecognizeTextRequest()
            request.usesLanguageCorrection = false
            let image = try XCTUnwrap(screenshot.image.cgImage)
            try VNImageRequestHandler(cgImage: image).perform([request])
            let labels = (request.results ?? []).filter { $0.topCandidates(1).first?.string == "SHIFT" }
            XCTAssertEqual(labels.count, shifted ? 1 : 0, "Unexpected SHIFT visibility at \(expected).")
            if shifted {
                let label = try XCTUnwrap(labels.first).boundingBox
                XCTAssertLessThan(label.midX, 0.25, "SHIFT should be in the upper-left.")
                XCTAssertGreaterThan(label.midY, 0.75, "SHIFT should be in the upper-left.")
            }
        }
    }

    private func launchJammer() -> XCUIApplication {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["MELO_IOS_TOUCH_SOUND_PROBE"] = "1"
        app.launch()
        XCUIDevice.shared.orientation = .portrait
        return app
    }

    private func tapButton(_ title: String, in app: XCUIApplication, capture: String? = nil) throws {
        let coordinate = try XCTUnwrap(try buttonCoordinate(title, in: app, capture: capture), "Jammer did not show \(title).")
        coordinate.tap()
    }

    private func buttonCoordinate(_ title: String, in app: XCUIApplication, capture: String? = nil) throws -> XCUICoordinate? {
        // Locate the visible label when the Compose menu is absent from the UIKit accessibility tree.
        let screenshot = app.screenshot()
        let image = try XCTUnwrap(screenshot.image.cgImage)
        let request = VNRecognizeTextRequest()
        try VNImageRequestHandler(cgImage: image).perform([request])
        guard let button = request.results?.first(where: { $0.topCandidates(1).first?.string.caseInsensitiveCompare(title) == .orderedSame }) else { return nil }
        if let capture {
            save(XCTAttachment(screenshot: screenshot), as: capture)
        }
        return app.coordinate(withNormalizedOffset: CGVector(dx: button.boundingBox.midX, dy: 1 - button.boundingBox.midY))
    }

    private func verifyCenterNote(in app: XCUIApplication, mode: String) throws {
        skipAnimationWaitForThisTest()
        let probe = app.descendants(matching: .any)["jammer.touchSoundProbe"]
        XCTAssertTrue(probe.waitForExistence(timeout: 15), "\(mode) did not open the field.")
        let ready = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == %@", "ready"), object: probe)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 15), .completed, "No ready audio mixer. Last probe value: \(String(describing: probe.value))")

        let peakPredicate = NSPredicate(format: "value BEGINSWITH %@", "peak=")
        let signal = XCTNSPredicateExpectation(predicate: peakPredicate, object: probe)
        signal.isInverted = true
        XCTAssertEqual(XCTWaiter.wait(for: [signal], timeout: 0.5), .completed, "The mixer produced a signal before touching the field.")
        XCTAssertEqual(probe.value as? String, "ready")

        // The probe sits over the kernel field's center note and passes touches through.
        probe.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 0.7)

        let sounded = XCTNSPredicateExpectation(predicate: peakPredicate, object: probe)
        XCTAssertEqual(XCTWaiter.wait(for: [sounded], timeout: 5), .completed, "No mixer signal after touching the center note. Last probe value: \(String(describing: probe.value))")
        let value = try XCTUnwrap(probe.value as? String)
        let peak = try XCTUnwrap(Double(value.dropFirst("peak=".count)), "Invalid mixer peak: \(value)")
        XCTAssertTrue(peak.isFinite)
        XCTAssertGreaterThan(peak, 0.0001)
        save(XCTAttachment(string: value), as: "\(mode) center note mixer peak")
    }

    private func save(_ attachment: XCTAttachment, as name: String) {
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
