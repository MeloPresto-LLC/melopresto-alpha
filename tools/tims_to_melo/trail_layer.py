#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""The trails layer: fitted trails as first-class canonical corpus data.

Owner instruction of 2026-08-06: a fitted trail must live beside the chord
names in the canonical authority, not only inside a report file. This module
turns the fitted artifacts of the trail fleet into `data/trails.json`, one
record per fitted trail, of record schema `melo-trails/v1`.

What this module does NOT do: it never re-fits a trail. Trail fitting lives
in `tools/tims_to_melo/trail_probe_v2.py`, segmentation in
`tools/tims_to_melo/trail_segments.py`, and the fleet run in
`tools/tims_to_melo/trail_fleet.py`. This module ingests what those wrote
and LINKS it to the authority.

The load-bearing link is the ordered list of chord-token identifiers a trail
covers. A fitted artifact records its span as a row interval over the
composition's OBSERVATION sequence — the time-ordered chords that survive
the stage-1 vertical reduction of `trail_probe.passage_observations` — and
each observation carries the `source_location` string that the canonical
chord tokens also carry. Re-deriving that observation sequence (a
deterministic read of the source tables, not a re-fit) therefore names the
exact chord token behind every station of every trail, in order. A chord
resolves to its station by position in `chord_token_ids`; a trail resolves
to its chords by reading that list.

Two scopes of record are emitted:

- `residue_passage`: one of the 69 fitted residue passages of the fleet run,
  carrying the probe's classification, legs, corridor transits, cusp value,
  and its chord-exact segmentation;
- `whole_piece`: one of the whole-piece segmentation profiles, carrying the
  tonal bookends, the trail interior, and the chord-exact seams between
  them. A profile with no trail interior is not a trail and is refused.

Command line, consistent with the other tools in this directory::

    python3 -m tools.tims_to_melo.trail_layer \\
        --fleet-dir <fitted-trail-artifact-directory> \\
        --source-root <read-only-corpus-snapshot> \\
        --authority-root <restricted-canonical-authority> \\
        --adjudications research/tims_to_melopresto/adjudications.json \\
        --summary-output <summary-path>

Every path is explicit and has no default, so restricted local data can never
accidentally default into Git. The concrete local paths for this workstream
are named in `research/tims_to_melopresto/reports/trail-layer.md`.
"""

from __future__ import annotations

import argparse
import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Iterator, Optional, Sequence

#: The record schema this module writes. The file envelope stays the
#: authority-wide `melo-tims-to-melo/v1`; every row names its own record
#: schema so a consumer can version trails independently.
TRAIL_SCHEMA_VERSION = "melo-trails/v1"

#: The v0.1 taxonomy: (a) closed circuit in window, (b) closed circuit with
#: excursion, (c) drift, (d) hybrid, (e) open. "open" became the canonical
#: fifth type by owner ruling 2a of 2026-08-06; it was the classifier's honest
#: extra value before that.
TRAIL_TYPES = ("a", "b", "c", "d", "open")

TRAIL_TYPE_NAMES = {
    "a": "closed circuit in window",
    "b": "closed circuit with excursion",
    "c": "drift",
    "d": "hybrid",
    "open": "open",
}

SCOPES = ("residue_passage", "whole_piece")

#: Windowed neo-Riemannian applicability scores were computed during the
#: fleet run but only their seam list was persisted, so a trail record
#: reports the seams and an explicitly null score rather than inventing one.
APPLICABILITY_SCORE_BASIS = (
    "windowed neo-Riemannian applicability scores were not persisted by the "
    "trail-fleet run; only the seam list survives in the fitted artifact"
)

TRAIL_PROVENANCE_CONSUMER = "trail_interpretation"


# --------------------------------------------------------------------------
# The work link: one composition's ordered observations and chord tokens
# --------------------------------------------------------------------------


@dataclass(frozen=True)
class WorkLink:
    """One composition's join between observation rows and chord tokens."""

    composition: str
    work_id: str
    analysis_id: str
    corpus_id: str
    provenance: dict
    #: Chord-token identifiers, one per observation row, in time order.
    token_ids: list = field(default_factory=list)
    #: The parallel `source_location` strings, in the same order.
    source_locations: list = field(default_factory=list)

    def slice(self, start: int, end: int) -> tuple[list, list]:
        """The token identifiers and source locations of rows `start..end`."""
        if start < 0 or end < start:
            raise ValueError(f"{self.composition}: malformed row interval {(start, end)}")
        if end >= len(self.token_ids):
            raise ValueError(
                f"{self.composition}: row interval {(start, end)} runs past the "
                f"{len(self.token_ids)} linked rows of the work"
            )
        return (
            list(self.token_ids[start : end + 1]),
            list(self.source_locations[start : end + 1]),
        )


