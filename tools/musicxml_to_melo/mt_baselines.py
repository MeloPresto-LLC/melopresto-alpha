# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Transparent M/T event baselines over the released textbook benchmark."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import asdict, dataclass
import math
from typing import Any, Iterable, Literal

import numpy as np
from scipy.optimize import minimize

from .mt_benchmark import BenchmarkRecord, SOURCE_FAMILIES


BinaryLabel = Literal["modulation", "tonicization"]


@dataclass(frozen=True)
class TransitionExample:
    """One reference modulation boundary or applied-key span."""

    example_id: str
    source_family: str
    source_file: str
    offset_quarter_notes: float
    label: BinaryLabel
    prior_key: str
    destination_key: str
    duration_quarter_notes: float
    onset_count: int
    returns_to_prior: bool
    boundary_on_tonic: bool
    closes_v_to_i: bool
    tonic_distance_semitones: int

    def feature_vector(self) -> tuple[float, ...]:
        return (
            math.log1p(self.duration_quarter_notes),
            math.log1p(self.onset_count),
            float(self.returns_to_prior),
            float(self.boundary_on_tonic),
            float(self.closes_v_to_i),
            self.tonic_distance_semitones / 6.0,
        )


def _tonic_distance(first: str, second: str) -> int:
    from music21 import key

    def parse(value: str) -> Any:
        tonic, mode = value.rsplit(" ", 1)
        return key.Key(tonic, mode)

    first_pc = parse(first).tonic.pitchClass
    second_pc = parse(second).tonic.pitchClass
    distance = abs(first_pc - second_pc)
    return min(distance, 12 - distance)


def _is_tonic_figure(figure: str) -> bool:
    token = figure.split("/", 1)[0].lstrip("#b")
    return token.startswith("I") or token.startswith("i")


def _closes_v_i(figures: list[str]) -> bool:
    if len(figures) < 2:
        return False
    prior = figures[-2].split("/", 1)[0].lstrip("#b")
    final = figures[-1].split("/", 1)[0].lstrip("#b")
    return prior.startswith(("V", "vii")) and final.startswith(("I", "i"))


def _modulation_examples(records: list[BenchmarkRecord]) -> list[TransitionExample]:
    boundaries = [index for index, record in enumerate(records) if record.local_key_change]
    results = []
    for position, start in enumerate(boundaries):
        end = boundaries[position + 1] if position + 1 < len(boundaries) else len(records)
        span = records[start:end]
        prior_key = records[start - 1].modulation_key
        destination = records[start].modulation_key
        following_key = records[end].modulation_key if end < len(records) else None
        results.append(
            TransitionExample(
                example_id=f"{records[start].source_file}:M:{records[start].offset}",
                source_family=records[start].source_family,
                source_file=records[start].source_file,
                offset_quarter_notes=float(records[start].offset),
                label="modulation",
                prior_key=prior_key,
                destination_key=destination,
                duration_quarter_notes=float(sum((item.duration for item in span), start=records[start].duration * 0)),
                onset_count=len(span),
                returns_to_prior=following_key == prior_key,
                boundary_on_tonic=_is_tonic_figure(records[start].figure),
                closes_v_to_i=_closes_v_i([item.figure for item in span]),
                tonic_distance_semitones=_tonic_distance(prior_key, destination),
            )
        )
    return results


def _tonicization_examples(records: list[BenchmarkRecord]) -> list[TransitionExample]:
    results = []
    index = 0
    while index < len(records):
        first = records[index]
        if not first.is_tonicized:
            index += 1
            continue
        end = index + 1
        while (
            end < len(records)
            and records[end].is_tonicized
            and records[end].modulation_key == first.modulation_key
            and records[end].tonicization_key == first.tonicization_key
        ):
            end += 1
        span = records[index:end]
        following = records[end] if end < len(records) else None
        results.append(
            TransitionExample(
                example_id=f"{first.source_file}:T:{first.offset}",
                source_family=first.source_family,
                source_file=first.source_file,
                offset_quarter_notes=float(first.offset),
                label="tonicization",
                prior_key=first.modulation_key,
                destination_key=first.tonicization_key,
                duration_quarter_notes=float(sum((item.duration for item in span), start=first.duration * 0)),
                onset_count=len(span),
                returns_to_prior=following is not None and following.tonicization_key == first.modulation_key,
                boundary_on_tonic=_is_tonic_figure(first.figure),
                closes_v_to_i=_closes_v_i([item.figure for item in span]),
                tonic_distance_semitones=_tonic_distance(first.modulation_key, first.tonicization_key),
            )
        )
        index = end
    return results


