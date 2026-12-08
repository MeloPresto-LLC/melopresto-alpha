// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import Combine
import Foundation

/// Chooses a Core MIDI endpoint, then asks the shared Rust projector how to address its receiver.
/// The closures are the Kotlin/Native `IosAudioOutput` MIDI methods; no pitch or protocol policy is copied here.
@MainActor
final class MeloPrestoMidiRouting: ObservableObject {
    static let scoreDestination = "melo-native-score"

    // Score's negotiated organization ID is reserved for private development.
    static var permitsNativeScore: Bool {
        #if DEBUG || MELO_PRIVATE_SCORE_DEVELOPMENT
        return true
        #else
        return false
        #endif
    }

    struct Choice: Equatable {
        let id: String
        let label: String
    }

    struct Route: Equatable {
        let receiver: String
        let label: String
        let profile: String?
        let synth: String?
        let recommended: Bool
    }

    struct Snapshot: Equatable {
        var destinations: [Choice] = []
        var selectedDestination: String?
        var receivingSynths: [Choice] = []
        var selectedReceivingSynth: String?
        var routes: [Choice] = []
        var selectedRoute: String?
        var status = "No MIDI destination is chosen."
        var notice: String?
        var scoreAddress: String?
    }

    @Published private(set) var snapshot = Snapshot()

    private let output: MeloPrestoMidiOutput
    private let preferences: UserDefaults
    private let profilesJson: String
    private let routesJson: (String, String, String, String, String) -> String
    private let openPort: (String, String, String, String, String, String) -> String
    private let takePackets: () -> String
    private let closePort: () -> String
    private let openScore: (String) -> String
    private let scoreStatus: () -> String
    private let closeScore: () -> Void
    private var scoreSelected = false
    private var scoreMessage = ""
    private var scoreAddress: String { preferences.string(forKey: "jammer.ios.score.address") ?? "" }
    private var observation: AnyCancellable?
    private var selected: MeloPrestoMidiOutput.Destination?
    private var allRoutes: [Route] = []
    private var currentRoute: Route?
    private var currentSelection: [String: Any]?
    private var suspended = false
    private var update: (() -> Void)?
    private var pump: Timer?

    init(
        profilesJson: String,
        output: MeloPrestoMidiOutput,
        preferences: UserDefaults = .standard,
        routesJson: @escaping (String, String, String, String, String) -> String,
        openPort: @escaping (String, String, String, String, String, String) -> String,
        takePackets: @escaping () -> String,
        closePort: @escaping () -> String,
        openScore: @escaping (String) -> String,
        scoreStatus: @escaping () -> String,
        closeScore: @escaping () -> Void
    ) {
        self.preferences = preferences
        self.profilesJson = profilesJson
        self.output = output
        self.routesJson = routesJson
        self.openPort = openPort
        self.takePackets = takePackets
        self.closePort = closePort
        self.openScore = openScore
        self.scoreStatus = scoreStatus
        self.closeScore = closeScore
        observation = output.$destinations.dropFirst().sink { [weak self] _ in
            Task { @MainActor [weak self] in self?.destinationsChanged() }
        }
        destinationsChanged()
        restoreSelection()
    }

    deinit {
        pump?.invalidate()
    }

    func onUpdate(_ update: @escaping () -> Void) {
        self.update = update
        update()
    }

    func refresh() {
        output.refresh()
        destinationsChanged()
    }

    func chooseDestination(_ id: String?) {
        guard id != Self.scoreDestination || Self.permitsNativeScore else { return }
        closeCurrent()
        scoreSelected = id == Self.scoreDestination
        if scoreSelected {
            _ = output.select(nil)
            selected = nil
            allRoutes = []
            preferences.set(id, forKey: "jammer.ios.midi.destination")
            connectScore(scoreAddress)
            return
        }
        let destination = output.destinations.first { $0.routeID == id }
        guard output.select(destination) else {
            publish(notice: output.errorMessage)
            return
        }
        selected = destination
        preferences.set(destination?.routeID, forKey: "jammer.ios.midi.destination")
        readRoutes()
        if destination != nil { openSelected(preferred: savedReceiver()) }
        else { publish(notice: nil) }
    }

