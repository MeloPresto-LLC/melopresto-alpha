# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Tests of the phone latency reader on synthetic recordings with known onsets and timestamps."""
import json
import struct

import numpy as np
import pytest

import phone_latency as pl

RATE = 48_000


def write_tap(stem, callbacks, notes, samples, facts=(1, 0, RATE, 384, 3072, 192, 1), hosted=()):
    """callbacks: (frames_written, frames, entry_ns, ts_pos, ts_ns); notes: (kind, note, captured, drained, frame, hosted);
    hosted: (first, popped, starved, queued, frame) of the hosted frames each callback played."""
    records = [(pl.KIND_STREAM, *facts)]
    for first, popped, starved, queued, frame in hosted:
        records.append((pl.KIND_HOSTED_FRAMES, first, popped, starved, queued, frame, 0, 0))
    for note in notes:
        records.append((note[0], note[1], note[2], note[3], note[4], note[5], 0, 0))
    for written, frames, entry, position, presented in callbacks:
        records.append((pl.KIND_CALLBACK, written, frames, entry, position, presented, entry + 100_000, 0))
    with open(f"{stem}.events", "wb") as out:
        for record in records:
            out.write(struct.pack("<8q", *record))
    np.asarray(samples, dtype="<f4").tofile(f"{stem}.f32")


def test_the_notes_the_stream_took_are_listed_by_whether_a_hosted_synthesizer_played(tmp_path):
    # MeloPresto Jammer makes no synthesizer's sound itself: a note taken while no hosted synthesizer was open has no
    # onset to read, and a note taken while one played has its onset read from the plug-in block that sounds it
    # (hosted_stream_onsets). Here only what the stream took is listed.
    block = 192
    callbacks = [(10_000 + index * block, block, 0, 10_000 + index * block - 960, 1_000_000_000 + index * 4_000_000) for index in range(40)]
    notes = [(pl.KIND_NOTE_ON, 60, 1_010_000_000, 1_013_000_000, 10_000 + 5 * block, 1),
             (pl.KIND_NOTE_OFF, 60, 1_050_000_000, 1_053_000_000, 10_000 + 15 * block, 1),
             (pl.KIND_NOTE_ON, 62, 1_110_000_000, 1_112_000_000, 10_000 + 30 * block, 0),
             (pl.KIND_NOTE_ON, 64, 1_210_000_000, 1_211_000_000, 99, 1)]  # taken in a callback the tap did not record
    write_tap(tmp_path / "run", callbacks, notes, np.zeros(40 * block, dtype=np.float32))
    tap = pl.read_tap(tmp_path / "run")
    assert tap["stream"]["sample_rate"] == RATE and tap["stream"]["burst_frames"] == 192
    hosted = pl.notes_taken(tap)
    assert [(row["note"], row["stamp_ns"]) for row in hosted] == [(60, 1_010_000_000), (64, 1_210_000_000)]
    assert hosted[0]["queue_ms"] == pytest.approx(3.0)
    assert "onset_frame" not in hosted[0] and "latency_ms" not in hosted[0]
    assert hosted[1]["onset_frame"] is None, "a note taken in a callback the tap did not record"
    silent = pl.notes_taken(tap, hosted=False)
    assert [row["note"] for row in silent] == [62]
    assert "latency_ms" not in silent[0] and "block_start_latency_ms" not in silent[0], "nothing sounds it: there is no onset"
    assert not hasattr(pl, "built_in_onsets")


def test_an_onset_over_a_ringing_note_is_found_by_its_rise(tmp_path):
    x = np.zeros(RATE, dtype=np.float32)
    x[:24_000] = 0.05 * np.sin(np.arange(24_000) * 0.1)
    x[24_000 + 40:] += 0.4
    assert pl.onset_after(x, 24_000, 4_800) == 24_040
    assert pl.onset_after(np.zeros(1000), 10, 500) is None


def write_capture(folder, stem, words_lines, ring_rows, facts, handover=None):
    (folder / f"{stem}.json").write_text(json.dumps(facts))
    (folder / f"{stem}.words").write_text("\n".join(words_lines) + "\n")
    np.zeros(0, dtype="<f4").tofile(folder / f"{stem}.f32")
    with open(folder / f"{stem}.ring", "wb") as out:
        for row in ring_rows:
            out.write(struct.pack("<4q", *row))
    if handover is not None:
        with open(folder / f"{stem}.handover", "wb") as out:
            for row in handover:
                out.write(struct.pack("<3q", *row))


