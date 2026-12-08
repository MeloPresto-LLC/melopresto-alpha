// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import AudioToolbox
import AVFoundation
import CoreAudioKit
import CoreMIDI
import UIKit

@MainActor
final class MeloPrestoAuV3Host: ObservableObject {
    struct Instrument: Identifiable, Equatable {
        let id: String
        let name: String
        let manufacturerName: String
        let version: UInt32
        fileprivate let component: AudioComponentDescription

        fileprivate init(_ unit: AVAudioUnitComponent) {
            component = unit.audioComponentDescription
            id = "\(component.componentType):\(component.componentSubType):\(component.componentManufacturer)"
            name = unit.name
            manufacturerName = unit.manufacturerName
            version = UInt32(truncatingIfNeeded: unit.version)
        }

        static func == (lhs: Self, rhs: Self) -> Bool { lhs.id == rhs.id }
    }

    @Published private(set) var instruments: [Instrument] = []
    @Published private(set) var selected: Instrument?
    @Published private(set) var editor: UIViewController?
    @Published private(set) var isLoading = false
    @Published private(set) var errorMessage: String?
    @Published private(set) var supportsNativeMIDI2 = false

    var onMediaServicesReset: ((Int?) -> Void)?
    var factoryPresets: [AUAudioUnitPreset] { unit?.auAudioUnit.factoryPresets ?? [] }
    var selectedPresetNumber: Int? { unit?.auAudioUnit.currentPreset?.number }

    func choosePreset(number: Int) {
        guard let preset = factoryPresets.first(where: { $0.number == number }) else { return }
        unit?.auAudioUnit.currentPreset = preset
    }

    var acceptsMIDIBytes: Bool { scheduleBytes != nil || scheduleEventList != nil }

    /// One complete projected Universal MIDI Packet, in host word order.
    struct ProjectedPacket {
        let words: [UInt32]
        let afterNoteOn: Bool

        init(words: [UInt32], afterNoteOn: Bool = false) {
            self.words = words
            self.afterNoteOn = afterNoteOn
        }
    }

    private struct Note: Hashable {
        let number: UInt8
        let channel: UInt8
    }

    private var engine = AVAudioEngine()
    private var unit: AVAudioUnit?
    private var scheduleEventList: AUMIDIEventListBlock?
    private var scheduleBytes: AUScheduleMIDIEventBlock?
    private var activeNotes = Set<Note>(minimumCapacity: 128)
    private var selectionGeneration = 0
    private var wantsPlayback = false
    private var isInterrupted = false
    private var observers: [NSObjectProtocol] = []
    #if DEBUG
    private var probeTapInstalled = false
    private var renderProbeToken: Int?
    private var armRenderProbe: ((Int64) -> Void)?
    #endif

    init() {
        // Standalone playback must be available before iOS discovers the bundled
        // extensions. The app and extensions both use the same instrument class.
        MeloPrestoRegisterBuiltInInstruments()
        observe(AVAudioUnitComponentManager.registrationsChangedNotification) { host, _ in
            host.refresh()
        }
        observe(.AVAudioEngineConfigurationChange) { host, notification in
            guard notification.object as? AVAudioEngine === host.engine else { return }
            host.recoverGraph()
        }
        observe(AVAudioSession.interruptionNotification) { host, notification in
            guard let value = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
                  let type = AVAudioSession.InterruptionType(rawValue: value) else { return }
            switch type {
            case .began:
                host.isInterrupted = true
                host.pauseGraph()
            case .ended:
                host.isInterrupted = false
                let value = notification.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
                if AVAudioSession.InterruptionOptions(rawValue: value).contains(.shouldResume) {
                    host.startIfRequested()
                }
            @unknown default:
                break
            }
        }
        observe(AVAudioSession.mediaServicesWereResetNotification) { host, _ in
            let preset = host.selectedPresetNumber
            host.unload()
            host.engine = AVAudioEngine()
            host.isInterrupted = false
            host.onMediaServicesReset?(preset)
            host.refresh()
        }
        refresh()
    }

    deinit {
        for observer in observers {
            NotificationCenter.default.removeObserver(observer)
        }
    }

