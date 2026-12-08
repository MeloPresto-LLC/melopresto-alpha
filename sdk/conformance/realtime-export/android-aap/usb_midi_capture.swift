// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

// Records every byte that arrives from one MIDI source on this Mac, with the
// time CoreMIDI stamped on its packet. It forms and sends nothing.
//
//   usb_midi_capture --list
//   usb_midi_capture --source <part of the source's name> --seconds <n> --out <file>
//
// Each line of the file is one packet: the packet's time in nanoseconds of
// the host clock, then its bytes in hexadecimal, as they arrived. The first
// line is a comment naming the source.
// Build: swiftc -O usb_midi_capture.swift -o usb_midi_capture

import CoreMIDI
import Foundation

func name(of endpoint: MIDIEndpointRef) -> String {
    var value: Unmanaged<CFString>?
    if MIDIObjectGetStringProperty(endpoint, kMIDIPropertyDisplayName, &value) == noErr, let text = value?.takeRetainedValue() {
        return text as String
    }
    return "?"
}

let arguments = CommandLine.arguments
func option(_ flag: String) -> String? {
    guard let index = arguments.firstIndex(of: flag), index + 1 < arguments.count else { return nil }
    return arguments[index + 1]
}

let sources = (0..<MIDIGetNumberOfSources()).map { MIDIGetSource($0) }
if arguments.contains("--list") {
    for source in sources { print(name(of: source)) }
    exit(0)
}
guard let wanted = option("--source"), let out = option("--out") else {
    FileHandle.standardError.write("usage: usb_midi_capture --list | --source <name part> --seconds <n> --out <file>\n".data(using: .utf8)!)
    exit(2)
}
let seconds = Double(option("--seconds") ?? "60") ?? 60
guard let source = sources.first(where: { name(of: $0).contains(wanted) }) else {
    FileHandle.standardError.write("no MIDI source whose name contains \(wanted); sources: \(sources.map(name(of:)))\n".data(using: .utf8)!)
    exit(1)
}

var timebase = mach_timebase_info_data_t()
mach_timebase_info(&timebase)
FileManager.default.createFile(atPath: out, contents: nil)
let file = FileHandle(forWritingAtPath: out)!
file.write("# source: \(name(of: source))\n".data(using: .utf8)!)
// The recording's start and planned end on the packets' clock, so a reader can tell a window that closed early.
let startNanos = mach_absolute_time() * UInt64(timebase.numer) / UInt64(timebase.denom)
file.write("# started: \(startNanos) seconds: \(seconds)\n".data(using: .utf8)!)
let lock = NSLock()

var client = MIDIClientRef()
MIDIClientCreateWithBlock("usb_midi_capture" as CFString, &client, nil)
var port = MIDIPortRef()
MIDIInputPortCreateWithBlock(client, "in" as CFString, &port) { list, _ in
    var lines = ""
    for packet in list.unsafeSequence() {
        let length = Int(packet.pointee.length)
        let bytes = withUnsafeBytes(of: packet.pointee.data) { Array($0.prefix(length)) }
        let nanos = UInt64(packet.pointee.timeStamp) * UInt64(timebase.numer) / UInt64(timebase.denom)
        lines += "\(nanos) " + bytes.map { String(format: "%02X", $0) }.joined(separator: " ") + "\n"
    }
    lock.lock()
    file.write(lines.data(using: .utf8)!)
    lock.unlock()
}
MIDIPortConnectSource(port, source, nil)
FileHandle.standardError.write("recording \(name(of: source)) for \(seconds) s\n".data(using: .utf8)!)
RunLoop.main.run(until: Date(timeIntervalSinceNow: seconds))
lock.lock()
file.closeFile()
lock.unlock()
