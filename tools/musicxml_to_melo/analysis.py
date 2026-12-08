# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

"""Analyze stock MusicXML, delegate musical facts, and preserve the source XML."""

from __future__ import annotations

import hashlib
import json
import statistics
import subprocess
import tempfile
import zipfile
from copy import deepcopy
from collections import Counter
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any, Iterable
from xml.etree import ElementTree

from tools.chord_normalizer.normalize import ChordInput, normalize, result_to_fields


SCHEMA = "melo.stock-musicxml-conversion.v2"
MODE_ROTATIONS = {
    "major": (0, "Do-mode"),
    "ionian": (0, "Do-mode"),
    "dorian": (1, "Re-mode"),
    "phrygian": (2, "Mi-mode"),
    "lydian": (3, "Fa-mode"),
    "mixolydian": (4, "So-mode"),
    "minor": (5, "La-mode"),
    "aeolian": (5, "La-mode"),
    "locrian": (6, "Ti-mode"),
}
PROFILE_ANALYZERS = (
    "KrumhanslSchmuckler",
    "AardenEssen",
    "BellmanBudge",
    "TemperleyKostkaPayne",
)


class ConversionError(RuntimeError):
    """A typed conversion refusal whose evidence belongs in the manifest."""


@dataclass(frozen=True)
class StandardPitch:
    step: str
    alter: int
    octave: int


def _local_name(tag: str) -> str:
    return tag.rsplit("}", 1)[-1]


def _children(element: ElementTree.Element, name: str) -> list[ElementTree.Element]:
    return [child for child in element if _local_name(child.tag) == name]


def _child_text(element: ElementTree.Element, name: str) -> str | None:
    for child in element:
        if _local_name(child.tag) == name:
            return (child.text or "").strip()
    return None


def _read_source(path: Path) -> tuple[str, str]:
    if path.suffix.lower() != ".mxl":
        return path.read_text(encoding="utf-8-sig"), path.name
    with zipfile.ZipFile(path) as archive:
        container = ElementTree.fromstring(archive.read("META-INF/container.xml"))
        rootfile = next(
            element
            for element in container.iter()
            if _local_name(element.tag) == "rootfile"
        )
        member = rootfile.attrib["full-path"]
        return archive.read(member).decode("utf-8-sig"), member


def _stock_pitch(pitch: Any, *, octave: int | None = None) -> StandardPitch:
    alter = 0 if pitch.accidental is None else pitch.accidental.alter
    if alter is None or float(alter).is_integer() is False or not -2 <= int(alter) <= 2:
        raise ConversionError(f"pitch {pitch.nameWithOctave} is outside the MeloPresto 35-class spelling field")
    resolved_octave = octave if octave is not None else pitch.octave
    if resolved_octave is None:
        raise ConversionError(f"pitch {pitch.name} has no octave")
    return StandardPitch(pitch.step, int(alter), int(resolved_octave))


def _declared_keys(root: ElementTree.Element) -> list[dict[str, Any]]:
    keys = []
    for part_index, part in enumerate(
        (element for element in root if _local_name(element.tag) == "part"), start=1
    ):
        for measure_index, measure in enumerate(_children(part, "measure"), start=1):
            for attributes in _children(measure, "attributes"):
                for key_element in _children(attributes, "key"):
                    fifths_text = _child_text(key_element, "fifths")
                    if fifths_text is None:
                        continue
                    keys.append(
                        {
                            "part_index": part_index,
                            "measure_index": measure_index,
                            "fifths": int(fifths_text),
                            "mode": (_child_text(key_element, "mode") or "").lower() or None,
                        }
                    )
    return keys


def _structure(root: ElementTree.Element) -> dict[str, Any]:
    parts = [element for element in root if _local_name(element.tag) == "part"]
    staves = []
    for part in parts:
        declared = []
        for element in part.iter():
            if _local_name(element.tag) == "staves" and element.text:
                declared.append(int(element.text.strip()))
        staves.append(max(declared, default=1))
    return {"part_count": len(parts), "staves_per_part": staves}


def _profile_margin(solution: Any) -> float | None:
    coefficient = getattr(solution, "correlationCoefficient", None)
    alternates = getattr(solution, "alternateInterpretations", None) or []
    if coefficient is None or not alternates:
        return None
    alternate = getattr(alternates[0], "correlationCoefficient", None)
    return None if alternate is None else float(coefficient) - float(alternate)


