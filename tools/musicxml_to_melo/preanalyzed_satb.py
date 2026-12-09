# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

"""Convert an aligned pre-analyzed SATB score to MeloPresto-MusicXML through the common Melo-Ready writer."""

from __future__ import annotations

import bisect
import hashlib
import json
import subprocess
import tempfile
import shutil
from collections import Counter
from copy import deepcopy
from dataclasses import asdict
from fractions import Fraction
from pathlib import Path
from typing import Any, Iterable

from lxml import etree

from tools.chord_normalizer.normalize import FunctionalStatement
from tools.musicxml_to_melo.analysis import (
    ConversionError,
    MODE_ROTATIONS,
    StandardPitch,
    _stock_pitch,
)
from tools.musicxml_to_melo.lyric_enrichment import enrich_score_lyrics
from tools.musicxml_to_melo.mt_adjudication import TransitionDecision, adjudicate_state_timeline


SCHEMA = "melopresto.preanalyzed-satb-conversion.v2"
from tools.musicxml_to_melo.ready_writer import NS as MELO


J = f"{{{MELO}}}"
# The MeloPresto extension namespaces of the versions the converter has written (version 4 in the frozen
# production sets, version 5 now). Their elements are MeloPresto analysis, not part of the musical
# fingerprint of the standard MusicXML content.
EXTENSION_PREFIXES = ("{urn:melopresto:musicxml:4}", J)
SATB_LABELS = (
    ("soprano", "Soprano", "S"),
    ("alto", "Alto", "A"),
    ("tenor", "Tenor", "T"),
    ("bass", "Bass", "B"),
)


def discover_musicxml_melo_root(explicit: Path | None = None) -> Path:
    """Resolve the MeloPresto-MusicXML checkout from an option or nearby project layout."""
    candidates: list[Path] = []
    configured = __import__("os").environ.get("MELO_MUSICXML_ROOT")
    if explicit is None and configured:
        explicit = Path(configured)
    if explicit is not None:
        candidates.append(explicit)
    else:
        anchors = (Path.cwd().resolve(), Path(__file__).resolve())
        for anchor in anchors:
            base = anchor if anchor.is_dir() else anchor.parent
            for parent in (base, *base.parents):
                candidates.extend(
                    (
                        parent / "notation" / "musicxml",
                        parent / "GitHub" / "musicxml-melo",
                        parent / "musicxml-melo",
                        parent.parent / "musicxml-melo",
                    )
                )
    seen: set[Path] = set()
    for candidate in candidates:
        resolved = candidate.expanduser().resolve()
        if resolved in seen:
            continue
        seen.add(resolved)
        if all(
            path.is_file()
            for path in (
                resolved / "schema" / "musicxml.xsd",
                resolved / "schema" / "catalog.xml",
                resolved / "tests" / "schematron.py",
                resolved / "tests" / "validations" / "melo.xsl",
            )
        ):
            return resolved
    if explicit is not None:
        raise FileNotFoundError(f"MeloPresto MusicXML schema root is incomplete: {explicit}")
    raise FileNotFoundError(
        "MeloPresto MusicXML schema root was not found; pass --musicxml-melo-root"
    )


def _fraction(value: Any) -> Fraction:
    if isinstance(value, Fraction):
        return value
    return Fraction(str(value)).limit_denominator(10080)


def _local(element_or_tag: Any) -> str:
    tag = element_or_tag.tag if hasattr(element_or_tag, "tag") else element_or_tag
    return etree.QName(tag).localname if isinstance(tag, str) else "#comment"


def _child(element: etree._Element, name: str) -> etree._Element | None:
    return next((item for item in element if _local(item) == name), None)


def _child_text(element: etree._Element, name: str, default: str | None = None) -> str | None:
    item = _child(element, name)
    return default if item is None or item.text is None else item.text.strip()


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _read_xml(path: Path) -> tuple[bytes, str]:
    import zipfile

    if path.suffix.lower() != ".mxl":
        return path.read_bytes(), path.name
    with zipfile.ZipFile(path) as archive:
        container = etree.fromstring(archive.read("META-INF/container.xml"))
        rootfile = next(item for item in container.iter() if _local(item) == "rootfile")
        member = rootfile.attrib["full-path"]
        return archive.read(member), member


def _parse_source(path: Path) -> tuple[etree._ElementTree, str, str]:
    payload, member = _read_xml(path)
    parser = etree.XMLParser(resolve_entities=False, load_dtd=False, no_network=True, remove_blank_text=False)
    tree = etree.ElementTree(etree.fromstring(payload, parser))
    return tree, member, hashlib.sha256(payload).hexdigest()


def _music21_event_signature(path: Path) -> tuple[Any, ...]:
    from music21 import converter

    score = converter.parse(path, forceSource=True)
    return tuple(
        tuple(
            (
                str(_fraction(event.offset)),
                str(_fraction(event.duration.quarterLength)),
                tuple(sorted(pitch.nameWithOctave for pitch in event.pitches)),
                bool(event.isRest),
            )
            for event in part.flatten().notesAndRests
        )
        for part in score.parts
    )


