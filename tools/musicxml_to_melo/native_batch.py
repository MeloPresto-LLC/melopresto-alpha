# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

"""Run MeloPresto Score conversion, render, and semantic round-trip gates."""

from __future__ import annotations

import argparse
import json
import subprocess
import time
from collections import Counter
from fractions import Fraction
from pathlib import Path

from typing import Any

from lxml import etree

from .native_source import score_process_environment
from .preanalyzed_satb import MELO, _local, _validate


SCHEMA = "melo.musicxml-to-melo.native-batch-result.v1"
J = f"{{{MELO}}}"


def discover_musescore(explicit: Path | None = None) -> Path:
    """Resolve a preserved MeloPresto Score executable without changing its build."""
    candidates: list[Path] = []
    if explicit is not None:
        candidates.append(explicit)
    else:
        anchors = (Path.cwd().resolve(), Path(__file__).resolve())
        relative_executables = (
            Path("GitHub/melopresto-score/build.release/src/app/mscore.app/Contents/MacOS/mscore"),
            Path("GitHub/melopresto-score/build.install/mscore.app/Contents/MacOS/mscore"),
            Path("melopresto-score/build.release/src/app/mscore.app/Contents/MacOS/mscore"),
            Path("melopresto-score/build.install/mscore.app/Contents/MacOS/mscore"),
        )
        for anchor in anchors:
            base = anchor if anchor.is_dir() else anchor.parent
            for parent in (base, *base.parents):
                candidates.extend(parent / relative for relative in relative_executables)
    seen: set[Path] = set()
    for candidate in candidates:
        resolved = candidate.expanduser().resolve()
        if resolved in seen:
            continue
        seen.add(resolved)
        if resolved.is_file():
            return resolved
    if explicit is not None:
        raise FileNotFoundError(f"MeloPresto Score binary not found: {explicit}")
    raise FileNotFoundError("MeloPresto Score binary was not found; pass --musescore")


def _duration(element: etree._Element, divisions: int) -> Fraction:
    child = next((item for item in element if _local(item) == "duration"), None)
    if child is None or child.text is None:
        return Fraction(0)
    return Fraction(int(child.text.strip()), divisions)


def _element_value(element: etree._Element) -> tuple[Any, ...]:
    text = (element.text or "").strip()
    if _local(element) in {"generator-cents", "period-cents"} and text:
        text = str(Fraction(text))
    attributes = dict(element.attrib)
    if _local(element) == "staff-state":
        # The MusicXML reader assigns an omitted number to the first staff.
        attributes.setdefault("number", "1")
    return (
        _local(element),
        tuple(sorted(attributes.items())),
        text,
        tuple(_element_value(child) for child in element),
    )


def _snapshot(path: Path) -> dict[str, Any]:
    root = etree.parse(str(path)).getroot()
    if any(isinstance(item.tag, str) and item.tag.startswith('{urn:melopresto:musicxml:4}') for item in root.iter()):
        raise ValueError('Native validation requires version 5; regenerate the source analysis')
    part_list = next((item for item in root if _local(item) == "part-list"), None)
    part_labels = []
    if part_list is not None:
        for score_part in (item for item in part_list if _local(item) == "score-part"):
            name = next((item for item in score_part if _local(item) == "part-name"), None)
            abbreviation = next((item for item in score_part if _local(item) == "part-abbreviation"), None)
            part_labels.append(
                (
                    (name.text or "").strip() if name is not None else "",
                    (abbreviation.text or "").strip() if abbreviation is not None else "",
                )
            )
    states = []
    active_states = {}
    chords = []
    chord_evidence = []
    pitches = []
    divisions = 1
    for part_index, part in enumerate(item for item in root if _local(item) == "part"):
        divisions = 1
        for measure_index, measure in enumerate(item for item in part if _local(item) == "measure"):
            cursor = Fraction(0)
            last_note_onset = Fraction(0)
            for item in measure:
                name = _local(item)
                if name == "attributes":
                    division = next((child for child in item if _local(child) == "divisions"), None)
                    if division is not None and division.text:
                        divisions = int(division.text.strip())
                    for state in item:
                        if state.tag == J + "staff-state":
                            value = _element_value(state)
                            staff = (part_index, state.get("number", "1"))
                            # Identical repeated declarations do not change the effective state.
                            if active_states.get(staff) != value:
                                states.append((part_index, measure_index, str(cursor), value))
                                active_states[staff] = value
                elif name == "backup":
                    cursor -= _duration(item, divisions)
                elif name == "forward":
                    cursor += _duration(item, divisions)
                elif name == "harmony":
                    offset = next((child for child in item if _local(child) == "offset"), None)
                    local_offset = cursor
                    if offset is not None and offset.text:
                        local_offset += Fraction(offset.text.strip()) / divisions
                    for proof in item.iter(J + "chord-evidence"):
                        chord_evidence.append((part_index, measure_index, str(local_offset), proof.get("origin"),
                                               json.loads(proof.text or "")))
                    for chord_name in item.iter(J + "chord-name"):
                        chords.append((part_index, measure_index, str(local_offset), chord_name.text or ""))
                elif name == "note":
                    onset = last_note_onset if any(_local(child) == "chord" for child in item) else cursor
                    pitch = next((child for child in item if _local(child) == "pitch"), None)
                    melo_pitch = next((child for child in item if child.tag == J + "pitch"), None)
                    if pitch is not None and melo_pitch is not None:
                        conventional = (
                            next((child.text or "" for child in pitch if _local(child) == "step"), ""),
                            next((child.text or "0" for child in pitch if _local(child) == "alter"), "0"),
                            next((child.text or "" for child in pitch if _local(child) == "octave"), ""),
                        )
                        pitches.append(
                            (
                                part_index,
                                measure_index,
                                str(onset),
                                conventional,
                                tuple(sorted(melo_pitch.attrib.items())),
                            )
                        )
                    if not any(_local(child) == "chord" for child in item):
                        last_note_onset = cursor
                        cursor += _duration(item, divisions)
    melody = next(root.iter(J + "melody-part"), None)
    return {
        "reference_timeline": [_element_value(item) for item in root.findall(J + "reference-timeline")],
        "states": states,
        "chords": chords,
        "chord_evidence": chord_evidence,
        "pitches": sorted(pitches),
        "melody_part": (melody.text or "").strip() if melody is not None else "soprano",
        "part_labels": part_labels,
    }


