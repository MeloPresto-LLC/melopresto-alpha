// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

#if DEBUG
import AVFAudio
import Foundation
import Synchronization

/// Debug-only, stereo Float32 capture with timestamps on the device's host clock.
final class MeloPrestoAudioCapture: @unchecked Sendable {
    let mode: String
    var measuresTouch: Bool { mode == "touch" || mode == "touch-synth" }
    private let queue = DispatchQueue(label: "org.melopresto.jammer.audio-capture")
    private let pcm: FileHandle
    private let trace: FileHandle
    private var offset = 0

    init?(mode: String) {
        guard ["presets", "touch", "touch-synth", "recovery"].contains(mode),
              let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
        else { return nil }
        self.mode = mode
        let pcmURL = documents.appendingPathComponent("parity-\(mode).f32")
        let traceURL = documents.appendingPathComponent("parity-\(mode).tsv")
        do {
            try FileManager.default.createDirectory(at: documents, withIntermediateDirectories: true)
            try Data().write(to: pcmURL)
            try Data().write(to: traceURL)
            pcm = try FileHandle(forWritingTo: pcmURL)
            trace = try FileHandle(forWritingTo: traceURL)
        } catch {
            NSLog("MELO_PARITY_CAPTURE unable to create capture: %@", error.localizedDescription)
            return nil
        }
    }

    func record(_ buffer: AVAudioPCMBuffer, at time: AVAudioTime) {
        guard time.isHostTimeValid, let channels = buffer.floatChannelData else { return }
        let frames = Int(buffer.frameLength)
        let right = Int(buffer.format.channelCount) > 1 ? 1 : 0
        var samples = [Float](repeating: 0, count: frames * 2)
        for frame in 0..<frames {
            samples[frame * 2] = channels[0][frame]
            samples[frame * 2 + 1] = channels[right][frame]
        }
        let data = samples.withUnsafeBytes { Data($0) }
        let ns = Int64(AVAudioTime.seconds(forHostTime: time.hostTime) * 1_000_000_000)
        let sampleRate = buffer.format.sampleRate
        queue.async {
            do {
                try self.pcm.write(contentsOf: data)
                self.write("buffer\t\(ns)\t\(self.offset)\t\(frames)\t\(sampleRate)")
                self.offset += frames
            } catch {
                NSLog("MELO_PARITY_CAPTURE PCM write failed: %@", error.localizedDescription)
            }
        }
    }

    func mark(_ event: String, ns: Int64, fields: [String] = []) {
        let row = ([event, String(ns)] + fields).joined(separator: "\t")
        queue.async { self.write(row) }
    }

    private func write(_ row: String) {
        do {
            try trace.write(contentsOf: Data((row + "\n").utf8))
        } catch {
            NSLog("MELO_PARITY_CAPTURE trace write failed: %@", error.localizedDescription)
        }
    }
}

/// Wait for the first render callback after an observed MIDI Note On enters the host.
@available(iOS 18.0, *)
final class MeloPrestoRenderProbe: Sendable {
    private let armedAt = Atomic<Int64>(0)

    // This observer has one writer, the audio thread. Only report anomalies.
    private let nextFrame = Atomic<Int64>(.min)
    func discontinuity(start: Int64, frames: Int64) -> Bool {
        let expected = nextFrame.exchange(start + frames, ordering: .relaxed)
        return expected != .min && expected != start
    }

    func arm(at ns: Int64) { armedAt.store(ns, ordering: .releasing) }
    func take() -> Int64 { armedAt.exchange(0, ordering: .acquiringAndReleasing) }
}
#endif