def _resolve_musicxml_source(path: Path) -> tuple[Path, dict[str, Any] | None]:
    if path.suffix.lower() in {".mxl", ".xml", ".musicxml"}:
        return path, None
    siblings = [
        candidate
        for suffix in (".mxl", ".musicxml", ".xml")
        if (candidate := path.with_suffix(suffix)).is_file()
    ]
    if not siblings:
        raise ConversionError(f"source {path} is not MusicXML and has no sibling MusicXML representation")
    requested_signature = _music21_event_signature(path)
    for candidate in siblings:
        candidate_signature = _music21_event_signature(candidate)
        differences = sum(
            left != right
            for requested_part, candidate_part in zip(requested_signature, candidate_signature)
            for left, right in zip(requested_part, candidate_part)
        )
        differences += sum(abs(len(left) - len(right)) for left, right in zip(requested_signature, candidate_signature))
        return candidate, {
            "requested_path": str(path.resolve()),
            "requested_sha256": _sha256(path),
            "resolution": "sibling-musicxml-format-resolution",
            "note_event_identical": differences == 0,
            "note_event_difference_count": differences,
        }
    raise AssertionError("the sibling MusicXML list unexpectedly became empty")


def _pitch_key(pitch: StandardPitch) -> tuple[str, int, int]:
    return pitch.step, pitch.alter, pitch.octave


def roman_function_claim(numeral):
    from tools.tims_to_melo.source_frame import pitch_spelling_ngen
    def coordinate(pitch):
        return pitch_spelling_ngen(pitch.name.replace("-", "b"))
    form = "%" if numeral.isHalfDiminishedSeventh() else "o" if "o" in numeral.figure or "°" in numeral.figure else "+" if "+" in numeral.figure else ""
    return {"numeral": numeral.romanNumeral, "label": numeral.figure,
            "root": coordinate(numeral.root()), "chord_tones": tuple(coordinate(p) for p in numeral.pitches),
            "figbass": numeral.figuresWritten, "form": form,
            "special": numeral.romanNumeral if numeral.romanNumeral in {"It", "Fr", "Ger"} else "",
            "relativeroot": numeral.secondaryRomanNumeral.figure if numeral.secondaryRomanNumeral is not None else ""}


def published_function(claim, mode):
    from tools.tims_to_melo.published_harmony import published_shape
    shape, borrowed, _ = published_shape(claim, mode)
    return None if shape is None and borrowed is None else FunctionalStatement(shape, borrowed)


def _analysis_events(analysis: Any) -> list[dict[str, Any]]:
    from music21 import roman

    events = []
    for numeral in analysis.recurse().getElementsByClass(roman.RomanNumeral):
        mode = numeral.key.mode
        if mode not in MODE_ROTATIONS:
            raise ConversionError(f"analysis mode {mode!r} is not a supported diatonic mode")
        root = _stock_pitch(numeral.root(), octave=4)
        tonic = _stock_pitch(numeral.key.tonic, octave=4)
        events.append(
            {
                "offset": _fraction(numeral.getOffsetInHierarchy(analysis)),
                "duration": _fraction(numeral.duration.quarterLength),
                "analysis_measure_start": _fraction(
                    numeral.getContextByClass("Measure").getOffsetInHierarchy(analysis)
                ),
                "figure": numeral.figure,
                "function_claim": roman_function_claim(numeral),
                "tonic": tonic,
                "conventional_tonic": numeral.key.tonic.name,
                "mode": mode,
                "mode_rotation": MODE_ROTATIONS[mode][0],
                "melo_mode": MODE_ROTATIONS[mode][1],
                "root": root,
                "root_pitch_class": int(numeral.root().pitchClass),
                "declared_pitches": tuple(_stock_pitch(pitch, octave=4) for pitch in numeral.pitches),
                "declared_bass": _stock_pitch(numeral.bass(), octave=4),
                "expected_pitch_classes": tuple(sorted({int(pitch.pitchClass) for pitch in numeral.pitches})),
            }
        )
    events.sort(key=lambda item: item["offset"])
    if not events:
        raise ConversionError("the prior analysis contains no Roman-numeral events")
    return events


def _state_timeline(events: list[dict[str, Any]], *, retain_repeated: bool = False) -> list[dict[str, Any]]:
    timeline = []
    previous = None
    for event in events:
        identity = (_pitch_key(event["tonic"]), event["mode_rotation"])
        if identity == previous and not retain_repeated:
            continue
        timeline.append(
            {
                "offset": event["offset"],
                "tonic": event["tonic"],
                "conventional_tonic": event["conventional_tonic"],
                "mode": event["mode"],
                "mode_rotation": event["mode_rotation"],
                "melo_mode": event["melo_mode"],
            }
        )
        previous = identity
    if timeline[0]["offset"] != 0:
        raise ConversionError("the prior analysis does not establish a tonal state at score offset zero")
    return timeline


def _measure_spans(score: Any, expected: int) -> list[tuple[Fraction, Fraction, str]]:
    measures = list(score.parts[0].getElementsByClass("Measure"))
    if len(measures) != expected:
        raise ConversionError(f"score parser found {len(measures)} Soprano measures but MusicXML contains {expected}")
    spans = []
    for measure in measures:
        start = _fraction(measure.getOffsetInHierarchy(score))
        duration = _fraction(measure.duration.quarterLength)
        spans.append((start, start + duration, str(measure.number)))
    return spans


