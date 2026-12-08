// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import Combine
import CoreMIDI
import Darwin
import Foundation

/// Sends already projected messages. Receiver policy and note bookkeeping belong to the Rust projector.
@MainActor
final class MeloPrestoMidiOutput: ObservableObject {
    enum Transport: String {
        case midi1Bytes = "MIDI1_BYTES"
        case ump = "UMP"
    }

    struct Destination: Identifiable, Equatable {
        let id: MIDIUniqueID
        let name: String
        let transport: Transport
        fileprivate let endpoint: MIDIEndpointRef

        var routeID: String { "ios-midi:\(id):\(transport.rawValue)" }
    }

    /// Ordered packets produced by the projector. A MIDI 1 packet contains one complete,
    /// explicit-status message. UMP words use host byte order.
    enum Packet {
        case midi1([UInt8], afterNoteOn: Bool = false)
        case ump([UInt32], afterNoteOn: Bool = false)
    }

    @Published private(set) var destinations: [Destination] = []
    @Published private(set) var selected: Destination?
    @Published private(set) var errorMessage: String?

    private var client: MIDIClientRef = 0
    private var port: MIDIPortRef = 0
    private var lastTimestamp: MIDITimeStamp = 0

    init() {
        refresh()
    }

    deinit {
        if port != 0 { MIDIPortDispose(port) }
        if client != 0 { MIDIClientDispose(client) }
    }

    func refresh() {
        guard initialize() else { return }
        var available: [Destination] = []
        for index in 0..<MIDIGetNumberOfDestinations() {
            let endpoint = MIDIGetDestination(index)
            var id: Int32 = 0
            var offline: Int32 = 0
            guard endpoint != 0,
                  MIDIObjectGetIntegerProperty(endpoint, kMIDIPropertyUniqueID, &id) == noErr else {
                continue
            }
            if MIDIObjectGetIntegerProperty(endpoint, kMIDIPropertyOffline, &offline) == noErr,
               offline != 0 {
                continue
            }
            available.append(Destination(
                id: id,
                name: endpointName(endpoint, fallback: "MIDI Destination \(id)"),
                transport: endpointTransport(endpoint),
                endpoint: endpoint
            ))
        }
        destinations = available.sorted { lhs, rhs in
            let comparison = lhs.name.localizedStandardCompare(rhs.name)
            return comparison == .orderedSame ? lhs.id < rhs.id : comparison == .orderedAscending
        }

        if let previous = selected {
            if let current = destinations.first(where: {
                $0.id == previous.id && $0.endpoint == previous.endpoint && $0.transport == previous.transport
            }) {
                if current != previous { selected = current }
            } else {
                selected = nil
                errorMessage = "\(previous.name) disconnected or changed MIDI protocol. Select the destination again."
            }
        }
    }

    /// The caller sends the old projector's release packets before changing destinations.
    @discardableResult
    func select(_ destination: Destination?) -> Bool {
        guard let destination else {
            selected = nil
            errorMessage = nil
            return true
        }
        refresh()
        guard let current = destinations.first(where: {
            $0.id == destination.id && $0.endpoint == destination.endpoint && $0.transport == destination.transport
        }) else {
            errorMessage = "\(destination.name) is no longer available."
            return false
        }
        selected = current
        errorMessage = nil
        return true
    }

    @discardableResult
    func send(_ packets: [Packet]) -> Bool {
        if packets.isEmpty { return true }
        guard let destination = selected else { return false }
        for packet in packets {
            let status: OSStatus
            switch packet {
            case .midi1(let bytes, let afterNoteOn):
                guard destination.transport == .midi1Bytes else {
                    errorMessage = "The projector supplied MIDI 1.0 bytes for a native MIDI 2.0 route."
                    return false
                }
                status = sendMIDI1(bytes, destination: destination.endpoint, timestamp: nextTimestamp(afterNoteOn: afterNoteOn))
            case .ump(let words, let afterNoteOn):
                guard destination.transport == .ump else {
                    errorMessage = "The projector supplied MIDI 2.0 packets for a MIDI 1.0 route."
                    return false
                }
                let timestamp = nextTimestamp(afterNoteOn: afterNoteOn)
                status = words.withUnsafeBufferPointer { buffer in
                    sendEventList(buffer, protocolID: ._2_0, destination: destination.endpoint, timestamp: timestamp)
                }
            }
            guard status == noErr else {
                refresh()
                if selected != nil {
                    errorMessage = "Couldn't send MIDI to \(destination.name) (Core MIDI status \(status))."
                }
                return false
            }
        }
        return true
    }

    @discardableResult
    func allNotesOff(_ releasePackets: [Packet]) -> Bool {
        send(releasePackets)
    }

    private func nextTimestamp(afterNoteOn: Bool) -> MIDITimeStamp {
        // Core MIDI timestamps use host clock ticks. A marked message must be
        // later than the preceding message even on a receiver that sorts them.
        let prior = afterNoteOn ? lastTimestamp + 1 : lastTimestamp
        lastTimestamp = max(mach_absolute_time(), prior)
        return lastTimestamp
    }

