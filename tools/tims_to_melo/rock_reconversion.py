# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Registered, restricted-data-safe measurements for RockCorpus reconversion."""

from __future__ import annotations

from collections import Counter, defaultdict
from hashlib import sha256
import json
from pathlib import Path
import random
from typing import Any, Iterable, Mapping, Sequence

from tools.tims_to_melo.canonical_records import canonical_name_digest
from tools.tims_to_melo.rock import RockToken, parse_expanded


CORPUS_ID = "rock-corpus"


def _corpus_id(row: Mapping[str, Any]) -> str | None:
    return row.get("corpus_id") or (row.get("provenance") or {}).get("corpus_id")


def _stable_id(row: Mapping[str, Any]) -> str:
    for field in ("token_id", "event_id", "region_id", "work_id", "corpus_id"):
        if field in row:
            return f"{field}:{row[field]}"
    raise ValueError("canonical row has no stable identifier")


def canonical_partition_digest(rows: Iterable[Mapping[str, Any]]) -> str:
    """Hash canonical rows independently of input ordering."""
    payload = json.dumps(
        sorted(rows, key=_stable_id),
        ensure_ascii=False,
        separators=(",", ":"),
        sort_keys=True,
    )
    return sha256(payload.encode("utf-8")).hexdigest()


def deterministic_work_sample(
    work_ids: Iterable[str], *, seed: int, sample_size: int
) -> list[str]:
    population = sorted(set(work_ids))
    if len(population) < sample_size:
        raise ValueError("sample size exceeds the RockCorpus work population")
    return sorted(random.Random(seed).sample(population, sample_size))


def align_timed_labels(
    expanded_labels: Sequence[str], timed_labels: Sequence[str]
) -> list[int]:
    """Map timed change labels to their ordered expanded-token occurrences."""
    positions: list[int] = []
    cursor = 0
    for label in timed_labels:
        while cursor < len(expanded_labels) and expanded_labels[cursor] != label:
            cursor += 1
        if cursor == len(expanded_labels):
            raise ValueError("timed labels are not an ordered subsequence of expanded labels")
        positions.append(cursor)
        cursor += 1
    return positions


def result_transition_matrix(
    old_rows: Iterable[Mapping[str, Any]],
    new_rows: Iterable[Mapping[str, Any]],
) -> dict[str, int]:
    old = {str(row["token_id"]): row for row in old_rows}
    new = {str(row["token_id"]): row for row in new_rows}
    if set(old) != set(new):
        raise ValueError("old/new RockCorpus token-ID sets differ")
    counts = Counter(
        f"{old[token_id]['normalizer_result']}->{new[token_id]['normalizer_result']}"
        for token_id in sorted(old)
    )
    return dict(sorted(counts.items()))


def _partition_rows(root: Path, name: str, corpus_id: str) -> list[dict[str, Any]]:
    rows = json.loads((root / "data" / name).read_text(encoding="utf-8"))["rows"]
    return [row for row in rows if _corpus_id(row) == corpus_id]


def _timed_events(path: Path) -> tuple[list[tuple[float, str]], float]:
    events: list[tuple[float, str]] = []
    end: float | None = None
    for line in path.read_text(encoding="utf-8").splitlines():
        fields = line.split()
        if len(fields) < 3:
            continue
        beat = float(fields[1])
        if fields[2] == "End":
            end = beat
        else:
            events.append((beat, fields[2]))
    if not events or end is None:
        raise ValueError(f"timed analysis lacks events or End marker: {path.name}")
    return events, end


def source_inventory(expanded_root: Path, timed_root: Path) -> dict[str, Any]:
    expanded_paths = sorted(expanded_root.glob("*_dt.txt")) + sorted(
        expanded_root.glob("*_tdc.txt")
    )
    timed_paths = sorted(timed_root.glob("*_dt.clt")) + sorted(
        timed_root.glob("*_tdc.clt")
    )
    if len(expanded_paths) != 400 or len(timed_paths) != 400:
        raise ValueError("RockCorpus requires 400 expanded and 400 timed analyses")
    expanded_stems = {path.stem for path in expanded_paths}
    timed_stems = {path.stem for path in timed_paths}
    if expanded_stems != timed_stems:
        raise ValueError("expanded/timed RockCorpus analyst pairs are incomplete")
    expanded_tokens = timed_events = 0
    exact_sequences = 0
    for path in expanded_paths:
        tokens = parse_expanded(path.read_text(encoding="utf-8"))
        events, _ = _timed_events(timed_root / f"{path.stem}.clt")
        expanded_labels = [token.label for token in tokens]
        timed_labels = [label for _, label in events]
        align_timed_labels(expanded_labels, timed_labels)
        expanded_tokens += len(tokens)
        timed_events += len(events)
        exact_sequences += expanded_labels == timed_labels
    if expanded_tokens != 37403:
        raise ValueError(f"expected 37,403 expanded tokens, found {expanded_tokens}")
    return {
        "expanded_analysis_count": len(expanded_paths),
        "timed_analysis_count": len(timed_paths),
        "expanded_token_count": expanded_tokens,
        "timed_event_count": timed_events,
        "exact_sequence_count": exact_sequences,
        "ordered_subsequence_count": len(expanded_paths),
        "alignment_failure_count": 0,
    }


