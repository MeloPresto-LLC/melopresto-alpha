#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""What arrived on the Mac from MeloPresto Jammer over USB, against what the session crate forms, and what it sounds.

`usb_midi_capture` records each packet that arrives from the phone with its
time. This reads those packets into MIDI 1.0 messages, asks the session
crate's example `midi_port_bytes` for the bytes its `MidiPortOutput` forms for
the same receiver statement and the same five notes, and compares the two,
message by message. It forms no MIDI message of its own: the expected bytes
are the session crate's, and the bytes played into a synthesizer are the
captured ones, unchanged, through the CLAP probe's `bytes` mode
(`../probe/clap_pitch_probe`).

    python usb_midi_check.py check --runs <folder of runs> --out <result.json> [--probe <clap_pitch_probe> --plugin <Surge XT.clap>]
"""
import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

import aap_analyze

ROOT = Path(__file__).resolve().parents[4]
# The pitch run's tuning and note-buttons (run_part3_jammer.py): quarter-comma meantone, Reference Pitch D4 at A4 = 440 Hz.
from run_part3_jammer import NOTE_BUTTONS, lattice_hz, nearest_key  # noqa: E402

# The strength the engine gives a note-button's touch: the app's 0.9, as the engine stores it in a byte.
ENGINE_STRENGTH = round(0.9 * 255) / 255
DATA_BYTES = {0x80: 2, 0x90: 2, 0xA0: 2, 0xB0: 2, 0xC0: 1, 0xD0: 1, 0xE0: 2}


def parse_capture(path):
    """The capture's MIDI 1.0 messages in arrival order: (time in ns, the message's bytes).

    A packet may hold several messages, and a message may leave out its status
    byte when it repeats the one before (running status); both are read here.
    System real-time bytes (0xF8 and above) are left out; system exclusive is
    kept whole.
    """
    messages, status = [], None
    for line in Path(path).read_text().splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        fields = line.split()
        at, data = int(fields[0]), [int(value, 16) for value in fields[1:]]
        index = 0
        while index < len(data):
            byte = data[index]
            if byte >= 0xF8:
                index += 1
                continue
            if byte == 0xF0:
                end = data.index(0xF7, index) if 0xF7 in data[index:] else len(data) - 1
                messages.append((at, data[index:end + 1]))
                index, status = end + 1, None
                continue
            if byte & 0x80:
                status, index = byte, index + 1
            if status is None:
                index += 1
                continue
            count = DATA_BYTES.get(status & 0xF0, 0)
            messages.append((at, [status, *data[index:index + count]]))
            index += count
    return messages


def notes_requested():
    """The five notes of the pitch run, in the order they were played, each started then ended."""
    events = [{"op": "setup"}]
    for voice, note in enumerate(NOTE_BUTTONS, start=1):
        events.append({"op": "note_start", "voice": voice, "frequency_hz": lattice_hz(note), "strength": ENGINE_STRENGTH})
        events.append({"op": "note_end", "voice": voice})
    return events


def expected_bytes(statement, port_name="Android USB Peripheral Port"):
    """What the session crate forms: its example `midi_port_bytes`, run with Cargo."""
    request = {"profiles": str(ROOT / "sdk/realtime-export/profiles"), "port": {"name": port_name, "version": "", "route": "usb"},
               "transport": "MIDI1_BYTES", "receiver": statement, "events": notes_requested()}
    done = subprocess.run(["cargo", "run", "-q", "--offline", "-p", "melo-realtime-session", "--example", "midi_port_bytes"],
                          input=json.dumps(request), capture_output=True, text=True, cwd=ROOT / "Libraries/melo", check=True)
    return json.loads(done.stdout)


def split_expected(document):
    """The setup's messages, and each note's messages with each one's place: before or after its Note On."""
    events = document["events"]
    setup = [packet["bytes"] for packet in events[0]["packets"]]
    notes = [[(packet["bytes"], packet["after_note_on"]) for packet in event["packets"]] for event in events[1:]]
    return setup, notes


def compare(captured, document):
    """Message-by-message comparison of the notes, and of the last setup before the first note."""
    setup, notes = split_expected(document)
    expected_notes = [bytes_ for event in notes for bytes_, _ in event]
    first_note = next((index for index, (_, message) in enumerate(captured) if message[0] & 0xF0 in (0x80, 0x90, 0xE0)), len(captured))
    before = [message for _, message in captured[:first_note]]
    # The bytes that prepare the receiver are sent each time the destination opens; the last such run is checked.
    setups_seen = sum(1 for start in range(len(before)) if setup and before[start:start + len(setup)] == setup)
    last_setup = before[-len(setup):] if setup else []
    played = captured[first_note:]
    rows = []
    for index in range(max(len(expected_notes), len(played))):
        want = expected_notes[index] if index < len(expected_notes) else None
        got = played[index][1] if index < len(played) else None
        rows.append({"index": index, "expected": want, "captured": got, "time_ns": played[index][0] if index < len(played) else None,
                     "match": want == got})
    gaps = []
    for index, (at, message) in enumerate(played):
        if message[0] & 0xF0 == 0x90 and message[2] > 0:
            channel = message[0] & 0x0F
            bend = next(((other_at, other) for other_at, other in reversed(played[max(0, index - 3):index]) if other[0] == 0xE0 | channel), None)
            after = next(((other_at, other) for other_at, other in played[index + 1:index + 3] if other[0] == 0xE0 | channel), None)
            gaps.append({"note_on": message, "bend_before_us": None if bend is None else (at - bend[0]) / 1000,
                         "bend_after_us": None if after is None else (after[0] - at) / 1000})
    return {
        "setup_expected_messages": len(setup), "setups_seen_before_the_notes": setups_seen,
        "last_setup_matches": last_setup == setup, "messages_before_the_notes": len(before),
        "notes_expected_messages": len(expected_notes), "notes_captured_messages": len(played),
        "all_note_messages_match": all(row["match"] for row in rows), "rows": rows, "bend_and_note_on_times": gaps,
    }


