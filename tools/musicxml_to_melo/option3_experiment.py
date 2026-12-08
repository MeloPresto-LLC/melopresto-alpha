# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0

"""Freeze and validate the Option 3 SATB conversion experiment manifest."""

from __future__ import annotations

import argparse
import hashlib
import json
import random
import re
import zipfile
from collections import Counter, defaultdict
from pathlib import Path

from typing import Any, Iterable
from xml.etree import ElementTree


SCHEMA = "melo.musicxml-to-melo.option3-manifest.v1"
SEED = "JiMS-Option3-2026-08-25-v1"
COHORT_COUNTS = {"calibration": 40, "learning": 260, "confirmation": 100}
GOUDIMEL_COUNTS = {"calibration": 8, "learning": 25, "confirmation": 8}
TREATMENTS = (
    "deterministic",
    "ai-adjudication",
    "adversarial-critic",
    "ai-plus-adversarial",
)
KEY_RE = re.compile(r"(?:^|\s)([A-Ga-g](?:[#b-])?):(?=\s)")
MEASURE_RE = re.compile(r"^m(\d+)(?:var\d+)?(?:\s|$)")
BEAT_RE = re.compile(r"\bb(\d+(?:\.\d+)?)\b")


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _seed_int(label: str) -> int:
    return int.from_bytes(hashlib.sha256(f"{SEED}:{label}".encode()).digest()[:8], "big")


def _score_root(path: Path) -> ElementTree.Element:
    if path.suffix.lower() != ".mxl":
        return ElementTree.parse(path).getroot()
    with zipfile.ZipFile(path) as archive:
        container = ElementTree.fromstring(archive.read("META-INF/container.xml"))
        rootfile = next(element for element in container.iter() if element.tag.endswith("rootfile"))
        return ElementTree.fromstring(archive.read(rootfile.attrib["full-path"]))


def _local(tag: str) -> str:
    return tag.rsplit("}", 1)[-1]


def _score_features(path: Path) -> dict[str, Any]:
    try:
        root = _score_root(path)
    except ElementTree.ParseError:
        from music21 import converter

        score = converter.parse(path, forceSource=True)
        return {
            "source_format": path.suffix.lower().lstrip("."),
            "part_count": len(score.parts),
            "measure_count": max((len(part.getElementsByClass("Measure")) for part in score.parts), default=0),
            "voice_tokens": [],
            "key_signature_fifths": [],
            "has_repeats": bool(score.recurse().getElementsByClass("Repeat")),
            "has_endings": bool(score.recurse().getElementsByClass("RepeatBracket")),
            "pitched_note_count": len(score.flatten().notes),
        }
    parts = [element for element in root if _local(element.tag) == "part"]
    measures = [sum(1 for child in part if _local(child.tag) == "measure") for part in parts]
    voices = sorted({(element.text or "").strip() for element in root.iter() if _local(element.tag) == "voice"})
    fifths = sorted({(element.text or "").strip() for element in root.iter() if _local(element.tag) == "fifths"})
    return {
        "source_format": path.suffix.lower().lstrip("."),
        "part_count": len(parts),
        "measure_count": max(measures, default=0),
        "voice_tokens": voices,
        "key_signature_fifths": fifths,
        "has_repeats": any(_local(element.tag) == "repeat" for element in root.iter()),
        "has_endings": any(_local(element.tag) == "ending" for element in root.iter()),
        "pitched_note_count": sum(1 for element in root.iter() if _local(element.tag) == "pitch"),
    }


def _analysis_features(path: Path) -> dict[str, Any]:
    text = path.read_text(encoding="utf-8-sig")
    event_lines = []
    keys: list[str] = []
    mid_measure_key_changes = 0
    previous: str | None = None
    for raw in text.splitlines():
        line = raw.strip()
        if not MEASURE_RE.match(line):
            continue
        event_lines.append(line)
        beat_positions = [(match.start(), float(match.group(1))) for match in BEAT_RE.finditer(line)]
        for match in KEY_RE.finditer(line):
            key = match.group(1)
            if key != previous:
                beat = 1.0
                for position, candidate in beat_positions:
                    if position < match.start():
                        beat = candidate
                if previous is not None and beat != 1.0:
                    mid_measure_key_changes += 1
                keys.append(key)
                previous = key
    return {
        "event_line_count": len(event_lines),
        "tonal_state_count": len(keys),
        "distinct_tonal_state_count": len(set(keys)),
        "mid_measure_tonal_change_count": mid_measure_key_changes,
        "has_variants": "var" in text,
    }


