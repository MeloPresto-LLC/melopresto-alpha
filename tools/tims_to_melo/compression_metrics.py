# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Compute preregistered MeloPresto chord-compression measurements."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from dataclasses import dataclass, field
import json
from pathlib import Path
import random
import re
from typing import Any, Callable, Iterable, Mapping

from tools.tims_to_melo.canonical_records import _write_json
from tools.chord_normalizer import tables
from tools.tims_to_melo.source_frame import pitch_spelling_ngen


BOOTSTRAP_ITERATIONS = 10_000
RAREFACTION_ITERATIONS = 1_000
SEED = 20260802
_APRIORI_RE = re.compile(r"(?:(?:Do|Re|Mi|Fa|So|La|Ti)(?:3|5|7|9|11|13)|m3³|M3²)")


@dataclass
class WorkStats:
    total: int = 0
    named: int = 0
    note_list: int = 0
    unknown_linear: int = 0
    tagged_linear: int = 0
    apriori: int = 0
    colon_free: int = 0
    folds: int = 0
    identities: set[str] = field(default_factory=set)
    full_names: set[str] = field(default_factory=set)
    tims_labels: set[str] = field(default_factory=set)
    absolute_symbols: set[str] = field(default_factory=set)
    nashville_symbols: set[str] = field(default_factory=set)


def _identity_body(identity: str) -> str:
    plain = identity[1:] if identity.startswith("!") else identity
    return plain.rsplit("@", 1)[-1].split(":", 1)[-1]


def is_apriori(identity: str) -> bool:
    body = _identity_body(identity)
    # `m3²` is the diminished-triad pattern already represented by `Ti5`
    # among the 27 diatonic truncation patterns.  The normalizer can serialize
    # transplanted diminished triads in symmetric form, but that spelling does
    # not create a thirtieth interval pattern.
    if body == "m3²":
        return True
    return "+" not in body and _APRIORI_RE.fullmatch(body) is not None


def _quantile(values: list[float], probability: float) -> float:
    ordered = sorted(values)
    if not ordered:
        raise ValueError("cannot take a quantile of no values")
    position = (len(ordered) - 1) * probability
    lower = int(position)
    upper = min(lower + 1, len(ordered) - 1)
    fraction = position - lower
    return ordered[lower] * (1 - fraction) + ordered[upper] * fraction


def _interval(values: list[float]) -> dict[str, float]:
    return {
        "lower_95": _quantile(values, 0.025),
        "median": _quantile(values, 0.5),
        "upper_95": _quantile(values, 0.975),
    }


def _bit_count(value: int) -> int:
    """Count set bits on every supported project Python version."""
    return bin(value).count("1")


def _coverage_counts(counter: Counter[str]) -> dict[str, int]:
    total = sum(counter.values())
    result: dict[str, int] = {}
    cumulative = 0
    for index, (_, count) in enumerate(counter.most_common(), start=1):
        cumulative += count
        for label, threshold in (("N90", 0.90), ("N99", 0.99), ("N100", 1.0)):
            if label not in result and cumulative / total >= threshold:
                result[label] = index
    return result


def _source_label(row: Mapping[str, Any]) -> str:
    return str(row.get("source_chord_symbol") or row.get("source_function_label") or "")


def _fold(value: int) -> int:
    while value < -10:
        value += 12
    while value > 10:
        value -= 12
    return value


def _frame_offset(row: Mapping[str, Any], region: Mapping[str, Any]) -> int:
    mode_tonic = tables.class_ngen(tables.mode_tonic(str(row["mode"])))
    if row["corpus_id"] == "distant-listening-corpus":
        evidence = " ".join(str(value) for value in region["diatonic_pitch_set_evidence"])
        match = re.search(r"source_local_tonic_ngen=(-?\d+)", evidence)
        if match is None:
            raise ValueError("Distant Listening region lacks its source tonic position")
        tonic = int(match.group(1))
    elif row["corpus_id"] == "rock-corpus":
        tonic = pitch_spelling_ngen(str(region["source_tims_key_claim"]))
    else:
        tonic = pitch_spelling_ngen(str(region["source_tims_key_claim"]).replace("-", "b"))
    return tonic - mode_tonic