def hosted_stream(tmp_path, notes, onsets, samples=None):
    """An output stream of callbacks of 192 frames that played the hosted frames 0, 192, 384, ... in order,
    the frame written first at 10_000; frame `written - 960` is presented at 1 s + callback * 4 ms."""
    block = 192
    callbacks, hosted = [], []
    samples = np.zeros(60 * block, dtype=np.float32) if samples is None else np.asarray(samples, dtype=np.float32)
    for index in range(60):
        written = 10_000 + index * block
        callbacks.append((written, block, 0, written - 960, 1_000_000_000 + index * 4_000_000))
        hosted.append((index * block, block, 0, 300, written))
    for sample in onsets:
        samples[sample:sample + 400] = 0.3
    write_tap(tmp_path / "tap", callbacks, notes, samples, hosted=hosted)
    return pl.read_tap(tmp_path / "tap")


def test_a_hosted_note_is_timed_from_its_block_in_the_ring_to_the_callback_that_played_that_frame(tmp_path):
    frames = 256
    # The note's Note On is handed over in block 10, which the hosted thread queued at ring frame 2000.
    write_capture(tmp_path, "001", ["0 40903C7F", "10 20903C7F", "14 20803C00"],
                  [(k, 2000 + (k - 10) * frames, 0, 0) for k in range(20)], {"sample_rate": RATE, "block_frames": frames})
    # The stream took the note in callback 5; ring frame 2000 is in callback 10 (frames 1920..2111), at 80.
    tap = hosted_stream(tmp_path, [(pl.KIND_NOTE_ON, 60, 1_010_000_000, 1_013_000_000, 10_000 + 5 * 192, 1),
                                   (pl.KIND_NOTE_OFF, 60, 1_050_000_000, 1_053_000_000, 10_000 + 15 * 192, 1)], onsets=[10 * 192 + 85])
    rows = pl.hosted_stream_onsets(pl.read_hosted(tmp_path / "001"), tap, span_ms=200)
    assert len(rows) == 1
    row = rows[0]
    frame = 10_000 + 10 * 192 + 80
    presented = 1_000_000_000 + 10 * 4_000_000 + (frame - (10_000 + 10 * 192 - 960)) * 1e9 / RATE
    assert row["stream_frame"] == frame
    assert row["block_start_latency_ms"] == pytest.approx((presented - 1_010_000_000) / 1e6, abs=1e-6)
    # The onset measure reads the output stream itself, from the first frame of the block that sounds the note.
    onset = 10_000 + 10 * 192 + 85
    heard = 1_000_000_000 + 10 * 4_000_000 + (onset - (10_000 + 10 * 192 - 960)) * 1e9 / RATE
    assert row["latency_ms"] == pytest.approx((heard - 1_010_000_000) / 1e6, abs=1e-6)
    assert row["ring_frames_ahead"] == 80
    assert row["onset_after_block_frames"] == 5


def test_a_hosted_onset_under_a_ringing_tail_is_read_from_the_block_that_sounds_the_note(tmp_path):
    # The note is taken in callback 5 (stream sample 960); the block that sounds it starts at sample 2000 (callback 10,
    # at 80). A ringing tail decays between them: loud in the 10 ms before the take, quiet in the 10 ms before the block.
    frames = 256
    write_capture(tmp_path, "001", ["10 20903C7F"], [(k, 2000 + (k - 10) * frames, 0, 0) for k in range(20)],
                  {"sample_rate": RATE, "block_frames": frames})
    n = np.arange(60 * 192)
    samples = 0.525 * np.exp(-n / 646.0) * np.sin(0.1 * n)
    # The new note begins at sample 2000 at 0.15 and grows to 0.6 after 240 samples.
    samples[2000:2240] += 0.15
    samples[2240:2640] += 0.6
    assert 0.4 < 2 * np.abs(samples[480:960]).max() < 0.6 and 2 * np.abs(samples[1520:2000]).max() < 0.125
    tap = hosted_stream(tmp_path, [(pl.KIND_NOTE_ON, 60, 1_010_000_000, 1_013_000_000, 10_000 + 5 * 192, 1)], onsets=[], samples=samples)
    row = pl.hosted_stream_onsets(pl.read_hosted(tmp_path / "001"), tap, span_ms=200)[0]
    # The baseline of the 10 ms before the block finds the onset at the block's first sample; the baseline of the
    # 10 ms before the take (one callback and the ring's frames early) would put it at sample 2240, 5 ms late.
    onset = 10_000 + 2000
    heard = 1_000_000_000 + 10 * 4_000_000 + (onset - (10_000 + 10 * 192 - 960)) * 1e9 / RATE
    assert row["onset_frame"] == onset
    assert row["latency_ms"] == pytest.approx((heard - 1_010_000_000) / 1e6, abs=1e-6)
    assert row["onset_after_block_frames"] == 0