def _reconcile_analysis_timing(
    score: Any,
    analysis: Any,
    spans: list[tuple[Fraction, Fraction, str]],
    events: list[dict[str, Any]],
    *,
    allow_terminal_continuation: bool = False,
) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    score_duration = _fraction(score.highestTime)
    analysis_duration = _fraction(analysis.highestTime)
    analysis_measures = list(analysis.parts[0].getElementsByClass("Measure"))
    raw_starts = [_fraction(measure.getOffsetInHierarchy(analysis)) for measure in analysis_measures]
    all_onsets_inside = all(event["offset"] < score_duration for event in events)
    terminal = None
    if allow_terminal_continuation and analysis_duration < score_duration and all_onsets_inside:
        score_starts = {span[0] for span in spans}
        declared = {(p.step, p.alter) for p in events[-1]['declared_pitches']}
        tail = [item for item in score.recurse().notes
                if _fraction(item.getOffsetInHierarchy(score)) + _fraction(item.duration.quarterLength) > analysis_duration]
        matching = all((_stock_pitch(p).step, _stock_pitch(p).alter) in declared for item in tail for p in item.pitches)
        if tail and all(start in score_starts for start in raw_starts) and matching:
            terminal = {'policy': 'continue-final-declaration-through-matching-terminal-notes',
                        'source_analysis_end': str(analysis_duration), 'score_end': str(score_duration),
                        'matching_written_spelling': True, 'observed_tail_events': len(tail)}
    if analysis_duration >= score_duration and all_onsets_inside:
        scale = Fraction(1)
    elif terminal is not None:
        scale = Fraction(1)
    else:
        scale = score_duration / analysis_duration
        score_starts = {span[0] for span in spans}
        mapped_starts = [start * scale for start in raw_starts]
        required_matches = min(3, len(mapped_starts))
        matching_boundaries = sum(start in score_starts for start in mapped_starts)
        all_boundaries_match = all(
            start >= score_duration or start in score_starts for start in mapped_starts
        )
        mapped_onsets_inside = all(event["offset"] * scale < score_duration for event in events)
        if not all_boundaries_match or matching_boundaries < required_matches or not mapped_onsets_inside:
            if analysis_duration < score_duration:
                raise ConversionError(
                    f"prior analysis ends at {analysis_duration} before the score ends at {score_duration}"
                )
            raise ConversionError("the score and prior analysis do not share a validated rational time base")
    transformed = []
    for event in events:
        item = deepcopy(event)
        item["offset"] *= scale
        item["duration"] *= scale
        item["analysis_measure_start"] *= scale
        transformed.append(item)
    if terminal is not None:
        transformed[-1]['duration'] = score_duration - transformed[-1]['offset']
    transformed_starts = [start * scale for start in raw_starts]
    return transformed, {
        "scale": scale,
        "raw_duration": analysis_duration,
        "transformed_duration": score_duration if terminal is not None else analysis_duration * scale,
        "measure_starts": transformed_starts,
        "raw_measure_starts": raw_starts,
        "measure_count": len(analysis_measures),
        "terminal_continuation": terminal,
    }


def _align_scaled_events_to_score(
    score: Any,
    events: list[dict[str, Any]],
    timing: dict[str, Any],
) -> tuple[list[dict[str, Any]], dict[str, Any] | None]:
    if timing["scale"] == 1:
        return events, None
    chords = _sounding_chords(score)
    score_duration = _fraction(score.highestTime)
    measure_starts = [start for start in timing["measure_starts"] if start < score_duration]
    groups: dict[Fraction, list[dict[str, Any]]] = {}
    for event in events:
        groups.setdefault(event["analysis_measure_start"], []).append(event)
    aligned: list[dict[str, Any]] = []
    pitch_exact_or_subset = 0
    total = 0
    shifts: list[Fraction] = []
    for index, start in enumerate(measure_starts):
        group = groups.get(start, [])
        if not group:
            continue
        end = measure_starts[index + 1] if index + 1 < len(measure_starts) else score_duration
        candidates = [
            chord for chord in chords if start <= _fraction(chord.offset) < end
        ]
        states: dict[int, tuple[float, list[int]]] = {-1: (0.0, [])}
        for event in group:
            expected = set(event["expected_pitch_classes"])
            root = event["root_pitch_class"]
            next_states: dict[int, tuple[float, list[int]]] = {}
            for previous, (cost, path) in states.items():
                for candidate_index in range(previous + 1, len(candidates)):
                    candidate = candidates[candidate_index]
                    actual = {int(pitch.pitchClass) for pitch in candidate.pitches}
                    candidate_offset = _fraction(candidate.offset)
                    pitch_cost = 3 * len(expected - actual) + 2 * len(actual - expected)
                    root_cost = 0 if root in actual else 5
                    time_cost = float(abs(candidate_offset - event["offset"]))
                    value = (cost + pitch_cost + root_cost + time_cost, [*path, candidate_index])
                    existing = next_states.get(candidate_index)
                    if existing is None or value[0] < existing[0]:
                        next_states[candidate_index] = value
            states = next_states
        if not states:
            raise ConversionError("scaled analysis events cannot be aligned monotonically within score measures")
        _, path = min(states.values(), key=lambda item: item[0])
        for event, candidate_index in zip(group, path):
            candidate = candidates[candidate_index]
            actual = {int(pitch.pitchClass) for pitch in candidate.pitches}
            expected = set(event["expected_pitch_classes"])
            if actual == expected or actual < expected:
                pitch_exact_or_subset += 1
            total += 1
            item = deepcopy(event)
            mapped = _fraction(candidate.offset)
            shifts.append(abs(mapped - event["offset"]))
            item["offset"] = mapped
            aligned.append(item)
    if total != len(events) or pitch_exact_or_subset / total < 0.9:
        raise ConversionError("scaled analysis-to-score harmonic alignment did not meet the 90% agreement gate")
    aligned.sort(key=lambda item: item["offset"])
    for index, event in enumerate(aligned):
        end = aligned[index + 1]["offset"] if index + 1 < len(aligned) else score_duration
        event["duration"] = end - event["offset"]
    return aligned, {
        "method": "measure-constrained-monotonic-harmonic-alignment",
        "event_count": total,
        "exact_or_subset_pitch_agreement": pitch_exact_or_subset,
        "agreement_rate": pitch_exact_or_subset / total,
        "maximum_offset_correction_quarter_notes": str(max(shifts, default=Fraction(0))),
    }