def trail_identifier(analysis_id: str, scope: str, row_interval: Sequence[int]) -> str:
    """A stable identifier for one fitted trail within one analysis."""
    if scope not in SCOPES:
        raise ValueError(f"unknown trail scope {scope!r}")
    kind = "passage" if scope == "residue_passage" else "whole"
    start, end = int(row_interval[0]), int(row_interval[1])
    return f"trail:{analysis_id}:{kind}:{start}-{end}"


# --------------------------------------------------------------------------
# Record assembly
# --------------------------------------------------------------------------


def _cusp_block(fitted: Optional[dict], context: dict) -> dict:
    cusp = (fitted or {}).get("cusp") or {}
    return {
        "passage_cusp_per_chord": cusp.get("cusp_per_chord"),
        "passage_cusp_total": cusp.get("cusp_total"),
        "free_description_length": cusp.get("free_description_length"),
        "static_description_length": cusp.get("static_description_length"),
        "static_center_label": cusp.get("static_center_label"),
        "composition_cusp_per_chord": context.get("cusp_per_chord"),
        "composition_cusp_basis": context.get("basis"),
    }


def _applicability_block(
    fitted: Optional[dict], context: dict, cusp_cutoff: Optional[float]
) -> dict:
    return {
        "seams": list((fitted or {}).get("applicability_seams") or []),
        "score": None,
        "score_basis": APPLICABILITY_SCORE_BASIS,
        "literature_verdict": context.get("verdict"),
        "literature_source": context.get("source"),
        "owner_listed": bool(context.get("owner_listed")),
        "cusp_cutoff": cusp_cutoff,
    }


def _segment_block(segment: dict, offset: int, token_ids: Sequence[str]) -> dict:
    """One segment, with its span and chord references in ABSOLUTE rows.

    A segmentation artifact numbers its segments from the start of the span
    it segmented, so a passage's segments are relative; `offset` lifts them
    to the composition's own row numbering, which is what the chord-token
    identifiers are indexed by.
    """
    relative_start = int(segment["row_interval"][0])
    relative_end = int(segment["row_interval"][1])
    start, end = relative_start + offset, relative_end + offset
    return {
        "kind": segment["kind"],
        "role": segment.get("role"),
        "row_interval": [start, end],
        "mn_range": list(segment.get("mn_range") or []),
        "n_chords": segment.get("n_chords"),
        "home_center_label": segment.get("home_center_label"),
        "notated_key": segment.get("notated_key"),
        "notated_local_key": segment.get("notated_local_key"),
        "token_string": segment.get("token_string"),
        "trail_type": segment.get("trail_type"),
        "net_displacement_fifths": segment.get("net_displacement_fifths"),
        "chord_token_id_start": token_ids[start] if start < len(token_ids) else None,
        "chord_token_id_end": token_ids[end] if end < len(token_ids) else None,
    }