def test_a_note_whose_block_the_stream_never_played_has_no_time_and_starved_frames_are_summed(tmp_path):
    frames = 256
    write_capture(tmp_path, "001", ["50 20903C7F"], [(k, -1 if k == 50 else k * frames, 0, 0) for k in range(60)],
                  {"sample_rate": RATE, "block_frames": frames})
    tap = hosted_stream(tmp_path, [(pl.KIND_NOTE_ON, 60, 1_010_000_000, 1_013_000_000, 10_000, 1)], onsets=[])
    rows = pl.hosted_stream_onsets(pl.read_hosted(tmp_path / "001"), tap, span_ms=100)
    assert rows[0].get("block_start_latency_ms") is None
    assert pl.hosted_starved(tap) == {"callbacks_short": 0, "frames_short": 0}


def test_hosted_counts_a_note_on_with_no_word_as_lost(tmp_path):
    write_capture(tmp_path, "001", ["3 20903C7F"], [(k, k * 256, 0, 0) for k in range(10)], {"sample_rate": RATE, "block_frames": 256})
    write_tap(tmp_path / "tap", [], [(pl.KIND_NOTE_ON, 1, 5, 5, 0, 1), (pl.KIND_NOTE_ON, 2, 6, 6, 0, 1)], [])
    counts = pl.lost_and_stuck_hosted(pl.read_hosted(tmp_path / "001"), pl.read_tap(tmp_path / "tap"))
    assert counts["lost"] == 1 and counts["unreleased"] == 1


def test_hosted_words_are_taken_only_from_the_run_of_the_tap(tmp_path):
    # A note before the run (block 5, handed over at 1 s) and the run's note (block 30, at 5 s).
    write_capture(tmp_path, "001", ["5 20903C7F", "8 20803C00", "30 20903E7F"], [(k, k * 256, 0, 0) for k in range(40)],
                  {"sample_rate": RATE, "block_frames": 256},
                  handover=[(5, 1_000_000_000, 1), (8, 1_050_000_000, 1), (30, 5_000_000_000, 1)])
    write_tap(tmp_path / "tap", [], [(pl.KIND_NOTE_ON, 62, 4_990_000_000, 4_995_000_000, 0, 1)], [])
    instance, tap = pl.read_hosted(tmp_path / "001"), pl.read_tap(tmp_path / "tap")
    assert [key for _, key, _, _ in pl.hosted_note_words(instance, tap)] == [0x3E]
    assert pl.lost_and_stuck_hosted(instance, tap)["note_on_words"] == 1


def test_a_callback_short_of_hosted_frames_is_counted(tmp_path):
    write_tap(tmp_path / "tap", [], [], [], hosted=[(0, 192, 0, 100, 0), (192, 50, 142, 0, 192), (242, 192, 0, 80, 384)])
    assert pl.hosted_starved(pl.read_tap(tmp_path / "tap")) == {"callbacks_short": 1, "frames_short": 142}


MEASURED_ON = "SM-F966B"


def test_the_latency_rule_is_an_absolute_bound_on_the_device_it_was_measured_on():
    bound = pl.PATH_BOUND
    assert (bound["reference_p95_ms"], bound["go_ms"], bound["report_ms"]) == (17.11, 27.11, 37.11)
    assert bound["device_model"] == MEASURED_ON
    assert pl.gate(27.11, lost=0, stuck=0, device_model=MEASURED_ON) == "go"
    assert pl.gate(15.0, lost=0, stuck=0, device_model=MEASURED_ON) == "go"
    assert pl.gate(27.12, lost=0, stuck=0, device_model=MEASURED_ON) == "report to the owner"
    assert pl.gate(37.11, lost=0, stuck=0, device_model=MEASURED_ON) == "report to the owner"
    assert pl.gate(37.12, lost=0, stuck=0, device_model=MEASURED_ON) == "no-go"
    assert pl.gate(1.0, lost=1, stuck=0, device_model=MEASURED_ON) == "no-go"
    assert pl.gate(1.0, lost=0, stuck=2, device_model=MEASURED_ON) == "no-go"


