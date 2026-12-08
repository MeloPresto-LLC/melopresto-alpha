// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import Combine
import AVFAudio
import Foundation
import MeloPrestoJammerShared
import UIKit

/// Keeps the shared Rust performance engine and the selected AUv3 instrument in one lifetime.
/// Note IDs from the button field are MeloPresto IDs, never MIDI key numbers: only the Rust
/// projector's framed packets cross into the Audio Unit.
@MainActor
final class MeloPrestoSoundCoordinator: NSObject, ObservableObject, @preconcurrency IosNoteEventSink, @preconcurrency IosMidiMenuBridge, @preconcurrency IosSynthMenuBridge {
    @Published private(set) var status = "Connecting MeloPresto Singer…"
    @Published private(set) var selectedInstrumentID: String?

    var showSynthesizerEditor: ((UIViewController, String) -> Void)?
    var hideSynthesizerEditor: (() -> Void)?

    private(set) var audio: IosAudioOutput?
    let host = MeloPrestoAuV3Host()
    let midiState = IosMidiMenuState()
    let synthState = IosSynthMenuState()
    let motionHaptics = MeloPrestoMotionHaptics()
    var onPlayModeChanged: ((Bool) -> Void)?
    private var midiRouting: MeloPrestoMidiRouting?
    private var profilesJson = "[]"
    private var libraryJson = ""
    private var preferredInstrumentID: String?
    private var recoveryPresetNumber: Int?
    private var timer: DispatchSourceTimer?
    private var subscriptions = Set<AnyCancellable>()
    private var configured = false
    private var selecting = false
    private var serial: Int64 = 0
    private var nextSerial: Int64 = 1
    private var lastMotionTimestampNs: Int64 = 0
    private var resetProbeScheduled = false
    #if DEBUG
    let parityCapture = ProcessInfo.processInfo.environment["MELO_IOS_PARITY_MODE"]
        .flatMap(MeloPrestoAudioCapture.init)
    private var paritySweepStarted = false
    private let touchSoundProbeEnabled = ProcessInfo.processInfo.environment["MELO_IOS_TOUCH_SOUND_PROBE"] == "1"
    var onTouchSoundProbeUpdate: ((String) -> Void)?
    private(set) var touchSoundProbeState: String?
    private func updateTouchSoundProbe(_ state: String) {
        touchSoundProbeState = state
        onTouchSoundProbeUpdate?(state)
    }
    #endif
    private var playModeActive = false
    var isPlayModeActive: Bool { playModeActive }
    private var suspended = false
    private var previousAlertInterruptionPreference: Bool?

    private let bundledSingerID = "1635085685:1399418471:1298492527"

