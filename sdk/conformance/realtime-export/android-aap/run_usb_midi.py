#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""MeloPresto Jammer on a phone sends MIDI to this Mac over the USB cable: what arrives.

The phone's USB function is MIDI (with debugging kept), so Android lists the
cable as a MIDI destination ("Android USB Peripheral Port") and the Mac sees a
MIDI source. This driver works MeloPresto Jammer through its screen, as
`run_part3_jammer.py` does: it chooses that destination and a receiver behind
it, puts the engine in quarter-comma meantone through the debug bridge, holds
the five note-buttons of the pitch run, and records with `usb_midi_capture`
every byte that arrives on the Mac, with its time. It forms no MIDI message.

The synthesizer chosen is MeloPresto Synth, the one MeloPresto Jammer starts
with. What it sounds does not matter here: a chosen MIDI destination is sent
every note whichever synthesizer plays, and also while none can sound (the
button-field then plays in silence). So the run goes on when MeloPresto Synth
does not come to play, and the record says which it was.

    python run_usb_midi.py play --serial <phone> --capture-tool <usb_midi_capture> --out <folder> --receiver "<label>" --run <n>
"""
import argparse
import json
import re
import subprocess
import time
import xml.etree.ElementTree as ElementTree
from pathlib import Path

import run_part3_jammer as part3

DESTINATION = "Android USB Peripheral Port, port 0, MIDI 1.0"
# What the Mac names the phone's MIDI source: "USB MIDI Device" at first, "SAMSUNG_Android" after the phone's USB
# function was switched away and back. The first of these names the Mac lists is used.
MAC_SOURCES = ("USB MIDI Device", "SAMSUNG_Android")


def mac_source(capture_tool):
    listed = subprocess.run([capture_tool, "--list"], capture_output=True, text=True, check=True).stdout.splitlines()
    for name in MAC_SOURCES:
        if any(name in line for line in listed):
            return name
    raise SystemExit(f"the Mac lists no MIDI source from the phone; it lists {listed}")


def screen_tree():
    xml = part3.adb("exec-out", "uiautomator dump /dev/tty", check=False).stdout.decode(errors="replace")
    xml = xml[xml.find("<?xml"):xml.rfind(">") + 1]
    return ElementTree.fromstring(xml)


def marked_choices():
    """The labels of the choice rows the screen marks as chosen (a selected row holds its label as a child text)."""
    marked = []
    for node in screen_tree().iter("node"):
        if node.get("selected") == "true" or node.get("checked") == "true":
            texts = [child.get("text") for child in node.iter("node") if child.get("text")]
            marked += texts
    return marked


def scroll_to(text, tries=8, up_first=False):
    """Scrolls the menu until a line starting with `text` is on the screen; returns its centre."""
    for attempt in range(tries):
        # Only lines well inside the screen are touched: the unfolded phone's taskbar lies along its bottom edge.
        found = next(((x, y) for label, x, y in part3.screen_texts() if label.startswith(text) and 200 < y < 2050), None)
        if found:
            return found
        # Down the menu first, then back up for a line above (such as "Free Play").
        down = (attempt < tries // 2) != up_first
        direction = (1600, 800) if down else (800, 1600)
        part3.shell(f"input swipe 1000 {direction[0]} 1000 {direction[1]} 400")
        time.sleep(0.8)
    raise SystemExit(f"the menu never showed {text!r}")


def status_lines():
    """The MIDI destination's whole status line and notice, scrolled into view below the receivers."""
    for attempt in range(6):
        texts = [label for label, _, y in part3.screen_texts() if y < 2150]
        found = [text for text in texts if text.startswith(DESTINATION.split(",")[0]) and " is sent " in text
                 or text.startswith("No MIDI destination")]
        if found:
            return found
        part3.shell("input swipe 1000 1600 1000 1000 400")
        time.sleep(0.8)
    return []


def synthesizer_status(tries=6):
    """The synthesizer's status line on the menu: that MeloPresto Synth plays, or what the menu says instead."""
    for attempt in range(tries):
        texts = [label for label, _, y in part3.screen_texts() if y < 2150]
        found = next((text for text in texts if text.startswith(part3.MELOPRESTO_SYNTH_PLAYS)), None)
        if found:
            return found
        time.sleep(1.5)
    return next((text for text in texts if text.startswith((part3.NO_SYNTHESIZER_PLAYS, "Starting ", part3.NO_SYNTHESIZER_CAN_SOUND))), None)


def choose(text, up_first=False):
    x, y = scroll_to(text, up_first=up_first)
    part3.shell(f"input tap {x} {y}")
    time.sleep(1.5)


def play(arguments):
    folder = Path(arguments.out) / re.sub(r"[^A-Za-z0-9]+", "_", arguments.receiver or "nothing_stated").strip("_") / f"run{arguments.run}"
    folder.mkdir(parents=True, exist_ok=True)
    # The capture starts before MeloPresto Jammer does: the bytes that prepare the receiver are sent when
    # the destination opens, at the start and again at each choice.
    capture = subprocess.Popen([arguments.capture_tool, "--source", mac_source(arguments.capture_tool), "--seconds", str(arguments.seconds), "--out",
                                str(folder / "capture.txt")])
    time.sleep(1.0)
    part3.start_jammer(f"usb_midi_run{arguments.run}", fresh=False)
    # MeloPresto Synth's row: its name and its package's version (the status line also begins with its name).
    choose(part3.MELOPRESTO_SYNTH + ", version", up_first=True)
    synthesizer = synthesizer_status()
    choose(DESTINATION)
    if arguments.receiver:
        choose(arguments.receiver)
    scroll_to("Receiver")
    marked = marked_choices()
    screen = {"marked": marked, "status": status_lines(), "synthesizer_status": synthesizer}
    part3.set_tuning()
    choose("Free Play", up_first=True)
    time.sleep(3.0)
    part3.locate_buttons()
    for note in part3.NOTE_BUTTONS:
        part3.hold(note["x"], note["y"], part3.HOLD_MS)
        time.sleep(part3.GAP_SECONDS)
    part3.shell("input keyevent BACK")
    part3.wait_text("Synthesizer")
    capture.terminate()
    capture.wait()
    record = {"receiver_chosen": arguments.receiver, "destination": DESTINATION, "screen": screen,
              "buttons": [{key: note[key] for key in ("name", "n_per", "n_gen")} for note in part3.NOTE_BUTTONS]}
    (folder / "screen.json").write_text(json.dumps(record, indent=1) + "\n")
    print(json.dumps(record), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=["play"])
    parser.add_argument("--serial", required=True)
    parser.add_argument("--capture-tool", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--receiver", default=None, help="the receiver's label on the menu; none for nothing stated")
    parser.add_argument("--run", type=int, default=1)
    parser.add_argument("--seconds", type=float, default=300.0)
    arguments = parser.parse_args()
    part3.DEVICE = arguments.serial
    play(arguments)


if __name__ == "__main__":
    main()