    func refresh() {
        let v3Flag = AudioComponentFlags.isV3AudioUnit.rawValue
        let query = AudioComponentDescription(
            componentType: kAudioUnitType_MusicDevice,
            componentSubType: 0,
            componentManufacturer: 0,
            componentFlags: v3Flag,
            componentFlagsMask: v3Flag
        )
        var ids = Set<String>()
        let discovered = AVAudioUnitComponentManager.shared().components(matching: query)
            .map(Instrument.init)
            .filter { ids.insert($0.id).inserted }
            .sorted { lhs, rhs in
                let comparison = lhs.name.localizedStandardCompare(rhs.name)
                if comparison == .orderedSame { return lhs.id < rhs.id }
                return comparison == .orderedAscending
            }
        if instruments != discovered { instruments = discovered }
    }

    func select(_ instrument: Instrument) async {
        unload()
        let generation = selectionGeneration
        isLoading = true
        wantsPlayback = true

        do {
            // Third-party extensions run in a separate process. The two built-in
            // instruments are registered by this app and use the same host graph.
            let options: AudioComponentInstantiationOptions =
                MeloPrestoIsBuiltInInstrument(instrument.component) ? [] : .loadOutOfProcess
            let loadedUnit = try await AVAudioUnit.instantiate(
                with: instrument.component,
                options: options
            )
            guard generation == selectionGeneration else { return }
            guard !Task.isCancelled else {
                unload()
                return
            }

            let audioUnit = loadedUnit.auAudioUnit
            audioUnit.hostMIDIProtocol = ._2_0
            scheduleEventList = audioUnit.scheduleMIDIEventListBlock
            scheduleBytes = audioUnit.scheduleMIDIEventBlock
            guard scheduleEventList != nil || scheduleBytes != nil else {
                unload()
                errorMessage = "\(instrument.name) has no MIDI input."
                return
            }
            supportsNativeMIDI2 = scheduleEventList != nil && audioUnit.audioUnitMIDIProtocol == ._2_0

            unit = loadedUnit
            engine.attach(loadedUnit)
            connect(loadedUnit)
            selected = instrument
            isLoading = false
            startIfRequested()
            Task { [weak self] in
                let controller = await loadedUnit.auAudioUnit.requestViewController()
                guard let self, generation == self.selectionGeneration else { return }
                self.editor = controller
            }
        } catch {
            guard generation == selectionGeneration else { return }
            unload()
            if !Task.isCancelled {
                errorMessage = "Couldn't load \(instrument.name). \(error.localizedDescription)"
            }
        }
    }

    /// Pause the selected instrument while preserving its editor and settings.
    func stop() {
        wantsPlayback = false
        pauseGraph()
    }

    func resume() {
        wantsPlayback = true
        startIfRequested()
    }

    /// Leave Audio Unit mode or release the selected extension.
    func unload() {
        selectionGeneration += 1
        stop()
        #if DEBUG
        endAudioProbe()
        #endif
        if let unit { engine.detach(unit) }
        unit = nil
        scheduleEventList = nil
        scheduleBytes = nil
        supportsNativeMIDI2 = false
        selected = nil
        editor = nil
        isLoading = false
        errorMessage = nil
    }

    func noteOn(note: Int, velocity: Int, channel: Int = 0) {
        guard engine.isRunning, (0...127).contains(note), (0...15).contains(channel) else { return }
        let key = Note(number: UInt8(note), channel: UInt8(channel))
        guard activeNotes.insert(key).inserted else { return }
        send(0x90 | key.channel, key.number, UInt8(max(1, min(velocity, 127))))
    }

    func noteOff(note: Int, channel: Int = 0) {
        guard (0...127).contains(note), (0...15).contains(channel) else { return }
        let key = Note(number: UInt8(note), channel: UInt8(channel))
        guard activeNotes.remove(key) != nil, engine.isRunning else { return }
        send(0x80 | key.channel, key.number, 0)
    }

    func allNotesOff() {
        if engine.isRunning {
            for note in activeNotes {
                send(0x80 | note.channel, note.number, 0)
            }
        }
        activeNotes.removeAll(keepingCapacity: true)
    }

    /// Releases for projected voices must also come from the projector.
    @discardableResult
    func sendProjectedPacket(words: [UInt32], afterNoteOn: Bool = false) -> Bool {
        guard engine.isRunning else { return false }
        let packet = ProjectedPacket(words: words, afterNoteOn: afterNoteOn)
        guard canSend(packet) else { return refuseProjectedPacket() }
        return schedule(packet, at: AUEventSampleTimeImmediate + (afterNoteOn ? 1 : 0))
    }