def _seam_block(seam: dict, offset: int, token_ids: Sequence[str]) -> dict:
    """One chord-exact seam, lifted to the composition's own row numbering."""
    absolute = int(seam["row_index"]) + offset
    return {
        "row_index": absolute,
        "mn": seam.get("mn"),
        "onset": seam.get("onset"),
        "direction": seam.get("direction"),
        "home_center_label": seam.get("home_center_label"),
        "notated_key": seam.get("notated_key"),
        "notated_local_key": seam.get("notated_local_key"),
        "moved": seam.get("moved"),
        "chord_token_id": (
            token_ids[absolute] if 0 <= absolute < len(token_ids) else None
        ),
    }


def passage_trail_record(
    fitted: dict,
    segmented: Optional[dict],
    link: WorkLink,
    context: dict,
    cusp_cutoff: Optional[float] = None,
) -> dict:
    """One `residue_passage` trail record from a fitted fleet artifact."""
    start, end = int(fitted["row_interval"][0]), int(fitted["row_interval"][1])
    token_ids, locations = link.slice(start, end)
    segmented = segmented or {}
    segments = segmented.get("segments") or []
    seams = segmented.get("seams") or []
    return {
        "trail_id": trail_identifier(link.analysis_id, "residue_passage", (start, end)),
        "trail_schema_version": TRAIL_SCHEMA_VERSION,
        "scope": "residue_passage",
        "composition": link.composition,
        "work_id": link.work_id,
        "analysis_id": link.analysis_id,
        "corpus_id": link.corpus_id,
        "row_interval": [start, end],
        "source_location_start": locations[0],
        "source_location_end": locations[-1],
        "mn_range": list(fitted.get("mn_range") or []),
        "n_chords": fitted.get("n_chords", len(token_ids)),
        "token_string": fitted.get("trail_tokens"),
        "token_refusal": fitted.get("trail_token_refusal"),
        "trail_type": fitted.get("trail_type"),
        "trail_type_name": fitted.get(
            "trail_type_name", TRAIL_TYPE_NAMES.get(fitted.get("trail_type"))
        ),
        "type_note": fitted.get("type_note"),
        "net_displacement_fifths": fitted.get("net_displacement_fifths"),
        "out_leg": list(fitted.get("out_leg") or []),
        "home_leg": list(fitted.get("home_leg") or []),
        "corridor_transits": list(fitted.get("corridor_transits") or []),
        "torus_orbits": list(fitted.get("torus_orbits") or []),
        "pointset_stations": list(fitted.get("pointset_stations") or []),
        "segment_pattern": segmented.get("pattern"),
        "notated_global_key": segmented.get("notated_global_key"),
        "segments": [_segment_block(seg, start, link.token_ids) for seg in segments],
        "seams": [_seam_block(seam, start, link.token_ids) for seam in seams],
        "cusp": _cusp_block(fitted, context),
        "applicability": _applicability_block(fitted, context, cusp_cutoff),
        "chord_token_ids": token_ids,
        "provenance": dict(link.provenance),
    }


