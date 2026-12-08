# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Measure the pitch the built VST3 plug-in sings for a host's notes.

Run `python3 verify_plugin_notes.py /absolute/singer_host /absolute/MeloSinger.vst3
/absolute/output-directory` after `build.sh` has built both; `build.sh` runs
it itself. Each note goes through the plug-in bundle as a VST3 NoteOn with a
key, a tuning in cents and its `melo.note.nGen` identity, as MeloPresto Score
sends it. A note in reach must sound within 1 cent of
440 * 2^((key - 69) / 12 + tuning / 1200) hertz; a note outside 32.7 Hz to
2637 Hz must render silence. The pitch is found with no pitch expected (the
shortest time after which the sound repeats), so a note sung at another key
or in another octave fails. Needs only the Python standard library. Writes
each note's events and render into the output directory, prints one line per
note and exits non-zero on any failure.
"""
import array
import math
import operator
import pathlib
import subprocess
import sys

RATE = 48000
BLOCK = 257
LIMIT_CENTS = 1.0
LOWEST_HZ, HIGHEST_HZ = 32.7, 2637.0
MIN_NGEN, SPAN = -17, 34
# Key, tuning in cents, note-class. The first three: below the recorded
# range, above it, and a tuning offset inside it as a 31-edo (equal division
# of the octave into 31 steps) staff sends. Then the lowest and highest keys
# 12-edo at A = 440 Hz puts in reach, offsets that take a key of the recorded
# range past its edge, a key of the recorded range at tuning 0, and four
# notes out of reach.
NOTES = [
    (43, 0.0, -1), (91, 0.0, -1), (65, -29.1, -3),
    (24, 0.0, -2), (99, 0.0, 4), (79, 31.0, -1), (60, -50.0, -2), (69, 0.0, 1),
    (23, 0.0, -2), (24, -0.5, -2), (100, 0.0, 2), (112, 0.0, -2),
]


def asked_hz(key, tuning):
    return 440.0 * 2.0 ** ((key - 69) / 12.0 + tuning / 1200.0)


def alike(x, start, length, lag):
    """How alike x is to itself `lag` samples later: 1 when it repeats exactly."""
    a, b = x[start:start + length], x[start + lag:start + lag + length]
    aa = sum(map(operator.mul, a, a))
    bb = sum(map(operator.mul, b, b))
    return 0.0 if aa == 0.0 or bb == 0.0 else sum(map(operator.mul, a, b)) / math.sqrt(aa * bb)


def peak(x, start, length, lag):
    a, b, c = (alike(x, start, length, n) for n in (lag - 1, lag, lag + 1))
    bend = a - 2.0 * b + c
    return float(lag) if bend == 0.0 else lag + 0.5 * (a - c) / bend


def sung_hz(x, start):
    """The pitch from sample `start` on, between 25 Hz and 4000 Hz, or None."""
    length, shortest, longest = 9600, 12, 1920
    table = [alike(x, start, length, lag) for lag in range(shortest - 1, longest + 2)]
    best = max(table[1:-1])
    if best < 0.8:
        return None
    first = next(i for i in range(1, len(table) - 1)
                 if table[i] >= best - 0.05 and table[i] >= table[i - 1] and table[i] >= table[i + 1])
    period = peak(x, start, length, first + shortest - 1)
    cycles = 1
    while period * cycles * 2 <= 4800.0:
        cycles *= 2
        centre = round(period * cycles)
        reach = max(int(period / 4.0), 1)
        lag = max(range(centre - reach, centre + reach + 1), key=lambda n: alike(x, start, length, n))
        period = peak(x, start, length, lag) / cycles
    return RATE / period


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    host, bundle, out = (pathlib.Path(a).resolve() for a in sys.argv[1:])
    out.mkdir(parents=True, exist_ok=True)
    failures = 0
    for key, tuning, g in NOTES:
        name = f'key{key}_tuning{tuning:+.1f}'
        events, render = out / f'{name}.tsv', out / f'{name}.f32'
        events.write_text(
            f'0.05 tuning 0 0 {tuning}\n'
            f'0.05 on 1 {key} 0.7\n'
            f'0.05 ngen 1 0 {(g - MIN_NGEN) / SPAN}\n'
            f'1.4 off 1 {key} 0\n')
        run = subprocess.run([str(host), str(bundle), str(events), str(render), str(RATE), str(BLOCK), '0', '1.6'],
                             capture_output=True, text=True)
        if run.returncode != 0:
            print(f'FAIL {name}: host: {run.stdout.strip()} {run.stderr.strip()}')
            failures += 1
            continue
        x = array.array('f')
        x.frombytes(render.read_bytes())
        x = x.tolist()
        asked = asked_hz(key, tuning)
        if not LOWEST_HZ <= asked <= HIGHEST_HZ:
            ok = all(v == 0.0 for v in x)
            print(f"{'PASS' if ok else 'FAIL'} key {key} tuning {tuning:+.1f}: {asked:.3f} Hz is out of reach, "
                  f"{'refused, silent' if ok else 'but it sounds'}")
        else:
            sung = sung_hz(x, int(0.45 * RATE))
            if sung is None:
                ok = False
                print(f'FAIL key {key} tuning {tuning:+.1f}: asked {asked:.3f} Hz, no pitch sounds '
                      f'(peak {max(map(abs, x)):.4f})')
            else:
                error = 1200.0 * math.log2(sung / asked)
                ok = abs(error) < LIMIT_CENTS
                print(f"{'PASS' if ok else 'FAIL'} key {key} tuning {tuning:+.1f}: asked {asked:.3f} Hz, "
                      f'sung {sung:.3f} Hz, {error:+.3f} cent')
        failures += not ok
    print(f'{len(NOTES) - failures} of {len(NOTES)} notes pass')
    sys.exit(1 if failures else 0)


if __name__ == '__main__':
    main()