    /// Keep the entire projector batch together so later unmarked packets cannot
    /// jump ahead of an earlier packet marked for delivery after its Note On.
    @discardableResult
    func sendProjectedPackets(_ packets: [ProjectedPacket]) -> Bool {
        if packets.isEmpty { return true }
        guard engine.isRunning else { return false }
        var markedCount: AUEventSampleTime = 0
        for packet in packets {
            guard canSend(packet) else { return refuseProjectedPacket() }
            if packet.afterNoteOn { markedCount += 1 }
            guard markedCount < 4096 else {
                errorMessage = "The projected MIDI batch exceeds the Audio Unit scheduling offset."
                return false
            }
        }
        var time = AUEventSampleTimeImmediate
        for packet in packets {
            if packet.afterNoteOn { time += 1 }
            if !schedule(packet, at: time) { return false }
        }
        return true
    }

    private func canSend(_ packet: ProjectedPacket) -> Bool {
        guard let word = packet.words.first else { return false }
        switch word >> 28 {
        case 0x2:
            let status = UInt8(truncatingIfNeeded: word >> 16)
            return packet.words.count == 1 && (0x80..<0xF0).contains(status) && (scheduleEventList != nil
                || (scheduleBytes != nil && word & 0x0F00_0000 == 0))
        case 0x4:
            return supportsNativeMIDI2 && packet.words.count == 2
        case 0x5:
            return supportsNativeMIDI2 && packet.words.count == 4
        default:
            return false
        }
    }

    private func refuseProjectedPacket() -> Bool {
        errorMessage = "The selected Audio Unit cannot accept this projected MIDI packet."
        return false
    }

    private func schedule(_ packet: ProjectedPacket, at time: AUEventSampleTime) -> Bool {
        let word = packet.words[0]
        let isMIDI1 = (word >> 28) == 0x2
        if let scheduleEventList {
            let status = packet.words.withUnsafeBufferPointer { words in
                guard let baseAddress = words.baseAddress else { return kMIDIInvalidClient }
                var events = MIDIEventList()
                let first = MIDIEventListInit(&events, isMIDI1 ? ._1_0 : ._2_0)
                _ = MIDIEventListAdd(&events, MemoryLayout<MIDIEventList>.size,
                                     first, 0, words.count, baseAddress)
                return scheduleEventList(time, 0, &events)
            }
            guard status == noErr else {
                errorMessage = "The Audio Unit rejected a MIDI packet (status \(status))."
                return false
            }
            return true
        }

        // A raw MIDI 2 or SysEx8 packet has no lossless MIDI 1 fallback.
        guard let scheduleBytes, isMIDI1 else { return false }
        let status = UInt8(truncatingIfNeeded: word >> 16)
        let operation = status & 0xF0
        let length = operation == 0xC0 || operation == 0xD0 ? 2 : 3
        var bytes = (status, UInt8(truncatingIfNeeded: word >> 8), UInt8(truncatingIfNeeded: word))
        withUnsafeBytes(of: &bytes) { buffer in
            guard let pointer = buffer.bindMemory(to: UInt8.self).baseAddress else { return }
            scheduleBytes(time, 0, length, pointer)
        }
        return true
    }

    private func send(_ status: UInt8, _ byte1: UInt8, _ byte2: UInt8) {
        if let scheduleEventList {
            // MIDI 1.0 channel voice message in Universal MIDI Packet group zero.
            var word = UInt32(0x20000000) | (UInt32(status) << 16) | (UInt32(byte1) << 8) | UInt32(byte2)
            var events = MIDIEventList()
            let packet = MIDIEventListInit(&events, ._1_0)
            _ = MIDIEventListAdd(&events, MemoryLayout<MIDIEventList>.size, packet, 0, 1, &word)
            _ = scheduleEventList(AUEventSampleTimeImmediate, 0, &events)
        } else if let scheduleBytes {
            var bytes = (status, byte1, byte2)
            withUnsafeBytes(of: &bytes) { buffer in
                guard let pointer = buffer.bindMemory(to: UInt8.self).baseAddress else { return }
                scheduleBytes(AUEventSampleTimeImmediate, 0, 3, pointer)
            }
        }
    }

