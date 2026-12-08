# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Measure real finger events on an installed development build. No microphone."""
import argparse
from datetime import datetime
import json
from pathlib import Path
import subprocess
import time

from analyze_latency import analyze


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("device", help="iPhone identifier from Xcode")
    parser.add_argument("--count", type=int, default=20)
    parser.add_argument("--output", type=Path, default=Path.cwd())
    args = parser.parse_args()
    folder = args.output / datetime.now().strftime("Jammer-fingers-%Y%m%d-%H%M%S")
    folder.mkdir(parents=True, exist_ok=False)
    app = "org.melopresto.jammer.ios"
    device = ["--device", args.device]

    def run(*command):
        subprocess.run(["xcrun", "devicectl", "device", *command], check=True)

    def launch(*options):
        run("process", "launch", *device, "--terminate-existing", *options, app)

    def copy(ext):
        name = "parity-touch-synth." + ext
        path = folder / name
        run("copy", "from", *device, "--domain-type", "appDataContainer",
            "--domain-identifier", app, "--source", "Documents/" + name,
            "--destination", str(path))
        return path

    print("On your iPhone, unlock the screen and keep the phone upright.")
    print("This test reopens the Jammer and temporarily selects Synth LineOut.")
    print("It saves the Jammer mixer output on your Mac. It does not use a microphone.")
    input("On your Mac, press Return to start. ")
    launch("-e", json.dumps({"MELO_IOS_PARITY_MODE": "touch-synth", "MELO_IOS_TOUCH_SOUND_PROBE": "1"}))
    try:
        print("On your iPhone, tap Play. Wait for the button-field.")
        print(f"Tap the center of Re₀ exactly {args.count} times with one finger.")
        print("Lift your finger after each tap. Leave two seconds between taps.")
        input("On your Mac, press Return after the last note fades. ")
        time.sleep(0.5)
        path = copy("tsv")
        copy("f32")
    finally:
        launch()
    print(f"On your Mac, the recordings are in {folder}")
    report = analyze(path, args.count, 0)
    (folder / "results.json").write_text(json.dumps(report, indent=2) + "\n")
    for key, label in [("touch_to_delivery", "iPhone touch timestamp to delivery"),
                       ("delivery_to_signal", "Delivery to mixer signal"),
                       ("touch_to_signal", "iPhone touch timestamp to mixer signal")]:
        row = report["milliseconds"][key]
        print(f"{label} in milliseconds — median {row['median']}, 95th percentile {row['p95']}, worst {row['max']}")
    print("Physical contact and sound leaving the speaker require a separate recording.")


if __name__ == "__main__":
    main()