def _analysis_pitch_transposition(
    score: Any, events: list[dict[str, Any]]
) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    """Validate score/analysis pitch alignment and transpose a corroborated analysis."""
    from music21 import interval, key, pitch

    chords = _sounding_chords(score)
    candidates = []
    for chromatic in range(12):
        cost = 0
        exact_or_subset = 0
        root_present = 0
        compared = 0
        for event in events:
            sounding = _sounding_at(event["offset"], chords)
            if sounding is None:
                continue
            actual = {int(item.pitchClass) for item in sounding.pitches}
            expected = {
                (int(pitch_class) + chromatic) % 12
                for pitch_class in event["expected_pitch_classes"]
            }
            cost += 3 * len(expected - actual) + 2 * len(actual - expected)
            exact_or_subset += actual == expected or actual < expected
            root_present += (int(event["root_pitch_class"]) + chromatic) % 12 in actual
            compared += 1
        candidates.append(
            {
                "chromatic_transposition": chromatic,
                "compared_event_count": compared,
                "exact_or_subset_count": exact_or_subset,
                "root_present_count": root_present,
                "cost": cost,
                "fit_score": (
                    0.6 * (exact_or_subset / compared)
                    + 0.35 * (root_present / compared)
                    - 0.05 * min((cost / compared) / 4, 1)
                )
                if compared
                else float("-inf"),
            }
        )
    candidates.sort(
        key=lambda item: (
            -item["fit_score"],
            item["cost"],
            item["chromatic_transposition"],
        )
    )
    best = candidates[0]
    total = best["compared_event_count"]
    if total == 0:
        raise ConversionError("the score and prior analysis have no sounding events to align")
    agreement_rate = best["exact_or_subset_count"] / total
    root_rate = best["root_present_count"] / total
    normalized_cost = best["cost"] / total
    fit_margin = best["fit_score"] - candidates[1]["fit_score"]
    if (
        agreement_rate < 0.6
        or root_rate < 0.85
        or normalized_cost > 2.5
        or best["fit_score"] < 0.7
        or fit_margin < 0.1
    ):
        raise ConversionError(
            "the score and prior analysis fail harmonic pitch alignment "
            f"(agreement={agreement_rate:.3f}, root={root_rate:.3f}, cost={normalized_cost:.3f}, "
            f"fit={best['fit_score']:.3f}, margin={fit_margin:.3f})"
        )

    signature_counts: Counter[int] = Counter()
    for signature in score.recurse().getElementsByClass(key.KeySignature):
        if _fraction(signature.getOffsetInHierarchy(score)) == 0:
            signature_counts[int(signature.sharps)] += 1
    target_tonic = None
    signature_delta = None
    if signature_counts:
        fifths, frequency = signature_counts.most_common(1)[0]
        if list(signature_counts.values()).count(frequency) == 1:
            try:
                target_key = key.KeySignature(fifths).asKey(events[0]["mode"])
                target_tonic = target_key.tonic
                signature_delta = (
                    int(target_tonic.pitchClass)
                    - int(pitch.Pitch(events[0]["conventional_tonic"]).pitchClass)
                ) % 12
            except Exception:
                target_tonic = None
                signature_delta = None
    chromatic = int(best["chromatic_transposition"])
    if chromatic != 0 and signature_delta != chromatic:
        raise ConversionError(
            "a nonzero score/analysis transposition lacks matching key-signature corroboration"
        )

    transformed = events
    interval_name = "P1"
    if chromatic != 0:
        assert target_tonic is not None
        source_tonic = pitch.Pitch(events[0]["conventional_tonic"])
        source_tonic.octave = 4
        target_tonic = deepcopy(target_tonic)
        target_tonic.octave = 4
        transposition = interval.Interval(noteStart=source_tonic, noteEnd=target_tonic)
        interval_name = transposition.directedName
        transformed = []
        for event in events:
            item = deepcopy(event)
            conventional_tonic = pitch.Pitch(event["conventional_tonic"])
            conventional_tonic.octave = 4
            moved_tonic = conventional_tonic.transpose(transposition)
            source_root = pitch.Pitch()
            source_root.step = event["root"].step
            source_root.accidental = pitch.Accidental(event["root"].alter)
            source_root.octave = event["root"].octave
            moved_root = source_root.transpose(transposition)
            item["tonic"] = _stock_pitch(moved_tonic, octave=4)
            item["conventional_tonic"] = moved_tonic.name
            item["root"] = _stock_pitch(moved_root, octave=4)
            def transpose_declared(value):
                original = pitch.Pitch()
                original.step, original.octave = value.step, value.octave
                original.accidental = pitch.Accidental(value.alter)
                return _stock_pitch(original.transpose(transposition), octave=4)
            item["declared_pitches"] = tuple(transpose_declared(value) for value in event.get("declared_pitches", ()))
            if "declared_bass" in event:
                item["declared_bass"] = transpose_declared(event["declared_bass"])
            item["root_pitch_class"] = (int(event["root_pitch_class"]) + chromatic) % 12
            item["expected_pitch_classes"] = tuple(
                sorted((int(value) + chromatic) % 12 for value in event["expected_pitch_classes"])
            )
            transformed.append(item)
    return transformed, {
        "method": "global-pitch-class-fit-with-key-signature-corroboration",
        "chromatic_transposition": chromatic,
        "directed_interval": interval_name,
        "compared_event_count": total,
        "exact_or_subset_pitch_agreement": best["exact_or_subset_count"],
        "agreement_rate": agreement_rate,
        "root_present_count": best["root_present_count"],
        "root_present_rate": root_rate,
        "normalized_cost": normalized_cost,
        "fit_score": best["fit_score"],
        "runner_up_fit_margin": fit_margin,
        "score_key_signature_fifths": None if not signature_counts else signature_counts.most_common(1)[0][0],
        "runner_up_chromatic_transposition": candidates[1]["chromatic_transposition"],
    }


