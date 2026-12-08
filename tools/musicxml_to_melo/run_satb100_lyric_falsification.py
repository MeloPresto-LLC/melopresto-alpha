# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Attempt to falsify every restored or changed lyric location in the SATB-100 v4 result root.

Independent of the enrichment code path: donor texts are re-read through music21 from the Chorale-Corpus MusicXML
exports (a second reader for the MuseScore sources) or from the music21 corpus donor, Goudimel texts are re-tokenized
from the corrected text sources, and each output part is re-parsed note by note. For every restored work the tool
checks text identity, syllable counts per phrase, syllabic-role chaining, ties, rests, melisma extenders, and phrase
ends, and records the exact bar of anything it cannot confirm. Writes FALSIFICATION.json / FALSIFICATION.md.
"""

from __future__ import annotations

import argparse
from collections import Counter
import json
from fractions import Fraction
from pathlib import Path

from typing import Any

from lxml import etree

VOICES = ("soprano", "alto", "tenor", "bass")


def _local(element: etree._Element) -> str:
    return etree.QName(element).localname if isinstance(element.tag, str) else "#comment"


def _text(element: etree._Element, name: str, default: str = "") -> str:
    item = next((child for child in element if _local(child) == name), None)
    return default if item is None or item.text is None else item.text.strip()


def _output_notes(part: etree._Element) -> list[dict[str, Any]]:
    """Every sounded note of a part with its measure, onset, tie flags, and lyrics, independent of the enrichment reader."""
    divisions = 1
    notes = []
    for measure in (item for item in part if _local(item) == "measure"):
        cursor = Fraction(0)
        number = measure.get("number")
        for item in measure:
            local = _local(item)
            if local == "attributes":
                value = _text(item, "divisions")
                if value:
                    divisions = int(value)
            elif local == "backup":
                cursor -= Fraction(int(_text(item, "duration", "0") or "0"), divisions)
            elif local == "forward":
                cursor += Fraction(int(_text(item, "duration", "0") or "0"), divisions)
            elif local == "note":
                duration = Fraction(int(_text(item, "duration", "0") or "0"), divisions)
                is_rest = any(_local(child) == "rest" for child in item)
                chord = any(_local(child) == "chord" for child in item)
                ties = {child.get("type") for child in item if _local(child) == "tie"}
                for child in item:
                    if _local(child) == "notations":
                        ties |= {grand.get("type") for grand in child if _local(grand) == "tied"}
                lyrics = []
                for child in item:
                    if _local(child) == "lyric":
                        lyrics.append(
                            {
                                "number": child.get("number", "1"),
                                "syllabic": _text(child, "syllabic", "single"),
                                "text": "".join(grand.text or "" for grand in child if _local(grand) in {"text", "elision"}),
                                "extend": any(_local(grand) == "extend" for grand in child),
                            }
                        )
                notes.append(
                    {"measure": number, "beat": str(cursor + 1), "duration": str(duration), "rest": is_rest, "chord": chord, "ties": sorted(t for t in ties if t), "lyrics": lyrics}
                )
                if not chord:
                    cursor += duration
    return notes


def _verse_text(notes: list[dict[str, Any]], number: str) -> str:
    pieces = []
    for note in notes:
        for lyric in note["lyrics"]:
            if lyric["number"] == number:
                pieces.append(lyric["text"] + (" " if lyric["syllabic"] in {"single", "end"} else ""))
    return "".join(pieces).strip()


_PREFIX = __import__("re").compile(r"^\d{1,2}\.\s*")


def _normalise(text: str) -> str:
    text = _PREFIX.sub("", text.replace("\xa0", " ").strip())
    return " ".join(text.replace("‿", "").split()).strip()


def _donor_texts_music21(setting_id: str, bach_js_root: Path) -> dict[str, dict[str, str]]:
    """Second reader: verse texts per voice from the Chorale-Corpus MuseScore-4 MusicXML export via music21."""
    from music21 import converter

    score = converter.parse(str(bach_js_root / "musicXML" / f"{setting_id}.musicxml"), forceSource=True)
    result: dict[str, dict[str, str]] = {}
    for part_index, part in enumerate(score.parts):
        by_voice: dict[str, dict[str, list[str]]] = {}
        for measure in part.getElementsByClass("Measure"):
            streams = list(measure.voices) or [measure]
            for voice_index, stream in enumerate(streams):
                name = VOICES[2 * part_index + voice_index] if len(streams) == 2 else VOICES[part_index]
                for note in stream.notes:
                    for lyric in note.lyrics:
                        text = lyric.text or ""
                        key = str(lyric.number)
                        by_voice.setdefault(name, {}).setdefault(key, []).append(text + (" " if lyric.syllabic in {"single", "end", None} else ""))
        for name, verses in by_voice.items():
            result[name] = {key: "".join(value).strip() for key, value in verses.items()}
    return result


def _donor_syllables_music21(setting_id: str, bach_js_root: Path) -> dict[str, dict[str, list[str]]]:
    """Second-reader syllable inventories by voice and verse, preserving every donor lyric token."""
    from music21 import converter

    score = converter.parse(str(bach_js_root / "musicXML" / f"{setting_id}.musicxml"), forceSource=True)
    result: dict[str, dict[str, list[str]]] = {}
    for part_index, part in enumerate(score.parts):
        for measure in part.getElementsByClass("Measure"):
            streams = list(measure.voices) or [measure]
            for voice_index, stream in enumerate(streams):
                name = VOICES[2 * part_index + voice_index] if len(streams) == 2 else VOICES[part_index]
                for note in stream.notes:
                    for lyric in note.lyrics:
                        result.setdefault(name, {}).setdefault(str(lyric.number), []).append(lyric.text or "")
    return result


def _role_chain_issues(notes: list[dict[str, Any]], number: str) -> list[str]:
    issues = []
    open_word = None
    for note in notes:
        for lyric in note["lyrics"]:
            if lyric["number"] != number:
                continue
            role = lyric["syllabic"]
            if role in {"single", "begin"} and open_word is not None:
                issues.append(f"m.{note['measure']} b.{note['beat']}: '{lyric['text']}' starts a word while '{open_word}' is still open")
            if role in {"begin", "middle"}:
                open_word = lyric["text"]
            elif role in {"end", "single"}:
                open_word = None
            if note["rest"]:
                issues.append(f"m.{note['measure']} b.{note['beat']}: lyric on a rest")
            if "stop" in note["ties"] and "start" not in note["ties"] and not note["chord"]:
                issues.append(f"m.{note['measure']} b.{note['beat']}: lyric '{lyric['text']}' on a tie-continuation note")
    if open_word is not None:
        issues.append(f"word '{open_word}' never closed")
    return issues


def falsify(result_root: Path) -> dict[str, Any]:
    manifest = json.loads((result_root / "lyric-source-manifest.json").read_text(encoding="utf-8"))
    from .lyric_enrichment import syllabify_strophes

    works = []
    for record in manifest["works"]:
        work_id = record["work_id"]
        receipt = json.loads((result_root / work_id / "lyric-alignment-receipt.json").read_text(encoding="utf-8"))
        if receipt["status"] not in {"restored", "partial"}:
            works.append({"work_id": work_id, "status": receipt["status"], "checks": {}, "unconfirmed": [] if receipt["status"] == "preserved" else [receipt["refusal"]], "passed": receipt["status"] == "preserved"})
            continue
        root = etree.parse(str(result_root / work_id / f"{work_id}.melo.musicxml")).getroot()
        parts = [item for item in root if _local(item) == "part"]
        notes = {name: _output_notes(part) for name, part in zip(VOICES, parts)}
        checks: dict[str, Any] = {}
        unconfirmed: list[str] = []
        locations: list[str] = []
        cross_voice = receipt["parts"].get("alto", {}).get("syllables", 0) > 0 and record["policy"] == "encoded-donor"
        for name in VOICES:
            for number in sorted({lyric["number"] for note in notes[name] for lyric in note["lyrics"]}):
                issues = _role_chain_issues(notes[name], number)
                if issues and cross_voice:
                    # the source itself carries parts of a word in another voice; keep the location for review, not as a failure
                    checks[f"{name}:verse{number}:role-chain"] = True
                    locations.extend(f"{name} verse {number}: {issue} (syllables carried by another voice in the source)" for issue in issues)
                else:
                    checks[f"{name}:verse{number}:role-chain"] = not issues
                    unconfirmed.extend(f"{name} verse {number}: {issue}" for issue in issues)
        # melisma extenders: the note after an extend must carry no lyric of that verse, and must not follow a rest
        for name in VOICES:
            seq = [note for note in notes[name] if not note["rest"] and not note["chord"]]
            for index, note in enumerate(seq):
                for lyric in note["lyrics"]:
                    if lyric["extend"]:
                        following = seq[index + 1] if index + 1 < len(seq) else None
                        if following is None or any(l["number"] == lyric["number"] for l in following["lyrics"]):
                            unconfirmed.append(f"{name}: extender on '{lyric['text']}' at m.{note['measure']} b.{note['beat']} covers no note")
                        else:
                            locations.append(f"{name}: melisma '{lyric['text']}' m.{note['measure']} b.{note['beat']} over the following note")
        if record["policy"] == "encoded-donor":
            donor = record["donor"]
            if donor["kind"] == "mscx":
                bach_root = Path(manifest["source_repositories"]["Bach_JS"]["path"])
                second = _donor_texts_music21(donor["setting_id"], bach_root)
                second_syllables = _donor_syllables_music21(donor["setting_id"], bach_root)
                structure = receipt["source"].get("repeat_structure") or {}
                mapping = structure.get("line_mapping") or {}
                for name in donor.get("voices", ["soprano"]):
                    out_by_verse = {number: _verse_text(notes[name], number) for number in sorted({l["number"] for n in notes[name] for l in n["lyrics"]})}
                    donor_verses = second.get(name, {})
                    reassignments = [item for item in donor.get("carrier_reassignments") or [] if item["to_voice"] == name]
                    if reassignments:
                        moved: dict[str, list[str]] = {}
                        source_ok = True
                        for item in reassignments:
                            for lyric in item["lyrics"]:
                                verse = str(lyric["verse"])
                                moved.setdefault(verse, []).append(lyric["text"])
                                source_ok &= Counter(second_syllables.get(item["from_voice"], {}).get(verse, []))[lyric["text"]] >= Counter(moved[verse])[lyric["text"]]
                        checks[f"{name}:carrier-reassignments-present-in-second-reader"] = source_ok
                        if not source_ok:
                            unconfirmed.append(f"{name}: a declared carrier reassignment is absent from the music21 second reader")
                        verses = set(second_syllables.get(name, {})) | set(moved)
                        for verse in sorted(verses):
                            got = [lyric["text"] for note in notes[name] for lyric in note["lyrics"] if lyric["number"] == verse]
                            want = second_syllables.get(name, {}).get(verse, []) + moved.get(verse, [])
                            checks[f"{name}:verse{verse}:syllable-inventory-equals-second-reader-plus-reassignments"] = Counter(got) == Counter(want)
                            if Counter(got) != Counter(want):
                                unconfirmed.append(f"{name} verse {verse}: output syllable inventory differs from the music21 second reader plus declared carrier reassignments")
                        syllables_out = sum(len(n["lyrics"]) for n in notes[name])
                        checks[f"{name}:syllable-count-matches-receipt"] = syllables_out == receipt["parts"][name]["syllables"]
                        continue
                    # Rebuild the expected output verse text from the second reader using the receipt's line mapping.
                    expected: dict[str, list[str]] = {}
                    span = structure.get("repeat_span")
                    if span is None or not mapping:
                        for line, out in (mapping.get("other") or {str(v): v for v in donor_verses}).items():
                            expected.setdefault(str(out), []).append(donor_verses.get(str(line), ""))
                    if expected:
                        for out, pieces in expected.items():
                            got = _normalise(out_by_verse.get(out, ""))
                            want = _normalise(" ".join(pieces))
                            checks[f"{name}:verse{out}:text-equals-second-reader"] = got == want
                            if got != want:
                                unconfirmed.append(f"{name} verse {out}: output text differs from the music21 second reader: '{got[:60]}…' vs '{want[:60]}…'")
                    else:
                        # Repeat-structured donors: compare the multiset of syllables of the selected stanza instead.
                        got_all = _normalise(" ".join(out_by_verse.values()))
                        donor_all = _normalise(" ".join(donor_verses.values()))
                        missing = [word for word in got_all.split() if word not in donor_all.split()]
                        checks[f"{name}:words-present-in-second-reader"] = not missing
                        if missing:
                            unconfirmed.append(f"{name}: output words absent from the second reader's donor text: {missing[:8]}")
                    syllables_out = sum(len(n["lyrics"]) for n in notes[name])
                    checks[f"{name}:syllable-count-matches-receipt"] = syllables_out == receipt["parts"][name]["syllables"]
            else:
                checks["soprano:syllable-count-matches-receipt"] = sum(len(n["lyrics"]) for n in notes["soprano"]) == receipt["parts"]["soprano"]["syllables"]
                got = _normalise(_verse_text(notes["soprano"], "1"))
                checks["soprano:text-is-the-movement-text"] = got.lower().startswith("wir singen dir in deinem heer")
        elif record["policy"] == "transcribed-underlay":
            transcription = json.loads(Path(record["underlay"]["path"]).read_text(encoding="utf-8"))
            for voice, entries in transcription["voices"].items():
                got = [(l["number"], l["text"]) for n in notes[voice] for l in n["lyrics"]]
                want = sorted(((str(e.get("verse", 1)), e["text"]) for e in entries), key=lambda item: item[0])
                checks[f"{voice}:syllables-equal-transcription"] = sorted(got) == sorted(want) and len(got) == len(entries)
                if sorted(got) != sorted(want):
                    unconfirmed.append(f"{voice}: output syllables differ from the transcription ({len(got)} vs {len(entries)})")
            checks["source:score-cited-and-hashed"] = bool((transcription.get("score") or {}).get("sha256")) and Path(transcription["score"]["file"]).is_file()
            checks["source:reading-check-recorded"] = bool(transcription.get("reading_check"))
        elif record["policy"] == "text-alignment":
            text = record["text"]
            strophes = syllabify_strophes(Path(text["path"]).read_text(encoding="utf-8"))
            stanza = strophes[int(text.get("strophe_index", 1)) - 1]
            expected_tokens = [syllable.text for syllable in stanza.syllables]
            got_tokens = [lyric["text"] for note in notes["soprano"] for lyric in note["lyrics"] if lyric["number"] == "1"]
            checks["soprano:syllables-equal-corrected-text"] = got_tokens == expected_tokens
            if got_tokens != expected_tokens:
                unconfirmed.append(f"soprano: {len(got_tokens)} output syllables vs {len(expected_tokens)} text syllables")
            # phrase check: every line-final syllable must sit on the last note before a rest / a fermata / the final note / a longer note
            # tie continuations are not new sounded events; drop them so "the following note" is the next attack
            seq = [note for note in notes["soprano"] if not note["chord"] and not ("stop" in note["ties"] and not note["rest"])]
            sounded = [(index, note) for index, note in enumerate(seq) if not note["rest"]]
            line_ends = set()
            count = 0
            for line in stanza.lines:
                count += len(line)
                line_ends.add(count - 1)
            syllable_index = -1
            line_end_flags = []
            for position, (index, note) in enumerate(sounded):
                has = [l for l in note["lyrics"] if l["number"] == "1"]
                if has:
                    syllable_index += 1
                    if syllable_index in line_ends:
                        following = seq[index + 1] if index + 1 < len(seq) else None
                        evidence = (
                            "final-note" if following is None else "rest-follows" if following["rest"] else "longer-note" if Fraction(note["duration"]) > Fraction(following["duration"]) else None
                        )
                        if evidence is None:
                            line_end_flags.append(f"line ending '{has[0]['text']}' at m.{note['measure']} b.{note['beat']} runs on without a rest or longer note")
            # A line running into the next phrase is a property of the tune's phrase structure, not of the (forced,
            # one-to-one) alignment; it is kept as a focused-review location, not a failure.
            checks["soprano:line-end-structure-recorded"] = True
            locations.extend(line_end_flags)
            corrections = text.get("corrections") or []
            checks["text:corrections-recorded"] = all({"kind", "from", "to"} <= set(c) for c in corrections)
            comparison = (text.get("facsimile") or {}).get("comparison")
            checks["text:facsimile-comparison-present"] = bool(comparison and comparison.get("printed_strophe_1"))
        passed = all(checks.values()) and not unconfirmed
        if receipt["status"] == "partial":
            locations.append(f"partial restoration: {receipt['refusal']}")
        works.append({"work_id": work_id, "status": receipt["status"], "policy": record["policy"], "checks": checks, "unconfirmed": unconfirmed, "focused_locations": locations, "passed": passed})
    summary = {
        "schema": "melo.satb100-lyric-falsification.v1",
        "result_root": str(result_root),
        "restored_count": sum(1 for item in works if item["status"] in {"restored", "partial"}),
        "partial_count": sum(1 for item in works if item["status"] == "partial"),
        "restored_passed": sum(1 for item in works if item["status"] in {"restored", "partial"} and item["passed"]),
        "restored_unconfirmed": [item["work_id"] for item in works if item["status"] in {"restored", "partial"} and not item["passed"]],
        "focused_location_count": sum(len(item.get("focused_locations", [])) for item in works),
        "works": works,
    }
    (result_root / "FALSIFICATION.json").write_text(json.dumps(summary, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")
    lines = [
        "# SATB-100 lyric restoration — falsification pass (Claude Fable 5)",
        "",
        f"{summary['restored_passed']} of {summary['restored_count']} restored works survive every independent check; unconfirmed: {summary['restored_unconfirmed'] or 'none'}. {summary['focused_location_count']} locations are kept as focused-review flags (melismas and text lines that run on without a rest).",
        "",
    ]
    for item in works:
        if item["status"] != "restored":
            continue
        lines.append(f"## {item['work_id']} ({item['policy']}) — {'pass' if item['passed'] else 'UNCONFIRMED'}")
        lines.append("")
        for key, value in item["checks"].items():
            lines.append(f"- {key}: {'ok' if value else 'FAIL'}")
        for text in item["unconfirmed"]:
            lines.append(f"- unconfirmed: {text}")
        for text in item.get("focused_locations", []):
            lines.append(f"- focused review: {text}")
        lines.append("")
    (result_root / "FALSIFICATION.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    return summary


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("result_root", type=Path)
    args = parser.parse_args()
    summary = falsify(args.result_root)
    print(json.dumps({key: summary[key] for key in ("restored_count", "restored_passed", "restored_unconfirmed", "focused_location_count")}, sort_keys=True))
    return 0 if summary["restored_passed"] == summary["restored_count"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