def _symbol_signatures(
    row: Mapping[str, Any], region: Mapping[str, Any]
) -> tuple[str | None, str | None]:
    if row["normalizer_result"] not in {"Named", "DocumentedUnknown"} or row["analytical_root_ngen"] is None:
        return None, None
    root = int(row["analytical_root_ngen"])
    bass = row["bass_ngen"]
    members = tuple(sorted(int(value) for value in row["member_ngens"]))
    offset = _frame_offset(row, region)
    absolute = (
        _fold(root + offset),
        tuple(sorted(_fold(value + offset) for value in members)),
        None if bass is None else _fold(int(bass) + offset),
    )
    nashville = (root, members, bass, row["mode"])
    return repr(absolute), repr(nashville)


def _work_stats(
    rows: Iterable[Mapping[str, Any]], regions: Mapping[str, Mapping[str, Any]]
) -> tuple[dict[str, WorkStats], Counter[str], set[str]]:
    by_work: dict[str, WorkStats] = defaultdict(WorkStats)
    identity_counts: Counter[str] = Counter()
    tails: set[str] = set()
    for row in rows:
        stats = by_work[str(row["work_id"])]
        stats.total += 1
        stats.folds += int(row["folds"])
        if row["linear_status"] == "unknown":
            stats.unknown_linear += 1
        else:
            stats.tagged_linear += 1
        if row["normalizer_result"] not in {"Named", "DocumentedUnknown"}:
            continue
        stats.named += 1
        stats.note_list += row["normalizer_result"] == "DocumentedUnknown"
        identity = str(row["canonical_melo_identity"])
        full = str(row["canonical_melo_name"])
        label = _source_label(row)
        stats.identities.add(identity)
        stats.full_names.add(full)
        if label:
            stats.tims_labels.add(label)
        absolute, nashville = _symbol_signatures(row, regions[str(row["region_id"])])
        if absolute is not None:
            stats.absolute_symbols.add(absolute)
        if nashville is not None:
            stats.nashville_symbols.add(nashville)
        identity_counts[identity] += 1
        if is_apriori(identity):
            stats.apriori += 1
        if row["normalizer_result"] == "Named" and ":" not in identity:
            stats.colon_free += 1
        if "+" in _identity_body(identity):
            tails.add(_identity_body(identity).split("+", 1)[1])
    return dict(by_work), identity_counts, tails


def _raw_metrics(
    rows: list[Mapping[str, Any]], regions: Mapping[str, Mapping[str, Any]]
) -> tuple[dict[str, Any], dict[str, WorkStats]]:
    by_work, identity_counts, tails = _work_stats(rows, regions)
    total = sum(stats.total for stats in by_work.values())
    named = sum(stats.named for stats in by_work.values())
    functional = named - sum(stats.note_list for stats in by_work.values())
    identities = set().union(*(stats.identities for stats in by_work.values()))
    full_names = set().union(*(stats.full_names for stats in by_work.values()))
    labels = set().union(*(stats.tims_labels for stats in by_work.values()))
    absolute = set().union(*(stats.absolute_symbols for stats in by_work.values()))
    nashville = set().union(*(stats.nashville_symbols for stats in by_work.values()))
    raw = {
        "work_count": len(by_work),
        "token_count": total,
        "named_count": named,
        "functional_name_count": functional,
        "note_list_name_count": named - functional,
        "functional_metric_denominator": "functional names only (Named)",
        "unnameable_fraction_U": (total - named) / total,
        "tagged_linear_count": sum(stats.tagged_linear for stats in by_work.values()),
        "unknown_linear_count": sum(stats.unknown_linear for stats in by_work.values()),
        "unknown_linear_fraction_X": sum(stats.unknown_linear for stats in by_work.values()) / total,
        "distinct_melo_identities_Nj_id": len(identities),
        "distinct_melo_full_names_Nj_full": len(full_names),
        "distinct_source_degree_labels_V_rn": len(labels),
        "distinct_reconstructed_absolute_symbols_V_sym": len(absolute),
        "distinct_derived_nashville_symbols_V_nns": len(nashville),
        "economy_floor_Q": len(labels) / len(identities),
        "practical_factor_Uf": (len(absolute) + len(labels)) / len(identities),
        "practical_nashville_factor_Uf_prime": (len(absolute) + len(nashville)) / len(identities),
        "key_invariance_factor_K": len(absolute) / len(labels),
        "inversion_factor_I": len(full_names) / len(identities),
        "apriori_shape_share_A": sum(stats.apriori for stats in by_work.values()) / functional if functional else 0.0,
        "colon_free_share_D": sum(stats.colon_free for stats in by_work.values()) / functional if functional else 0.0,
        "distinct_tail_patterns_T": len(tails),
        "fold_count": sum(stats.folds for stats in by_work.values()),
        "folds_per_token": sum(stats.folds for stats in by_work.values()) / total,
        **_coverage_counts(identity_counts),
    }
    return raw, by_work