    func connectScore(_ address: String) {
        guard scoreSelected else { return }
        pump?.invalidate()
        pump = nil
        closeScore()
        preferences.set(address, forKey: "jammer.ios.score.address")
        guard !address.isEmpty, !suspended else {
            scoreMessage = suspended ? "Score connection paused." : "Enter the Mac’s address to connect."
            publish(notice: nil)
            return
        }
        guard updateScoreStatus(openScore(address)) else { return }
        // Notes travel straight from the Rust performance engine to its network worker.
        // Poll only the user-facing connection status here.
        let timer = Timer(timeInterval: 0.5, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, self.scoreSelected, !self.suspended else { return }
                if !self.updateScoreStatus(self.scoreStatus()) {
                    self.pump?.invalidate()
                    self.pump = nil
                }
            }
        }
        pump = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    private func updateScoreStatus(_ json: String) -> Bool {
        let report = Self.jsonObject(json)
        let message = report?["message"] as? String ?? report?["error"] as? String
            ?? "Score connection status unavailable."
        if scoreMessage != message || snapshot.scoreAddress != scoreAddress {
            scoreMessage = message
            publish(notice: nil)
        }
        switch report?["state"] as? String {
        case "connecting", "waiting_for_staff", "ready": return true
        default: return false
        }
    }

    func chooseReceivingSynth(_ profile: String) {
        guard selected != nil else { return }
        let matching = allRoutes.filter { ($0.profile ?? "") == profile }
        guard let route = matching.first(where: { $0.recommended }) ?? matching.first else { return }
        chooseRoute(route.receiver)
    }

    func chooseRoute(_ receiver: String) {
        guard selected != nil, allRoutes.contains(where: { $0.receiver == receiver }) else { return }
        guard currentRoute?.receiver != receiver || currentSelection == nil else { return }
        closeCurrent()
        preferences.set(receiver, forKey: receiverStoreKey())
        openSelected(preferred: receiver)
    }

    /// Drain immediately after the Rust core receives an input event. Packets retain Rust order.
    func drain() {
        guard selected != nil, currentSelection != nil, !suspended else { return }
        guard sendPacketJson(takePackets()) else {
            let reason = output.errorMessage ?? "The MIDI destination stopped accepting packets."
            closeCurrent()
            publish(notice: reason)
            return
        }
    }

    /// Foreground transitions release every held note while keeping the chosen endpoint.
    func suspend() {
        guard !suspended else { return }
        suspended = true
        closeCurrent()
        publish(notice: nil)
    }

    func resume() {
        guard suspended else { return }
        suspended = false
        refresh()
        if scoreSelected { connectScore(scoreAddress) }
        else if selected != nil { openSelected(preferred: savedReceiver()) }
    }

    func close() {
        closeCurrent()
        scoreSelected = false
        selected = nil
        _ = output.select(nil)
        publish(notice: nil)
    }

    private func restoreSelection() {
        guard let id = preferences.string(forKey: "jammer.ios.midi.destination") else { return }
        if id == Self.scoreDestination {
            chooseDestination(id)
            return
        }
        guard let destination = output.destinations.first(where: { $0.routeID == id }) else { return }
        guard output.select(destination) else { return }
        selected = destination
        readRoutes()
        openSelected(preferred: savedReceiver())
    }

    private func destinationsChanged() {
        if let previous = selected,
           !output.destinations.contains(where: { $0.routeID == previous.routeID }) {
            closeCurrent()
            selected = nil
            preferences.removeObject(forKey: "jammer.ios.midi.destination")
            allRoutes = []
            publish(notice: "\(previous.name) was removed. No MIDI destination is chosen.")
        } else {
            if let selected { self.selected = output.destinations.first { $0.routeID == selected.routeID } }
            publish(notice: snapshot.notice)
        }
    }