def whole_piece_trail_record(
    profile: dict,
    link: WorkLink,
    context: dict,
    cusp_cutoff: Optional[float] = None,
) -> Optional[dict]:
    """One `whole_piece` trail record, or None when no trail interior exists.

    A whole-piece profile whose segmentation is entirely functional carries
    no fitted trail; recording it as a trail would assert a journey the
    segmenter explicitly declined to find.
    """
    segments = profile.get("segments") or []
    interiors = [seg for seg in segments if seg.get("kind") == "trail_interior"]
    if not interiors:
        return None
    n_chords = int(profile["n_chords"])
    start, end = 0, n_chords - 1
    token_ids, locations = link.slice(start, end)
    interior = interiors[0]
    token_string = interior.get("token_string") or interior.get("trail_tokens")
    return {
        "trail_id": trail_identifier(link.analysis_id, "whole_piece", (start, end)),
        "trail_schema_version": TRAIL_SCHEMA_VERSION,
        "scope": "whole_piece",
        "composition": link.composition,
        "work_id": link.work_id,
        "analysis_id": link.analysis_id,
        "corpus_id": link.corpus_id,
        "row_interval": [start, end],
        "source_location_start": locations[0],
        "source_location_end": locations[-1],
        "mn_range": [
            (segments[0].get("mn_range") or [None])[0],
            (segments[-1].get("mn_range") or [None, None])[-1],
        ],
        "n_chords": n_chords,
        "token_string": token_string if len(interiors) == 1 else None,
        "token_refusal": interior.get("trail_token_refusal"),
        "trail_type": interior.get("trail_type"),
        "trail_type_name": TRAIL_TYPE_NAMES.get(interior.get("trail_type")),
        "type_note": (
            "whole-piece profile: the classification is the trail interior's; "
            "the tonal bookends are notated functionally from one home centre"
        ),
        "net_displacement_fifths": interior.get("net_displacement_fifths"),
        "out_leg": None,
        "home_leg": None,
        "corridor_transits": None,
        "torus_orbits": [],
        "pointset_stations": None,
        "segment_pattern": profile.get("pattern"),
        "notated_global_key": profile.get("notated_global_key"),
        "segments": [_segment_block(seg, 0, link.token_ids) for seg in segments],
        "seams": [_seam_block(seam, 0, link.token_ids) for seam in profile.get("seams") or []],
        "cusp": _cusp_block(None, context),
        "applicability": _applicability_block(None, context, cusp_cutoff),
        "chord_token_ids": token_ids,
        "provenance": dict(link.provenance),
    }


# --------------------------------------------------------------------------
# Reading the authority and the fitted artifacts
# --------------------------------------------------------------------------


def stream_rows(path: Path) -> Iterator[dict]:
    """Yield one authority row at a time without loading the whole file.

    The chord-token file of the restricted partition is roughly half a
    gigabyte on one physical line, so it is read incrementally.
    """
    decoder = json.JSONDecoder()
    chunk_size = 1 << 20
    with path.open("r", encoding="utf-8") as handle:
        buffer = handle.read(chunk_size)
        while '"rows"' not in buffer:
            chunk = handle.read(chunk_size)
            if not chunk:
                return
            buffer += chunk
        buffer = buffer[buffer.index("[", buffer.index('"rows"')) + 1 :]
        while True:
            buffer = buffer.lstrip()
            if not buffer:
                chunk = handle.read(chunk_size)
                if not chunk:
                    return
                buffer += chunk
                continue
            if buffer[0] == "]":
                return
            if buffer[0] == ",":
                buffer = buffer[1:]
                continue
            while True:
                try:
                    row, offset = decoder.raw_decode(buffer)
                    break
                except ValueError:
                    chunk = handle.read(chunk_size)
                    if not chunk:
                        raise
                    buffer += chunk
            yield row
            buffer = buffer[offset:]


def chord_token_index(path: Path, compositions: Sequence[str]) -> dict:
    """Map `source_location` to the chord-token row, for the given works."""
    prefixes = {}
    for composition in compositions:
        subcorpus, piece = composition.split("/", 1)
        prefixes[f"{subcorpus}/harmonies/{piece}.harmonies.tsv:"] = composition
    index: dict = {}
    for row in stream_rows(path):
        location = row.get("source_location")
        if not isinstance(location, str):
            continue
        for prefix in prefixes:
            if location.startswith(prefix):
                index[location] = row
                break
    return index


def observation_locations(
    source_root: Path, composition: str, adjudications: Optional[Path]
) -> list:
    """The composition's ordered observation `source_location` strings.

    This is the stage-1 vertical reduction of `trail_probe`, the same read a
    fitted artifact's row interval indexes into. It reads the source tables
    and fits nothing.
    """
    from tools.tims_to_melo.trail_probe import passage_observations

    subcorpus, piece = composition.split("/", 1)
    observations, _meta = passage_observations(
        source_root, subcorpus, piece, None, 0, adjudications
    )
    return [observation.location for observation in observations]