def _bit_masks(by_work: Mapping[str, WorkStats]) -> tuple[list[str], dict[str, tuple[int, int, int, int, int]]]:
    works = sorted(by_work)
    identities = sorted(set().union(*(by_work[work].identities for work in works)))
    full_names = sorted(set().union(*(by_work[work].full_names for work in works)))
    labels = sorted(set().union(*(by_work[work].tims_labels for work in works)))
    absolute = sorted(set().union(*(by_work[work].absolute_symbols for work in works)))
    nashville = sorted(set().union(*(by_work[work].nashville_symbols for work in works)))
    identity_bits = {value: 1 << index for index, value in enumerate(identities)}
    full_bits = {value: 1 << index for index, value in enumerate(full_names)}
    label_bits = {value: 1 << index for index, value in enumerate(labels)}
    absolute_bits = {value: 1 << index for index, value in enumerate(absolute)}
    nashville_bits = {value: 1 << index for index, value in enumerate(nashville)}
    masks = {
        work: (
            sum(identity_bits[value] for value in by_work[work].identities),
            sum(full_bits[value] for value in by_work[work].full_names),
            sum(label_bits[value] for value in by_work[work].tims_labels),
            sum(absolute_bits[value] for value in by_work[work].absolute_symbols),
            sum(nashville_bits[value] for value in by_work[work].nashville_symbols),
        )
        for work in works
    }
    return works, masks


def _bootstrap(by_work: Mapping[str, WorkStats]) -> dict[str, dict[str, float]]:
    works, masks = _bit_masks(by_work)
    rng = random.Random(SEED)
    samples: dict[str, list[float]] = defaultdict(list)
    for _ in range(BOOTSTRAP_ITERATIONS):
        selected = [rng.choice(works) for _ in works]
        multiplicity = Counter(selected)
        total = sum(by_work[work].total * count for work, count in multiplicity.items())
        named = sum(by_work[work].named * count for work, count in multiplicity.items())
        functional = named - sum(by_work[work].note_list * count for work, count in multiplicity.items())
        apriori = sum(by_work[work].apriori * count for work, count in multiplicity.items())
        colon_free = sum(by_work[work].colon_free * count for work, count in multiplicity.items())
        identity_mask = full_mask = label_mask = absolute_mask = nashville_mask = 0
        for work in multiplicity:
            identity, full, label, absolute, nashville = masks[work]
            identity_mask |= identity
            full_mask |= full
            label_mask |= label
            absolute_mask |= absolute
            nashville_mask |= nashville
        identity_count = _bit_count(identity_mask)
        samples["U"].append((total - named) / total)
        samples["A"].append(apriori / functional if functional else 0.0)
        samples["D"].append(colon_free / functional if functional else 0.0)
        samples["Q"].append(_bit_count(label_mask) / identity_count)
        samples["I"].append(_bit_count(full_mask) / identity_count)
        samples["Uf"].append((_bit_count(absolute_mask) + _bit_count(label_mask)) / identity_count)
        samples["Uf_prime"].append((_bit_count(absolute_mask) + _bit_count(nashville_mask)) / identity_count)
        samples["K"].append(_bit_count(absolute_mask) / _bit_count(label_mask))
    return {metric: _interval(values) for metric, values in samples.items()}


