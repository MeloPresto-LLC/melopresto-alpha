// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import CoreHaptics
import CoreMotion
import UIKit

/// iOS sensor and haptic I/O. The audio engine determines the musical gesture
/// and supplies the Boolean cue after each submitted sample.
@MainActor
final class MeloPrestoMotionHaptics {
    struct Sample: Equatable, Sendable {
        let timestampNs: Int64
        let valid: Bool
        let qw: Float
        let qx: Float
        let qy: Float
        let qz: Float
        let screenQuarterTurns: UInt8

        static let invalid = Sample(
            timestampNs: 0, valid: false, qw: 1, qx: 0, qy: 0, qz: 0, screenQuarterTurns: 0
        )
    }

    private let motion = CMMotionManager()
    private var orientation: (@MainActor () -> UIInterfaceOrientation)?
    private var onSample: (@MainActor (Sample) -> Void)?
    private var generation: UInt64 = 0
    private var timestampNs: Int64 = 0
    private var hasValidSample = false

    private var engine: CHHapticEngine?
    private var player: CHHapticAdvancedPatternPlayer?
    private var hapticGeneration: UInt64 = 0
    private var lastActiveCueNs: Int64?
    private var attemptedCurrentCue = false

    /// Use the playing scene's interface orientation and start while it is active.
    func start(
        orientation: @escaping @MainActor () -> UIInterfaceOrientation,
        onSample: @escaping @MainActor (Sample) -> Void
    ) {
        self.orientation = orientation
        self.onSample = onSample
        guard !motion.isDeviceMotionActive else { return }
        let frames = CMMotionManager.availableAttitudeReferenceFrames()
        let reference: CMAttitudeReferenceFrame
        if frames.contains(.xArbitraryZVertical) {
            reference = .xArbitraryZVertical
        } else if frames.contains(.xArbitraryCorrectedZVertical) {
            reference = .xArbitraryCorrectedZVertical
        } else {
            invalidate()
            return
        }
        guard motion.isDeviceMotionAvailable else {
            invalidate()
            return
        }

        generation &+= 1
        let generation = self.generation
        // The Android game sensor requests a sample every 20 milliseconds.
        motion.deviceMotionUpdateInterval = 1.0 / 50.0
        motion.startDeviceMotionUpdates(using: reference, to: .main) { [weak self] data, error in
            // This callback was registered on OperationQueue.main.
            MainActor.assumeIsolated {
                guard let self, generation == self.generation else { return }
                guard error == nil, let data else {
                    self.invalidate()
                    return
                }
                self.receive(data)
            }
        }
    }

    /// Call on pause, stop and disposal. Queued samples from the old stream
    /// are discarded and a final invalid sample clears the engine's motion input.
    func stop() {
        generation &+= 1
        motion.stopDeviceMotionUpdates()
        let report = onSample
        orientation = nil
        onSample = nil
        invalidate()
        hapticGeneration &+= 1
        engine?.stop(completionHandler: nil)
        engine = nil
        report?(.invalid)
    }

    /// Receives an explicit engine cue at the submitted sensor sample's timestamp.
    /// A cue starts immediately and tolerates gaps shorter than 80 ms.
    func onCue(_ active: Bool, timestampNs: Int64) {
        guard hasValidSample, timestampNs > 0 else { return }
        if active {
            lastActiveCueNs = timestampNs
            guard !attemptedCurrentCue else { return }
            attemptedCurrentCue = true
            startHaptic()
        } else if let lastActiveCueNs, timestampNs >= lastActiveCueNs,
                  timestampNs - lastActiveCueNs >= 80_000_000 {
            clearCue()
        }
    }

    private func receive(_ data: CMDeviceMotion) {
        let nanos = data.timestamp * 1_000_000_000
        let q = data.attitude.quaternion
        guard nanos.isFinite, nanos >= 1, nanos < Double(Int64.max),
              q.w.isFinite, q.x.isFinite, q.y.isFinite, q.z.isFinite else {
            invalidate()
            return
        }
        let timestamp = Int64(nanos)
        guard timestamp > timestampNs else { return }

        timestampNs = timestamp
        hasValidSample = true
        // Core Motion's reference-to-device rotation is inverted for the
        // device-to-world quaternion consumed by the Android/Rust motion path.
        onSample?(Sample(
            timestampNs: timestamp, valid: true,
            qw: Float(q.w), qx: Float(-q.x), qy: Float(-q.y), qz: Float(-q.z),
            screenQuarterTurns: Self.quarterTurns(orientation?() ?? .unknown)
        ))
    }

    private static func quarterTurns(_ orientation: UIInterfaceOrientation) -> UInt8 {
        switch orientation {
        case .landscapeRight: return 1
        case .portraitUpsideDown: return 2
        case .landscapeLeft: return 3
        default: return 0
        }
    }

    private func invalidate() {
        timestampNs = 0
        hasValidSample = false
        clearCue()
        onSample?(.invalid)
    }

    private func clearCue() {
        lastActiveCueNs = nil
        attemptedCurrentCue = false
        if let player {
            try? player.stop(atTime: CHHapticTimeImmediate)
            self.player = nil
        }
    }

    private func startHaptic() {
        guard CHHapticEngine.capabilitiesForHardware().supportsHaptics else { return }

        do {
            let engine = try hapticEngine()
            try engine.start()
            let pulse = CHHapticEvent(
                eventType: .hapticContinuous,
                parameters: [
                    .init(parameterID: .hapticIntensity, value: 90.0 / 255.0),
                    .init(parameterID: .hapticSharpness, value: 0.1)
                ],
                relativeTime: 0,
                duration: 0.5
            )
            let pattern = try CHHapticPattern(events: [pulse], parameters: [])
            let player = try engine.makeAdvancedPlayer(with: pattern)
            player.loopEnd = 0.5
            player.loopEnabled = true
            try player.start(atTime: CHHapticTimeImmediate)
            self.player = player
        } catch {
            // Feedback is optional. Permit another attempt on the next cue transition.
        }
    }

    private func hapticEngine() throws -> CHHapticEngine {
        if let engine { return engine }

        let engine = try CHHapticEngine()
        engine.playsHapticsOnly = true
        engine.isAutoShutdownEnabled = true
        hapticGeneration &+= 1
        let generation = hapticGeneration
        engine.resetHandler = { [weak self] in
            Task { @MainActor in
                guard let self, generation == self.hapticGeneration else { return }
                self.player = nil
                self.attemptedCurrentCue = false
            }
        }
        engine.stoppedHandler = { [weak self] _ in
            Task { @MainActor in
                guard let self, generation == self.hapticGeneration else { return }
                self.player = nil
                self.attemptedCurrentCue = false
            }
        }
        self.engine = engine
        return engine
    }
}