def _seed_unannotated_prelude(score: Any, events: list[dict[str, Any]]) -> tuple[list[dict[str, Any]], dict[str, Any] | None]:
    if events[0]["offset"] == 0:
        return events, None
    from music21 import key

    signatures = [
        item
        for item in score.recurse().getElementsByClass(key.KeySignature)
        if _fraction(item.getOffsetInHierarchy(score)) == 0
    ]
    if not signatures:
        raise ConversionError("the prior analysis begins after offset zero and the score has no initial key signature")
    expected = key.Key(events[0]["conventional_tonic"], events[0]["mode"])
    if signatures[0].sharps != expected.sharps:
        raise ConversionError("the delayed prior analysis conflicts with the score's initial key signature")
    seed = deepcopy(events[0])
    seed["offset"] = Fraction(0)
    seed["duration"] = events[0]["offset"]
    return [seed, *events], {
        "start_offset_quarter_notes": "0",
        "end_offset_quarter_notes": str(events[0]["offset"]),
        "state_source": "first-analysis-key-confirmed-by-score-key-signature",
    }


def _verify_analysis_alignment(
    score: Any,
    spans: list[tuple[Fraction, Fraction, str]],
    events: list[dict[str, Any]],
    timing: dict[str, Any],
) -> dict[str, Any]:
    score_duration = _fraction(score.highestTime)
    if any(event["offset"] >= score_duration for event in events):
        raise ConversionError("a prior-analysis chord onset lies at or beyond the end of the score")
    if timing["transformed_duration"] < score_duration:
        raise ConversionError(
            f"prior analysis ends at {timing['transformed_duration']} before the score ends at {score_duration}"
        )
    score_starts = {span[0] for span in spans}
    interior_starts = [
        start for start in timing["measure_starts"] if start < score_duration and start not in score_starts
    ]
    return {
        "score_duration_quarter_notes": str(score_duration),
        "analysis_duration_quarter_notes": str(timing["raw_duration"]),
        "analysis_time_scale": str(timing["scale"]),
        "transformed_analysis_duration_quarter_notes": str(timing["transformed_duration"]),
        "analysis_trailing_bar_padding_quarter_notes": str(timing["transformed_duration"] - score_duration),
        "score_measure_count": len(spans),
        "analysis_measure_count": timing["measure_count"],
        "score_split_measure_count": len(spans) - timing["measure_count"],
        "roman_event_count": len(events),
        "analysis_interior_measure_starts": [str(start) for start in interior_starts],
        "all_analysis_onsets_inside_score": True,
    }


def _locate(offset: Fraction, spans: list[tuple[Fraction, Fraction, str]]) -> tuple[int, Fraction]:
    starts = [item[0] for item in spans]
    index = bisect.bisect_right(starts, offset) - 1
    if index < 0 or index >= len(spans):
        raise ConversionError(f"analysis offset {offset} lies outside the score")
    start, end, _ = spans[index]
    if offset > end or (offset == end and index + 1 < len(spans)):
        index += 1
        start = spans[index][0]
    return index, offset - start


def _sounding_chords(score: Any) -> list[Any]:
    from music21 import chord

    return list(score.chordify().flatten().getElementsByClass(chord.Chord))


def _sounding_at(offset: Fraction, chords: list[Any]) -> Any | None:
    starts = [_fraction(item.offset) for item in chords]
    index = bisect.bisect_right(starts, offset) - 1
    if index < 0:
        return None
    item = chords[index]
    if offset >= _fraction(item.offset) + _fraction(item.duration.quarterLength):
        return None
    return item


def _identification(root: etree._Element, inserted_standard: set[etree._Element]) -> etree._Element:
    existing = next((item for item in root if _local(item) == "identification"), None)
    if existing is not None:
        return existing
    identification = etree.Element("identification")
    inserted_standard.add(identification)
    before = next(
        (index for index, item in enumerate(root) if _local(item) in {"defaults", "credit", "part-list", "part"}),
        len(root),
    )
    root.insert(before, identification)
    return identification


def _semantic_fingerprint(
    element: etree._Element, skipped: set[etree._Element], *, root: bool = True
) -> Any:
    if element in skipped:
        return None
    if isinstance(element.tag, str) and element.tag.startswith(EXTENSION_PREFIXES):
        return None
    attributes = tuple(
        sorted((key, value) for key, value in element.attrib.items() if not (root and _local(key) == "version"))
    )
    text = element.text or ""
    if not text.strip():
        text = ""
    children = []
    for child in element:
        value = _semantic_fingerprint(child, skipped, root=False)
        if value is not None:
            children.append(value)
    return (_local(element), attributes, text, tuple(children))


def _validate(output: Path, musicxml_melo_root: Path | None = None) -> dict[str, Any]:
    output = output.resolve()
    schema_root = discover_musicxml_melo_root(musicxml_melo_root)
    musicxml_schema = schema_root / "schema" / "musicxml.xsd"
    musicxml_catalog = schema_root / "schema" / "catalog.xml"
    schematron = schema_root / "tests" / "schematron.py"
    schematron_xsl = schema_root / "tests" / "validations" / "melo.xsl"
    env = {"XML_CATALOG_FILES": str(musicxml_catalog)}
    xsd = subprocess.run(
        ["xmllint", "--schema", str(musicxml_schema), str(output), "--noout"],
        capture_output=True,
        text=True,
        env={**__import__("os").environ, **env},
    )
    schematron_result = subprocess.run(
        [str(schematron), str(schematron_xsl), str(output)],
        capture_output=True,
        text=True,
        cwd=schematron.parent,
    )
    return {
        "xsd": {"passed": xsd.returncode == 0, "diagnostic": (xsd.stderr or xsd.stdout).strip()},
        "schematron": {
            "passed": schematron_result.returncode == 0,
            "diagnostic": (schematron_result.stderr or schematron_result.stdout).strip(),
        },
    }