def _ensemble(score: Any) -> dict[str, Any]:
    from music21.analysis import discrete

    results = []
    for name in PROFILE_ANALYZERS:
        analyzer = getattr(discrete, name)()
        try:
            solution = analyzer.getSolution(score)
            results.append(
                {
                    "algorithm": name,
                    "tonic": solution.tonic.name,
                    "mode": solution.mode,
                    "correlation": getattr(solution, "correlationCoefficient", None),
                    "margin": _profile_margin(solution),
                }
            )
        except Exception as error:
            results.append({"algorithm": name, "error": f"{type(error).__name__}: {error}"})
    votes = Counter(
        (result["tonic"], result["mode"])
        for result in results
        if "tonic" in result and result["mode"] in {"major", "minor"}
    )
    winner, count = votes.most_common(1)[0] if votes else ((None, None), 0)
    winner_margins = [
        result["margin"]
        for result in results
        if result.get("tonic") == winner[0]
        and result.get("mode") == winner[1]
        and result.get("margin") is not None
    ]
    return {
        "algorithms": results,
        "winner": {"tonic": winner[0], "mode": winner[1]} if winner[0] else None,
        "agreement": count / len(PROFILE_ANALYZERS),
        "median_margin": statistics.median(winner_margins) if winner_margins else None,
    }


def _key_decision(declared: list[dict[str, Any]], ensemble: dict[str, Any]) -> dict[str, Any]:
    from music21 import key

    distinct = {(item["fifths"], item["mode"]) for item in declared}
    if len(distinct) > 1:
        raise ConversionError("the bounded converter does not yet emit a changing key timeline")
    if distinct:
        fifths, declared_mode = next(iter(distinct))
        if declared_mode in MODE_ROTATIONS:
            mode = declared_mode
            source = "declared-key-signature-and-mode"
        elif declared_mode is not None:
            raise ConversionError(f"MusicXML mode {declared_mode!r} is not a supported diatonic mode")
        else:
            winner = ensemble.get("winner")
            if (
                winner is None
                or ensemble["agreement"] < 0.75
                or ensemble["median_margin"] is None
                or ensemble["median_margin"] < 0.10
            ):
                raise ConversionError("the declared key signature has no mode and the profile ensemble is not decisive")
            inferred = key.Key(winner["tonic"], winner["mode"])
            if inferred.sharps != fifths:
                raise ConversionError("the inferred tonic and mode contradict the declared key signature")
            mode = winner["mode"]
            source = "declared-key-signature-plus-inferred-mode"
        conventional = key.KeySignature(fifths).asKey(mode=mode)
    else:
        winner = ensemble.get("winner")
        if (
            winner is None
            or ensemble["agreement"] < 0.75
            or ensemble["median_margin"] is None
            or ensemble["median_margin"] < 0.10
        ):
            raise ConversionError("no declared key and the profile ensemble is not decisive")
        conventional = key.Key(winner["tonic"], winner["mode"])
        mode = winner["mode"]
        source = "inferred-profile-ensemble"
    rotation, melo_mode = MODE_ROTATIONS[mode]
    tonic = _stock_pitch(conventional.tonic, octave=4)
    return {
        "source": source,
        "conventional_tonic": conventional.tonic.name,
        "mode": mode,
        "melo_mode": melo_mode,
        "mode_rotation": rotation,
        "tonic": asdict(tonic),
    }


def _melody_and_pitches(score: Any) -> tuple[list[StandardPitch], list[StandardPitch], str]:
    from music21 import chord, note

    melody = []
    all_pitches = []
    for event in score.parts[0].flatten().notes:
        if getattr(event.duration, "quarterLength", 0) == 0:
            continue
        if isinstance(event, note.Note):
            event_pitches = [event.pitch]
        elif isinstance(event, chord.Chord):
            event_pitches = list(event.pitches)
        else:
            continue
        converted = [_stock_pitch(pitch) for pitch in event_pitches]
        all_pitches.extend(converted)
        melody.append(_stock_pitch(max(event_pitches, key=lambda pitch: pitch.ps)))
    if not melody:
        raise ConversionError("the score has no pitched melody evidence")
    heuristic = "only-sounding-pitch" if all(len(getattr(event, "pitches", [1])) == 1 for event in score.parts[0].flatten().notes) else "highest-pitch-per-event"
    return melody, all_pitches, heuristic