    private func connect(_ unit: AVAudioUnit) {
        engine.connect(unit, to: engine.mainMixerNode, format: nil)
    }

    #if DEBUG
    /// Opt-in mixer probe for instrument output checks.
    func beginAudioProbe(
        capture: MeloPrestoAudioCapture? = nil,
        onPeak: (@Sendable (Float) -> Void)? = nil
    ) {
        guard !probeTapInstalled else { return }
        probeTapInstalled = true
        capture?.mark("presentation", ns: Int64(ProcessInfo.processInfo.systemUptime * 1e9),
                      fields: [String(engine.outputNode.presentationLatency),
                               String(engine.mainMixerNode.outputPresentationLatency),
                               AVAudioSession.sharedInstance().mode.rawValue])
        if #available(iOS 18.0, *), let capture, let au = unit?.auAudioUnit {
            let probe = MeloPrestoRenderProbe()
            armRenderProbe = probe.arm
            renderProbeToken = au.token(byAddingRenderObserver: { flags, time, frames, _ in
                guard flags.contains(.unitRenderAction_PreRender) else { return }
                if time.pointee.mFlags.contains(.sampleTimeValid),
                   probe.discontinuity(start: Int64(time.pointee.mSampleTime), frames: Int64(frames)) {
                    capture.mark("render_gap", ns: Int64(AVAudioTime.seconds(forHostTime: mach_absolute_time()) * 1e9))
                }
                let scheduled = probe.take()
                guard scheduled != 0 else { return }
                let hostTime = time.pointee.mHostTime
                let sampleNs = Int64(AVAudioTime.seconds(forHostTime: hostTime) * 1_000_000_000)
                let callbackNs = Int64(AVAudioTime.seconds(forHostTime: mach_absolute_time()) * 1_000_000_000)
                capture.mark("render", ns: callbackNs, fields: [String(scheduled), String(sampleNs), String(frames)])
            })
        }
        var reported = false
        engine.mainMixerNode.installTap(onBus: 0, bufferSize: 256, format: nil) { buffer, time in
            capture?.record(buffer, at: time)
            guard !reported, let channels = buffer.floatChannelData else { return }
            let frames = Int(buffer.frameLength)
            let maximum = (0..<Int(buffer.format.channelCount)).reduce(Float.zero) { found, channel in
                max(found, (0..<frames).reduce(Float.zero) { peak, frame in
                    max(peak, abs(channels[channel][frame]))
                })
            }
            if maximum > 0.0001 {
                reported = true
                NSLog("MELO_AUDIO_PROBE nonzero output peak=%f", maximum)
                onPeak?(maximum)
            }
        }
    }

    func markNoteScheduling(ns: Int64) {
        armRenderProbe?(ns)
    }

    func endAudioProbe() {
        if let token = renderProbeToken { unit?.auAudioUnit.removeRenderObserver(token) }
        renderProbeToken = nil
        armRenderProbe = nil
        guard probeTapInstalled else { return }
        engine.mainMixerNode.removeTap(onBus: 0)
        probeTapInstalled = false
    }
    #endif

    private func startIfRequested() {
        guard wantsPlayback, !isInterrupted, unit != nil, !engine.isRunning else { return }
        do {
            try engine.start()
            errorMessage = nil
        } catch {
            errorMessage = "Couldn't start instrument audio. \(error.localizedDescription)"
        }
    }

    private func pauseGraph() {
        allNotesOff()
        engine.stop()
        // Off events may not render when a graph stops or a route is lost.
        // Reset the unit's voices before that graph is allowed to play again.
        engine.reset()
    }

    private func recoverGraph() {
        guard let unit else { return }
        pauseGraph()
        engine.disconnectNodeOutput(unit)
        connect(unit)
        startIfRequested()
    }

    private func observe(
        _ name: Notification.Name,
        action: @escaping @MainActor (MeloPrestoAuV3Host, Notification) -> Void
    ) {
        let observer = NotificationCenter.default.addObserver(forName: name, object: nil, queue: nil) {
            [weak self] notification in
            // Defer graph reconfiguration beyond AVAudioEngine's notification callback.
            Task { @MainActor in
                guard let self else { return }
                action(self, notification)
            }
        }
        observers.append(observer)
    }
}