def build_work_link(
    composition: str,
    source_root: Path,
    adjudications: Optional[Path],
    tokens_by_location: dict,
) -> tuple[Optional[WorkLink], list]:
    """Join one composition's observations to its chord tokens.

    Returns the link and the list of observation source locations that no
    chord token resolves, so an unresolved reference is reported, never
    silently dropped.
    """
    locations = observation_locations(source_root, composition, adjudications)
    unresolved = [
        location for location in locations if location not in tokens_by_location
    ]
    if unresolved or not locations:
        return None, unresolved
    first = tokens_by_location[locations[0]]
    provenance = dict(first.get("provenance") or {})
    provenance["consumer"] = TRAIL_PROVENANCE_CONSUMER
    link = WorkLink(
        composition=composition,
        work_id=first["work_id"],
        analysis_id=first["analysis_id"],
        corpus_id=first["corpus_id"],
        provenance=provenance,
        token_ids=[tokens_by_location[location]["token_id"] for location in locations],
        source_locations=locations,
    )
    return link, unresolved


def load_fitted_artifacts(fleet_dir: Path) -> tuple[list, list, dict]:
    """The fitted passages, the whole-piece profiles, and the fleet summary."""
    passages = []
    for path in sorted(fleet_dir.glob("*.json")):
        payload = json.loads(path.read_text(encoding="utf-8"))
        if payload.get("schema_version") != "melo-trail-fleet/v1":
            continue
        segmented_path = fleet_dir / "segmented" / path.name
        segmented = (
            json.loads(segmented_path.read_text(encoding="utf-8"))
            if segmented_path.is_file()
            else None
        )
        passages.append((path.name, payload, segmented))
    wholes = []
    segmented_dir = fleet_dir / "segmented"
    if segmented_dir.is_dir():
        for path in sorted(segmented_dir.glob("whole__*.json")):
            wholes.append((path.name, json.loads(path.read_text(encoding="utf-8"))))
    summary_path = fleet_dir / "fleet_summary.json"
    summary = (
        json.loads(summary_path.read_text(encoding="utf-8"))
        if summary_path.is_file()
        else {}
    )
    return passages, wholes, summary


def build_rows(
    fleet_dir: Path,
    source_root: Path,
    authority_root: Path,
    adjudications: Optional[Path] = None,
) -> tuple[list, dict]:
    """Build every trail record, plus a summary of coverage and refusals."""
    passages, wholes, summary = load_fitted_artifacts(fleet_dir)
    contexts = {
        row["composition"]: row
        for row in (summary.get("residue_compositions") or [])
    }
    cusp_cutoff = (summary.get("cutoff") or {}).get("cutoff")
    compositions = sorted(
        {payload["composition"] for _name, payload, _seg in passages}
        | {payload["composition"] for _name, payload in wholes}
    )
    tokens_by_location = chord_token_index(
        authority_root / "data" / "chord-tokens.json", compositions
    )
    links: dict = {}
    unresolved_by_composition: dict = {}
    for composition in compositions:
        link, unresolved = build_work_link(
            composition, source_root, adjudications, tokens_by_location
        )
        if link is None:
            unresolved_by_composition[composition] = unresolved
            continue
        links[composition] = link

    rows: list = []
    skipped: list = []
    for name, payload, segmented in passages:
        composition = payload["composition"]
        link = links.get(composition)
        if link is None:
            skipped.append(
                {
                    "artifact": name,
                    "scope": "residue_passage",
                    "composition": composition,
                    "reason": "no chord token resolves one or more of the "
                    "composition's observation rows",
                }
            )
            continue
        try:
            rows.append(
                passage_trail_record(
                    payload,
                    segmented,
                    link,
                    contexts.get(composition, {}),
                    cusp_cutoff,
                )
            )
        except ValueError as error:
            skipped.append(
                {
                    "artifact": name,
                    "scope": "residue_passage",
                    "composition": composition,
                    "reason": str(error),
                }
            )
    for name, payload in wholes:
        composition = payload["composition"]
        link = links.get(composition)
        if link is None:
            skipped.append(
                {
                    "artifact": name,
                    "scope": "whole_piece",
                    "composition": composition,
                    "reason": "no chord token resolves one or more of the "
                    "composition's observation rows",
                }
            )
            continue
        try:
            record = whole_piece_trail_record(
                payload, link, contexts.get(composition, {}), cusp_cutoff
            )
        except ValueError as error:
            skipped.append(
                {
                    "artifact": name,
                    "scope": "whole_piece",
                    "composition": composition,
                    "reason": str(error),
                }
            )
            continue
        if record is None:
            skipped.append(
                {
                    "artifact": name,
                    "scope": "whole_piece",
                    "composition": composition,
                    "reason": "the segmentation found no trail interior, so the "
                    "profile carries no fitted trail",
                }
            )
            continue
        rows.append(record)

    rows.sort(key=lambda row: row["trail_id"])
    covered: set = set()
    for row in rows:
        covered.update(row["chord_token_ids"])
    report = {
        "schema_version": "melo-trail-layer-summary/v1",
        "trails": len(rows),
        "passage_trails": sum(1 for row in rows if row["scope"] == "residue_passage"),
        "whole_piece_trails": sum(1 for row in rows if row["scope"] == "whole_piece"),
        "compositions": len({row["composition"] for row in rows}),
        "works": len({row["work_id"] for row in rows}),
        "chords_in_trails": sum(row["n_chords"] for row in rows),
        "distinct_chord_tokens_covered": len(covered),
        "token_refusals": [
            {"trail_id": row["trail_id"], "refusal": row["token_refusal"]}
            for row in rows
            if row["token_string"] is None
        ],
        "skipped_artifacts": skipped,
        "unresolved_compositions": {
            composition: unresolved[:5]
            for composition, unresolved in unresolved_by_composition.items()
        },
        "segment_patterns": _count(rows, "segment_pattern"),
        "trail_types": _count(rows, "trail_type"),
    }
    return rows, report