def test_on_another_device_the_time_is_reported_and_not_judged():
    not_judged = "not judged: the bound holds for Samsung Galaxy Z Fold 7 (model SM-F966B)"
    for model in ("sdk_gphone64_arm64", "Pixel 9", "", None):
        assert pl.gate(20.0, lost=0, stuck=0, device_model=model) == not_judged
        assert pl.gate(200.0, lost=0, stuck=0, device_model=model) == not_judged
        # A lost or stuck note is a fault on any device.
        assert pl.gate(20.0, lost=1, stuck=0, device_model=model) == "no-go"
        assert pl.gate(20.0, lost=0, stuck=1, device_model=model) == "no-go"


def test_the_bound_is_the_recorded_figure_and_the_plans_two_steps_and_names_no_serial():
    from pathlib import Path
    bound = pl.PATH_BOUND
    recorded = json.loads((Path(__file__).parent / "results" / "phone-support.json").read_text())
    assert bound["source_file"] == "results/phone-support.json"
    field = recorded
    for key in bound["source_field"].split("."):
        field = field[key]
    assert field == bound["reference_p95_ms"] == 17.11
    assert recorded["measured_on"] == bound["measured_on"] == "2026-11-24"
    assert bound["device_model"] in recorded["device"] and "Samsung Galaxy Z Fold 7" in recorded["device"]
    assert bound["go_ms"] == pytest.approx(bound["reference_p95_ms"] + 10.0) and bound["report_ms"] == pytest.approx(bound["reference_p95_ms"] + 20.0)
    # The device is named by its model, never by a serial number.
    assert bound["device"] == "Samsung Galaxy Z Fold 7 (model SM-F966B)"
    assert not any("PHONE" in str(value) or "serial" in str(value).lower() for value in bound.values())


def _entry(p95, lost=0, unreleased=0, onset_p95=40.0):
    counts = {"lost": lost, "unreleased": unreleased}
    measures = {"block_start_latency_ms": {"p95": p95}, "latency_ms": {"p95": onset_p95}}
    return {"runs": {run: {"counts": counts, **measures} for run in ("fast1", "fast2", "fast3", "long")},
            "three_fast_runs_pooled": measures}


def test_a_case_is_judged_on_the_path_measure_alone_against_the_bound():
    import run_phone_latency
    judged = run_phone_latency.judge(_entry(24.85), MEASURED_ON)
    assert judged["rule"] == pl.PATH_BOUND
    assert judged["device_model"] == MEASURED_ON
    assert judged["three_fast_runs_pooled"] == {"path_p95_ms": 24.85, "over_the_reference_ms": pytest.approx(7.74), "verdict": "go"}
    assert judged["runs"]["long"]["verdict"] == "go"
    # The onset measure includes the sound's own attack; it is reported in the summary and never judged.
    assert all(set(verdict) == {"path_p95_ms", "over_the_reference_ms", "verdict"} for verdict in judged["runs"].values())
    assert judged["rule"]["measure"] == "block_start_latency_ms at the 95th percentile"
    assert run_phone_latency.judge(_entry(30.0), MEASURED_ON)["three_fast_runs_pooled"]["verdict"] == "report to the owner"
    assert run_phone_latency.judge(_entry(24.0, lost=1), MEASURED_ON)["three_fast_runs_pooled"]["verdict"] == "no-go"
    assert run_phone_latency.judge(_entry(24.0, unreleased=1), MEASURED_ON)["runs"]["fast2"]["verdict"] == "no-go"
    other = run_phone_latency.judge(_entry(24.0), "sdk_gphone64_arm64")
    assert other["three_fast_runs_pooled"]["verdict"].startswith("not judged: the bound holds for ")
    assert other["three_fast_runs_pooled"]["path_p95_ms"] == 24.0, "the figure is still reported"
    # A case in which no note was played has no path measure and is not judged at all.
    assert run_phone_latency.judge({"runs": {}, "three_fast_runs_pooled": {"block_start_latency_ms": {}, "latency_ms": {}}}, MEASURED_ON)["three_fast_runs_pooled"] is None