def _part_label_elements(root: etree._Element, parts: list[etree._Element]) -> set[etree._Element]:
    part_ids = {part.get("id") for part in parts}
    part_list = _child(root, "part-list")
    if part_list is None:
        raise ConversionError("the SATB score lacks a part-list")
    return {
        child
        for score_part in part_list
        if _local(score_part) == "score-part" and score_part.get("id") in part_ids
        for child in score_part
        if _local(child) in {"part-name", "part-abbreviation"}
    }


def _write_satb_labels(root: etree._Element, parts: list[etree._Element]) -> tuple[set[etree._Element], list[dict[str, str]]]:
    part_list = _child(root, "part-list")
    if part_list is None:
        raise ConversionError("the SATB score lacks a part-list")
    score_parts = {
        score_part.get("id"): score_part
        for score_part in part_list
        if _local(score_part) == "score-part"
    }
    touched: set[etree._Element] = set()
    receipt: list[dict[str, str]] = []
    for part, (role, full_name, abbreviation) in zip(parts, SATB_LABELS, strict=True):
        part_id = part.get("id")
        score_part = score_parts.get(part_id)
        if score_part is None:
            raise ConversionError(f"the part-list has no score-part for {part_id!r}")
        part_name = _child(score_part, "part-name")
        if part_name is None:
            part_name = etree.Element("part-name")
            score_part.insert(0, part_name)
        part_name.text = full_name
        abbreviation_element = _child(score_part, "part-abbreviation")
        if abbreviation_element is None:
            abbreviation_element = etree.Element("part-abbreviation")
            score_part.insert(score_part.index(part_name) + 1, abbreviation_element)
        abbreviation_element.text = abbreviation
        touched.update((part_name, abbreviation_element))
        receipt.append(
            {
                "part_id": str(part_id),
                "role": role,
                "part_name": full_name,
                "part_abbreviation": abbreviation,
            }
        )
    return touched, receipt


def _title_elements(root: etree._Element) -> list[etree._Element]:
    return [item for item in root.iter() if _local(item) in {"work-title", "movement-title"}]


def _title_reference(value: str) -> str:
    return "".join(character for character in value.casefold() if character.isalnum())


def _filename_title_reference(value: str) -> str:
    title = value.strip()
    for suffix in (".musicxml", ".mxl", ".xml"):
        if title.casefold().endswith(suffix):
            return _title_reference(title[: -len(suffix)])
    return ""


def _opaque_title_references(root: etree._Element) -> set[str]:
    return {
        reference
        for item in _title_elements(root)
        if (reference := _filename_title_reference((item.text or "").strip()))
    }


def _catalog_title_credits(root: etree._Element, references: set[str]) -> list[tuple[etree._Element, etree._Element]]:
    matches: list[tuple[etree._Element, etree._Element]] = []
    for credit in root:
        if _local(credit) != "credit":
            continue
        words = [item for item in credit if _local(item) == "credit-words"]
        if len(words) == 1 and _title_reference((words[0].text or "").strip()) in references:
            matches.append((credit, words[0]))
    return matches


def _replaceable_identity_elements(root: etree._Element) -> set[etree._Element]:
    opaque_references = _opaque_title_references(root)
    replaceable = {
        item
        for item in root.iter()
        if _local(item) in {"work-title", "movement-title"}
        and (not (item.text or "").strip() or _filename_title_reference((item.text or "").strip()))
        or _local(item) == "creator" and item.get("type") == "composer" and not (item.text or "").strip()
    }
    replaceable.update(credit for credit, _words in _catalog_title_credits(root, opaque_references))
    return replaceable


def _composer_credit(root: etree._Element, title_credit: etree._Element, title_words: etree._Element, composer: str) -> etree._Element:
    credit = etree.Element("credit", page=title_credit.get("page", "1"))
    etree.SubElement(credit, "credit-type").text = "composer"
    y = float(title_words.get("default-y", "1500")) - 55
    words = etree.SubElement(
        credit,
        "credit-words",
        **{
            "default-x": title_words.get("default-x", "656"),
            "default-y": f"{y:g}",
            "font-family": title_words.get("font-family", "Helvetica"),
            "font-size": "10",
            "justify": title_words.get("justify", "center"),
            "valign": title_words.get("valign", "top"),
        },
    )
    words.text = composer
    root.insert(root.index(title_credit) + 1, credit)
    return credit


