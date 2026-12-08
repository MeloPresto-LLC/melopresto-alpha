// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import Vision
import XCTest

final class ParitySoundTests: XCTestCase {
    func testTouchLatencyCapture() throws {
        try captureTouches(mode: "touch", warmup: 0, rest: 0)
    }

    func testSynthTouchLatencyCapture() throws {
        try captureTouches(mode: "touch-synth", warmup: 5, rest: 0.45)
    }

    func testFieldSlideAndTwoFingers() throws {
        let (app, probe) = try openField(mode: "touch")
        let center = probe.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let left = center.withOffset(CGVector(dx: -90, dy: 0))
        let right = center.withOffset(CGVector(dx: 90, dy: 0))
        left.press(forDuration: 0.2, thenDragTo: right)
        Thread.sleep(forTimeInterval: 0.4)
        app.pinch(withScale: 0.25, velocity: -1)
        Thread.sleep(forTimeInterval: 0.5)
        let peak = try XCTUnwrap(probe.value as? String)
        XCTAssertTrue(peak.hasPrefix("peak="))
        app.terminate()
    }

    private func openField(mode: String) throws -> (XCUIApplication, XCUIElement) {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchEnvironment["MELO_IOS_TOUCH_SOUND_PROBE"] = "1"
        app.launchEnvironment["MELO_IOS_PARITY_MODE"] = mode
        let settings = ProcessInfo.processInfo.environment
        app.launchEnvironment["MELO_TEST_FRAMES"] = settings["MELO_TEST_FRAMES"]
        app.launch()
        XCUIDevice.shared.orientation = .portrait

        skipAnimationWaitForThisTest()
        // A preceding landscape test can leave UIKit mid-rotation. Locate
        // Play on the settled portrait screen before starting the measurement.
        var play: CGPoint?
        let deadline = Date().addingTimeInterval(10)
        repeat {
            if app.frame.height > app.frame.width {
                let image = try XCTUnwrap(app.screenshot().image.cgImage)
                let text = VNRecognizeTextRequest()
                try VNImageRequestHandler(cgImage: image).perform([text])
                if let item = text.results?.first(where: { $0.topCandidates(1).first?.string.lowercased() == "play" }) {
                    play = CGPoint(x: item.boundingBox.midX, y: 1 - item.boundingBox.midY)
                    break
                }
            }
            Thread.sleep(forTimeInterval: 0.2)
        } while Date() < deadline
        let center = try XCTUnwrap(play)
        app.coordinate(withNormalizedOffset: CGVector(dx: center.x, dy: center.y)).tap()
        let probe = app.descendants(matching: .any)["jammer.touchSoundProbe"]
        XCTAssertTrue(probe.waitForExistence(timeout: 15))
        let ready = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value == 'ready'"), object: probe)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 15), .completed)

        return (app, probe)
    }

    private func captureTouches(mode: String, warmup: Int, rest: TimeInterval) throws {
        let (app, probe) = try openField(mode: mode)
        let settings = ProcessInfo.processInfo.environment
        let note = probe.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        let count = Int(settings["MELO_TEST_COUNT"] ?? "") ?? 110
        try XCTSkipIf(count < 1, "The latency run requires at least one measured press.")
        for _ in 0..<(count + warmup) {
            note.press(forDuration: 0.12)
            if rest > 0 { Thread.sleep(forTimeInterval: rest) }
        }
        let peak = XCTNSPredicateExpectation(predicate: NSPredicate(format: "value BEGINSWITH 'peak='"), object: probe)
        XCTAssertEqual(XCTWaiter.wait(for: [peak], timeout: 5), .completed)
        Thread.sleep(forTimeInterval: 0.5)
        app.terminate()
    }
}

// Continuous display updates can make XCTest wait a minute for every press.
// Follow WebDriverAgent's test-runner approach. Only substitute the two known
// signatures, restore them after this case and still wait for explicit UI state.
// No private XCTest calls are linked into the app.
extension XCTestCase {
    func skipAnimationWaitForThisTest() {
        guard let cls = NSClassFromString("XCUIApplicationProcess") else { return }
        func replace(_ name: String, arguments: UInt32, block: Any) {
            guard let method = class_getInstanceMethod(cls, NSSelectorFromString(name)),
                  method_getNumberOfArguments(method) == arguments else { return }
            let replacement = imp_implementationWithBlock(block)
            let original = method_setImplementation(method, replacement)
            addTeardownBlock {
                method_setImplementation(method, original)
                imp_removeBlock(replacement)
            }
        }
        let one: @convention(block) (AnyObject, Bool) -> Void = { _, _ in }
        let two: @convention(block) (AnyObject, Bool, Bool) -> Void = { _, _, _ in }
        replace("waitForQuiescenceIncludingAnimationsIdle:", arguments: 3, block: one)
        replace("waitForQuiescenceIncludingAnimationsIdle:isPreEvent:", arguments: 4, block: two)
    }
}