    private func readRoutes() {
        guard let destination = selected else { allRoutes = []; return }
        let json = routesJson(destination.name, "", destination.routeID,
                              destination.transport.rawValue, profilesJson)
        guard let entries = Self.jsonArray(json) else {
            allRoutes = []
            publish(notice: "The routes for \(destination.name) cannot be listed.")
            return
        }
        allRoutes = entries.compactMap { entry in
            guard let receiver = entry["receiver"] as? String,
                  let label = entry["label"] as? String else { return nil }
            return Route(receiver: receiver, label: label,
                         profile: entry["profile"] as? String,
                         synth: entry["synth"] as? String,
                         recommended: entry["recommended"] as? Bool ?? false)
        }
    }

    private func openSelected(preferred: String?) {
        guard !suspended, let destination = selected else { publish(notice: nil); return }
        let route = allRoutes.first { $0.receiver == preferred }
            ?? allRoutes.first { $0.recommended }
            ?? allRoutes.first
        let statement = route?.receiver ?? ""
        let json = openPort(destination.name, "", destination.routeID,
                            destination.transport.rawValue, profilesJson, statement)
        guard let selection = Self.jsonObject(json), selection["error"] == nil else {
            currentSelection = nil
            currentRoute = route
            let reason = Self.jsonObject(json)?["error"] as? String ?? "The receiver route could not be opened."
            publish(notice: "\(destination.name) is selected but is not sending (\(reason)).")
            return
        }
        currentSelection = selection
        currentRoute = route
        if let setup = selection["setup"] as? [[String: Any]], !sendPackets(setup) {
            closeCurrent()
            publish(notice: output.errorMessage ?? "The receiver setup could not be sent.")
            return
        }
        startPump()
        let storedWarning = selection["stored_receiver_not_used"] as? String
        publish(notice: storedWarning.map { "The stored receiver was not used (\($0))." })
    }

    private func closeCurrent() {
        pump?.invalidate()
        pump = nil
        if scoreSelected {
            closeScore()
            scoreMessage = "Score connection paused."
        }
        // Rust returns queued packets and held-note releases before the old Core MIDI endpoint changes.
        if currentSelection != nil { _ = sendPacketJson(closePort()) }
        currentSelection = nil
        currentRoute = nil
    }