def _write_identity_metadata(
    root: etree._Element,
    identity_metadata: dict[str, str] | None,
    inserted_standard: set[etree._Element],
) -> dict[str, str]:
    title = str((identity_metadata or {}).get("title") or "").strip()
    composer = str((identity_metadata or {}).get("composer") or "").strip()
    opaque_references = _opaque_title_references(root)
    catalog_credits = _catalog_title_credits(root, opaque_references)
    titles = [item for item in _title_elements(root) if (item.text or "").strip()]
    if titles and title and all(_filename_title_reference((item.text or "").strip()) for item in titles):
        for item in titles:
            item.text = title
            inserted_standard.add(item)
    elif not titles and title:
        work = next((item for item in root if _local(item) == "work"), None)
        if work is None:
            work = etree.Element("work")
            root.insert(0, work)
            inserted_standard.add(work)
        work_title = next((item for item in work if _local(item) == "work-title"), None)
        if work_title is None:
            work_title = etree.SubElement(work, "work-title")
            inserted_standard.add(work_title)
        work_title.text = title
        inserted_standard.add(work_title)
    creators = [item for item in root.iter() if _local(item) == "creator" and item.get("type") == "composer" and (item.text or "").strip()]
    if not creators and composer:
        identification = _identification(root, inserted_standard)
        creator = next((item for item in identification if _local(item) == "creator" and item.get("type") == "composer"), None)
        if creator is None:
            creator = etree.Element("creator", type="composer")
            identification.insert(0, creator)
        creator.text = composer
        inserted_standard.add(creator)
        creators = [creator]
    resolved_composer = next(((item.text or "").strip() for item in creators), "")
    if title and resolved_composer:
        for credit, words in catalog_credits:
            title_type = next((item for item in credit if _local(item) == "credit-type" and (item.text or "").strip() == "title"), None)
            if title_type is None:
                credit.insert(0, etree.Element("credit-type"))
                credit[0].text = "title"
            words.text = title
            inserted_standard.add(credit)
            inserted_standard.add(_composer_credit(root, credit, words, resolved_composer))
    resolved_title = next(((item.text or "").strip() for item in _title_elements(root) if (item.text or "").strip()), "")
    return {"title": resolved_title, "composer": resolved_composer}


def _jsonable(value: Any) -> Any:
    if isinstance(value, Fraction):
        return str(value)
    if isinstance(value, StandardPitch):
        return asdict(value)
    if isinstance(value, dict):
        return {key: _jsonable(item) for key, item in value.items() if key not in {"projection", "states"}}
    if isinstance(value, list):
        return [_jsonable(item) for item in value]
    return value


