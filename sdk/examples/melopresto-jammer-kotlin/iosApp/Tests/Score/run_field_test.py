# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Relay physical Jammer field touches while Score is open; compare its saved notation."""
import argparse
from pathlib import Path
import plistlib
import subprocess
import tempfile
import time
import uuid

from verify_capture import played_chords, read_score, written_chords


def test_bundle(products, target, run_id):
    subprocess.run(["cp", "-cR", products, target], check=True)
    app = target / "Debug-iphoneos/MeloPresto Jammer.app"
    manifest = app / "Info.plist"
    settings = plistlib.loads(manifest.read_bytes())
    settings["UIBackgroundModes"] = ["audio"]  # iOS requires this to publish a test MIDI destination.
    manifest.write_bytes(plistlib.dumps(settings, fmt=plistlib.FMT_BINARY))
    signed = subprocess.run(["codesign", "-dvv", products / app.relative_to(target)],
                            capture_output=True, check=True, text=True)
    identity = next(line.removeprefix("Authority=") for line in signed.stderr.splitlines()
                    if line.startswith("Authority=Apple Development:"))
    subprocess.run(["codesign", "--force", "--preserve-metadata=entitlements,identifier,flags",
                    "--sign", identity, app], check=True)
    runner, = target.glob("*iphoneos*.xctestrun")
    config = plistlib.loads(runner.read_bytes())
    env = config["MeloPrestoJammerUITests"].setdefault("EnvironmentVariables", {})
    env.update(MELO_QA_SCORE_TOUCH="1", MELO_QA_TRACE_ID=run_id)
    runner.write_bytes(plistlib.dumps(config))
    return runner


def forward_new_notes(copied, offset, sink):
    if not copied.exists():
        return offset
    lines = copied.read_bytes().splitlines(keepends=True)
    for line in lines[offset:]:
        if not line.endswith(b"\n"):
            break
        _, *words = line.split()
        for word in words:
            packet = bytes.fromhex(word.decode())
            if len(packet) != 4 or packet[0] >> 4 != 2:
                raise ValueError(f"Unexpected packet on Score's key-number route: {word!r}")
            if packet[1] >> 4 in (8, 9):
                sink.write(packet[1:].hex(" ") + "\n")
                sink.flush()
        offset += 1
    return offset


def run(args, temp):
    run_id = str(uuid.uuid4()).upper()
    runner = test_bundle(args.products, temp / "products", run_id)
    binary = temp / "source"
    subprocess.run(["swiftc", Path(__file__).with_name("ScoreTestSource.swift"), "-o", binary], check=True)
    trace = temp / "touches.txt"
    copy = ["xcrun", "devicectl", "device", "copy", "from", "--device", args.device,
            "--domain-type", "appDataContainer", "--domain-identifier", "org.melopresto.jammer.ios",
            "--source", f"Documents/external-field-{run_id}.txt", "--destination", trace]
    original_app = args.products / "Debug-iphoneos/MeloPresto Jammer.app"
    with subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as source:
        try:
            if source.stdout.readline().strip() != "Ready":
                raise RuntimeError("Core MIDI source failed to start")
            input("On the Mac, select Jammer field test as Score's MIDI input. Select the first rest "
                  "on an empty five-line staff and enable Metronome real-time input at 750 ms. Press Return here. ")
            command = ["xcodebuild", "test-without-building", "-xctestrun", runner, "-destination",
                       f"platform=iOS,id={args.device}", "-parallel-testing-enabled", "NO",
                       "-collect-test-diagnostics", "never",
                       "-only-testing:MeloPrestoJammerUITests/PlaySoundTests/testExternalScoreFieldPresses"]
            offset = 0
            with subprocess.Popen(command, stdin=subprocess.DEVNULL, start_new_session=True) as test:
                try:
                    while test.poll() is None:
                        if subprocess.run(copy, capture_output=True).returncode == 0:
                            offset = forward_new_notes(trace, offset, source.stdin)
                        time.sleep(0.05)
                    if test.returncode:
                        raise RuntimeError(f"iPhone XCTest failed with exit code {test.returncode}")
                    subprocess.run(copy, capture_output=True, check=True)
                    forward_new_notes(trace, offset, source.stdin)
                finally:
                    if test.poll() is None:
                        test.terminate()
            input(f"On the Mac, save this take as {args.score}. Press Return here after saving. ")
            played = played_chords(trace)
            written = written_chords(read_score(args.score))
            if played != [[62], [62], [62]] or written != [{62: 2}] * 3:
                raise RuntimeError(f"Expected three two-beat D4 notes. Phone: {played}. Score: {written}")
            print("PASS: three physical field presses, three releases, three two-beat D4 attacks")
        finally:
            source.stdin.close()
            subprocess.run(["xcrun", "devicectl", "device", "install", "app", "--device", args.device,
                            original_app], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("products", type=Path, help="Signed Xcode build-for-testing Build/Products directory")
    parser.add_argument("device", help="Physical iPhone UDID")
    parser.add_argument("score", type=Path, help="New .mscx or .mscz test score")
    args = parser.parse_args()
    if args.score.exists():
        parser.error("Choose a new score path so a pre-existing file cannot pass this test.")
    with tempfile.TemporaryDirectory(prefix="jammer-score-") as temp:
        run(args, Path(temp))
