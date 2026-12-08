// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import CoreMIDI
import Foundation
import Network

public protocol MeloRealtimeSession: AnyObject {
    func connect(route: String, mode: String) throws
    func requestRoute(route: String, mode: String) throws -> Bool
    func takeNextJson() throws -> String?
    func resetJson() throws -> String
    func disconnect() throws
}

public protocol MeloPacketSink: AnyObject {
    func send(_ packet: Data) throws
    func close()
}

public struct MeloPlatformDispatch: Decodable, Equatable, Sendable {
    public let kind: String
    public let packets: [[UInt8]]
    public let route: String
    public let connectionEpoch: UInt64

    enum CodingKeys: String, CodingKey {
        case kind, packets, route
        case connectionEpoch = "connection_epoch"
    }
}

public enum MeloRealtimeOutputError: Error, Equatable {
    case disconnected
    case routeMismatch(expected: String, actual: String)
    case invalidPacket(String)
    case coreMIDI(OSStatus)
}

@MainActor
public final class MeloRealtimeOutputCoordinator {
    private let session: MeloRealtimeSession
    private var sink: MeloPacketSink?
    private var route: String?
    private var pending: (route: String, sink: MeloPacketSink)?
    private let decoder = JSONDecoder()

    public init(session: MeloRealtimeSession) {
        self.session = session
    }

    public func connect(route: String, mode: String, sink: MeloPacketSink) throws {
        try session.connect(route: route, mode: mode)
        self.route = route
        self.sink = sink
    }

    @discardableResult
    public func requestRoute(route: String, mode: String, sink: MeloPacketSink) throws -> Bool {
        let immediate = try session.requestRoute(route: route, mode: mode)
        if immediate {
            self.sink?.close()
            self.route = route
            self.sink = sink
        } else {
            pending?.sink.close()
            pending = (route, sink)
        }
        return immediate
    }

    public func drain() throws {
        while let json = try session.takeNextJson() {
            try send(decoder.decode(MeloPlatformDispatch.self, from: Data(json.utf8)))
        }
    }

    public func reset() throws {
        let json = try session.resetJson()
        let releases = try decoder.decode([MeloPlatformDispatch].self, from: Data(json.utf8))
        for release in releases {
            try send(release)
        }
    }

    public func disconnect() throws {
        if sink != nil {
            try reset()
        }
        sink?.close()
        pending?.sink.close()
        sink = nil
        pending = nil
        route = nil
        try session.disconnect()
    }

    private func send(_ dispatch: MeloPlatformDispatch) throws {
        guard var route, var sink else { throw MeloRealtimeOutputError.disconnected }
        if dispatch.route != route {
            guard let pending, pending.route == dispatch.route else {
                throw MeloRealtimeOutputError.routeMismatch(expected: route, actual: dispatch.route)
            }
            sink.close()
            route = pending.route
            sink = pending.sink
            self.route = route
            self.sink = sink
            self.pending = nil
        }
        for packet in dispatch.packets {
            try sink.send(Data(packet))
        }
    }
}

public struct CoreMIDIDestination: Equatable, Sendable {
    public let endpoint: MIDIEndpointRef
    public let name: String
    public let protocolID: MIDIProtocolID
}

public final class CoreMIDIDestinationCatalog {
    public init() {}

    public func destinations() -> [CoreMIDIDestination] {
        (0..<MIDIGetNumberOfDestinations()).compactMap { index in
            let endpoint = MIDIGetDestination(index)
            guard endpoint != 0 else { return nil }
            var name: Unmanaged<CFString>?
            MIDIObjectGetStringProperty(endpoint, kMIDIPropertyDisplayName, &name)
            var protocolValue: Int32 = 1
            MIDIObjectGetIntegerProperty(endpoint, kMIDIPropertyProtocolID, &protocolValue)
            let protocolID = MIDIProtocolID(rawValue: protocolValue) ?? ._1_0
            return CoreMIDIDestination(
                endpoint: endpoint,
                name: name?.takeRetainedValue() as String? ?? "CoreMIDI \(endpoint)",
                protocolID: protocolID
            )
        }
    }
}

