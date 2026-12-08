# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Pitch-profile, melody, Bass, and persistence evidence for M/T."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import asdict, dataclass
import math
from pathlib import Path
from typing import Any, Iterable

import numpy as np
from scipy.optimize import minimize

from .mt_baselines import BinaryLabel, TransitionExample, binary_metrics
from .mt_benchmark import SOURCE_FAMILIES


MAJOR_PROFILE = np.asarray([6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88])
MINOR_PROFILE = np.asarray([6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17])
MAJOR_SCALE = (0, 2, 4, 5, 7, 9, 11)
MINOR_SCALE = (0, 2, 3, 5, 7, 8, 10)


@dataclass(frozen=True)
class MusicalEvidence:
    example_id: str
    source_family: str
    label: BinaryLabel
    region_profile_margin: float
    pre_profile_margin: float
    post_profile_margin: float
    region_diatonic_margin: float
    post_diatonic_margin: float
    destination_bass_anchor: float
    destination_melody_anchor: float
    prior_bass_anchor: float
    log_duration: float
    log_onset_count: float
    returns_to_prior: float
    tonic_distance: float

    def musical_vector(self) -> tuple[float, ...]:
        return tuple(getattr(self, name) for name in MUSICAL_FEATURES)

    def combined_vector(self) -> tuple[float, ...]:
        return tuple(getattr(self, name) for name in COMBINED_FEATURES)


MUSICAL_FEATURES = (
    "region_profile_margin",
    "pre_profile_margin",
    "post_profile_margin",
    "region_diatonic_margin",
    "post_diatonic_margin",
    "destination_bass_anchor",
    "destination_melody_anchor",
    "prior_bass_anchor",
)
COMBINED_FEATURES = MUSICAL_FEATURES + (
    "log_duration",
    "log_onset_count",
    "returns_to_prior",
    "tonic_distance",
)


def _key(value: str) -> Any:
    from music21 import key

    tonic, mode = value.rsplit(" ", 1)
    return key.Key(tonic, mode)


def _profile(key_value: Any) -> np.ndarray:
    base = MAJOR_PROFILE if key_value.mode == "major" else MINOR_PROFILE
    return np.roll(base, key_value.tonic.pitchClass)


def _correlation(histogram: np.ndarray, key_value: Any) -> float:
    if histogram.sum() == 0 or np.std(histogram) == 0:
        return 0.0
    return float(np.corrcoef(histogram, _profile(key_value))[0, 1])


def _diatonic_rate(histogram: np.ndarray, key_value: Any) -> float:
    scale = MAJOR_SCALE if key_value.mode == "major" else MINOR_SCALE
    pcs = [(key_value.tonic.pitchClass + interval) % 12 for interval in scale]
    return float(histogram[pcs].sum() / histogram.sum()) if histogram.sum() else 0.0


def _histogram(score: Any, start: float, end: float) -> np.ndarray:
    values = np.zeros(12)
    for event in score.flatten().notes:
        offset = float(event.getOffsetInHierarchy(score))
        event_end = offset + float(event.duration.quarterLength)
        overlap = max(0.0, min(end, event_end) - max(start, offset))
        if overlap == 0:
            continue
        for pitch in event.pitches:
            values[pitch.pitchClass] += overlap
    return values


def _anchors(chordified: Any, start: float, end: float, pitch_class: int) -> tuple[float, float]:
    bass = melody = total = 0.0
    for event in chordified.flatten().notes:
        offset = float(event.getOffsetInHierarchy(chordified))
        event_end = offset + float(event.duration.quarterLength)
        overlap = max(0.0, min(end, event_end) - max(start, offset))
        if overlap == 0 or not event.pitches:
            continue
        total += overlap
        bass += overlap * int(min(event.pitches, key=lambda pitch: pitch.ps).pitchClass == pitch_class)
        melody += overlap * int(max(event.pitches, key=lambda pitch: pitch.ps).pitchClass == pitch_class)
    if total == 0:
        return 0.0, 0.0
    return bass / total, melody / total