def build_transition_examples(records: Iterable[BenchmarkRecord]) -> tuple[TransitionExample, ...]:
    """Derive event-level modulation and tonicization examples."""
    by_file: dict[str, list[BenchmarkRecord]] = defaultdict(list)
    for record in records:
        by_file[record.source_file].append(record)
    examples: list[TransitionExample] = []
    for source_file, items in by_file.items():
        items.sort(key=lambda item: item.ordinal)
        examples.extend(_modulation_examples(items))
        examples.extend(_tonicization_examples(items))
    return tuple(
        sorted(examples, key=lambda item: (item.source_file, item.offset_quarter_notes, item.label))
    )


def binary_metrics(labels: Iterable[BinaryLabel], predictions: Iterable[BinaryLabel]) -> dict[str, Any]:
    truth = tuple(labels)
    predicted = tuple(predictions)
    if len(truth) != len(predicted) or not truth:
        raise ValueError("metrics require equal nonempty label and prediction sequences")
    matrix = {
        actual: {guess: 0 for guess in ("modulation", "tonicization")}
        for actual in ("modulation", "tonicization")
    }
    for actual, guess in zip(truth, predicted, strict=True):
        matrix[actual][guess] += 1
    per_class = {}
    recalls = []
    for label in ("modulation", "tonicization"):
        tp = matrix[label][label]
        fn = sum(matrix[label].values()) - tp
        fp = sum(matrix[other][label] for other in matrix if other != label)
        precision = tp / (tp + fp) if tp + fp else 0.0
        recall = tp / (tp + fn) if tp + fn else 0.0
        f1 = 2 * precision * recall / (precision + recall) if precision + recall else 0.0
        per_class[label] = {"precision": precision, "recall": recall, "f1": f1}
        recalls.append(recall)
    return {
        "count": len(truth),
        "accuracy": sum(a == b for a, b in zip(truth, predicted, strict=True)) / len(truth),
        "balanced_accuracy": sum(recalls) / len(recalls),
        "per_class": per_class,
        "confusion": matrix,
    }


def _fit_threshold(train: list[TransitionExample], field: str) -> tuple[float, bool]:
    values = sorted({float(getattr(item, field)) for item in train})
    candidates = [values[0] - 1.0, *[(a + b) / 2 for a, b in zip(values, values[1:])], values[-1] + 1.0]
    best: tuple[float, float, bool] | None = None
    labels = [item.label for item in train]
    for threshold in candidates:
        for high_is_modulation in (True, False):
            predictions = [
                "modulation"
                if (float(getattr(item, field)) >= threshold) == high_is_modulation
                else "tonicization"
                for item in train
            ]
            score = binary_metrics(labels, predictions)["balanced_accuracy"]
            candidate = (score, -threshold, high_is_modulation)
            if best is None or candidate > best:
                best = candidate
    assert best is not None
    return -best[1], best[2]


def _threshold_predictions(items: list[TransitionExample], field: str, model: tuple[float, bool]) -> list[BinaryLabel]:
    threshold, high_is_modulation = model
    return [
        "modulation"
        if (float(getattr(item, field)) >= threshold) == high_is_modulation
        else "tonicization"
        for item in items
    ]