def _convert(musescore: Path, source: Path, output: Path) -> None:
    output.parent.mkdir(parents=True, exist_ok=True)
    completed = subprocess.run(
        [str(musescore), "-o", str(output), str(source)],
        capture_output=True,
        env=score_process_environment(),
        text=True,
        timeout=180,
        check=False,
    )
    if completed.returncode != 0 or not output.exists() or output.stat().st_size == 0:
        detail = completed.stderr.strip() or completed.stdout.strip() or "no output was created"
        raise RuntimeError(f"MeloPresto Score conversion failed: {detail}")


def run_native_batch(batch_summary: Path, output_root: Path, musescore: Path | None = None) -> dict[str, Any]:
    musescore = discover_musescore(musescore)
    batch = json.loads(batch_summary.read_text(encoding="utf-8"))
    receipts = []
    started = time.time()
    for source_receipt in batch["receipts"]:
        if source_receipt["status"] != "converted" or not source_receipt["output_path"]:
            continue
        work_id = source_receipt["work_id"]
        source = Path(source_receipt["output_path"])
        work_root = output_root / work_id
        native = work_root / f"{work_id}.meloscore"
        roundtrip = work_root / f"{work_id}.roundtrip.musicxml"
        pdf = work_root / f"{work_id}.pdf"
        receipt: dict[str, Any] = {"work_id": work_id, "source": str(source.resolve())}
        try:
            _convert(musescore, source, native)
            _convert(musescore, native, roundtrip)
            _convert(musescore, native, pdf)
            before = _snapshot(source)
            after = _snapshot(roundtrip)
            semantic = {key: before[key] == after[key] for key in before}
            validation = _validate(roundtrip)
            receipt.update(
                {
                    "status": "passed" if all(semantic.values()) and all(item["passed"] for item in validation.values()) else "failed",
                    "semantic_roundtrip": semantic,
                    "validation": validation,
                    "native_path": str(native.resolve()),
                    "roundtrip_path": str(roundtrip.resolve()),
                    "pdf_path": str(pdf.resolve()),
                }
            )
        except Exception as error:
            receipt.update({"status": "failed", "error": str(error)})
        receipts.append(receipt)
        work_root.mkdir(parents=True, exist_ok=True)
        (work_root / "native-receipt.json").write_text(
            json.dumps(receipt, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
    result = {
        "schema": SCHEMA,
        "batch_summary": str(batch_summary.resolve()),
        "musescore": str(musescore.resolve()),
        "work_count": len(receipts),
        "status_counts": dict(sorted(Counter(item["status"] for item in receipts).items())),
        "elapsed_seconds": round(time.time() - started, 6),
        "receipts": receipts,
    }
    output_root.mkdir(parents=True, exist_ok=True)
    (output_root / "native-batch-summary.json").write_text(
        json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--batch-summary", type=Path, required=True)
    parser.add_argument("--output-root", type=Path, required=True)
    parser.add_argument("--musescore", type=Path)
    args = parser.parse_args()
    result = run_native_batch(args.batch_summary, args.output_root, args.musescore)
    print(json.dumps({key: result[key] for key in ("work_count", "status_counts", "elapsed_seconds")}, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