def _token_ordinal(row: Mapping[str, Any]) -> int:
    return int(str(row["token_id"]).rsplit(":", 1)[-1])


def _analysis_events(
    slug: str,
    analyst: str,
    rows_by_id: Mapping[str, Mapping[str, Any]],
    expanded_root: Path,
    timed_root: Path,
) -> tuple[list[dict[str, Any]], float]:
    stem = f"{slug}_{analyst}"
    tokens: list[RockToken] = parse_expanded(
        (expanded_root / f"{stem}.txt").read_text(encoding="utf-8")
    )
    timed, end = _timed_events(timed_root / f"{stem}.clt")
    positions = align_timed_labels(
        [token.label for token in tokens], [label for _, label in timed]
    )
    events: list[dict[str, Any]] = []
    for (beat, label), ordinal in zip(timed, positions, strict=True):
        token_id = f"rock:{slug}:{analyst}:token:{ordinal}"
        row = rows_by_id[token_id]
        events.append(
            {
                "beat": beat,
                "source_label": label,
                "result": row["normalizer_result"],
                "name": row.get("canonical_melo_name"),
            }
        )
    return events, end


def _event_at(events: Sequence[Mapping[str, Any]], beat: float) -> Mapping[str, Any]:
    selected = events[0]
    for event in events[1:]:
        if float(event["beat"]) > beat:
            break
        selected = event
    return selected