def _count(rows: Sequence[dict], field_name: str) -> dict:
    counts: dict = {}
    for row in rows:
        key = str(row.get(field_name))
        counts[key] = counts.get(key, 0) + 1
    return dict(sorted(counts.items()))


def write_trails(authority_root: Path, rows: Sequence[dict]) -> Path:
    """Write `data/trails.json` and register it in the authority manifest."""
    data_path = authority_root / "data" / "trails.json"
    data_path.parent.mkdir(parents=True, exist_ok=True)
    data_path.write_text(
        json.dumps(
            {"schema_version": "melo-tims-to-melo/v1", "rows": list(rows)},
            indent=2,
            sort_keys=True,
        )
        + "\n",
        encoding="utf-8",
    )
    license_path = data_path.with_suffix(".json.license")
    if not license_path.is_file():
        license_path.write_text(
            "SPDX-FileCopyrightText: 2026 Jim Plamondon\n"
            "SPDX-License-Identifier: Apache-2.0\n",
            encoding="utf-8",
        )
    manifest_path = authority_root / "manifest.json"
    if manifest_path.is_file():
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        manifest.setdefault("data_files", {})["trails"] = "data/trails.json"
        manifest_path.write_text(
            json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
    return data_path


# --------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------


def main(argv: Optional[list] = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--fleet-dir",
        type=Path,
        required=True,
        help="directory holding the fitted trail artifacts and segmented/",
    )
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--authority-root", type=Path, required=True)
    parser.add_argument("--adjudications", type=Path, default=None)
    parser.add_argument("--summary-output", type=Path, default=None)
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="build and report without writing trails.json",
    )
    args = parser.parse_args(argv)

    rows, report = build_rows(
        args.fleet_dir, args.source_root, args.authority_root, args.adjudications
    )
    if not args.dry_run:
        report["output"] = str(write_trails(args.authority_root, rows))
    if args.summary_output is not None:
        args.summary_output.parent.mkdir(parents=True, exist_ok=True)
        args.summary_output.write_text(
            json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