def _untimed(**counts):
    """A case of which no note was timed: no row has the path measure, so there is no 95th percentile."""
    measures = {"block_start_latency_ms": {}, "latency_ms": {}}
    return {"runs": {run: {"counts": dict(counts), **measures} for run in ("fast1", "fast2", "fast3", "long")},
            "three_fast_runs_pooled": measures}


NO_GO_UNTIMED = {"path_p95_ms": None, "over_the_reference_ms": None, "verdict": "no-go"}


@pytest.mark.parametrize("model", [MEASURED_ON, "sdk_gphone64_arm64", None])
def test_a_case_in_which_every_note_was_lost_is_no_go_on_any_device(model):
    import run_phone_latency
    # The synthesizer sounded nothing: 200 notes played in each run, all lost, so no note has a time.
    judged = run_phone_latency.judge(_untimed(lost=200, unreleased=0, note_ons_played=200), model)
    assert judged["three_fast_runs_pooled"] == NO_GO_UNTIMED
    assert all(verdict == NO_GO_UNTIMED for verdict in judged["runs"].values()) and set(judged["runs"]) == {"fast1", "fast2", "fast3", "long"}


@pytest.mark.parametrize("model", [MEASURED_ON, "sdk_gphone64_arm64", None])
def test_a_stuck_note_with_no_note_timed_is_no_go_on_any_device(model):
    import run_phone_latency
    judged = run_phone_latency.judge(_untimed(lost=0, unreleased=1, note_ons_played=1), model)
    assert judged["three_fast_runs_pooled"] == NO_GO_UNTIMED and judged["runs"]["long"] == NO_GO_UNTIMED


def test_one_run_that_lost_every_note_is_no_go_while_the_others_keep_their_own_verdicts():
    import run_phone_latency
    entry = _entry(24.0)
    entry["runs"]["fast2"] = {"counts": {"lost": 200, "unreleased": 0, "note_ons_played": 200}, "block_start_latency_ms": {}, "latency_ms": {}}
    judged = run_phone_latency.judge(entry, MEASURED_ON)
    assert judged["runs"]["fast2"] == NO_GO_UNTIMED
    assert judged["runs"]["fast1"]["verdict"] == "go"
    assert judged["three_fast_runs_pooled"]["verdict"] == "no-go" and judged["three_fast_runs_pooled"]["path_p95_ms"] == 24.0


def test_notes_the_stream_took_while_no_synthesizer_was_open_sounded_nowhere_and_are_lost():
    import run_phone_latency
    # The chosen synthesizer had stopped: the stream took the notes and no synthesizer was open to sound them.
    counts = {"lost": 0, "unreleased": 0, "note_ons_taken": 0, "note_ons_taken_with_no_synthesizer": 200, "note_ons_played": 200}
    assert run_phone_latency.judge(_untimed(**counts), "sdk_gphone64_arm64")["three_fast_runs_pooled"] == NO_GO_UNTIMED
    timed = _entry(24.0)
    timed["runs"]["fast3"]["counts"] = {"lost": 0, "unreleased": 0, "note_ons_taken_with_no_synthesizer": 3}
    assert run_phone_latency.judge(timed, MEASURED_ON)["runs"]["fast3"]["verdict"] == "no-go"


def test_notes_played_of_which_none_was_timed_are_no_go_even_when_none_is_counted_lost():
    import run_phone_latency
    # Every note reached the synthesizer as a word and none was found in a block of its sound: nothing shows that it sounded.
    counts = {"lost": 0, "unreleased": 0, "note_ons_taken": 200, "note_on_words": 200, "note_ons_played": 200}
    assert run_phone_latency.judge(_untimed(**counts), MEASURED_ON)["three_fast_runs_pooled"] == NO_GO_UNTIMED
    # A touch run in which nothing was touched: no note at all, so nothing to judge.
    nothing = {"lost": 0, "unreleased": 0, "note_ons_taken": 0, "note_ons_played": 0, "note_ons_not_taken": None}
    assert run_phone_latency.judge(_untimed(**nothing), MEASURED_ON)["three_fast_runs_pooled"] is None
    assert run_phone_latency.verdict_line(None) == "no note played" and run_phone_latency.verdict_line(NO_GO_UNTIMED) == "no-go"