def _run_kernel(root: Path, request: dict[str, Any]) -> dict[str, Any]:
    with tempfile.NamedTemporaryFile("w", suffix=".json", encoding="utf-8") as request_file:
        json.dump(request, request_file, separators=(",", ":"))
        request_file.flush()
        command = [
            "cargo",
            "run",
            "--quiet",
            "--manifest-path",
            str(root / "Libraries/melo/Cargo.toml"),
            "-p",
            "melo-musicxml-conversion",
            "--example",
            "stock_musicxml_v3",
            "--",
            "analyze",
            request_file.name,
        ]
        completed = subprocess.run(command, check=False, capture_output=True, text=True)
    if completed.returncode:
        raise ConversionError(completed.stderr.strip() or "the MeloPresto Kernel rejected the analysis")
    return json.loads(completed.stdout)


def _projection_key(pitch: StandardPitch) -> tuple[str, int, int]:
    return pitch.step, pitch.alter, pitch.octave


def _chord_analysis(score: Any, projections: dict[tuple[str, int, int], int], mode: str) -> dict[str, Any]:
    from music21 import chord, harmony

    harmonies = list(score.flatten().getElementsByClass(harmony.Harmony))
    harmony_by_offset = {round(float(item.offset), 8): item for item in harmonies}
    sounding_score = deepcopy(score)
    for annotation in list(sounding_score.recurse().getElementsByClass(harmony.Harmony)):
        if annotation.activeSite is not None:
            annotation.activeSite.remove(annotation)
    events = []
    counts: Counter[str] = Counter()
    cache: dict[tuple[Any, ...], dict[str, Any]] = {}
    for token in sounding_score.chordify().flatten().getElementsByClass(chord.Chord):
        token_pitches = [_stock_pitch(pitch) for pitch in token.pitches]
        if not token_pitches:
            continue
        notes_ngen = sorted({projections[_projection_key(pitch)] for pitch in token_pitches})
        bass_pitch = _stock_pitch(min(token.pitches, key=lambda pitch: pitch.ps))
        bass_ngen = projections[_projection_key(bass_pitch)]
        source_harmony = harmony_by_offset.get(round(float(token.offset), 8))
        root_ngen = None
        if source_harmony is not None and source_harmony.root() is not None:
            root_pitch = _stock_pitch(source_harmony.root(), octave=4)
            root_ngen = projections.get(_projection_key(root_pitch))
        cache_key = (tuple(notes_ngen), bass_ngen, root_ngen, mode)
        fields = cache.get(cache_key)
        if fields is None:
            fields = result_to_fields(
                normalize(
                    ChordInput(
                        notes_ngen=notes_ngen,
                        bass_ngen=bass_ngen,
                        analytical_root_ngen=root_ngen,
                        mode=mode,
                    )
                )
            )
            cache[cache_key] = fields
        counts[str(fields["melo_result"])] += 1
        events.append(
            {
                "offset_quarter_notes": float(token.offset),
                "source_harmony": source_harmony.figure if source_harmony is not None else None,
                "notes_nGen": notes_ngen,
                "bass_nGen": bass_ngen,
                "analytical_root_nGen": root_ngen,
                **fields,
            }
        )
    return {
        "carrier": "analysis-sidecar-only; bounded emitter is MeloPresto-MusicXML v5",
        "known_successor": "MeloPresto-MusicXML v5 melo:chord-name; chord emission remains separate",
        "segmentation": "music21 chordify onset/offset slices",
        "source_root_policy": "use an aligned MusicXML harmony root; never guess a functional root",
        "result_counts": dict(sorted(counts.items())),
        "events": events,
    }


def _enrich(root: Path, source_xml: str, kernel: dict[str, Any]) -> str:
    timeline = {
        "schema": "melo.musicxml-enrichment.v5",
        "reference_timeline": kernel["reference_timeline"],
        "states": [{"measure_index": 1, "offset_divisions": 0, "configuration": kernel["configuration"]}],
    }
    with tempfile.TemporaryDirectory() as directory:
        temporary = Path(directory)
        source_path = temporary / "source.musicxml"
        timeline_path = temporary / "timeline.json"
        source_path.write_text(source_xml, encoding="utf-8")
        timeline_path.write_text(json.dumps(timeline, separators=(",", ":")), encoding="utf-8")
        command = [
            "cargo",
            "run",
            "--quiet",
            "--manifest-path",
            str(root / "Libraries/melo/Cargo.toml"),
            "-p",
            "melo-musicxml-conversion",
            "--example",
            "musicxml_v5",
            "--",
            "enrich",
            str(source_path),
            str(timeline_path),
        ]
        completed = subprocess.run(command, check=False, capture_output=True, text=True)
    if completed.returncode:
        raise ConversionError(completed.stderr.strip() or "the MeloPresto MusicXML enricher rejected the document")
    return completed.stdout