def _song_agreement(
    slug: str,
    rows_by_id: Mapping[str, Mapping[str, Any]],
    expanded_root: Path,
    timed_root: Path,
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    left, left_end = _analysis_events(
        slug, "dt", rows_by_id, expanded_root, timed_root
    )
    right, right_end = _analysis_events(
        slug, "tdc", rows_by_id, expanded_root, timed_root
    )
    start = max(float(left[0]["beat"]), float(right[0]["beat"]))
    end = min(left_end, right_end)
    bounds = sorted(
        {start, end}
        | {float(row["beat"]) for row in left + right if start < float(row["beat"]) < end}
    )
    totals: Counter[str] = Counter()
    spans: list[dict[str, Any]] = []
    for begin, finish in zip(bounds, bounds[1:], strict=False):
        duration = finish - begin
        dt = _event_at(left, begin)
        tdc = _event_at(right, begin)
        dt_named = dt["result"] == "Named"
        tdc_named = tdc["result"] == "Named"
        totals["overlap"] += duration
        totals["dt_named"] += duration if dt_named else 0
        totals["tdc_named"] += duration if tdc_named else 0
        totals["both_named"] += duration if dt_named and tdc_named else 0
        totals["same_name"] += (
            duration if dt_named and tdc_named and dt["name"] == tdc["name"] else 0
        )
        if dt.get("source_label") != tdc.get("source_label") or dt.get("name") != tdc.get("name"):
            spans.append(
                {
                    "start": begin,
                    "end": finish,
                    "dt_source": dt.get("source_label"),
                    "tdc_source": tdc.get("source_label"),
                    "dt_name": dt.get("name"),
                    "tdc_name": tdc.get("name"),
                }
            )
    both_named = totals["both_named"]
    return (
        {
            "work": slug,
            "overlap_duration": totals["overlap"],
            "dt_named_duration": totals["dt_named"],
            "tdc_named_duration": totals["tdc_named"],
            "both_named_duration": both_named,
            "same_name_duration": totals["same_name"],
            "both_named_agreement": (
                totals["same_name"] / both_named if both_named else None
            ),
            "disagreement_span_count": len(spans),
        },
        spans,
    )


def _base_naming_signature(row: Mapping[str, Any]) -> str:
    fields = {
        "source_function_label": row.get("source_function_label"),
        "mode": row.get("mode"),
        "member_ngens": row.get("member_ngens"),
        "analytical_root_ngen": row.get("analytical_root_ngen"),
        "application_base_ngen": row.get("application_base_ngen"),
        "bass_ngen": row.get("bass_ngen"),
        "shape_root_ngen": row.get("shape_root_ngen"),
        "borrowed_from_mode": row.get("borrowed_from_mode"),
        "evidence_status": row.get("evidence_status"),
    }
    return json.dumps(fields, sort_keys=True, separators=(",", ":"))


def cross_analyst_determinism(rows: Sequence[Mapping[str, Any]]) -> dict[str, int]:
    analyses: dict[tuple[str, str], list[Mapping[str, Any]]] = defaultdict(list)
    for row in rows:
        analyst = str(row["analysis_id"]).rsplit(":", 1)[-1]
        analyses[(str(row["work_id"]), analyst)].append(row)
    contexts: dict[tuple[str, str], dict[str, set[str | None]]] = defaultdict(
        lambda: defaultdict(set)
    )
    for (work_id, analyst), analysis_rows in analyses.items():
        ordered = sorted(analysis_rows, key=_token_ordinal)
        bases = [_base_naming_signature(row) for row in ordered]
        for index, row in enumerate(ordered):
            context = json.dumps(
                {
                    "previous": bases[index - 1] if index else None,
                    "current": bases[index],
                    "next": bases[index + 1] if index + 1 < len(bases) else None,
                },
                sort_keys=True,
                separators=(",", ":"),
            )
            contexts[(work_id, context)][analyst].add(row.get("canonical_melo_name"))
    comparable = violations = 0
    for by_analyst in contexts.values():
        if "dt" not in by_analyst or "tdc" not in by_analyst:
            continue
        comparable += 1
        violations += by_analyst["dt"] != by_analyst["tdc"]
    return {"comparable_context_count": comparable, "violation_count": violations}


def measure_reconversion(
    old_authority: Path,
    new_authority: Path,
    expanded_root: Path,
    timed_root: Path,
    detail_output: Path,
    owner_sample_output: Path,
) -> dict[str, Any]:
    old_chords = _partition_rows(old_authority, "chord-tokens.json", CORPUS_ID)
    new_chords = _partition_rows(new_authority, "chord-tokens.json", CORPUS_ID)
    new_works = _partition_rows(new_authority, "works.json", CORPUS_ID)
    inventory = source_inventory(expanded_root, timed_root)
    rows_by_id = {str(row["token_id"]): row for row in new_chords}
    work_ids = [str(row["work_id"]) for row in new_works]
    selected = deterministic_work_sample(work_ids, seed=20260812, sample_size=24)
    per_song: list[dict[str, Any]] = []
    sample: list[dict[str, Any]] = []
    totals: Counter[str] = Counter()
    for work_id in sorted(work_ids):
        slug = work_id.removeprefix("rock:")
        metrics, spans = _song_agreement(slug, rows_by_id, expanded_root, timed_root)
        per_song.append(metrics)
        for key in (
            "overlap_duration",
            "dt_named_duration",
            "tdc_named_duration",
            "both_named_duration",
            "same_name_duration",
        ):
            totals[key] += metrics[key]
        if work_id in selected:
            sample.append({"work": slug, "metrics": metrics, "differing_spans": spans})
    detail_output.parent.mkdir(parents=True, exist_ok=True)
    detail_output.write_text(
        json.dumps(per_song, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        + "\n",
        encoding="utf-8",
    )
    owner_sample_output.parent.mkdir(parents=True, exist_ok=True)
    owner_sample_output.write_text(
        json.dumps(sample, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        + "\n",
        encoding="utf-8",
    )
    selected_payload = "\n".join(selected).encode("utf-8") + b"\n"
    population_payload = "\n".join(sorted(work_ids)).encode("utf-8") + b"\n"
    both_named = totals["both_named_duration"]
    return {
        "source_inventory": inventory,
        "transition_matrix": result_transition_matrix(old_chords, new_chords),
        "old_result_counts": dict(
            sorted(Counter(row["normalizer_result"] for row in old_chords).items())
        ),
        "new_result_counts": dict(
            sorted(Counter(row["normalizer_result"] for row in new_chords).items())
        ),
        "rock_partition_digest": canonical_partition_digest(new_chords),
        "canonical_name_digest": canonical_name_digest(new_chords),
        "cross_analyst_determinism": cross_analyst_determinism(new_chords),
        "per_song_agreement": {
            "work_count": len(per_song),
            **dict(totals),
            "both_named_agreement": (
                totals["same_name_duration"] / both_named if both_named else None
            ),
        },
        "sample": {
            "seed": 20260812,
            "population_count": len(work_ids),
            "sample_count": len(selected),
            "population_sha256": sha256(population_payload).hexdigest(),
            "selected_list_sha256": sha256(selected_payload).hexdigest(),
            "owner_sample_sha256": sha256(owner_sample_output.read_bytes()).hexdigest(),
        },
        "per_song_detail_sha256": sha256(detail_output.read_bytes()).hexdigest(),
    }