def _bootstrap_d_difference(
    left: Mapping[str, WorkStats], right: Mapping[str, WorkStats]
) -> dict[str, float]:
    left_works = sorted(left)
    right_works = sorted(right)
    rng = random.Random(SEED + 77)
    values: list[float] = []
    for _ in range(BOOTSTRAP_ITERATIONS):
        left_sample = [left[rng.choice(left_works)] for _ in left_works]
        right_sample = [right[rng.choice(right_works)] for _ in right_works]
        left_d = sum(row.colon_free for row in left_sample) / sum(row.named - row.note_list for row in left_sample)
        right_d = sum(row.colon_free for row in right_sample) / sum(row.named - row.note_list for row in right_sample)
        values.append(left_d - right_d)
    return _interval(values)


def _rarefaction(by_work: Mapping[str, WorkStats]) -> list[dict[str, Any]]:
    works, masks = _bit_masks(by_work)
    sizes = sorted({size for size in (10, 25, 50, 100, 150, 200, len(works)) if size <= len(works)})
    rng = random.Random(SEED + len(works))
    curve: list[dict[str, Any]] = []
    for size in sizes:
        values: dict[str, list[float]] = defaultdict(list)
        iterations = 1 if size == len(works) else RAREFACTION_ITERATIONS
        for _ in range(iterations):
            selected = works if size == len(works) else rng.sample(works, size)
            identity_mask = full_mask = label_mask = absolute_mask = nashville_mask = 0
            for work in selected:
                identity, full, label, absolute, nashville = masks[work]
                identity_mask |= identity
                full_mask |= full
                label_mask |= label
                absolute_mask |= absolute
                nashville_mask |= nashville
            identities = _bit_count(identity_mask)
            values["Nj_id"].append(float(identities))
            values["Nj_full"].append(float(_bit_count(full_mask)))
            values["V_rn"].append(float(_bit_count(label_mask)))
            values["Q"].append(_bit_count(label_mask) / identities)
            values["Uf"].append((_bit_count(absolute_mask) + _bit_count(label_mask)) / identities)
            values["Uf_prime"].append((_bit_count(absolute_mask) + _bit_count(nashville_mask)) / identities)
        curve.append(
            {
                "sampled_works": size,
                "iterations": iterations,
                **{metric: _interval(metric_values) for metric, metric_values in values.items()},
            }
        )
    return curve


def _timed_events(path: Path) -> tuple[list[tuple[float, str]], float]:
    events: list[tuple[float, str]] = []
    end = 0.0
    for line in path.read_text(encoding="utf-8").splitlines():
        fields = line.split()
        if len(fields) < 3:
            continue
        beat = float(fields[1])
        if fields[2] == "End":
            end = beat
        else:
            events.append((beat, fields[2]))
    return events, end


def rock_agreement(root: Path) -> dict[str, Any]:
    work_rows: list[dict[str, Any]] = []
    for first in sorted(root.glob("*_dt.clt")):
        second = root / f"{first.name[:-7]}_tdc.clt"
        left, left_end = _timed_events(first)
        right, right_end = _timed_events(second)
        end = min(left_end, right_end)
        bounds = sorted({beat for beat, _ in left + right if beat < end} | {end})
        left_index = right_index = 0
        same = total = 0.0
        for start, finish in zip(bounds, bounds[1:]):
            while left_index + 1 < len(left) and left[left_index + 1][0] <= start:
                left_index += 1
            while right_index + 1 < len(right) and right[right_index + 1][0] <= start:
                right_index += 1
            duration = finish - start
            total += duration
            if left[left_index][1] == right[right_index][1]:
                same += duration
        work_rows.append({"work": first.name[:-7], "same_beats": same, "total_beats": total})
    rng = random.Random(SEED)
    bootstrap: list[float] = []
    for _ in range(BOOTSTRAP_ITERATIONS):
        selected = [rng.choice(work_rows) for _ in work_rows]
        bootstrap.append(
            sum(row["same_beats"] for row in selected) / sum(row["total_beats"] for row in selected)
        )
    same = sum(row["same_beats"] for row in work_rows)
    total = sum(row["total_beats"] for row in work_rows)
    return {
        "work_count": len(work_rows),
        "definition": "duration-weighted exact agreement of published labels over aligned bar-beat spans",
        "agreement_G": same / total,
        "bootstrap_95": _interval(bootstrap),
        "gate": "carry_disagreement_rate" if 0.70 <= same / total < 0.90 else "stable" if same / total >= 0.90 else "no_single_headline",
    }


