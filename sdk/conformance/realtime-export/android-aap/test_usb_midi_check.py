# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Tests of the reader of what arrives over USB MIDI, on hand-written captures."""
import usb_midi_check as check


def test_a_packet_with_several_messages_and_running_status_is_read_message_by_message(tmp_path):
    capture = tmp_path / "capture.txt"
    capture.write_text("# source: USB MIDI Device\n"
                       "100 B0 65 00 64 06 06 0F\n"          # running status: three controller messages in one packet
                       "200 E1 00 40 91 3E 73\n"             # a bend, then a Note On, in one packet
                       "250 F8\n"                            # a timing clock byte is left out
                       "300 81 3E 00\n"
                       "400 F0 7E 7F 06 01 F7 C2 05\n")     # system exclusive, then a program change of one data byte
    assert check.parse_capture(capture) == [
        (100, [0xB0, 0x65, 0x00]), (100, [0xB0, 0x64, 0x06]), (100, [0xB0, 0x06, 0x0F]),
        (200, [0xE1, 0x00, 0x40]), (200, [0x91, 0x3E, 0x73]),
        (300, [0x81, 0x3E, 0x00]),
        (400, [0xF0, 0x7E, 0x7F, 0x06, 0x01, 0xF7]), (400, [0xC2, 0x05])]


def test_the_comparison_checks_the_last_setup_each_note_message_and_the_time_from_bend_to_note_on():
    document = {"events": [
        {"op": "setup", "packets": [{"bytes": [176, 101, 0], "after_note_on": False}, {"bytes": [176, 6, 15], "after_note_on": False}]},
        {"op": "note_start", "packets": [{"bytes": [225, 0, 64], "after_note_on": False}, {"bytes": [145, 62, 115], "after_note_on": False}]},
        {"op": "note_end", "packets": [{"bytes": [129, 62, 0], "after_note_on": False}]}]}
    captured = [(0, [176, 101, 0]), (1, [176, 6, 15]), (5_000, [176, 101, 0]), (5_001, [176, 6, 15]),
                (10_000, [225, 0, 64]), (12_000, [145, 62, 115]), (99_000, [129, 62, 1])]
    result = check.compare(captured, document)
    assert result["setups_seen_before_the_notes"] == 2 and result["last_setup_matches"]
    assert [row["match"] for row in result["rows"]] == [True, True, False]
    assert result["rows"][2]["expected"] == [129, 62, 0] and result["rows"][2]["captured"] == [129, 62, 1]
    assert result["bend_and_note_on_times"] == [{"note_on": [145, 62, 115], "bend_before_us": 2.0, "bend_after_us": None}]
    assert not result["all_note_messages_match"]


def test_the_probe_is_handed_the_captured_bytes_unchanged_at_their_arrival_times(tmp_path):
    captured = [(1_000_000_000, [0xB0, 0x65, 0x00]), (3_500_000_000, [0x90, 0x3E, 0x73])]
    timed = check.probe_messages(captured, tmp_path / "messages.txt")
    assert (tmp_path / "messages.txt").read_text() == "0.500000 B0 65 00\n3.000000 90 3E 73\n"
    assert timed == [(0.5, [0xB0, 0x65, 0x00]), (3.0, [0x90, 0x3E, 0x73])]


def test_each_setup_block_before_the_notes_is_found_whole_or_cut_with_the_gap_after_it():
    setup = [[0xB0, 0x65, 0x00], [0xB0, 0x64, 0x06], [0xB0, 0x06, 0x0F], [0xB1, 0x65, 0x00], [0xB1, 0x06, 0x30]]
    captured = [(0, setup[0]), (1, setup[1]), (2, setup[2]), (3, [0xB1])]  # cut: a lone status byte
    captured += [(5_000_000_003 + index, message) for index, message in enumerate(setup)]  # whole, 5 s later
    captured += [(9_000_000_000, [0x91, 0x3E, 0x73])]
    blocks = check.setup_blocks(captured, [setup])
    assert [block["whole"] for block in blocks] == [False, True]
    assert blocks[0]["messages"] == 4 and blocks[0]["bytes"] == 10 and blocks[0]["last"] == "B1"
    assert blocks[0]["gap_after_ms"] == 5000.0
    assert blocks[1]["gap_after_ms"] == round((9_000_000_000 - 5_000_000_007) / 1e6, 3)
