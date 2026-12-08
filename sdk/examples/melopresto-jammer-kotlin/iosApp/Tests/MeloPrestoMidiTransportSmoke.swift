// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import CoreMIDI
import Foundation

@main
struct Smoke {
    @MainActor static func verifyScoreRouting() {
        let suite = "jammer.score-routing-test.\(UUID().uuidString)"
        let preferences = UserDefaults(suiteName: suite)!
        defer { preferences.removePersistentDomain(forName: suite) }
        var opened: [String] = []
        var connected = false
        func router() -> MeloPrestoMidiRouting {
            MeloPrestoMidiRouting(
                profilesJson: "[]", output: MeloPrestoMidiOutput(), preferences: preferences,
                routesJson: { _, _, _, _, _ in preconditionFailure("Unexpected conventional MIDI route") },
                openPort: { _, _, _, _, _, _ in preconditionFailure("Unexpected conventional MIDI output") },
                takePackets: { preconditionFailure("Score was drained as a conventional port") },
                closePort: { preconditionFailure("Unexpected conventional MIDI release") },
                openScore: { address in
                    opened.append(address)
                    if address == "bad:port" { return #"{"state":"error","message":"Invalid port."}"# }
                    connected = true
                    return #"{"state":"connecting","message":"Connecting."}"#
                },
                scoreStatus: { connected ? #"{"state":"ready","message":"Ready."}"# : #"{"state":"closed","message":"Closed."}"# },
                closeScore: { connected = false }
            )
        }
        let route = router()
        if !MeloPrestoMidiRouting.permitsNativeScore {
            precondition(!route.snapshot.destinations.contains { $0.id == MeloPrestoMidiRouting.scoreDestination })
            route.chooseDestination(MeloPrestoMidiRouting.scoreDestination)
            route.connectScore("studio.local:5504")
            precondition(!connected && opened.isEmpty && route.snapshot.selectedDestination == nil)
            return
        }
        route.chooseDestination(MeloPrestoMidiRouting.scoreDestination)
        precondition(route.snapshot.scoreAddress == "" && opened.isEmpty)
        route.connectScore("bad:port")
        RunLoop.main.run(until: Date().addingTimeInterval(0.6))
        precondition(route.snapshot.status == "Invalid port.", "Opening error must remain visible until a retry")
        route.connectScore("studio.local:5504")
        route.drain()
        RunLoop.main.run(until: Date().addingTimeInterval(0.6))
        precondition(route.snapshot.status == "Ready." && connected)
        route.suspend()
        precondition(!connected && route.snapshot.selectedDestination == MeloPrestoMidiRouting.scoreDestination)
        route.resume()
        precondition(connected && opened.suffix(2) == ["studio.local:5504", "studio.local:5504"])
        route.close()
        precondition(!connected)
        let restored = router()
        precondition(connected && restored.snapshot.scoreAddress == "studio.local:5504")
        restored.chooseDestination(nil)
        precondition(!connected && restored.snapshot.scoreAddress == nil)
    }

    @MainActor static func main() {
        verifyScoreRouting()
        var received: [UInt32] = []
        var secondWords: [UInt32] = []
        var wordCounts: [UInt32] = []
        var stamps: [MIDITimeStamp] = []
        var client: MIDIClientRef = 0
        var destination: MIDIEndpointRef = 0
        let clientStatus = MIDIClientCreate("Melo MIDI Smoke" as CFString, nil, nil, &client)
        precondition(clientStatus == noErr)
        let receive: MIDIReceiveBlock = { list, _ in
            withUnsafePointer(to: list.pointee.packet) { first in
                var packet = first
                for _ in 0..<list.pointee.numPackets {
                    stamps.append(packet.pointee.timeStamp)
                    received.append(packet.pointee.words.0)
                    secondWords.append(packet.pointee.words.1)
                    wordCounts.append(packet.pointee.wordCount)
                    packet = UnsafePointer(MIDIEventPacketNext(packet))
                }
            }
        }
        let destinationStatus = MIDIDestinationCreateWithProtocol(
            client, "Melo Virtual Receive" as CFString, ._1_0, &destination, receive
        )
        precondition(destinationStatus == noErr)
        let output = MeloPrestoMidiOutput()
        output.refresh()
        guard let choice = output.destinations.first(where: { $0.name.contains("Melo Virtual Receive") }) else {
            fatalError("Virtual destination was not discovered")
        }
        precondition(choice.transport == .midi1Bytes)
        precondition(output.select(choice))
        precondition(output.send([
            .midi1([0x90, 69, 102]),
            .midi1([0xE0, 0, 64], afterNoteOn: true),
            .midi1([0x80, 69, 0]),
        ]))
        let deadline = Date().addingTimeInterval(2)
        while received.count < 3 && Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.01))
        }
        precondition(received.count == 3, "Only \(received.count) MIDI messages delivered")
        precondition(received[0] == 0x20904566)
        precondition(received[1] == 0x20E00040)
        precondition(received[2] == 0x20804500)
        precondition(stamps[1] > stamps[0])
        received.removeAll()
        secondWords.removeAll()
        wordCounts.removeAll()
        stamps.removeAll()
        var midi2Destination: MIDIEndpointRef = 0
        let midi2Status = MIDIDestinationCreateWithProtocol(
            client, "Melo Virtual MIDI 2 Receive" as CFString, ._2_0, &midi2Destination, receive
        )
        precondition(midi2Status == noErr)
        output.refresh()
        guard let midi2Choice = output.destinations.first(where: { $0.name.contains("Melo Virtual MIDI 2 Receive") }) else {
            fatalError("Virtual MIDI 2.0 destination was not discovered")
        }
        precondition(midi2Choice.transport == .ump)
        precondition(output.select(midi2Choice))
        precondition(output.send([
            .ump([0x40904500, 0xFFFF0000]),
            .ump([0x40804500, 0x00000000], afterNoteOn: true),
        ]))
        let midi2Deadline = Date().addingTimeInterval(2)
        while received.count < 2 && Date() < midi2Deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.01))
        }
        precondition(received == [0x40904500, 0x40804500], "MIDI 2 words \(received)")
        precondition(secondWords == [0xFFFF0000, 0x00000000])
        precondition(wordCounts == [2, 2])
        precondition(stamps[1] > stamps[0])
        MIDIEndpointDispose(midi2Destination)
        MIDIEndpointDispose(destination)
        MIDIClientDispose(client)
        print("Core MIDI transport smoke passed: MIDI 1.0 and MIDI 2.0 projected packet order and marked timing")
    }
}
