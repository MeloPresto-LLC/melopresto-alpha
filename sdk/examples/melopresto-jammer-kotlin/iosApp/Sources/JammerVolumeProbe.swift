// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

#if DEBUG
import AVFAudio
import UIKit
import MeloPrestoJammerShared

/// Record native transitions separately from explicitly requested software display tests.
final class JammerVolumeProbe: UILabel {
    private let trace = DispatchQueue(label: "org.melopresto.jammer.volume-test")
    let checksHomeRelease = ProcessInfo.processInfo.environment["MELO_SHIFT_HOME_RELEASE"] == "1"
    private var upPress = 0
    private var upRelease = 0
    private var downPress = 0
    private var downRelease = 0
    private var initial: Float = 0
    private var observation: NSKeyValueObservation?
    var shift = false { didSet { publish() } }

    static func makeIfRequested() -> JammerVolumeProbe? {
        guard ProcessInfo.processInfo.environment["MELO_IOS_VOLUME_BUTTON_PROBE"] == "1" else { return nil }
        let probe = JammerVolumeProbe(frame: CGRect(x: 4, y: 4, width: 2, height: 2))
        probe.isAccessibilityElement = true
        probe.isUserInteractionEnabled = false
        probe.accessibilityIdentifier = "jammer.volumeButtonProbe"
        probe.accessibilityLabel = "Volume button events"
        return probe
    }

    func markDisplay(_ visible: Bool) {
        mark("layer \(visible)")
        let link = CADisplayLink(target: self, selector: #selector(nextFrame(_:)))
        link.add(to: .main, forMode: .common)
    }

    @objc private func nextFrame(_ link: CADisplayLink) {
        link.invalidate()
        mark("display callback target=\(link.targetTimestamp)")
    }

    func mark(_ event: String) {
        append(event, to: "shift-timing.log")
    }

    /// Isolate shared input through display from the time iOS takes to deliver a press.
    func runDisplayCheckIfRequested(input: JammerFieldInput) {
        guard ProcessInfo.processInfo.environment["MELO_SHIFT_TIMING"] == "1" else { return }
        for i in 0..<12 {
            DispatchQueue.main.asyncAfter(deadline: .now() + 2 + Double(i) * 0.45) { [weak self] in
                guard let self else { return }
                let pressed = i.isMultiple(of: 2)
                self.mark("input \(pressed)")
                input.volumeButton(key: .volumeup, pressed: pressed)
            }
        }
    }

    func attach(to view: UIView) {
        guard superview == nil else { return }
        view.addSubview(self)
        let audio = AVAudioSession.sharedInstance()
        initial = audio.outputVolume
        observation = audio.observe(\.outputVolume, options: [.new]) { [weak self] _, change in
            guard let volume = change.newValue else { return }
            DispatchQueue.main.async { self?.publish(volume: volume) }
        }
        publish()
    }

    func event(up: Bool, pressed: Bool, cancelled: Bool) {
        if cancelled {
            NSLog("Jammer volume button cancelled")
        } else if up {
            if pressed { upPress += 1 } else { upRelease += 1 }
        } else {
            if pressed { downPress += 1 } else { downRelease += 1 }
        }
        publish()
    }

    private func publish(volume: Float? = nil) {
        let level = volume ?? AVAudioSession.sharedInstance().outputVolume
        let value = String(format: "up=%d/%d down=%d/%d shift=%d volume=%.6f initial=%.6f",
                           upPress, upRelease, downPress, downRelease, shift ? 1 : 0, level, initial)
        accessibilityValue = value
        append(value, to: "volume-button-test.log")
    }

    private func append(_ value: String, to name: String) {
        let line = "\(ProcessInfo.processInfo.systemUptime) \(value)\n"
        trace.async {
            let file = URL.documentsDirectory.appendingPathComponent(name)
            do {
                if !FileManager.default.fileExists(atPath: file.path) {
                    try Data().write(to: file)
                }
                let output = try FileHandle(forWritingTo: file)
                defer { try? output.close() }
                try output.seekToEnd()
                try output.write(contentsOf: Data(line.utf8))
            } catch {
                NSLog("Jammer volume test log: %@", error.localizedDescription)
            }
        }
    }
}
#endif
