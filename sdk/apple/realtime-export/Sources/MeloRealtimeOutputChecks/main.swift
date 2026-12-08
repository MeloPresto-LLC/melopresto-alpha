// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import Foundation
import MeloRealtimeOutput

private final class SessionFake: MeloRealtimeSession {
    var queue: [String] = []
    var releases = "[]"
    var resetCount = 0
    var disconnected = false
    func connect(route: String, mode: String) throws {}
    func requestRoute(route: String, mode: String) throws -> Bool { false }
    func takeNextJson() throws -> String? { queue.isEmpty ? nil : queue.removeFirst() }
    func resetJson() throws -> String {
        resetCount += 1
        defer { releases = "[]" }
        return releases
    }
    func disconnect() throws { disconnected = true }
}

private final class SinkFake: MeloPacketSink {
    var packets: [Data] = []
    var closed = false
    func send(_ packet: Data) throws { packets.append(packet) }
    func close() { closed = true }
}

@MainActor
private func runChecks() throws {
    let session = SessionFake()
    let sink = SinkFake()
    let coordinator = MeloRealtimeOutputCoordinator(session: session)
    try coordinator.connect(route: "coremidi:1", mode: "legacy_midi1_mpe", sink: sink)
    session.releases = #"[{"kind":"Release","packets":[[128,60,0]],"route":"coremidi:1","connection_epoch":1}]"#
    session.queue = [#"{"kind":"Expression","packets":[[176,1,99]],"route":"coremidi:1","connection_epoch":1}"#]
    try coordinator.reset()
    session.queue = []
    try coordinator.disconnect()
    precondition(sink.packets == [Data([128, 60, 0])])
    precondition(session.resetCount == 2)
    precondition(session.disconnected)

    let mismatchSession = SessionFake()
    let mismatch = MeloRealtimeOutputCoordinator(session: mismatchSession)
    try mismatch.connect(route: "coremidi:1", mode: "legacy_midi1_basic", sink: SinkFake())
    mismatchSession.queue = [#"{"kind":"NoteStart","packets":[[144,60,100]],"route":"coremidi:2","connection_epoch":1}"#]
    do {
        try mismatch.drain()
        preconditionFailure("route mismatch was silently accepted")
    } catch MeloRealtimeOutputError.routeMismatch {
    }
}

try await MainActor.run {
    try runChecks()
}
print("MeloPresto Apple real-time output checks passed")