def setup_blocks(captured, setups):
    """The blocks of preparing bytes before the first note, one per opening of the destination.

    A block starts where one of `setups` starts (its first two messages) and
    runs to the next such start or to the first note. Each is reported whole
    when it equals one of `setups`, else cut, with what arrived of it and the
    time from its last message to the next message.
    """
    first_note = next((index for index, (_, message) in enumerate(captured) if message[0] & 0xF0 in (0x80, 0x90, 0xE0)), len(captured))
    heads = [setup[:2] for setup in setups if len(setup) >= 2]
    starts = [index for index in range(first_note) if any([message for _, message in captured[index:index + 2]] == head for head in heads)]
    blocks = []
    for number, start in enumerate(starts):
        end = starts[number + 1] if number + 1 < len(starts) else first_note
        messages = [message for _, message in captured[start:end]]
        following = captured[end][0] if end < len(captured) else None
        blocks.append({
            "whole": any(messages == setup for setup in setups), "messages": len(messages), "bytes": sum(len(message) for message in messages),
            "last": " ".join(f"{byte:02X}" for byte in messages[-1]) if messages else None,
            "gap_after_ms": None if following is None else round((following - captured[end - 1][0]) / 1e6, 3),
        })
    return blocks


def probe_messages(captured, path, lead_seconds=0.5):
    """The captured messages, unchanged, with their arrival times from the first, as the probe's `bytes` mode reads them."""
    start = captured[0][0]
    lines = [f"{lead_seconds + (at - start) / 1e9:.6f} " + " ".join(f"{byte:02X}" for byte in message) for at, message in captured]
    Path(path).write_text("\n".join(lines) + "\n")
    return [(lead_seconds + (at - start) / 1e9, message) for at, message in captured]


def sounding(render, timed, key_numbers_alone, rate=48_000):
    """Each note's sounding pitch in the render, against the lattice pitch, or the nearest key for key numbers alone."""
    rows, ons = [], [(at, message) for at, message in timed if message[0] & 0xF0 == 0x90 and message[2] > 0]
    offs = [(at, message) for at, message in timed if message[0] & 0xF0 == 0x80 or (message[0] & 0xF0 == 0x90 and message[2] == 0)]
    for (at, message), note in zip(ons, NOTE_BUTTONS):
        end = next((off_at for off_at, off in offs if off_at > at and off[1] == message[1] and off[0] & 0x0F == message[0] & 0x0F), at + 1.5)
        segment = render[int((at + 0.3) * rate):int(end * rate)]
        intended = lattice_hz(note)
        target = aap_analyze.key_hz(nearest_key(intended)) if key_numbers_alone else intended
        peaks = aap_analyze.peaks_near(segment, target, rate)
        rows.append({"note_button": note["name"], "key": message[1], "channel": message[0] & 0x0F, "lattice_hz": intended,
                     "target_hz": target, "against": "the nearest key" if key_numbers_alone else "the lattice pitch",
                     "error_cents": peaks[0] if peaks else None})
    return rows


STATEMENTS = {"nothing_stated": None, "MPE_synthesizer": {"kind": "mpe_synthesizer"},
              "Surge_XT_1_on_a_MIDI_port": {"kind": "profile", "profile_id": "surge-xt-1-midi-port"}}


def check(arguments):
    result = {}
    # Every receiver's preparing bytes: an opening at the start may still carry the receiver stated before.
    every_setup = [split_expected(expected_bytes(statement))[0] for statement in STATEMENTS.values()]
    every_setup = [setup for setup in every_setup if setup]
    for folder in sorted(Path(arguments.runs).iterdir()):
        if folder.name not in STATEMENTS:
            continue
        document = expected_bytes(STATEMENTS[folder.name])
        key_numbers_alone = document["mode"] != "LegacyMidi1Mpe" and "Mpe" not in document["mode"]
        runs = {}
        for run in sorted(folder.glob("run*")):
            captured = parse_capture(run / "capture.txt")
            entry = {"screen": json.loads((run / "screen.json").read_text())["screen"], "comparison": compare(captured, document),
                     "setup_blocks": setup_blocks(captured, every_setup)}
            if arguments.probe and arguments.plugin:
                timed = probe_messages(captured, run / "messages.txt")
                render_folder = run / "render"
                render_folder.mkdir(exist_ok=True)
                subprocess.run([arguments.probe, arguments.plugin, str(render_folder), "0", "bytes", str(run / "messages.txt")], check=True,
                               capture_output=True)
                render = np.fromfile(render_folder / "b0_recorded_bytes.f32", dtype="<f4")
                entry["pitch"] = sounding(render, timed, key_numbers_alone)
            runs[run.name] = entry
        result[folder.name] = {"expected_mode": document["mode"], "expected_profile": document["profile"], "expected_reason": document["reason"],
                               "runs": runs}
    Path(arguments.out).write_text(json.dumps(result, indent=1) + "\n")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=["check"])
    parser.add_argument("--runs", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--probe")
    parser.add_argument("--plugin")
    check(parser.parse_args())


if __name__ == "__main__":
    main()