def _unique_pitches(pitches: Iterable[StandardPitch]) -> list[StandardPitch]:
    return list(dict.fromkeys(pitches))


def convert_document(source: Path, output: Path, analysis_output: Path) -> dict[str, Any]:
    """Convert one bounded stock score or write a complete refusal manifest."""
    from music21 import converter, harmony
    import music21

    project_root = Path(__file__).resolve().parents[2]
    source_xml, package_member = _read_source(source)
    source_hash = hashlib.sha256(source_xml.encode("utf-8")).hexdigest()
    manifest: dict[str, Any] = {
        "schema": SCHEMA,
        "status": "needs-review",
        "source": {
            "path": str(source.resolve()),
            "package_member": package_member,
            "xml_sha256": source_hash,
        },
        "versions": {"music21": music21.__version__, "melo_musicxml": 5},
    }
    try:
        xml_root = ElementTree.fromstring(source_xml)
        structure = _structure(xml_root)
        manifest["structure"] = structure
        if _local_name(xml_root.tag) != "score-partwise":
            raise ConversionError("the bounded converter requires score-partwise MusicXML")
        if structure != {"part_count": 1, "staves_per_part": [1]}:
            raise ConversionError("the current Kernel enricher supports exactly one part and one staff")
        with tempfile.NamedTemporaryFile("w", suffix=".musicxml", encoding="utf-8") as parse_file:
            parse_file.write(source_xml)
            parse_file.flush()
            score = converter.parse(parse_file.name, forceSource=True)
        ensemble = _ensemble(score)
        declared = _declared_keys(xml_root)
        key_decision = _key_decision(declared, ensemble)
        manifest["key_analysis"] = {
            "declared": declared,
            "ensemble": ensemble,
            "decision": key_decision,
        }
        melody, score_pitches, melody_heuristic = _melody_and_pitches(score)
        harmony_roots = []
        for item in score.flatten().getElementsByClass(harmony.Harmony):
            if item.root() is not None:
                harmony_roots.append(_stock_pitch(item.root(), octave=4))
        requested_pitches = _unique_pitches([*score_pitches, *harmony_roots])
        request = {
            "schema": "melo.stock-musicxml-analysis.v1",
            "tonic": key_decision["tonic"],
            "mode_rotation": key_decision["mode_rotation"],
            "melody": [asdict(pitch) for pitch in melody],
            "pitches": [asdict(pitch) for pitch in requested_pitches],
        }
        kernel = _run_kernel(project_root, request)
        normalized_tonic = kernel["tonic"]
        requested_tonic = key_decision["tonic"]
        if any(
            normalized_tonic[field] != requested_tonic[field]
            for field in ("step", "alter")
        ):
            raise ConversionError(
                "the derived tonic label disagrees with the declared tonic spelling: "
                f"{normalized_tonic['label']} versus {key_decision['conventional_tonic']}; this "
                "would misclassify the source tonic lattice identity"
            )
        projection_map = {
            (item["step"], item["alter"], item["octave"]): item["nGen"]
            for item in kernel["pitches"]
        }
        manifest["melody_analysis"] = {
            "selection": melody_heuristic,
            "note_count": len(melody),
            "tonic_ambit": kernel["configuration"]["tonic_ambit"],
        }
        manifest["kernel"] = {
            "schema": kernel["schema"],
            "normalized_tonic": normalized_tonic,
            "reference_timeline": kernel["reference_timeline"],
            "configuration": kernel["configuration"],
        }
        manifest["chord_analysis"] = _chord_analysis(
            score, projection_map, key_decision["melo_mode"]
        )
        enriched = _enrich(project_root, source_xml, kernel)
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(enriched, encoding="utf-8")
        manifest["output"] = {
            "path": str(output.resolve()),
            "xml_sha256": hashlib.sha256(enriched.encode("utf-8")).hexdigest(),
            "source_preservation": "Kernel splice enrichment; no music21 or Partitura serialization",
        }
        manifest["status"] = "converted"
    except Exception as error:
        manifest["refusal"] = f"{type(error).__name__}: {error}"
    analysis_output.parent.mkdir(parents=True, exist_ok=True)
    analysis_output.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return manifest