def _fit_logistic(train: list[TransitionExample]) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    matrix = np.asarray([item.feature_vector() for item in train], dtype=float)
    labels = np.asarray([1.0 if item.label == "modulation" else 0.0 for item in train])
    mean = matrix.mean(axis=0)
    scale = matrix.std(axis=0)
    scale[scale == 0] = 1.0
    normalized = (matrix - mean) / scale
    design = np.column_stack([np.ones(len(normalized)), normalized])

    def objective(weights: np.ndarray) -> tuple[float, np.ndarray]:
        logits = np.clip(design @ weights, -30.0, 30.0)
        probabilities = 1.0 / (1.0 + np.exp(-logits))
        loss = -np.mean(labels * np.log(probabilities + 1e-12) + (1 - labels) * np.log(1 - probabilities + 1e-12))
        penalty = 0.01 * np.sum(weights[1:] ** 2)
        gradient = design.T @ (probabilities - labels) / len(labels)
        gradient[1:] += 0.02 * weights[1:]
        return float(loss + penalty), gradient

    fitted = minimize(
        lambda weights: objective(weights)[0],
        np.zeros(design.shape[1]),
        jac=lambda weights: objective(weights)[1],
        method="BFGS",
    )
    if not fitted.success:
        raise RuntimeError(f"logistic baseline failed to fit: {fitted.message}")
    return fitted.x, mean, scale


def _logistic_predictions(items: list[TransitionExample], model: tuple[np.ndarray, np.ndarray, np.ndarray]) -> list[BinaryLabel]:
    weights, mean, scale = model
    matrix = np.asarray([item.feature_vector() for item in items], dtype=float)
    design = np.column_stack([np.ones(len(matrix)), (matrix - mean) / scale])
    return ["modulation" if value >= 0 else "tonicization" for value in design @ weights]


def evaluate_leave_one_family_out(examples: Iterable[TransitionExample]) -> dict[str, Any]:
    """Evaluate transparent baselines without source-family leakage."""
    items = tuple(examples)
    folds = {}
    aggregate_labels: list[BinaryLabel] = []
    aggregate_predictions: dict[str, list[BinaryLabel]] = defaultdict(list)
    for held_out in SOURCE_FAMILIES:
        train = [item for item in items if item.source_family != held_out]
        test = [item for item in items if item.source_family == held_out]
        if not train or not test:
            raise ValueError(f"source-family fold {held_out} is empty")
        duration_model = _fit_threshold(train, "duration_quarter_notes")
        onset_model = _fit_threshold(train, "onset_count")
        logistic_model = _fit_logistic(train)
        predictions = {
            "source_annotation_oracle": [item.label for item in test],
            "always_modulation": ["modulation" for _ in test],
            "duration_threshold": _threshold_predictions(test, "duration_quarter_notes", duration_model),
            "onset_threshold": _threshold_predictions(test, "onset_count", onset_model),
            "regularized_combination": _logistic_predictions(test, logistic_model),
        }
        labels = [item.label for item in test]
        folds[held_out] = {
            "train_count": len(train),
            "test_count": len(test),
            "source_family_disjoint": not ({item.source_family for item in train} & {item.source_family for item in test}),
            "models": {name: binary_metrics(labels, values) for name, values in predictions.items()},
            "fitted": {
                "duration_threshold": {"threshold": duration_model[0], "high_is_modulation": duration_model[1]},
                "onset_threshold": {"threshold": onset_model[0], "high_is_modulation": onset_model[1]},
            },
        }
        aggregate_labels.extend(labels)
        for name, values in predictions.items():
            aggregate_predictions[name].extend(values)
    return {
        "schema": "melo.mt-transparent-baselines.v1",
        "example_count": len(items),
        "label_counts": {
            label: sum(item.label == label for item in items)
            for label in ("modulation", "tonicization")
        },
        "feature_names": [
            "log_duration",
            "log_onset_count",
            "returns_to_prior",
            "boundary_on_tonic",
            "closes_v_to_i",
            "tonic_distance_semitones",
        ],
        "folds": folds,
        "aggregate": {
            name: binary_metrics(aggregate_labels, values)
            for name, values in aggregate_predictions.items()
        },
        "examples": [asdict(item) for item in items],
    }