def _difficulty(score: dict[str, Any], analysis: dict[str, Any]) -> int:
    return (
        abs(score["part_count"] - 4) * 10_000
        + int(score["source_format"] not in {"mxl", "musicxml", "xml"}) * 100_000
        + analysis["mid_measure_tonal_change_count"] * 100
        + max(0, analysis["tonal_state_count"] - 1) * 20
        + analysis["distinct_tonal_state_count"] * 10
        + score["measure_count"]
        + analysis["event_line_count"]
        + int(score["has_repeats"]) * 25
        + int(score["has_endings"]) * 25
        + int(analysis["has_variants"]) * 50
    )


def _candidate(
    *,
    work_id: str,
    title: str,
    composer: str,
    analysis_path: Path,
    score_path: Path,
    analysis_revision: str,
    score_revision: str,
    score_source: str,
    score_rights: str = "source-specific-review-required",
) -> dict[str, Any]:
    score = _score_features(score_path)
    analysis = _analysis_features(analysis_path)
    score_digest = _sha256(score_path)
    return {
        "work_id": work_id,
        "title": title,
        "composer": composer,
        "analysis_path": str(analysis_path.resolve()),
        "analysis_sha256": _sha256(analysis_path),
        "analysis_revision": analysis_revision,
        "score_path": str(score_path.resolve()),
        "score_sha256": score_digest,
        "score_revision": score_revision,
        "score_source": score_source,
        "rights": {"analysis": "CC-BY-SA-4.0", "score": score_rights},
        "voice_roles": ["soprano", "alto", "tenor", "bass"],
        "melody_part": "soprano",
        "related_group": f"score-sha256:{score_digest}",
        "score_features": score,
        "analysis_features": analysis,
        "difficulty_score": _difficulty(score, analysis),
        "status": "assigned",
        "attempts": [],
    }


def inventory(when: Path, goudimel_scores: Path) -> list[dict[str, Any]]:
    from music21 import corpus

    bach_root = when / "Corpus/Early_Choral/Bach,_Johann_Sebastian/Chorales"
    goudimel_root = when / "Corpus/Early_Choral/Goudimel,_Claude/Psalmes"
    analysis_revision = _git_head(when)
    goudimel_score_revision = _git_head(goudimel_scores)
    candidates = []
    for directory in sorted(bach_root.iterdir()):
        analysis_path = directory / "analysis.txt"
        remote_path = directory / "remote.json"
        if not analysis_path.exists() or not remote_path.exists():
            continue
        metadata = json.loads(remote_path.read_text(encoding="utf-8"))
        work = metadata["music21"][0].removesuffix(".mxl")
        resolved = corpus.getWork(f"bach/{work}")
        score_path = Path(resolved[0] if isinstance(resolved, list) else resolved)
        candidates.append(
            _candidate(
                work_id=f"bach-chorale-{directory.name}",
                title=metadata.get("text") or metadata.get("tune") or f"Bach chorale {directory.name}",
                composer="Bach, Johann Sebastian",
                analysis_path=analysis_path,
                score_path=score_path,
                analysis_revision=analysis_revision,
                score_revision="music21-10.5.0-bundled-corpus",
                score_source=f"music21:bach/{work}",
            )
        )
    for directory in sorted(goudimel_root.iterdir()):
        analysis_path = directory / "analysis.txt"
        if not analysis_path.exists():
            continue
        score_path = goudimel_scores / f"Pseaumes/{directory.name}/Goudimel_{directory.name}_modern.mxl"
        if not score_path.exists():
            raise ValueError(f"missing recovered Goudimel score for Psalm {directory.name}")
        candidates.append(
            _candidate(
                work_id=f"goudimel-psalm-{directory.name}",
                title=f"Psalm {int(directory.name)}",
                composer="Goudimel, Claude",
                analysis_path=analysis_path,
                score_path=score_path,
                analysis_revision=analysis_revision,
                score_revision=goudimel_score_revision,
                score_source=f"Chorale-Corpus/Goudimel_C:Pseaumes/{directory.name}/Goudimel_{directory.name}_modern.mxl",
                score_rights="CC-BY-NC-SA-4.0",
            )
        )
    return candidates