def extract_musical_evidence(examples: Iterable[TransitionExample], benchmark_root: Path) -> tuple[MusicalEvidence, ...]:
    from music21 import converter

    cache: dict[str, tuple[Any, Any]] = {}
    result = []
    for item in examples:
        if item.source_file not in cache:
            score = converter.parse(str(benchmark_root / item.source_file))
            cache[item.source_file] = (score, score.chordify())
        score, chordified = cache[item.source_file]
        start = item.offset_quarter_notes
        end = start + item.duration_quarter_notes
        prior = _key(item.prior_key)
        destination = _key(item.destination_key)
        region = _histogram(score, start, end)
        pre = _histogram(score, max(0.0, start - 4.0), start)
        post = _histogram(score, end, min(float(score.highestTime), end + 4.0))
        destination_bass, destination_melody = _anchors(chordified, start, end, destination.tonic.pitchClass)
        prior_bass, _ = _anchors(chordified, start, end, prior.tonic.pitchClass)
        result.append(
            MusicalEvidence(
                example_id=item.example_id,
                source_family=item.source_family,
                label=item.label,
                region_profile_margin=_correlation(region, destination) - _correlation(region, prior),
                pre_profile_margin=_correlation(pre, destination) - _correlation(pre, prior),
                post_profile_margin=_correlation(post, destination) - _correlation(post, prior),
                region_diatonic_margin=_diatonic_rate(region, destination) - _diatonic_rate(region, prior),
                post_diatonic_margin=_diatonic_rate(post, destination) - _diatonic_rate(post, prior),
                destination_bass_anchor=destination_bass,
                destination_melody_anchor=destination_melody,
                prior_bass_anchor=prior_bass,
                log_duration=math.log1p(item.duration_quarter_notes),
                log_onset_count=math.log1p(item.onset_count),
                returns_to_prior=float(item.returns_to_prior),
                tonic_distance=item.tonic_distance_semitones / 6.0,
            )
        )
    return tuple(result)


def _fit(train: list[MusicalEvidence], vector: str) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    matrix = np.asarray([getattr(item, vector)() for item in train], dtype=float)
    labels = np.asarray([1.0 if item.label == "modulation" else 0.0 for item in train])
    mean = matrix.mean(axis=0)
    scale = matrix.std(axis=0)
    scale[scale == 0] = 1.0
    design = np.column_stack([np.ones(len(matrix)), (matrix - mean) / scale])

    def objective(weights: np.ndarray) -> tuple[float, np.ndarray]:
        logits = np.clip(design @ weights, -30, 30)
        probabilities = 1 / (1 + np.exp(-logits))
        loss = -np.mean(labels * np.log(probabilities + 1e-12) + (1 - labels) * np.log(1 - probabilities + 1e-12))
        gradient = design.T @ (probabilities - labels) / len(labels)
        loss += 0.02 * np.sum(weights[1:] ** 2)
        gradient[1:] += 0.04 * weights[1:]
        return float(loss), gradient

    fitted = minimize(lambda weights: objective(weights)[0], np.zeros(design.shape[1]), jac=lambda weights: objective(weights)[1], method="BFGS")
    if not fitted.success:
        raise RuntimeError(f"musical baseline fit failed: {fitted.message}")
    return fitted.x, mean, scale


def _predict(items: list[MusicalEvidence], model: tuple[np.ndarray, np.ndarray, np.ndarray], vector: str) -> list[BinaryLabel]:
    weights, mean, scale = model
    matrix = np.asarray([getattr(item, vector)() for item in items], dtype=float)
    design = np.column_stack([np.ones(len(matrix)), (matrix - mean) / scale])
    return ["modulation" if value >= 0 else "tonicization" for value in design @ weights]


def evaluate_musical_baselines(evidence: Iterable[MusicalEvidence]) -> dict[str, Any]:
    items = tuple(evidence)
    labels = []
    predictions: dict[str, list[BinaryLabel]] = defaultdict(list)
    prediction_rows = []
    folds = {}
    for held_out in SOURCE_FAMILIES:
        train = [item for item in items if item.source_family != held_out]
        test = [item for item in items if item.source_family == held_out]
        musical = _fit(train, "musical_vector")
        combined = _fit(train, "combined_vector")
        fold_labels = [item.label for item in test]
        fold_predictions = {
            "musical_evidence": _predict(test, musical, "musical_vector"),
            "musical_plus_shape": _predict(test, combined, "combined_vector"),
        }
        labels.extend(fold_labels)
        for name, values in fold_predictions.items():
            predictions[name].extend(values)
        for index, item in enumerate(test):
            prediction_rows.append(
                {
                    "example_id": item.example_id,
                    "label": item.label,
                    **{name: values[index] for name, values in fold_predictions.items()},
                }
            )
        folds[held_out] = {name: binary_metrics(fold_labels, values) for name, values in fold_predictions.items()}
    return {
        "schema": "melo.mt-musical-baselines.v1",
        "example_count": len(items),
        "musical_feature_names": list(MUSICAL_FEATURES),
        "combined_feature_names": list(COMBINED_FEATURES),
        "folds": folds,
        "aggregate": {name: binary_metrics(labels, values) for name, values in predictions.items()},
        "out_of_fold_predictions": sorted(prediction_rows, key=lambda item: item["example_id"]),
        "evidence": [asdict(item) for item in items],
    }
