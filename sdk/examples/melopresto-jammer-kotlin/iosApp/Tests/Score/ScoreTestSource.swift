// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

import CoreMIDI
import Foundation

var client = MIDIClientRef()
var source = MIDIEndpointRef()
guard MIDIClientCreateWithBlock("MeloPresto Score field test" as CFString, &client, { _ in }) == noErr,
      MIDISourceCreate(client, "Jammer field test" as CFString, &source) == noErr else { exit(1) }
defer {
    MIDIEndpointDispose(source)
    MIDIClientDispose(client)
}
print("Ready")
fflush(stdout)
while let line = readLine() {
    let bytes = line.split(separator: " ").compactMap { UInt8($0, radix: 16) }
    guard bytes.count == 3 else { exit(2) }
    var packets = MIDIPacketList()
    let first = MIDIPacketListInit(&packets)
    MIDIPacketListAdd(&packets, MemoryLayout<MIDIPacketList>.size, first, 0, bytes.count, bytes)
    guard MIDIReceived(source, &packets) == noErr else { exit(3) }
}