def _git_head(root: Path) -> str:
    import subprocess

    return subprocess.run(
        ["git", "-C", str(root), "rev-parse", "HEAD"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()


def _choose_population(candidates: list[dict[str, Any]]) -> list[dict[str, Any]]:
    bach = [item for item in candidates if item["composer"].startswith("Bach")]
    goudimel = [item for item in candidates if item["composer"].startswith("Goudimel")]
    if len(bach) != 371 or len(goudimel) != 41:
        raise ValueError(f"expected 371 Bach and 41 Goudimel candidates, found {len(bach)} and {len(goudimel)}")
    selected = sorted(
        candidates,
        key=lambda item: (item["difficulty_score"], item["score_sha256"], item["work_id"]),
    )[:400]
    if len(selected) != 400:
        raise AssertionError("population selection did not produce 400 works")
    return selected


def _groups(rows: Iterable[dict[str, Any]]) -> list[list[dict[str, Any]]]:
    grouped: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for row in rows:
        grouped[row["related_group"]].append(row)
    return list(grouped.values())


def _assign_exact(groups: list[list[dict[str, Any]]], capacities: dict[str, int], label: str) -> None:
    rng = random.Random(_seed_int(label))
    ordered = groups[:]
    rng.shuffle(ordered)
    ordered.sort(key=len, reverse=True)
    remaining = dict(capacities)
    for group in ordered:
        size = len(group)
        choices = [name for name, count in remaining.items() if count >= size]
        if not choices:
            raise ValueError(f"cannot assign related group of {size} under {remaining}")
        choices.sort(key=lambda name: (-remaining[name], _seed_int(f"{label}:{group[0]['work_id']}:{name}")))
        chosen = choices[0]
        for row in group:
            row[label] = chosen
        remaining[chosen] -= size
    if any(remaining.values()):
        raise ValueError(f"assignment left nonzero capacities: {remaining}")


def assign(candidates: list[dict[str, Any]]) -> list[dict[str, Any]]:
    selected = _choose_population(candidates)
    goudimel = [item for item in selected if item["composer"].startswith("Goudimel")]
    bach_strict = [
        item
        for item in selected
        if item["composer"].startswith("Bach") and item["score_features"]["part_count"] == 4
    ]
    bach_expanded = [
        item
        for item in selected
        if item["composer"].startswith("Bach") and item["score_features"]["part_count"] != 4
    ]
    if (len(goudimel), len(bach_strict), len(bach_expanded)) != (41, 349, 10):
        raise ValueError("selected strata differ from the preregistered 41/349/10 composition")
    _assign_exact(_groups(goudimel), GOUDIMEL_COUNTS, "cohort")
    _assign_exact(
        _groups(bach_strict),
        {"calibration": 30, "learning": 229, "confirmation": 90},
        "cohort",
    )
    _assign_exact(
        _groups(bach_expanded),
        {"calibration": 2, "learning": 6, "confirmation": 2},
        "cohort",
    )
    calibration_goudimel = [item for item in goudimel if item["cohort"] == "calibration"]
    calibration_strict = [item for item in bach_strict if item["cohort"] == "calibration"]
    calibration_expanded = [item for item in bach_expanded if item["cohort"] == "calibration"]
    _assign_exact(_groups(calibration_goudimel), {batch: 1 for batch in range(1, 9)}, "calibration_batch")
    _assign_exact(
        _groups(calibration_strict),
        {batch: 4 if batch <= 6 else 3 for batch in range(1, 9)},
        "calibration_batch",
    )
    _assign_exact(_groups(calibration_expanded), {7: 1, 8: 1}, "calibration_batch")
    learning_goudimel = [item for item in goudimel if item["cohort"] == "learning"]
    learning_strict = [item for item in bach_strict if item["cohort"] == "learning"]
    learning_expanded = [item for item in bach_expanded if item["cohort"] == "learning"]
    _assign_exact(
        _groups(learning_goudimel),
        dict(zip(TREATMENTS, (7, 6, 6, 6), strict=True)),
        "treatment",
    )
    _assign_exact(
        _groups(learning_strict),
        dict(zip(TREATMENTS, (57, 57, 58, 57), strict=True)),
        "treatment",
    )
    _assign_exact(
        _groups(learning_expanded),
        dict(zip(TREATMENTS, (1, 2, 1, 2), strict=True)),
        "treatment",
    )
    for item in selected:
        if item["cohort"] != "learning":
            item["treatment"] = "not-applicable"
        if item["cohort"] != "calibration":
            item["calibration_batch"] = None
    selected.sort(key=lambda item: item["work_id"])
    return selected


def manifest(when: Path, goudimel_scores: Path) -> dict[str, Any]:
    rows = assign(inventory(when, goudimel_scores))
    result = {
        "schema": SCHEMA,
        "seed": SEED,
        "population_rule": "the 400 lowest preregistered-difficulty candidates from 371 Bach and 41 Goudimel score-analysis pairs",
        "cohort_targets": COHORT_COUNTS,
        "goudimel_cohort_targets": GOUDIMEL_COUNTS,
        "learning_treatment_targets": {name: 65 for name in TREATMENTS},
        "works": rows,
    }
    result["manifest_sha256"] = manifest_digest(result)
    validate(result)
    return result


def manifest_digest(data: dict[str, Any]) -> str:
    copied = dict(data)
    copied.pop("manifest_sha256", None)
    encoded = json.dumps(copied, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(encoded).hexdigest()


def validate(data: dict[str, Any]) -> None:
    if data.get("schema") != SCHEMA or data.get("seed") != SEED:
        raise ValueError("manifest schema or seed differs from the preregistration")
    rows = data.get("works")
    if not isinstance(rows, list) or len(rows) != 400:
        raise ValueError("manifest must contain exactly 400 works")
    ids = [row["work_id"] for row in rows]
    if len(ids) != len(set(ids)):
        raise ValueError("duplicate work identifiers")
    if Counter(row["cohort"] for row in rows) != Counter(COHORT_COUNTS):
        raise ValueError("cohort counts do not match the preregistration")
    calibration = [row for row in rows if row["cohort"] == "calibration"]
    if Counter(row["calibration_batch"] for row in calibration) != Counter({batch: 5 for batch in range(1, 9)}):
        raise ValueError("calibration mini-batch counts do not match the preregistration")
    learning = [row for row in rows if row["cohort"] == "learning"]
    if Counter(row["treatment"] for row in learning) != Counter({name: 65 for name in TREATMENTS}):
        raise ValueError("learning treatment counts do not match the preregistration")
    group_cohorts: dict[str, set[str]] = defaultdict(set)
    group_treatments: dict[str, set[str]] = defaultdict(set)
    for row in rows:
        group_cohorts[row["related_group"]].add(row["cohort"])
        if row["cohort"] == "learning":
            group_treatments[row["related_group"]].add(row["treatment"])
        for field in ("analysis_path", "score_path"):
            if not Path(row[field]).is_file():
                raise ValueError(f"missing {field} for {row['work_id']}")
    if any(len(values) != 1 for values in group_cohorts.values()):
        raise ValueError("a related score group crosses cohort boundaries")
    if any(len(values) != 1 for values in group_treatments.values()):
        raise ValueError("a related score group crosses learning treatments")
    if data.get("manifest_sha256") != manifest_digest(data):
        raise ValueError("manifest digest does not match its content")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)
    freeze = subparsers.add_parser("freeze")
    freeze.add_argument("--when-in-rome-root", type=Path, required=True)
    freeze.add_argument("--goudimel-score-root", type=Path, required=True)
    freeze.add_argument("--output", type=Path, required=True)
    check = subparsers.add_parser("validate")
    check.add_argument("manifest", type=Path)
    args = parser.parse_args()
    if args.command == "freeze":
        data = manifest(args.when_in_rome_root, args.goudimel_score_root)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        print(f"frozen {len(data['works'])} works: {data['manifest_sha256']}")
        return 0
    data = json.loads(args.manifest.read_text(encoding="utf-8"))
    validate(data)
    print(f"valid {len(data['works'])} works: {data['manifest_sha256']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