    private func initialize() -> Bool {
        if port != 0 { return true }
        if client == 0 {
            let status = MIDIClientCreateWithBlock("MeloPresto Jammer" as CFString, &client) { [weak self] _ in
                // The Core MIDI notification pointer is only valid during that callback.
                Task { @MainActor in self?.refresh() }
            }
            guard status == noErr else {
                errorMessage = "Couldn't start Core MIDI (status \(status))."
                return false
            }
        }

        let status = MIDIOutputPortCreate(client, "MeloPresto Jammer Output" as CFString, &port)
        guard status == noErr else {
            errorMessage = "Couldn't open the Core MIDI output port (status \(status))."
            return false
        }
        errorMessage = nil
        return true
    }

    private func endpointName(_ endpoint: MIDIEndpointRef, fallback: String) -> String {
        for property in [kMIDIPropertyDisplayName, kMIDIPropertyName] {
            var value: Unmanaged<CFString>?
            if MIDIObjectGetStringProperty(endpoint, property, &value) == noErr,
               let name = value?.takeRetainedValue() as String?, !name.isEmpty {
                return name
            }
        }
        return fallback
    }

    private func endpointTransport(_ endpoint: MIDIEndpointRef) -> Transport {
        var protocolID: Int32 = 0
        if MIDIObjectGetIntegerProperty(endpoint, kMIDIPropertyProtocolID, &protocolID) == noErr,
           protocolID == MIDIProtocolID._2_0.rawValue {
            return .ump
        }
        return .midi1Bytes
    }

    /// Core MIDI translates MIDI 1.0 Universal MIDI Packets to the destination's wire framing.
    private func sendMIDI1(_ bytes: [UInt8], destination: MIDIEndpointRef, timestamp: MIDITimeStamp) -> OSStatus {
        guard let status = bytes.first, status >= 0x80 else { return kMIDIInvalidClient }
        if status == 0xF0 {
            return sendSysEx7(bytes, destination: destination, timestamp: timestamp)
        }

        let messageLength: Int
        switch status {
        case 0x80...0xBF, 0xE0...0xEF, 0xF2: messageLength = 3
        case 0xC0...0xDF, 0xF1, 0xF3: messageLength = 2
        case 0xF6, 0xF8, 0xFA...0xFC, 0xFE...0xFF: messageLength = 1
        default: return kMIDIInvalidClient
        }
        guard bytes.count == messageLength, bytes.dropFirst().allSatisfy({ $0 < 0x80 }) else {
            return kMIDIInvalidClient
        }

        let first = bytes.count >= 2 ? UInt32(bytes[1]) : 0
        let second = bytes.count == 3 ? UInt32(bytes[2]) : 0
        let type: UInt32 = status < 0xF0 ? 0x20000000 : 0x10000000
        var word = type | (UInt32(status) << 16) | (first << 8) | second
        return withUnsafePointer(to: &word) { pointer in
            sendEventList(UnsafeBufferPointer(start: pointer, count: 1),
                          protocolID: ._1_0, destination: destination, timestamp: timestamp)
        }
    }

    private func sendSysEx7(_ bytes: [UInt8], destination: MIDIEndpointRef, timestamp: MIDITimeStamp) -> OSStatus {
        guard bytes.count >= 2, bytes.last == 0xF7,
              bytes.dropFirst().dropLast().allSatisfy({ $0 < 0x80 }) else {
            return kMIDIInvalidClient
        }
        let end = bytes.count - 1
        var start = 1
        repeat {
            let count = min(6, end - start)
            let first = start == 1
            let last = start + count == end
            let kind: UInt32 = first ? (last ? 0 : 1) : (last ? 3 : 2)
            var message = UInt64(0x30000000 | (kind << 20) | (UInt32(count) << 16)) << 32
            for offset in 0..<count {
                message |= UInt64(bytes[start + offset]) << (40 - offset * 8)
            }
            var words = (UInt32(truncatingIfNeeded: message >> 32), UInt32(truncatingIfNeeded: message))
            let status = withUnsafeBytes(of: &words) { buffer in
                sendEventList(buffer.bindMemory(to: UInt32.self), protocolID: ._1_0,
                              destination: destination, timestamp: timestamp)
            }
            if status != noErr { return status }
            start += count
        } while start < end
        return noErr
    }

    private func sendEventList(
        _ words: UnsafeBufferPointer<UInt32>,
        protocolID: MIDIProtocolID,
        destination: MIDIEndpointRef,
        timestamp: MIDITimeStamp
    ) -> OSStatus {
        // Each projector packet is small enough for one stack-resident MIDIEventPacket.
        guard let start = words.baseAddress, (1...64).contains(words.count) else { return kMIDIInvalidClient }
        var list = MIDIEventList()
        let packet = MIDIEventListInit(&list, protocolID)
        _ = MIDIEventListAdd(&list, MemoryLayout<MIDIEventList>.size, packet, timestamp, words.count, start)
        return MIDISendEventList(port, destination, &list)
    }
}