def test_the_cases_are_hosted_synthesizers_alone_and_melopresto_synth_is_one():
    import run_phone_latency
    assert "built_in" not in run_phone_latency.CASES
    assert run_phone_latency.CASES["melopresto_synth"] == "MeloPresto Synth"
    assert not any("built" in label.lower() for label in run_phone_latency.CASES.values())


def test_the_device_model_of_a_case_is_read_from_its_measurement_log(tmp_path):
    import run_phone_latency
    assert run_phone_latency.device_model(tmp_path) is None
    (tmp_path / "measure_lat_dexed_100.json").write_text(json.dumps({"case": "dexed", "device_model": "Pixel 9"}))
    (tmp_path / "measure_lat_dexed_200.json").write_text(json.dumps({"case": "dexed", "device_model": MEASURED_ON}))
    assert run_phone_latency.device_model(tmp_path) == MEASURED_ON, "the latest measurement's"


def test_note_button_names_are_matched_as_the_screen_writes_them():
    import run_part3_jammer
    import run_phone_latency
    for module in (run_part3_jammer, run_phone_latency):
        assert module.screen_name("Re0") == "Re₀"
        assert module.screen_name("Do-1") == "Do₋₁"
        assert module.screen_name("Do1") == "Do₁"


def test_phone_latency_leaves_an_unselected_midi_destination_alone(monkeypatch):
    import run_phone_latency
    taps = []
    monkeypatch.setattr(run_phone_latency, "screen_nodes", lambda: [("No MIDI destination is chosen.", 500, 700)])
    monkeypatch.setattr(run_phone_latency, "shell", lambda command: taps.append(command))
    run_phone_latency.ensure_no_midi_destination()
    assert taps == []


def test_phone_latency_selects_none_when_a_midi_destination_is_set(monkeypatch):
    import run_phone_latency
    taps = []
    monkeypatch.setattr(run_phone_latency, "screen_nodes", lambda: [("MIDI destination", 100, 200), ("Dexed", 300, 400)])
    monkeypatch.setattr(run_phone_latency, "wait_text", lambda text: (text, 100, 200) if text == "MIDI destination" else (text, 300, 400))
    monkeypatch.setattr(run_phone_latency, "shell", lambda command: taps.append(command))
    run_phone_latency.ensure_no_midi_destination()
    assert taps == ["input tap 100 200", "input tap 300 400"]


def test_phone_latency_opens_the_synthesizer_chooser_before_selecting(monkeypatch):
    import run_phone_latency
    taps = []
    locations = {"Synthesizer": (100, 200), "MeloPresto Synth, version": (300, 400), "MeloPresto Synth plays.": (500, 600)}
    monkeypatch.setattr(run_phone_latency, "wait_text", lambda text: (text, *locations[text]))
    monkeypatch.setattr(run_phone_latency, "shell", lambda command: taps.append(command))
    assert run_phone_latency.choose("MeloPresto Synth") == "MeloPresto Synth plays."
    assert taps == ["input tap 100 200", "input tap 300 400"]


def test_phone_latency_touch_run_verifies_back_keeps_play_mode(monkeypatch):
    import run_phone_latency
    awaited = []
    inputs = []
    monkeypatch.setattr(run_phone_latency, "wait_text", lambda text: (awaited.append(text), 100, 200))
    monkeypatch.setattr(run_phone_latency, "screen_nodes", lambda: [("Re₀ note center", 300, 400), ("La₀ note center", 500, 600)])
    monkeypatch.setattr(run_phone_latency, "shell", lambda command: inputs.append(command))
    monkeypatch.setattr(run_phone_latency.time, "sleep", lambda _: None)
    run_phone_latency.touches({"count": 2, "period_ms": 1500, "hold_ms": 150})
    assert inputs[-1] == "input keyevent BACK"
    assert awaited == ["Free Play", "MeloPresto button field"]


class _Forwarded:
    def __init__(self, stdout):
        self.stdout = stdout


