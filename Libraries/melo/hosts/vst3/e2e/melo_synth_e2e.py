#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""MeloPresto Synth end-to-end oracle: MuseScore fork → MeloPresto Synth.vst3 → WAV.

Renders the fixtures from ``make_fixtures.py`` offline through the JiMS
MuseScore fork (``mscore -o out.wav fixture.mscz``) with the fork's
``MUSE_VST_EVENT_TRACE`` host-event trace enabled, derives every expected
frequency/identity through the Kernel bridge (``melo-musescore-bridge``'s
``request`` example — no hard-coded tuning arithmetic here), and checks:

  transport     each Note On carries the exact key + tuning the Kernel
                computes (within 0.01 cent) — the tuning is the one MeloPresto
                Score sends with the note: the tuning note expression (VST3
                type 2) for that note id at the Note On's own sample position
                (the Note On's own tuning field is 0 by design); a note with
                no such expression at that position fails — exactly one JiMS lattice pair
                decoding to the fixture's (nPer, nGen), and a unique note id
                whose Note Off follows;
  pitch         stable notes render within 5 cents of the Kernel frequency
                (spectral peak, Hann window, parabolic interpolation — the
                documented calibration is "none": MeloPresto Synth places partial 1
                at the exact sounding frequency);
  dyad          the untouched dyad voice stays within 1 cent of its control
                trajectory for the whole note while the partner bends; the
                bending voice follows the host's tuning curve (step-held
                values, 40 ms windows; the curve is measured from the key, so
                the expected pitch is the key's frequency moved by the curve,
                which counts the note's starting offset once) within the
                calibrated tolerance and shows no re-attack;
  crossing      opposite bends are followed per voice where the voices are
                separated by more than 80 cents; the post-bend notes are stable;
  unisons       two same-pitch, same-identity notes with distinct ids: the
                first Note Off leaves the second sounding (held level after
                the first release is well above the release-tail level after
                the second), and the held one stays on pitch;
  finite        no NaN/Inf, peak below 0 dBFS;
  determinism   two offline exports of each fixture are sample-identical.

Usage (from the Kernel worktree root):

  python3 Libraries/melo/hosts/vst3/e2e/melo_synth_e2e.py \\
      --mscore <fork>/build.install610/mscore.app/Contents/MacOS/mscore \\
      [--out Libraries/melo/target/melo-synth-vst3/e2e] [--fixtures <dir>] [--only name]

Exit status 0 when every check passes; the JSON report lands in --out.
"""

import argparse
import json
import math
import os
import struct
import subprocess
import sys
import time

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import make_fixtures as fx  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
WORKSPACE = os.path.abspath(os.path.join(HERE, "..", "..", ".."))  # Libraries/melo
NPER_TYPE = 100000
NGEN_TYPE = 100001
TUNING_TYPE = 2
TUNING_CENTS_PER_UNIT = 24000.0
BPM = 120.0
BEAT_SECONDS = 60.0 / BPM

# --------------------------------------------------------------------------- WAV


def read_wav(path):
    data = open(path, "rb").read()
    if data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise ValueError(f"{path}: not a RIFF/WAVE file")
    pos = 12
    fmt = None
    pcm = None
    while pos + 8 <= len(data):
        cid = data[pos:pos + 4]
        size = struct.unpack("<I", data[pos + 4:pos + 8])[0]
        body = data[pos + 8:pos + 8 + size]
        if cid == b"fmt ":
            fmt = struct.unpack("<HHIIHH", body[:16])
        elif cid == b"data":
            pcm = body
        pos += 8 + size + (size & 1)
    tag, channels, rate, _, _, bits = fmt
    if tag == 3 and bits == 32:
        x = np.frombuffer(pcm, dtype="<f4").astype(np.float64)
    elif tag == 1 and bits == 16:
        x = np.frombuffer(pcm, dtype="<i2").astype(np.float64) / 32768.0
    elif tag == 1 and bits == 24:
        b = np.frombuffer(pcm, dtype=np.uint8).reshape(-1, 3).astype(np.int32)
        x = (((b[:, 0] | (b[:, 1] << 8) | (b[:, 2] << 16)) << 8) >> 8).astype(np.float64) / 2 ** 23
    else:
        raise ValueError(f"{path}: unsupported WAV format {fmt}")
    return rate, x.reshape(-1, channels)


# --------------------------------------------------------------------------- Kernel oracle


class KernelOracle:
    """Sounding pitch for (nPer, nGen) via melo-musescore-bridge's `request` example."""

    def __init__(self, workspace):
        self.workspace = workspace
        self.cache = {}
        # Build once so the per-note calls are quick.
        subprocess.run(["cargo", "build", "-q", "-p", "melo-musescore-bridge", "--example", "request"],
                       cwd=workspace, check=True)
        # The fixtures' staff request, as the Kernel builds it (make_fixtures.kernel_staff).
        self.state = fx.kernel_staff(fx.KernelBridge(workspace))[1]

    def sounding(self, n_per, n_gen):
        key = (n_per, n_gen)
        if key in self.cache:
            return self.cache[key]
        req = {"abi": 2, "op": "note_sounding_pitch", "state": self.state, "nPer": n_per, "nGen": n_gen}
        out = subprocess.run(["cargo", "run", "-q", "-p", "melo-musescore-bridge", "--example", "request", "--",
                              json.dumps(req)], cwd=self.workspace, check=True, capture_output=True, text=True).stdout
        resp = json.loads(out)
        if not resp.get("ok"):
            raise RuntimeError(f"bridge refused {req}: {resp}")
        res = resp["result"]
        self.cache[key] = res
        return res


# --------------------------------------------------------------------------- expected events


def expected_notes(name):
    """Flatten a fixture into notes with (voice, start_beats, dur_beats, note name, gliss flags)."""
    spec = fx.FIXTURES[name]
    notes = []
    measure_start = 0.0
    for measure in spec["measures"]:
        measure_len = 0.0
        for voice_index, voice in enumerate(measure):
            t = 0.0
            for item in voice:
                dur = fx.DURATIONS_BEATS[item[1]]
                if item[0] == "note":
                    for spec_item in item[2]:
                        if isinstance(spec_item, tuple):
                            nm, gliss_to, gliss_from = spec_item
                        else:
                            nm, gliss_to, gliss_from = spec_item, None, None
                        notes.append(dict(voice=voice_index, start=measure_start + t, dur=dur, name=nm,
                                          bends_out=gliss_to is not None, bend_in=gliss_from is not None))
                t += dur
            measure_len = max(measure_len, t)
        measure_start += measure_len
    return notes


# --------------------------------------------------------------------------- trace


def parse_trace(path):
    """Return note-on list in order with their expressions and offs, keyed by id."""
    notes = {}
    order = []
    for line in open(path):
        parts = line.split()
        kv = {}
        kind = None
        for p in parts:
            if "=" in p:
                k, v = p.split("=", 1)
                kv[k] = v
            else:
                kind = p
        if kind in ("process", "param"):
            continue
        pos = int(kv["pos"])
        if kind == "noteOn":
            nid = int(kv["id"])
            notes[nid] = dict(id=nid, on_pos=pos, off_pos=None, pitch=int(kv["pitch"]),
                              tuning=float(kv["tuning"]), velocity=float(kv["velocity"]),
                              nper=[], ngen=[], tuning_curve=[])
            order.append(nid)
        elif kind == "noteOff":
            nid = int(kv["id"])
            if nid in notes and notes[nid]["off_pos"] is None:
                notes[nid]["off_pos"] = pos
            else:
                notes.setdefault("orphan_offs", []).append((nid, pos))
        elif kind == "noteExpression":
            nid = int(kv["id"])
            type_id = int(kv["typeId"])
            value = float(kv["value"])
            if nid not in notes:
                notes.setdefault("orphan_exprs", []).append((nid, pos, type_id, value))
                continue
            if type_id == NPER_TYPE:
                notes[nid]["nper"].append((pos, value))
            elif type_id == NGEN_TYPE:
                notes[nid]["ngen"].append((pos, value))
            elif type_id == TUNING_TYPE:
                notes[nid]["tuning_curve"].append((pos, value))
    return notes, order


def decode_lattice(value, minimum, step_count):
    scaled = value * step_count
    rounded = round(scaled)
    if abs(scaled - rounded) > 1e-6:
        return None
    return minimum + int(rounded)


# --------------------------------------------------------------------------- pitch estimation


def peak_frequency(mono, rate, start, length, f_expected, search_cents=100.0):
    seg = mono[start:start + length]
    if len(seg) < 256:
        return None, 0.0
    win = np.hanning(len(seg))
    n = 1
    while n < len(seg) * 16:
        n <<= 1
    spectrum = np.abs(np.fft.rfft(seg * win, n))
    freqs = np.fft.rfftfreq(n, 1.0 / rate)
    lo = np.searchsorted(freqs, f_expected * 2 ** (-search_cents / 1200.0))
    hi = np.searchsorted(freqs, f_expected * 2 ** (search_cents / 1200.0))
    if hi - lo < 3:
        return None, 0.0
    k = lo + int(np.argmax(spectrum[lo:hi]))
    if k <= 0 or k >= len(spectrum) - 1 or spectrum[k] <= 0:
        return None, 0.0
    a, b, c = spectrum[k - 1], spectrum[k], spectrum[k + 1]
    if a <= 0 or c <= 0:
        return freqs[k], float(b)
    la, lb, lc = math.log(a), math.log(b), math.log(c)
    denom = la - 2 * lb + lc
    delta = 0.5 * (la - lc) / denom if denom != 0 else 0.0
    return freqs[k] + delta * (freqs[1] - freqs[0]), float(b)


def cents(f_measured, f_expected):
    return 1200.0 * math.log2(f_measured / f_expected)


def rms(mono, start, length):
    seg = mono[start:start + length]
    return float(np.sqrt(np.mean(seg ** 2))) if len(seg) else 0.0


# --------------------------------------------------------------------------- checks


class Report:
    def __init__(self):
        self.checks = []

    def check(self, fixture, name, ok, detail):
        self.checks.append(dict(fixture=fixture, check=name, ok=bool(ok), detail=detail))
        flag = "PASS" if ok else "FAIL"
        print(f"  [{flag}] {name}: {detail}")

    @property
    def ok(self):
        return all(c["ok"] for c in self.checks)


def run_export(mscore, fixture_path, wav_path, trace_path):
    env = dict(os.environ)
    if trace_path:
        if os.path.exists(trace_path):
            os.remove(trace_path)
        env["MUSE_VST_EVENT_TRACE"] = trace_path
    if os.path.exists(wav_path):
        os.remove(wav_path)
    t0 = time.time()
    subprocess.run([mscore, "-o", wav_path, fixture_path], env=env, check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return time.time() - t0


def tuning_at_note_on(note):
    """Cents from the key that the host sends with the Note On: the tuning
    expression for the note id at the Note On's own sample position (the last
    one there, as a step-held curve would read it), or None when there is none."""
    at_on = [v for p, v in note["tuning_curve"] if p == note["on_pos"]]
    return (at_on[-1] - 0.5) * TUNING_CENTS_PER_UNIT if at_on else None


def curve_frequency(note, pos):
    """The host's step-held tuning curve as a frequency: the key's frequency
    (the Kernel frequency less its starting offset) moved by the curve, which
    is measured from the key."""
    return note["hz"] * 2 ** ((tuning_curve_cents_at(note["tuning_curve"], pos) - note["cents_offset"]) / 1200.0)


def tuning_curve_cents_at(curve, pos, base_cents=0.0):
    """Step-held host tuning curve value (cents) at sample position pos."""
    value = base_cents
    for p, v in curve:
        if p <= pos:
            value = (v - 0.5) * TUNING_CENTS_PER_UNIT
        else:
            break
    return value


def analyze_fixture(name, report, oracle, mscore, fixtures_dir, out_dir, bounds):
    print(f"== {name}")
    fixture_path = os.path.join(fixtures_dir, f"{name}.mscz")
    wav_path = os.path.join(out_dir, f"{name}.wav")
    wav2_path = os.path.join(out_dir, f"{name}.second.wav")
    trace_path = os.path.join(out_dir, f"{name}.trace")
    t_export = run_export(mscore, fixture_path, wav_path, trace_path)
    t_export2 = run_export(mscore, fixture_path, wav2_path, None)
    rate, audio = read_wav(wav_path)
    _, audio2 = read_wav(wav2_path)
    mono = audio.mean(axis=1)
    summary = dict(export_seconds=[t_export, t_export2], sample_rate=rate, frames=int(len(mono)),
                   peak=float(np.abs(audio).max()))

    # finite / bounded / deterministic
    report.check(name, "finite_samples", np.isfinite(audio).all() and np.isfinite(audio2).all(),
                 f"{len(mono)} frames at {rate} Hz, no NaN/Inf")
    report.check(name, "bounded_peak", summary["peak"] < 1.0,
                 f"peak {summary['peak']:.5f} ({20 * math.log10(max(summary['peak'], 1e-12)):.1f} dBFS)")
    same_shape = audio.shape == audio2.shape
    max_diff = float(np.abs(audio - audio2).max()) if same_shape else float("inf")
    report.check(name, "deterministic_offline_render", same_shape and max_diff == 0.0,
                 f"two exports: shapes {audio.shape} vs {audio2.shape}, max |diff| {max_diff:.3e} (tolerance 0)")

    # host events
    notes, order = parse_trace(trace_path)
    expected = expected_notes(name)
    expected_sorted = sorted(expected, key=lambda e: (e["start"], oracle.sounding(fx.NOTES[e["name"]]["nPer"],
                                                                                 fx.NOTES[e["name"]]["nGen"])["midi_key"],
                                                      e["voice"]))
    on_notes = [notes[i] for i in order]
    on_sorted = sorted(on_notes, key=lambda n: (n["on_pos"], n["pitch"]))
    report.check(name, "note_on_count", len(on_sorted) == len(expected_sorted),
                 f"{len(on_sorted)} Note On events for {len(expected_sorted)} expected notes")
    report.check(name, "unique_note_ids", len(set(order)) == len(order) and all(i >= 0 for i in order),
                 f"ids {order}")
    offs_ok = all(n["off_pos"] is not None and n["off_pos"] > n["on_pos"] for n in on_notes)
    report.check(name, "every_note_off_follows_its_note_on", offs_ok and "orphan_offs" not in notes,
                 f"orphan offs: {notes.get('orphan_offs', [])}")

    worst_transport = 0.0
    lattice_ok = True
    pairs = []
    for exp, got in zip(expected_sorted, on_sorted):
        lat = fx.NOTES[exp["name"]]
        kernel = oracle.sounding(lat["nPer"], lat["nGen"])
        exp["hz"] = kernel["frequency_hz"]
        exp["midi_key"] = kernel["midi_key"]
        exp["cents_offset"] = kernel["cents_offset"]
        exp["id"] = got["id"]
        exp["on_pos"] = got["on_pos"]
        exp["off_pos"] = got["off_pos"]
        exp["tuning_curve"] = got["tuning_curve"]
        sent = tuning_at_note_on(got)
        err = float("inf") if sent is None else \
            abs((got["pitch"] * 100.0 + sent) - (kernel["midi_key"] * 100.0 + kernel["cents_offset"]))
        worst_transport = max(worst_transport, err)
        n_per = decode_lattice(got["nper"][0][1], bounds["nPer_min"], bounds["nPer_max"] - bounds["nPer_min"]) \
            if len(got["nper"]) == 1 else None
        n_gen = decode_lattice(got["ngen"][0][1], bounds["nGen_min"], bounds["nGen_max"] - bounds["nGen_min"]) \
            if len(got["ngen"]) == 1 else None
        pair_ok = (n_per, n_gen) == (lat["nPer"], lat["nGen"]) and got["nper"][0][0] == got["on_pos"] \
            and got["ngen"][0][0] == got["on_pos"]
        lattice_ok = lattice_ok and pair_ok
        sent_text = "no tuning expression at Note On" if sent is None else f"{sent:+.6f}c"
        pairs.append(f"{exp['name']}→id{got['id']} key{got['pitch']} {sent_text} "
                     f"(kernel {kernel['midi_key']}{kernel['cents_offset']:+.6f}c, {kernel['frequency_hz']:.3f} Hz) "
                     f"lattice ({n_per},{n_gen})")
    report.check(name, "transport_precision_0_01_cent", len(on_sorted) == len(expected_sorted) and worst_transport <= 0.01,
                 f"worst |host − Kernel| = {worst_transport:.6f} cent; " + "; ".join(pairs))
    report.check(name, "lattice_identity_pairs", len(on_sorted) == len(expected_sorted) and lattice_ok,
                 "every Note On carries exactly one nPer+nGen pair at its own offset decoding to the fixture lattice")

    # audio per note
    for exp in expected_sorted:
        if "on_pos" not in exp:
            continue
        on, off = exp["on_pos"], exp["off_pos"]
        label = f"{exp['name']}(id{exp['id']})"
        if not exp["bends_out"]:
            start = on + int(0.08 * rate)
            length = min(int(0.35 * rate), max(0, off - int(0.02 * rate) - start))
            f_meas, mag = peak_frequency(mono, rate, start, length, exp["hz"])
            if f_meas is None:
                report.check(name, f"stable_pitch_{label}", False, "no peak found")
            else:
                dev = cents(f_meas, exp["hz"])
                report.check(name, f"stable_pitch_{label}", abs(dev) <= 5.0,
                             f"{f_meas:.3f} Hz vs Kernel {exp['hz']:.3f} Hz: {dev:+.2f} cent (window {length / rate:.2f} s)")
        else:
            # bending voice: follow the host tuning curve in 40 ms windows, skip where the
            # other voice is within 80 cents (the crossing fixture), check no re-attack.
            # Calibration of this measurement: a 40 ms Hann window resolves
            # ~350 cents at these pitches, so windows where another voice's
            # expected pitch lies within 400 cents are skipped (the crossing
            # fixture's middle), and a chirp of R cent/s smears the peak by
            # R × 0.04 s inside the window, so the tolerance is 5 cents plus
            # half that spread (≈ 9 cents for the 200 cent/s dyad bend,
            # ≈ 19 cents for the 700 cent/s crossing bends).
            others = [o for o in expected_sorted if o is not exp and "on_pos" in o]
            length = int(0.04 * rate)
            worst = 0.0
            errors = []
            count = 0
            skipped = 0
            t = on + int(0.10 * rate)
            span = (exp["off_pos"] - exp["on_pos"]) / rate
            total_bend = abs(tuning_curve_cents_at(exp["tuning_curve"], exp["off_pos"]))
            rate_cps = total_bend / max(span, 1e-9)
            tolerance = 5.0 + 0.5 * rate_cps * (length / rate)
            while t + length < off - int(0.02 * rate):
                centre = t + length // 2
                f_exp = curve_frequency(exp, centre)
                crowded = False
                for o in others:
                    if o["on_pos"] <= centre <= (o["off_pos"] or 0):
                        f_o = curve_frequency(o, centre)
                        if abs(cents(f_o, f_exp)) < 400.0:
                            crowded = True
                if crowded:
                    skipped += 1
                else:
                    f_meas, _ = peak_frequency(mono, rate, t, length, f_exp, search_cents=60.0)
                    if f_meas is not None:
                        err = abs(cents(f_meas, f_exp))
                        errors.append(err)
                        worst = max(worst, err)
                        count += 1
                t += length
            mean_err = sum(errors) / len(errors) if errors else float("inf")
            # Gate: mean window error within the calibrated tolerance and no
            # window beyond twice it (a single window can sit on a body
            # resonance of the struck instrument and bias the peak).
            report.check(name, f"bend_trajectory_{label}", count > 0 and mean_err <= tolerance and worst <= 2.0 * tolerance,
                         f"{count} windows ({skipped} skipped: other voice within 400 cents), |measured − host curve| mean "
                         f"{mean_err:.2f} / worst {worst:.2f} cent; tolerance {tolerance:.1f} cent (mean) and {2 * tolerance:.1f} "
                         f"(worst) for a {rate_cps:.0f} cent/s bend in 40 ms windows")
            # No new attack during the retune: the mix's 50 ms RMS envelope must
            # not jump by more than 3 dB between hops after the strike has
            # settled (a restrike of this struck instrument is a > 6 dB step).
            hop = int(0.05 * rate)
            env = []
            t = on + int(0.15 * rate)
            while t + hop < off - int(0.02 * rate):
                env.append(rms(mono, t, hop))
                t += hop
            jumps = [env[i + 1] / max(env[i], 1e-12) for i in range(len(env) - 1)]
            worst_jump = max(jumps) if jumps else 0.0
            report.check(name, f"no_reattack_during_bend_{label}", len(env) > 2 and worst_jump <= 10 ** (3.0 / 20.0),
                         f"{len(env)} envelope hops, max hop-to-hop RMS rise {20 * math.log10(max(worst_jump, 1e-12)):+.2f} dB "
                         f"(limit +3 dB)")

    # dyad: the untouched voice stays within 1 cent of its control trajectory
    # (the same La rendered by dyad_control, where nothing bends), window by
    # window, for the whole note.
    if name == "dyad_bend":
        control_wav = os.path.join(out_dir, "dyad_control.wav")
        held = next(e for e in expected_sorted if e["name"] == "La")
        if not os.path.exists(control_wav):
            report.check(name, "untouched_dyad_voice_within_1_cent_of_control", False, "dyad_control.wav missing")
        else:
            _, control_audio = read_wav(control_wav)
            control = control_audio.mean(axis=1)
            length = int(0.10 * rate)
            worst = 0.0
            worst_abs = 0.0
            count = 0
            t = held["on_pos"] + int(0.10 * rate)
            while t + length < held["off_pos"] - int(0.02 * rate):
                f_bent, _ = peak_frequency(mono, rate, t, length, held["hz"], search_cents=50.0)
                f_ctrl, _ = peak_frequency(control, rate, t, length, held["hz"], search_cents=50.0)
                if f_bent is not None and f_ctrl is not None:
                    worst = max(worst, abs(cents(f_bent, f_ctrl)))
                    worst_abs = max(worst_abs, abs(cents(f_bent, held["hz"])))
                    count += 1
                t += length
            report.check(name, "untouched_dyad_voice_within_1_cent_of_control", count > 0 and worst <= 1.0,
                         f"{count} 100 ms windows over the held La: worst |bent − control| = {worst:.3f} cent "
                         f"(worst |bent − Kernel| = {worst_abs:.2f} cent) while Re→Mi bends")

    # unisons: first Note Off leaves the second sounding
    if name == "unisons":
        a, b = sorted(expected_sorted, key=lambda e: e["on_pos"])
        win = int(0.30 * rate)
        after_first_off = rms(mono, a["off_pos"] + int(0.05 * rate), win)
        after_second_off = rms(mono, b["off_pos"] + int(0.05 * rate), win)
        both_held = rms(mono, b["on_pos"] + int(0.05 * rate), win)
        ratio = after_first_off / max(after_second_off, 1e-12)
        report.check(name, "first_note_off_leaves_second_unison_sounding", ratio >= 2.0 and after_first_off > 0.2 * both_held,
                     f"RMS after first Note Off {after_first_off:.5f} vs after second Note Off {after_second_off:.5f} "
                     f"(ratio {ratio:.2f}, need ≥ 2); both held {both_held:.5f}")
        f_meas, _ = peak_frequency(mono, rate, a["off_pos"] + int(0.05 * rate), win, b["hz"])
        dev = cents(f_meas, b["hz"]) if f_meas else float("nan")
        report.check(name, "second_unison_holds_pitch_after_first_release", f_meas is not None and abs(dev) <= 5.0,
                     f"{dev:+.2f} cent")

    return summary


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--mscore", default=os.environ.get("MELO_SYNTH_E2E_MSCORE"),
                    help="path to the fork's mscore executable (or env MELO_SYNTH_E2E_MSCORE)")
    ap.add_argument("--fixtures", default=os.path.join(HERE, "fixtures"))
    ap.add_argument("--out", default=os.path.join(WORKSPACE, "target", "melo-synth-vst3", "e2e"))
    ap.add_argument("--only", action="append", help="fixture name(s) to run")
    ap.add_argument("--regen", action="store_true", help="regenerate the fixture .mscz files first")
    args = ap.parse_args()
    if not args.mscore or not os.path.exists(args.mscore):
        print("error: --mscore (or MELO_SYNTH_E2E_MSCORE) must point at the fork's mscore executable", file=sys.stderr)
        return 2
    os.makedirs(args.out, exist_ok=True)
    if args.regen:
        fx.build_all(args.fixtures, fx.melo_synth_state_b64(fx.DEFAULT_INSTRUMENT, WORKSPACE))

    # Lattice transport bounds from the Kernel-generated conformance fixture (the single authority).
    bounds_path = os.path.join(WORKSPACE, "..", "..", "sdk", "conformance", "melo_lattice_note_expression_v1.json")
    conformance = json.load(open(os.path.abspath(bounds_path)))
    bounds = dict(nPer_min=conformance["nPer"]["min"], nPer_max=conformance["nPer"]["max"],
                  nGen_min=conformance["nGen"]["min"], nGen_max=conformance["nGen"]["max"])

    oracle = KernelOracle(WORKSPACE)
    report = Report()
    summaries = {}
    # held_blue_axis is the manual Blue Axis score; dyad_control must render before dyad_bend.
    names = [n for n in fx.FIXTURES if n != "held_blue_axis"]
    names.sort(key=lambda n: 0 if n == "dyad_control" else 1)
    if args.only:
        names = [n for n in names if n in args.only]
    for name in names:
        summaries[name] = analyze_fixture(name, report, oracle, args.mscore, args.fixtures, args.out, bounds)

    result = dict(ok=report.ok, mscore=args.mscore, fixtures=args.fixtures, checks=report.checks, summaries=summaries,
                  kernel_oracle={f"{k[0]},{k[1]}": v for k, v in oracle.cache.items()})
    json_path = os.path.join(args.out, "melo_synth_e2e_report.json")
    json.dump(result, open(json_path, "w"), indent=2)
    failed = [c for c in report.checks if not c["ok"]]
    print(f"\n{len(report.checks) - len(failed)}/{len(report.checks)} checks passed; report: {json_path}")
    return 0 if report.ok else 1


if __name__ == "__main__":
    sys.exit(main())
