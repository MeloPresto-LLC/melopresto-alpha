// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

#if DEBUG
import CoreMIDI
import Darwin
import Foundation
import MeloPrestoJammerShared
import UIKit

/// Invoked only on explicit test launches. Observe what Core MIDI actually delivers.
@MainActor
enum ExternalRouteProbe {
    static func run(mode: String, routing: MeloPrestoMidiRouting, sound: MeloPrestoSoundCoordinator) async {
        let previousIdleTimer = UIApplication.shared.isIdleTimerDisabled
        UIApplication.shared.isIdleTimerDisabled = true
        defer { UIApplication.shared.isIdleTimerDisabled = previousIdleTimer }
        for _ in 0..<50 where UIApplication.shared.applicationState != .active {
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
        guard UIApplication.shared.applicationState == .active else {
            print("MELO_EXT_ERROR app is not in foreground")
            fflush(stdout)
            return
        }
        let environment = ProcessInfo.processInfo.environment
        let usesTuning = mode == "tuning" || environment["MELO_QA_TUNING"] != nil
        let geometry = IosKernelGeometry()
        let positions: [(Int32, Int32)] = usesTuning
            ? [(0, 0), (-4, 7), (3, -5)] : [(0, 0), (-2, 4), (0, 1)]
        let notes = positions.compactMap { geometry.noteForPeriodGenerator(nPer: $0.0, nGen: $0.1)?.int32Value }
        guard notes.count == positions.count else { return }
        if usesTuning {
            guard let snapshot = ProcessInfo.processInfo.environment["MELO_QA_TUNING"],
                  let result = sound.audio?.prepareSnapshotJson(snapshotJson: snapshot, presetsJson: "[]",
                                                                referenceNamesJson: #"{"initial":null,"presets":[]}"#) else {
                print("MELO_EXT_ERROR missing tuning snapshot")
                return
            }
            print("MELO_EXT_SNAPSHOT", result)
            guard !result.contains("\"error\"") else { return }
        }
        if mode == "direct" || mode == "direct-field" {
            let network = MIDINetworkSession.default()
            let originallyEnabled = network.isEnabled
            var addedConnection: MIDINetworkConnection?
            if let host = ProcessInfo.processInfo.environment["MELO_QA_RTP_HOST"] {
                network.isEnabled = true
                let port = Int(ProcessInfo.processInfo.environment["MELO_QA_RTP_PORT"] ?? "") ?? 5004
                if !network.connections().contains(where: { $0.host.address == host && $0.host.port == port }) {
                    let peer = MIDINetworkHost(name: "Score field test", address: host, port: port)
                    let connection = MIDINetworkConnection(host: peer)
                    if network.addConnection(connection) { addedConnection = connection }
                }
                // Apple RTP-MIDI peers exchange invitations and synchronize clocks before accepting notes.
                try? await Task.sleep(nanoseconds: 15_000_000_000)
                print("MELO_EXT_PEERS", network.connections().map { $0.host.name })
            }
            defer {
                if let addedConnection { network.removeConnection(addedConnection) }
                if !originallyEnabled { network.isEnabled = false }
            }
            routing.refresh()
            print("MELO_EXT_DESTINATIONS", routing.snapshot.destinations.map(\.label))
            guard let label = ProcessInfo.processInfo.environment["MELO_QA_DESTINATION"],
                  !label.isEmpty,
                  let destination = routing.snapshot.destinations.first(where: { $0.label.contains(label) }) else {
                print("MELO_EXT_ERROR requested physical MIDI destination unavailable")
                fflush(stdout)
                return
            }
            let original = routing.snapshot.selectedDestination
            defer { routing.chooseDestination(original) }
            routing.chooseDestination(destination.id)
            let profile = environment["MELO_QA_PROFILE"] ?? "melo-musescore-4"
            routing.chooseReceivingSynth(profile)
            if let label = environment["MELO_QA_ROUTE"] {
                guard let route = routing.snapshot.routes.first(where: { $0.label.contains(label) }) else {
                    print("MELO_EXT_ERROR requested receiver route unavailable", label)
                    return
                }
                routing.chooseRoute(route.id)
            }
            print("MELO_EXT_DIRECT", routing.snapshot.status)
            fflush(stdout)
            guard (routing.snapshot.selectedReceivingSynth ?? "") == profile,
                  routing.snapshot.notice == nil else {
                print("MELO_EXT_ERROR receiver route not selected", routing.snapshot.notice ?? "")
                return
            }
            if mode == "direct-field" {
                try? await Task.sleep(nanoseconds: 70_000_000_000)
            } else {
                await phrase(notes, sound: sound, hold: 1_500_000_000)
            }
            print("MELO_EXT_DONE")
            fflush(stdout)
            return
        }
        let run = ProcessInfo.processInfo.environment["MELO_QA_TRACE_ID"].flatMap(UUID.init(uuidString:))
        let traceName = run.map { "external-field-\($0.uuidString).txt" } ?? "external-field-receive.txt"
        let traceURL = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            .appendingPathComponent(traceName)
        var file: FileHandle?
        if mode == "field" {
            try? Data().write(to: traceURL, options: .atomic)
            file = try? FileHandle(forWritingTo: traceURL)
        }
        let trace = file
        defer { try? trace?.close() }
        let previous = routing.snapshot.selectedDestination
        var timebase = mach_timebase_info_data_t()
        mach_timebase_info(&timebase)
        print("MELO_EXT_TIMEBASE", timebase.numer, timebase.denom)
        var client = MIDIClientRef()
        guard MIDIClientCreateWithBlock("Jammer QA observer" as CFString, &client, { _ in }) == noErr else { return }
        defer {
            routing.chooseDestination(previous)
            MIDIClientDispose(client)
        }
        let protocols: [MIDIProtocolID] = mode == "field" ? [._1_0] : [._1_0, ._2_0]
        for proto in protocols {
            let name = "Jammer QA receive \(proto.rawValue)"
            var endpoint = MIDIEndpointRef()
            let status = MIDIDestinationCreateWithProtocol(client, name as CFString, proto, &endpoint) { list, _ in
                list.unsafeSequence().forEach { packet in
                    let words = packet.words().map { String(format: "%08X", $0) }.joined(separator: " ")
                    if mode == "field" {
                        let line = "\(packet.pointee.timeStamp) \(words)\n"
                        try? trace?.write(contentsOf: Data(line.utf8))
                    }
                    print("MELO_EXT_PACKET", packet.pointee.timeStamp, words)
                    fflush(stdout)
                }
            }
            guard status == noErr else { print("MELO_EXT_ERROR", status); continue }
            defer { MIDIEndpointDispose(endpoint) }
            routing.refresh()
            print("MELO_EXT_DESTINATIONS", routing.snapshot.destinations.map(\.label))
            guard let destination = routing.snapshot.destinations.first(where: { $0.label.contains(name) }) else { continue }
            routing.chooseDestination(destination.id)
            let profiles = routing.snapshot.receivingSynths
            print("MELO_EXT_PROFILES", profiles.map(\.id))
            for profile in profiles where mode != "field" || profile.id == "melo-musescore-4" {
                routing.chooseReceivingSynth(profile.id)
                guard (routing.snapshot.selectedReceivingSynth ?? "") == profile.id else {
                    print("MELO_EXT_ERROR unavailable profile", profile.id, routing.snapshot.status, routing.snapshot.notice ?? "")
                    continue
                }
                for route in routing.snapshot.routes {
                    print("MELO_EXT_BEGIN", proto.rawValue, profile.id, route.label, separator: "|")
                    fflush(stdout)
                    routing.chooseRoute(route.id)
                    print("MELO_EXT_STATUS", routing.snapshot.status)
                    guard routing.snapshot.selectedRoute == route.id, routing.snapshot.notice == nil else {
                        print("MELO_EXT_ERROR", routing.snapshot.notice ?? "unexpected route")
                        continue
                    }
                    if mode == "field" {
                        NSLog("MELO_FIELD_READY")
                        try? await Task.sleep(nanoseconds: 70_000_000_000)
                        NSLog("MELO_FIELD_COMPLETE")
                        continue
                    }
                    await phrase(notes, sound: sound, hold: 650_000_000)
                    print("MELO_EXT_END")
                    fflush(stdout)
                }
            }
            routing.chooseDestination(nil)
        }
        print("MELO_EXT_DONE")
        fflush(stdout)
    }
    private static func phrase(_ notes: [Int32], sound: MeloPrestoSoundCoordinator, hold: UInt64) async {
        func now() -> Int64 { Int64(ProcessInfo.processInfo.systemUptime * 1_000_000_000) }
        for group in [[notes[0]], [notes[1]], [notes[2]], notes] {
            for note in group { sound.onNoteOn(note: note, velocity: 0.8, capturedNs: now()) }
            try? await Task.sleep(nanoseconds: hold)
            for note in group { sound.onNoteOff(note: note, capturedNs: now()) }
            try? await Task.sleep(nanoseconds: 350_000_000)
        }
    }

}
#endif