def test_each_driver_forwards_the_bridge_on_a_port_adb_chooses_so_two_drivers_never_share_one(monkeypatch):
    """Two drivers on one Mac, one for a phone and one for an emulator, each forwarding the same fixed port, sent one
    device's notes to the other device's MeloPresto Jammer. Each now asks adb for a free port (tcp:0) and uses it."""
    import run_part3_jammer
    import run_phone_latency
    for module in (run_part3_jammer, run_phone_latency):
        calls = []

        def fake_adb(*arguments, **keywords):
            calls.append(arguments)
            return _Forwarded(b"40123\n")

        # The driver removes its forward when it ends, through an exit hook. A test must leave no such hook:
        # when the tests end, the hook would call the real adb on whichever emulator is running.
        hooks = []
        monkeypatch.setattr(module.atexit, "register", lambda function, *arguments: hooks.append((function, arguments)))
        monkeypatch.setattr(module, "HOST_PORT", None)
        monkeypatch.setattr(module, "adb", fake_adb)
        assert module.forward_bridge() == 40123
        assert calls == [("forward", "tcp:0", "tcp:8787")]
        assert module.HOST_PORT == 40123, "the bridge is reached on the port adb chose"
        assert hooks == [(module._remove_forward, (40123,))], "and the forward is removed when the driver ends"
        # The hook removes that forward and no other, and a device that has gone stops nothing.
        hooks[0][0](*hooks[0][1])
        assert calls[-1] == ("forward", "--remove", "tcp:40123")


def test_a_note_played_into_a_stream_that_was_exactly_silent_is_told_apart_from_a_missed_onset(tmp_path):
    # Another app took the audio focus (an alarm): the hosted synthesizer is muted and the stream plays exact zeros.
    frames = 256
    # Two notes: one handed over in block 10 (ring frame 2000, stream sample 2000), one in block 30 (ring frame 7120).
    write_capture(tmp_path, "001", ["10 20903C7F", "12 20803C00", "30 20903E7F"], [(k, 2000 + (k - 10) * frames, 0, 0) for k in range(40)],
                  {"sample_rate": RATE, "block_frames": frames})
    samples = np.zeros(60 * 192, dtype=np.float32)
    samples[7000:] = 1.0e-5  # a quiet tail below the floor: a miss of the detector, not a silent stream
    tap = hosted_stream(tmp_path, [(pl.KIND_NOTE_ON, 60, 1_010_000_000, 1_013_000_000, 10_000 + 5 * 192, 1),
                                   (pl.KIND_NOTE_ON, 62, 1_110_000_000, 1_113_000_000, 10_000 + 30 * 192, 1)], onsets=[], samples=samples)
    rows = pl.hosted_stream_onsets(pl.read_hosted(tmp_path / "001"), tap, span_ms=40)
    assert [row.get("latency_ms") for row in rows] == [None, None]
    assert [row.get("stream_silent") for row in rows] == [True, False]
    assert all(row.get("block_start_latency_ms") is not None for row in rows), "the path measure needs no onset"


def test_hosted_note_words_are_read_as_whole_packets_and_midi2_notes_count():
    # A SysEx8 packet (MeloPresto Support's note start) whose payload words begin with the
    # nibble of a MIDI 1.0 channel-voice message, then a MIDI 2.0 Note On and its Note Off.
    sysex8 = [0x5016_007D, 0x2091_4564, 0x2081_4500, 0x0000_0000]
    midi2_on = [0x4090_3E01, 0xE6E6_0001]
    midi2_off = [0x4080_3E01, 0x0000_0001]
    instance = {"handover": np.zeros((0, 3), dtype=np.int64),
                "handed": [(10, sysex8 + midi2_on), (20, midi2_off)]}
    found = pl.hosted_note_words(instance)
    # No note is read inside the SysEx8 packet; the MIDI 2.0 Note On and Note Off are.
    assert found == [(10, 0x3E, 0, True), (20, 0x3E, 0, False)]


def test_the_host_tests_leave_no_exit_hook_that_would_call_adb():
    """No test may leave a hook that runs when the tests end and calls the real adb: with one emulator running it
    would send that emulator a command. The drivers register such hooks only in `forward_bridge`, which the test
    above runs with the registration replaced."""
    import atexit

    import run_part3_jammer
    import run_phone_latency
    for module in (run_part3_jammer, run_phone_latency):
        assert module.atexit is atexit
        assert module.HOST_PORT is None, f"{module.__name__} was left holding a forwarded port by a test"
        source = open(module.__file__).read()
        assert source.count("atexit.register(") == 1 and "atexit.register(_remove_forward, HOST_PORT)" in source, "a new exit hook needs the same care in the tests"