def compute(
    authority_root: Path, rock_timed_root: Path, mode_sensitivity_path: Path | None = None
) -> dict[str, Any]:
    works = json.loads((authority_root / "data" / "works.json").read_text(encoding="utf-8"))["rows"]
    from .stream_rows import rows as canonical_rows
    tokens = [{key: value for key, value in row.items() if key != "chord_evidence"}
              for row in canonical_rows(authority_root / "data" / "chord-tokens.json")]
    region_rows = json.loads((authority_root / "data" / "regions.json").read_text(encoding="utf-8"))["rows"]
    regions = {row["region_id"]: row for row in region_rows}
    stratum = {row["work_id"]: row["stratum"] for row in works}
    groups: dict[str, Callable[[Mapping[str, Any]], bool]] = {
        "common_practice_published": lambda row: stratum[row["work_id"]] == "common_practice",
        "popular_published_mode_inferred": lambda row: row["corpus_id"] == "rock-corpus",
        "jazz_inferred_shape_tier": lambda row: stratum[row["work_id"]] == "jazz",
        "primary_published_pooled": lambda row: row["corpus_id"] in {"distant-listening-corpus", "rock-corpus"},
    }
    result_groups: dict[str, Any] = {}
    work_groups: dict[str, dict[str, WorkStats]] = {}
    for name, predicate in groups.items():
        selected = [row for row in tokens if predicate(row)]
        raw, by_work = _raw_metrics(selected, regions)
        work_groups[name] = by_work
        result_groups[name] = {
            "raw": raw,
            "work_bootstrap_10000": _bootstrap(by_work),
            "work_rarefaction": _rarefaction(by_work),
        }
    mode_sensitivity = (
        None
        if mode_sensitivity_path is None
        else json.loads(mode_sensitivity_path.read_text(encoding="utf-8"))
    )
    result = {
        "schema_version": "melo-chord-compression-metrics/v1",
        "additional_corpus_coverage": {
            corpus: dict(Counter(row["normalizer_result"] for row in tokens if row["corpus_id"] == corpus))
            for corpus in sorted({row["corpus_id"] for row in tokens} - {"distant-listening-corpus", "rock-corpus", "jazz-harmony-treebank"})
        },
        "seed": SEED,
        "bootstrap_iterations": BOOTSTRAP_ITERATIONS,
        "rarefaction_iterations": RAREFACTION_ITERATIONS,
        "groups": result_groups,
        "cross_stratum": {
            "jazz_minus_common_colon_free_D": {
                "raw_difference": (
                    result_groups["jazz_inferred_shape_tier"]["raw"]["colon_free_share_D"]
                    - result_groups["common_practice_published"]["raw"]["colon_free_share_D"]
                ),
                "work_bootstrap_10000": _bootstrap_d_difference(
                    work_groups["jazz_inferred_shape_tier"],
                    work_groups["common_practice_published"],
                ),
                "eligibility": "exploratory only because jazz shape roots are inferred",
            }
        },
        "rock_independent_analyst_agreement": rock_agreement(rock_timed_root),
        "validity": {
            "linear_status_gate": "failed in every stratum; coverage values are descriptive only",
            "jazz_shape_truth": "inferred from symbols and tonic; excluded from primary published-function headline",
            "mode_passes": (
                "complete paired Distant Listening pass A/B sensitivity available"
                if mode_sensitivity is not None
                else "full cross-corpus A/B comparison pending"
            ),
        },
    }
    if mode_sensitivity is not None:
        result["mode_sensitivity"] = mode_sensitivity
        result["cross_stratum"]["jazz_minus_common_colon_free_D"] = mode_sensitivity[
            "jazz_minus_common_pass_b_D"
        ]
    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--authority-root", type=Path, required=True)
    parser.add_argument("--rock-timed-root", type=Path, required=True)
    parser.add_argument("--mode-sensitivity", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    result = compute(args.authority_root, args.rock_timed_root, args.mode_sensitivity)
    _write_json(args.output, result)
    print(json.dumps({"groups": {name: value["raw"] for name, value in result["groups"].items()}, "agreement": result["rock_independent_analyst_agreement"]}, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