public final class CoreMIDIPacketSink: MeloPacketSink {
    private var client = MIDIClientRef()
    private var port = MIDIPortRef()
    private let endpoint: MIDIEndpointRef
    private let protocolID: MIDIProtocolID

    public init(destination: CoreMIDIDestination) throws {
        endpoint = destination.endpoint
        protocolID = destination.protocolID
        var status = MIDIClientCreateWithBlock("MeloPresto Realtime Export" as CFString, &client) { _ in }
        guard status == noErr else { throw MeloRealtimeOutputError.coreMIDI(status) }
        status = MIDIOutputPortCreate(client, "MeloPresto Output" as CFString, &port)
        guard status == noErr else { throw MeloRealtimeOutputError.coreMIDI(status) }
    }

    public func send(_ packet: Data) throws {
        if protocolID == ._1_0 {
            try sendMIDI1(packet)
        } else {
            try sendUMP(packet)
        }
    }

    public func close() {
        if port != 0 { MIDIPortDispose(port); port = 0 }
        if client != 0 { MIDIClientDispose(client); client = 0 }
    }

    deinit { close() }

    private func sendMIDI1(_ data: Data) throws {
        guard !data.isEmpty && data.count <= 256 else {
            throw MeloRealtimeOutputError.invalidPacket("MIDI 1 packet must contain 1...256 bytes")
        }
        var packetList = MIDIPacketList()
        let status = withUnsafeMutablePointer(to: &packetList) { list in
            var packet = MIDIPacketListInit(list)
            packet = data.withUnsafeBytes { bytes in
                MIDIPacketListAdd(list, MemoryLayout<MIDIPacketList>.size, packet, 0, data.count, bytes.bindMemory(to: UInt8.self).baseAddress!)
            }
            return MIDISend(port, endpoint, list)
        }
        guard status == noErr else { throw MeloRealtimeOutputError.coreMIDI(status) }
    }

    private func sendUMP(_ data: Data) throws {
        guard !data.isEmpty && data.count.isMultiple(of: 4) else {
            throw MeloRealtimeOutputError.invalidPacket("MIDI 2 packet size must be a nonzero multiple of four bytes")
        }
        let words = stride(from: 0, to: data.count, by: 4).map { offset -> UInt32 in
            data[offset..<offset + 4].reduce(UInt32(0)) { ($0 << 8) | UInt32($1) }
        }
        let storageSize = MemoryLayout<MIDIEventList>.size + words.count * MemoryLayout<UInt32>.size
        let storage = UnsafeMutableRawPointer.allocate(byteCount: storageSize, alignment: MemoryLayout<MIDIEventList>.alignment)
        defer { storage.deallocate() }
        let list = storage.bindMemory(to: MIDIEventList.self, capacity: 1)
        var eventPacket = MIDIEventListInit(list, protocolID)
        eventPacket = words.withUnsafeBufferPointer { buffer in
            MIDIEventListAdd(list, storageSize, eventPacket, 0, words.count, buffer.baseAddress!)
        }
        let status = MIDISendEventList(port, endpoint, list)
        guard status == noErr else { throw MeloRealtimeOutputError.coreMIDI(status) }
    }
}

public final class OSCUDPPacketSink: MeloPacketSink {
    private let connection: NWConnection

    public init(host: String, port: UInt16) {
        connection = NWConnection(host: NWEndpoint.Host(host), port: NWEndpoint.Port(rawValue: port)!, using: .udp)
        connection.start(queue: DispatchQueue(label: "org.melopresto.realtime.osc"))
    }

    public func send(_ packet: Data) throws {
        connection.send(content: packet, completion: .contentProcessed { _ in })
    }

    public func close() { connection.cancel() }
}