    private func startPump() {
        guard pump == nil else { return }
        let timer = Timer(timeInterval: 0.001, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in self?.drain() }
        }
        RunLoop.main.add(timer, forMode: .common)
        pump = timer
    }

    private func sendPacketJson(_ json: String) -> Bool {
        guard let packets = Self.jsonArray(json) else { return false }
        return sendPackets(packets)
    }

    private func sendPackets(_ packets: [[String: Any]]) -> Bool {
        guard let destination = selected else { return packets.isEmpty }
        var converted: [MeloPrestoMidiOutput.Packet] = []
        converted.reserveCapacity(packets.count)
        for packet in packets {
            guard let byteValues = packet["bytes"] as? [Int],
                  byteValues.allSatisfy({ (0...255).contains($0) }) else { return false }
            let bytes = byteValues.map(UInt8.init)
            let after = packet["after_note_on"] as? Bool ?? false
            if destination.transport == .midi1Bytes {
                converted.append(.midi1(bytes, afterNoteOn: after))
                continue
            }
            guard !bytes.isEmpty, bytes.count % 4 == 0 else { return false }
            var words: [UInt32] = []
            words.reserveCapacity(bytes.count / 4)
            for index in stride(from: 0, to: bytes.count, by: 4) {
                words.append(UInt32(bytes[index]) << 24 | UInt32(bytes[index + 1]) << 16 |
                             UInt32(bytes[index + 2]) << 8 | UInt32(bytes[index + 3]))
            }
            converted.append(.ump(words, afterNoteOn: after))
        }
        return output.send(converted)
    }

    private func publish(notice: String?) {
        let profile = currentRoute?.profile ?? allRoutes.first(where: { $0.recommended })?.profile
        let relevant = allRoutes.filter { $0.profile == profile }
        var seen = Set<String>()
        let synths = allRoutes.compactMap { route -> Choice? in
            let id = route.profile ?? ""
            guard seen.insert(id).inserted else { return nil }
            return Choice(id: id, label: route.synth ?? (id.isEmpty ? "Unidentified receiver" : id))
        }
        let selection = currentSelection
        let routeName = selection?["route"] as? String
        let profileName = selection?["profile"] as? String
        var status: String
        if let selected, let routeName {
            let profileSuffix = profileName.map { " (profile \($0))" } ?? ""
            switch routeName {
            case "mpe": status = "\(selected.name) is sent each note with its own pitch\(profileSuffix)."
            case "midi2_absolute_pitch": status = "\(selected.name) is sent each note with its own MIDI 2.0 pitch\(profileSuffix)."
            case "key_number_only": status = "\(selected.name) is sent key numbers alone\(profileSuffix). There every note sounds at the nearest key of 12-edo."
            default: status = "\(selected.name) is sent the notes (\(routeName))."
            }
            if let reason = selection?["reason"] as? String { status += " Reason: \(reason)." }
        } else if let selected {
            status = "\(selected.name) is selected but is not sending."
        } else {
            status = "No MIDI destination is chosen."
        }
        var destinations = output.destinations.map {
            Choice(id: $0.routeID, label: "\($0.name), \($0.transport == .ump ? "MIDI 2.0 (UMP, Universal MIDI Packets)" : "MIDI 1.0")")
        }
        if Self.permitsNativeScore {
            destinations.append(Choice(id: Self.scoreDestination, label: "MeloPresto Score (native MIDI 2.0)"))
        }
        snapshot = Snapshot(
            destinations: destinations,
            selectedDestination: scoreSelected ? Self.scoreDestination : selected?.routeID,
            receivingSynths: synths,
            selectedReceivingSynth: profile,
            routes: relevant.map { Choice(id: $0.receiver, label: $0.label) },
            selectedRoute: currentRoute?.receiver,
            status: scoreSelected ? scoreMessage : status,
            notice: notice,
            scoreAddress: scoreSelected ? scoreAddress : nil
        )
        update?()
    }

    private func savedReceiver() -> String? {
        preferences.string(forKey: receiverStoreKey())
    }

    private func receiverStoreKey() -> String {
        "jammer.ios.midi.receiver.\(selected?.routeID ?? "")"
    }

    private static func jsonArray(_ text: String) -> [[String: Any]]? {
        guard let data = text.data(using: .utf8),
              let value = try? JSONSerialization.jsonObject(with: data) else { return nil }
        return value as? [[String: Any]]
    }

    private static func jsonObject(_ text: String) -> [String: Any]? {
        guard let data = text.data(using: .utf8),
              let value = try? JSONSerialization.jsonObject(with: data) else { return nil }
        return value as? [String: Any]
    }

    func snapshotJson() -> String {
        let object: [String: Any] = [
            "destinations": snapshot.destinations.map { ["id": $0.id, "label": $0.label] },
            "selectedDestination": (snapshot.selectedDestination as Any?) ?? NSNull(),
            "receivingSynths": snapshot.receivingSynths.map { ["id": $0.id, "label": $0.label] },
            "selectedReceivingSynth": (snapshot.selectedReceivingSynth as Any?) ?? NSNull(),
            "routes": snapshot.routes.map { ["id": $0.id, "label": $0.label] },
            "selectedRoute": (snapshot.selectedRoute as Any?) ?? NSNull(),
            "status": snapshot.status,
            "scoreAddress": (snapshot.scoreAddress as Any?) ?? NSNull(),
            "notice": (snapshot.notice as Any?) ?? NSNull(),
        ]
        guard JSONSerialization.isValidJSONObject(object),
              let data = try? JSONSerialization.data(withJSONObject: object),
              let result = String(data: data, encoding: .utf8) else { return "{}" }
        return result
    }
}