    override init() {
        super.init()
        host.onMediaServicesReset = { [weak self] preset in self?.recoverMediaServices(preset: preset) }
        host.$instruments.sink { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.publishSynthState()
                self?.selectDefaultIfAvailable()
            }
        }.store(in: &subscriptions)
        host.$editor.sink { [weak self] _ in
            Task { @MainActor [weak self] in self?.publishSynthState() }
        }.store(in: &subscriptions)
    }

    // Apply again after a media-services reset. A route that declines one
    // preference must still get the others and an active playback session.
    private func configurePlayback() {
        let session = AVAudioSession.sharedInstance()
        // Measurement removes about 10 ms of speaker processing on iPhone 13
        // Pro Max. It can lower speaker level. Leave the player's gain alone.
        do { try session.setCategory(.playback, mode: .measurement) }
        catch {
            NSLog("Jammer measurement mode unavailable: %@", error.localizedDescription)
            do { try session.setCategory(.playback, mode: .default) }
            catch { NSLog("Jammer playback category unavailable: %@", error.localizedDescription) }
        }
        do { try session.setPreferredSampleRate(48_000) }
        catch { NSLog("Jammer sample rate preference declined: %@", error.localizedDescription) }
        var frames = 32.0
        #if DEBUG
        frames = Double(ProcessInfo.processInfo.environment["MELO_TEST_FRAMES"] ?? "") ?? frames
        #endif
        do { try session.setPreferredIOBufferDuration(frames / 48_000) }
        catch { NSLog("Jammer buffer preference declined: %@", error.localizedDescription) }
        do { try session.setActive(true) }
        catch { NSLog("Jammer could not activate audio: %@", error.localizedDescription) }
        NSLog("MeloPresto Jammer audio route: sampleRate=%f ioBufferDuration=%f outputLatency=%f",
              session.sampleRate, session.ioBufferDuration, session.outputLatency)
    }

    func configure(libraryJson: String, profilesJson: String) {
        guard !configured else { return }
        configurePlayback()
        configured = true
        self.profilesJson = profilesJson
        self.libraryJson = libraryJson
        let output = IosAudioOutput(libraryJson: libraryJson)
        audio = output
        var preferences = UserDefaults.standard
        #if DEBUG
        let externalMode = ProcessInfo.processInfo.environment["MELO_IOS_EXTERNAL_PROBE"]
        if externalMode != nil, let testing = UserDefaults(suiteName: "jammer.external-route-test") {
            testing.removePersistentDomain(forName: "jammer.external-route-test")
            preferences = testing
        }
        #endif
        let routing = MeloPrestoMidiRouting(
            profilesJson: profilesJson,
            output: MeloPrestoMidiOutput(),
            preferences: preferences,
            routesJson: { name, version, route, transport, profiles in
                IosAudioOutput.companion.midiPortRoutesJson(name: name, version: version, route: route,
                                                            transport: transport, profilesJson: profiles)
            },
            openPort: { name, version, route, transport, profiles, receiver in
                output.openMidiPortJson(name: name, version: version, route: route, transport: transport,
                                       profilesJson: profiles, receiverJson: receiver)
            },
            takePackets: { output.takeMidiPortJson() },
            closePort: { output.closeMidiPortJson() },
            openScore: { output.openScoreJson(address: $0) },
            scoreStatus: { output.scoreStatusJson() },
            closeScore: { output.closeScore() }
        )
        midiRouting = routing
        #if DEBUG
        if let mode = externalMode, ["matrix", "field", "tuning", "direct", "direct-field"].contains(mode) {
            Task { [weak self] in
                try? await Task.sleep(nanoseconds: 1_500_000_000)
                guard let self else { return }
                await ExternalRouteProbe.run(mode: mode, routing: routing, sound: self)
            }
        }
        #endif
        routing.onUpdate { [weak self, weak routing] in
            guard let self, let routing else { return }
            self.midiState.update(snapshotJson: routing.snapshotJson())
        }
        guard output.start() else {
            status = "The iPhone audio output could not start."
            publishSynthState()
            return
        }
        startDrainTimer()
        host.refresh()
        selectDefaultIfAvailable()
        publishSynthState()
    }

    private func selectDefaultIfAvailable() {
        guard configured, !selecting, serial == 0, audio != nil else { return }
        #if DEBUG
        if (ProcessInfo.processInfo.environment["MELO_IOS_PRESET_PROBE"] == "1" ||
            parityCapture?.mode == "touch-synth"), preferredInstrumentID == nil {
            preferredInstrumentID = "1635085685:1400467060:1298492527"
        }
        #endif
        guard let singer = host.instruments.first(where: { $0.id == preferredInstrumentID })
            ?? host.instruments.first(where: { $0.id == bundledSingerID }) else {
            status = "MeloPresto Singer is not registered on this device."
            return
        }
        Task { [weak self] in
            guard let self, self.serial == 0 else { return }
            await self.selectInstrument(singer)
        }
    }

    func selectInstrument(_ instrument: MeloPrestoAuV3Host.Instrument) async {
        guard let audio, !selecting else { return }
        if synthState.editorOpen { closeSynthesizerScreen() }
        selecting = true
        defer { selecting = false }
        if serial != 0 {
            audio.releaseAuv3(serial: serial)
            drain()
            _ = audio.closeAuv3(serial: serial)
            serial = 0
        }
        status = "Connecting \(instrument.name)…"
        publishSynthState()
        await host.select(instrument)
        if suspended { host.stop() }
        guard host.selected?.id == instrument.id else {
            status = host.errorMessage ?? "The instrument could not open."
            publishSynthState()
            return
        }
        let opening = nextSerial
        nextSerial += 1
        let description = audio.openAuv3Json(
            serial: opening,
            componentId: instrument.id,
            componentVersion: Int32(bitPattern: instrument.version),
            takesMidiBytes: host.acceptsMIDIBytes,
            takesUniversalMidiPackets: host.supportsNativeMIDI2,
            profilesJson: profilesJson
        )
        if let error = Self.error(in: description) {
            status = "\(instrument.name): \(error)"
            host.unload()
            publishSynthState()
            return
        }
        if let preset = recoveryPresetNumber, instrument.id == preferredInstrumentID {
            host.choosePreset(number: preset)
        }
        recoveryPresetNumber = nil
        serial = opening
        selectedInstrumentID = instrument.id
        preferredInstrumentID = instrument.id
        if let data = description.data(using: .utf8),
           let route = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let mode = route["mode"] as? String, let reason = route["reason"] as? String {
            status = "\(instrument.name) — \(mode): \(reason)"
        } else {
            status = instrument.name
        }
        drain()
        publishSynthState()
        #if DEBUG
        if ProcessInfo.processInfo.environment["MELO_IOS_PRESET_PROBE"] == "1" {
            let presets = host.factoryPresets
            if let preset = presets.last {
                if opening == 1 { host.choosePreset(number: preset.number) }
                NSLog("MELO_PRESET_PROBE count=%ld selected=%ld expected=%ld name=%@", presets.count, host.selectedPresetNumber ?? -1, preset.number, preset.name)
                publishSynthState()
            } else { NSLog("MELO_PRESET_PROBE ERROR empty catalog") }
        }
        if parityCapture?.mode == "touch-synth", opening == 1 {
            choosePreset(id: "12") // LineOut is also the Android device comparison preset.
        }
        if ProcessInfo.processInfo.environment["MELO_IOS_RESET_PROBE"] == "1", !resetProbeScheduled {
            resetProbeScheduled = true
            DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(3)) {
                NSLog("MELO_RESET_PROBE posting media-services reset")
                NotificationCenter.default.post(name: AVAudioSession.mediaServicesWereResetNotification, object: nil)
            }
        }
        let session = AVAudioSession.sharedInstance()
        let outputs = session.currentRoute.outputs.map(\.portType.rawValue).joined(separator: ",")
        parityCapture?.mark("route", ns: Self.monotonicNs(),
                            fields: [instrument.name, outputs, String(session.outputVolume), description,
                                     String(host.selectedPresetNumber ?? -1), String(session.ioBufferDuration),
                                     String(session.outputLatency)])
        if touchSoundProbeEnabled {
            host.beginAudioProbe(capture: parityCapture) { [weak self] peak in
                Task { @MainActor [weak self] in
                    guard let self, self.touchSoundProbeState == "note_on" else { return }
                    self.updateTouchSoundProbe("peak=\(peak)")
                }
            }
            updateTouchSoundProbe("ready")
            NSLog("MELO_TOUCH_SOUND_PROBE ready outputs=%@ volume=%f", outputs, session.outputVolume)
        }
        if let capture = parityCapture, !touchSoundProbeEnabled {
            host.beginAudioProbe(capture: capture)
        }
        if parityCapture?.mode == "presets", !paritySweepStarted {
            paritySweepStarted = true
            Task { await runParityPresetSweep() }
        }
        if ProcessInfo.processInfo.environment["MELO_IOS_SOUND_PROBE"] == "1" {
            NSLog("MELO_AUDIO_PROBE route=%@ outputs=%@ volume=%f", description, outputs, session.outputVolume)
            host.beginAudioProbe(capture: parityCapture)
            if let note = IosKernelGeometry().noteForPeriodGenerator(nPer: 0, nGen: 0)?.int32Value {
                NSLog("MELO_AUDIO_PROBE field_opened serial=%lld", opening)
                onNoteOn(note: note, velocity: 0.8, capturedNs: Self.monotonicNs())
                DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(650)) { [weak self] in
                    self?.onNoteOff(note: note, capturedNs: Self.monotonicNs())
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(900)) { [weak self] in
                    guard let self, self.serial == opening else { return }
                    self.onAllOff()
                    NSLog("MELO_AUDIO_PROBE audio_paused serial=%lld", opening)
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(1_500)) { [weak self] in
                    guard let self, self.serial == opening else { return }
                    self.host.endAudioProbe()
                    self.host.beginAudioProbe(capture: self.parityCapture)
                    NSLog("MELO_AUDIO_PROBE audio_resumed serial=%lld", opening)
                    self.onNoteOn(note: note, velocity: 0.8, capturedNs: Self.monotonicNs())
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(2_150)) { [weak self] in
                    guard let self, self.serial == opening else { return }
                    self.onNoteOff(note: note, capturedNs: Self.monotonicNs())
                }
            }
        }
        #endif
    }

    #if DEBUG
    private func runParityPresetSweep() async {
        guard let capture = parityCapture else { return }
        let geometry = IosKernelGeometry()
        let positions: [(Int32, Int32)] = [(0, 0), (-2, 4), (0, 1)]
        let notes = positions.compactMap { period, generator in
            geometry.noteForPeriodGenerator(nPer: period, nGen: generator)?.int32Value
        }
        guard notes.count == positions.count else {
            NSLog("MELO_PARITY_CAPTURE invalid chord coordinates")
            return
        }
        try? await Task.sleep(nanoseconds: 900_000_000)
        await renderParityPhrase(notes, label: "Singer", number: -1, capture: capture)
        guard let synth = host.instruments.first(where: { $0.id == "1635085685:1400467060:1298492527" }) else {
            NSLog("MELO_PARITY_CAPTURE bundled Synth missing")
            return
        }
        await selectInstrument(synth)
        guard selectedInstrumentID == synth.id, !host.factoryPresets.isEmpty else {
            NSLog("MELO_PARITY_CAPTURE bundled Synth did not load presets")
            return
        }
        for (index, preset) in host.factoryPresets.enumerated() {
            // Start each measured patch on a fresh unit. A preceding reverb tail
            // can otherwise mask the next attack and change its measured spectrum.
            if index > 0 { await selectInstrument(synth) }
            choosePreset(id: String(preset.number))
            guard host.selectedPresetNumber == preset.number else {
                NSLog("MELO_PARITY_CAPTURE preset selection failed: %@", preset.name)
                return
            }
            await renderParityPhrase(notes, label: preset.name, number: preset.number, capture: capture)
        }
        capture.mark("done", ns: Self.monotonicNs())
        host.endAudioProbe()
        NSLog("MELO_PARITY_CAPTURE completed %ld presets and Singer", host.factoryPresets.count)
    }

    private func renderParityPhrase(_ notes: [Int32], label: String, number: Int,
                                    capture: MeloPrestoAudioCapture) async {
        try? await Task.sleep(nanoseconds: 350_000_000)
        capture.mark("phrase", ns: Self.monotonicNs(), fields: [String(number), label])
        for phrase in [[notes[0]], notes] {
            let on = Self.monotonicNs()
            for note in phrase { onNoteOn(note: note, velocity: 0.8, capturedNs: on) }
            try? await Task.sleep(nanoseconds: 600_000_000)
            let off = Self.monotonicNs()
            for note in phrase { onNoteOff(note: note, capturedNs: off) }
            try? await Task.sleep(nanoseconds: 850_000_000)
        }
    }
    #endif

    private static func monotonicNs() -> Int64 {
        Int64(ProcessInfo.processInfo.systemUptime * 1_000_000_000.0)
    }

    func onNoteOn(note: Int32, velocity: Float, capturedNs: Int64) {
        #if DEBUG
        parityCapture?.mark("note_entry", ns: Self.monotonicNs())
        parityCapture?.mark("on", ns: capturedNs, fields: [String(note), String(velocity)])
        if touchSoundProbeEnabled, touchSoundProbeState == "ready" {
            updateTouchSoundProbe("note_on")
            NSLog("MELO_TOUCH_SOUND_PROBE note_on note=%d velocity=%f", note, velocity)
        }
        #endif
        audio?.noteOn(note: note, velocity: velocity, capturedNs: capturedNs)
        #if DEBUG
        parityCapture?.mark("enqueued", ns: Self.monotonicNs())
        #endif
        drain()
        midiRouting?.drain()
    }

    func onNoteOff(note: Int32, capturedNs: Int64) {
        #if DEBUG
        parityCapture?.mark("off", ns: capturedNs, fields: [String(note)])
        #endif
        audio?.noteOff(note: note, capturedNs: capturedNs)
        drain()
        midiRouting?.drain()
    }

    func onAllOff() {
        audio?.allOff()
        drain()
        midiRouting?.drain()
    }

    func setPlayModeActive(active: Bool) {
        guard playModeActive != active else { return }
        playModeActive = active
        onPlayModeChanged?(active)
        UIApplication.shared.isIdleTimerDisabled = active
        applyPlayAlertPreference()
        if active {
            if !suspended { startMotion() }
        } else {
            onAllOff()
            motionHaptics.stop()
            lastMotionTimestampNs = 0
        }
    }

    private func applyPlayAlertPreference() {
        guard playModeActive || previousAlertInterruptionPreference != nil else { return }
        let session = AVAudioSession.sharedInstance()
        let current = session.prefersNoInterruptionsFromSystemAlerts
        if playModeActive {
            let previous = previousAlertInterruptionPreference ?? current
            do {
                if !current { try session.setPrefersNoInterruptionsFromSystemAlerts(true) }
                previousAlertInterruptionPreference = previous
            } catch {
                NSLog("MeloPresto Play Mode could not set the audio alert preference: %@", error.localizedDescription)
            }
        } else if let previous = previousAlertInterruptionPreference {
            do {
                if current != previous { try session.setPrefersNoInterruptionsFromSystemAlerts(previous) }
                previousAlertInterruptionPreference = nil
            } catch {
                NSLog("MeloPresto Play Mode could not restore the audio alert preference: %@", error.localizedDescription)
            }
        }
    }

    private func startMotion() {
        motionHaptics.start(
            orientation: {
                UIApplication.shared.connectedScenes
                    .compactMap { $0 as? UIWindowScene }
                    .first(where: { $0.activationState == .foregroundActive })?.interfaceOrientation ?? .unknown
            },
            onSample: { [weak self] sample in
                guard let self, let audio = self.audio else { return }
                self.lastMotionTimestampNs = sample.timestampNs
                audio.submitMotionSample(
                    timestampNs: sample.timestampNs, valid: sample.valid,
                    qw: sample.qw, qx: sample.qx, qy: sample.qy, qz: sample.qz,
                    screenQuarterTurns: Int32(sample.screenQuarterTurns)
                )
                self.drain()
                self.midiRouting?.drain()
            }
        )
    }

    var onShiftChanged: ((Bool) -> Void)?

    func setShiftActive(active: Bool) {
        audio?.setShiftActive(active: active)
        onShiftChanged?(active)
    }

    func shiftDeltaFromDo0(nPer: Int32, nGen: Int32) -> ShiftTransposeDelta? {
        audio?.shiftDeltaFromDo0(nPer: nPer, nGen: nGen)
    }

    func transposeReference(delta: ShiftTransposeDelta, capturedNs: Int64) -> Bool {
        guard let audio else { return false }
        let accepted = audio.transposeReference(delta: delta, capturedNs: capturedNs)
        drain()
        midiRouting?.drain()
        return accepted
    }

    func selectTuningPreset(index: Int32, capturedNs: Int64) -> Bool {
        guard let audio else { return false }
        let accepted = audio.selectTuningPreset(index: index, capturedNs: capturedNs)
        drain()
        midiRouting?.drain()
        return accepted
    }

    func notePitchLabelsJson(flatPositionsJson: String) -> String {
        audio?.notePitchLabelsJson(flatPositionsJson: flatPositionsJson) ?? "[]"
    }

    func silenceNow() {
        audio?.silenceNow()
        drain()
        midiRouting?.drain()
    }

    func suspend() {
        guard !suspended else { return }
        onAllOff()
        suspended = true
        motionHaptics.stop()
        midiRouting?.suspend()
        host.stop()
        _ = audio?.stop()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    func resume() {
        guard suspended else { return }
        suspended = false
        try? AVAudioSession.sharedInstance().setActive(true)
        applyPlayAlertPreference()
        _ = audio?.start()
        host.resume()
        midiRouting?.resume()
        if playModeActive { startMotion() }
    }

    func refresh() { midiRouting?.refresh() }

    func chooseDestination(id: String?) { midiRouting?.chooseDestination(id) }

    func connectScore(address: String) { midiRouting?.connectScore(address) }

    func chooseReceivingSynth(profileId: String) { midiRouting?.chooseReceivingSynth(profileId) }

    func chooseRoute(receiver: String) { midiRouting?.chooseRoute(receiver) }

    private func recoverMediaServices(preset: Int?) {
        recoveryPresetNumber = preset
        NSLog("MeloPresto recovering media services for %@", preferredInstrumentID ?? bundledSingerID)
        let library = libraryJson
        let profiles = profilesJson
        let wasPlayModeActive = playModeActive
        let wasSuspended = suspended
        motionHaptics.stop()
        closeAudioResources()
        selecting = false
        suspended = false
        applyPlayAlertPreference()
        configure(libraryJson: library, profilesJson: profiles)
        if wasSuspended { suspend() }
        else if wasPlayModeActive { startMotion() }
    }

    func choosePreset(id: String) {
        guard let number = Int(id) else { return }
        onAllOff()
        host.choosePreset(number: number)
        publishSynthState()
    }

    func chooseSynthesizer(id: String) {
        guard let instrument = host.instruments.first(where: { $0.id == id }) else { return }
        Task { await selectInstrument(instrument) }
    }

    func openSynthesizerScreen() {
        guard let editor = host.editor, let showSynthesizerEditor else { return }
        onAllOff()
        synthState.setEditorVisible(visible: true)
        showSynthesizerEditor(editor, host.selected?.name ?? "Synthesizer")
    }

    func closeSynthesizerScreen() {
        onAllOff()
        synthState.setEditorVisible(visible: false)
        hideSynthesizerEditor?()
    }

    /// Called immediately after a touch and every millisecond while the audio engine is active.
    /// Publish once for every destination before reading the projected AU packets.
    func drain() {
        guard !suspended else { return }
        audio?.processControls()
        if lastMotionTimestampNs > 0, let audio {
            motionHaptics.onCue(audio.blueAxisConsonanceCue(), timestampNs: lastMotionTimestampNs)
        }
        guard let audio, serial != 0 else { return }
        for _ in 0..<16 {
            let framed = audio.takeAuv3Words(serial: serial)
            if framed.size == 0 { return }
            var packets: [MeloPrestoAuV3Host.ProjectedPacket] = []
            var cursor: Int32 = 0
            while cursor < framed.size {
                let header = UInt32(bitPattern: framed.get(index: cursor))
                cursor += 1
                let count = Int32(header & 0xff)
                guard (1...4).contains(count), cursor + count <= framed.size else {
                    status = "The shared sound engine returned an invalid packet."
                    return
                }
                var words: [UInt32] = []
                words.reserveCapacity(Int(count))
                for index in 0..<count {
                    words.append(UInt32(bitPattern: framed.get(index: cursor + index)))
                }
                cursor += count
                packets.append(.init(words: words, afterNoteOn: (header & 0x100) != 0))
            }
            #if DEBUG
            if let capture = parityCapture, capture.mode == "presets" {
                let words = packets.flatMap(\.words).map { String($0, radix: 16) }
                capture.mark("packets", ns: Self.monotonicNs(), fields: words)
            }
            if let capture = parityCapture, capture.measuresTouch,
               packets.contains(where: { ($0.words[0] >> 20) & 0xf == 0x9 && ($0.words[0] >> 28) == 0x4 }) {
                let ns = Self.monotonicNs()
                capture.mark("schedule", ns: ns)
                host.markNoteScheduling(ns: ns)
            }
            #endif
            if !host.sendProjectedPackets(packets) {
                status = host.errorMessage ?? "The instrument refused a projected note."
                return
            }
        }
    }

    func close() {
        if playModeActive { setPlayModeActive(active: false) }
        else { applyPlayAlertPreference() }
        closeAudioResources()
    }

    private func closeAudioResources() {
        timer?.cancel()
        timer = nil
        onAllOff()
        midiRouting?.close()
        midiRouting = nil
        if serial != 0 {
            audio?.releaseAuv3(serial: serial)
            drain()
            _ = audio?.closeAuv3(serial: serial)
            serial = 0
        }
        host.unload()
        _ = audio?.stop()
        audio?.close()
        audio = nil
        configured = false
    }

    private func startDrainTimer() {
        guard timer == nil else { return }
        let timer = DispatchSource.makeTimerSource(queue: .main)
        timer.schedule(deadline: .now(), repeating: .milliseconds(1), leeway: .microseconds(250))
        timer.setEventHandler { [weak self] in
            self?.drain()
        }
        self.timer = timer
        timer.resume()
    }

    private static func error(in json: String) -> String? {
        guard let data = json.data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return "The receiver description is invalid."
        }
        return object["error"] as? String
    }

    private func publishSynthState() {
        let snapshot: [String: Any] = [
            "synthesizers": host.instruments.map {
                ["id": $0.id, "name": "\($0.name) \($0.version >> 16).\(($0.version >> 8) & 255).\($0.version & 255)"]
            },
            "presets": host.factoryPresets.map { ["id": String($0.number), "name": $0.name] },
            "selectedPreset": host.selectedPresetNumber.map(String.init) as Any? ?? NSNull(),
            "selected": selectedInstrumentID as Any? ?? NSNull(),
            "status": status,
            "notice": host.errorMessage as Any? ?? NSNull(),
            "hasScreen": host.editor != nil,
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: snapshot),
              let text = String(data: data, encoding: .utf8) else { return }
        synthState.update(snapshotJson: text)
    }
}