def convert_preanalyzed_satb(
    source: Path,
    prior_analysis: Path,
    output: Path,
    report_path: Path,
    *,
    adjudication_decisions: Iterable[TransitionDecision] = (),
    adjudication_mode: str = "literal-source",
    lyric_source: dict[str, Any] | None = None,
    lyric_receipt_path: Path | None = None,
    source_correction: dict[str, Any] | None = None,
    musicxml_melo_root: Path | None = None,
    identity_metadata: dict[str, str] | None = None,
) -> dict[str, Any]:
    """Convert one aligned SATB score and preserve a typed receipt or refusal.

    ``lyric_source`` is one lyric-source-manifest record; when present the lyric-enrichment layer runs before the
    source-preservation oracle, and only the lyric elements it inserts (or, when the record authorizes replacement,
    removes) are exempt from that oracle. Its receipt lands at ``lyric_receipt_path`` (default: beside the output).
    """
    from music21 import converter
    import music21

    project_root = Path(__file__).resolve().parents[2]
    requested_source = source
    report: dict[str, Any] = {
        "schema": SCHEMA,
        "status": "needs-review",
        "source": {"path": str(requested_source.resolve()), "sha256": _sha256(requested_source)},
        "prior_analysis": {"path": str(prior_analysis.resolve()), "sha256": _sha256(prior_analysis)},
        "versions": {"music21": music21.__version__, "melo_musicxml": 5},
    }
    if source_correction is not None:
        report["source_correction"] = {
            "original": source_correction["original"],
            "corrected": source_correction["corrected"],
            "measures": [item["measure"] for item in source_correction["corrections"]],
            "sources": source_correction.get("sources"),
        }
    try:
        source, source_resolution = _resolve_musicxml_source(requested_source)
        if source_resolution is not None:
            report["source"] = {
                **source_resolution,
                "path": str(source.resolve()),
                "sha256": _sha256(source),
            }
        tree, package_member, source_xml_hash = _parse_source(source)
        root = tree.getroot()
        report["source"].update({"package_member": package_member, "xml_sha256": source_xml_hash})
        if _local(root) != "score-partwise":
            raise ConversionError("the pre-analyzed converter requires score-partwise MusicXML")
        parts = [item for item in root if _local(item) == "part"]
        if len(parts) != 4:
            raise ConversionError(f"the SATB converter requires exactly four score parts, found {len(parts)}")
        decisions = tuple(adjudication_decisions)
        work_id = decisions[0].candidate_id.rsplit(':transition:', 1)[0] if decisions else output.stem
        replaceable_lyrics: set[etree._Element] = set()
        if lyric_source and lyric_source.get("replace_existing_lyrics"):
            replaceable_lyrics = {item for item in root.iter() if isinstance(item.tag, str) and _local(item) == "lyric"}
        replaceable_labels = _part_label_elements(root, parts)
        replaceable_identity = _replaceable_identity_elements(root)
        original_fingerprint = _semantic_fingerprint(root, replaceable_lyrics | replaceable_labels | replaceable_identity)
        inserted_standard: set[etree._Element] = set(replaceable_labels | replaceable_identity)
        root.set("version", "4.0")
        label_elements, part_labels = _write_satb_labels(root, parts)
        inserted_standard.update(label_elements)
        identity = _write_identity_metadata(root, identity_metadata, inserted_standard)
        lyric_receipt = None
        if lyric_source is not None:
            created_lyrics, _removed, lyric_receipt = enrich_score_lyrics(parts, lyric_source)
            inserted_standard.update(created_lyrics)
            for directive in lyric_receipt.get("layout_directives") or []:
                if not directive.get("created"):
                    continue
                measures = [item for item in parts[0] if _local(item) == "measure" and item.get("number") == directive["measure"]]
                print_elements = [item for item in measures[0] if _local(item) == "print"] if len(measures) == 1 else []
                if len(print_elements) != 1:
                    raise ConversionError(f"created lyric-layout directive at measure {directive['measure']} cannot be identified")
                inserted_standard.add(print_elements[0])
            if lyric_receipt["status"] not in {"restored", "partial"}:
                # A refused replacement keeps the prior underlay untouched; it stays outside the oracle on both sides.
                inserted_standard.update(replaceable_lyrics)
        preserved = original_fingerprint == _semantic_fingerprint(root, inserted_standard)
        if not preserved:
            raise ConversionError("the source-preservation oracle detected an unauthorized source mutation")
        from .romantext_ready import build_package
        from .ready_validate import validate_package
        from .ready_writer import convert_package
        from .ready_time import read_rational
        output.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='.satb-ready-', dir=output.parent) as temporary:
            staging = Path(temporary)
            prepared = staging / 'prepared.musicxml'
            tree.write(str(prepared), encoding='UTF-8', xml_declaration=True)
            package_dir = staging / (output.name + '.melo-ready')
            artifacts = [dict(id='original-score', role='source-artifact', path=source)]
            if source_correction is not None:
                artifacts.append(dict(id='uncorrected-score', role='source-artifact',
                    path=Path(source_correction['original']['path'])))
            if lyric_receipt and lyric_receipt.get('source'):
                artifacts.append(dict(id='lyric-source', role='source-artifact',
                    path=Path(lyric_receipt['source']['path'])))
            document = build_package(prepared, prior_analysis, package_dir,
                work_id=work_id, melody_part=parts[0].get('id'),
                policy_version='satb-source-adoption-v2',
                adjudication_decisions=decisions, adjudication_mode=adjudication_mode,
                additional_resources=artifacts, source_preparation=dict(original_source=report['source'],
                    source_correction=source_correction, lyrics=lyric_receipt, part_labels=part_labels,
                    identity_metadata=identity))
            package = validate_package(package_dir)
            pending = staging / output.name
            receipt = convert_package(package_dir, pending, musicxml_melo_root=musicxml_melo_root)
            # Keep the complete source/decision boundary beside the output so a
            # later regeneration never relies on a lossy conversion report.
            destination = output.parent / (output.name + '.melo-ready')
            if destination.exists():
                raise ConversionError(f'Melo-Ready destination already exists: {destination}')
            shutil.move(str(package_dir), destination)
            pending.replace(output)
        alignment = document['anchors']['source_maps'][0]['alignment']
        parameters = document['provenance']['parameters']
        kernel_timeline = parameters['selected_regions']
        adjudication_diagnostics = parameters['adjudication']
        tonic_ambit = package.derived['tonic_ambit']
        pitch_count = len(package.derived['notes'])
        chord_events = []
        for harmony, named in zip(document['harmonies'], package.names, strict=True):
            if named['evidence'] is None:
                continue
            display = named['evidence']['naming']
            chord_events.append(dict(offset=read_rational(harmony['start']) * 4,
                duration=(read_rational(harmony['end']) - read_rational(harmony['start'])) * 4,
                source_figure=harmony['source']['label'], source_tonic=harmony['source']['tonic'],
                source_mode=harmony['source']['mode'], melo_result=display['result']['kind'],
                melo_full=named['name'], evidence=named['evidence'], analysis_id=harmony['id']))
        chord_count = len(chord_events)
        validation = receipt['validation']
        counts = Counter(str(event["melo_result"]) for event in chord_events)
        report['melo_ready'] = {'path': str(destination.resolve()),
            'manifest_sha256': _sha256(destination / 'melo-ready.json')}
        report.update(
            {
                "alignment": {
                    **alignment,
                },
                "tonal_timeline": [_jsonable(item) for item in kernel_timeline],
                "mt_adjudication": {
                    "mode": adjudication_mode,
                    "candidates": [_jsonable(item) for item in adjudication_diagnostics],
                },
                "melody": {
                    "part": "soprano",
                    "tonic_ambit": tonic_ambit,
                    "selection_policy": "whole Soprano melody interpreted under the duration-dominant analyzed tonal state",
                    "note_ids": document["roles"]["melody_note_ids"],
                },
                "part_labels": part_labels,
                "identity_metadata": identity,
                "chords": {
                    "result_counts": dict(sorted(counts.items())),
                    "emitted_count": chord_count,
                    "events": [_jsonable(item) for item in chord_events],
                },
                "output": {
                    "path": str(output.resolve()),
                    "sha256": _sha256(output),
                    "melo_pitch_count": pitch_count,
                    "source_preservation_passed": preserved,
                },
                "validation": validation,
            }
        )
        if lyric_receipt is not None:
            lyric_receipt["output"] = {"path": str(output.resolve()), "sha256": report["output"]["sha256"]}
            receipt_path = lyric_receipt_path or output.parent / "lyric-alignment-receipt.json"
            receipt_path.parent.mkdir(parents=True, exist_ok=True)
            receipt_path.write_text(json.dumps(lyric_receipt, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")
            report["lyrics"] = {
                "status": lyric_receipt["status"],
                "policy": lyric_receipt["policy"],
                "method": (lyric_receipt.get("alignment") or {}).get("method"),
                "parts": lyric_receipt["parts"],
                "refusal": lyric_receipt["refusal"],
                "receipt_path": str(receipt_path.resolve()),
            }
        if not validation["xsd"]["passed"] or not validation["schematron"]["passed"]:
            report["refusal"] = "emitted document failed MeloPresto MusicXML validation"
        else:
            report["status"] = "converted"
    except Exception as error:
        report["refusal"] = f"{type(error).__name__}: {error}"
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return report
