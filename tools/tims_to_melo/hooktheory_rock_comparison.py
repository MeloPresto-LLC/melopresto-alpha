# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Spelling-independent comparison helpers for HookTheory and Rock Corpus."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Iterable


MIN_ALIGNED_PAIRS = 4
MIN_EXCERPT_COVERAGE = 0.75
MIN_ROOT_AGREEMENT = 0.80


@dataclass(frozen=True)
class RootAlignment:
    """One local sequence alignment expressed as source-index pairs."""

    pairs: tuple[tuple[int, int], ...]
    score: int
    root_agreement: float


def local_align_roots(
    excerpt: Iterable[int], full_analysis: Iterable[int]
) -> RootAlignment:
    """Smith-Waterman alignment weighted primarily by analytical root."""
    left = [int(value) % 12 for value in excerpt]
    right = [int(value) % 12 for value in full_analysis]
    if not left or not right:
        return RootAlignment((), 0, 0.0)
    scores = [[0] * (len(right) + 1) for _ in range(len(left) + 1)]
    traces = [[0] * (len(right) + 1) for _ in range(len(left) + 1)]
    best_score = 0
    best = (0, 0)
    for i, left_root in enumerate(left, start=1):
        for j, right_root in enumerate(right, start=1):
            diagonal = scores[i - 1][j - 1] + (3 if left_root == right_root else -2)
            up = scores[i - 1][j] - 1
            across = scores[i][j - 1] - 1
            value = max(0, diagonal, up, across)
            scores[i][j] = value
            traces[i][j] = (
                1 if value == diagonal and value > 0
                else 2 if value == up and value > 0
                else 3 if value == across and value > 0
                else 0
            )
            if value > best_score:
                best_score = value
                best = (i, j)
    i, j = best
    pairs: list[tuple[int, int]] = []
    while i > 0 and j > 0 and scores[i][j] > 0:
        trace = traces[i][j]
        if trace == 1:
            pairs.append((i - 1, j - 1))
            i -= 1
            j -= 1
        elif trace == 2:
            i -= 1
        elif trace == 3:
            j -= 1
        else:
            break
    pairs.reverse()
    agreements = sum(left[a] == right[b] for a, b in pairs)
    return RootAlignment(
        tuple(pairs),
        best_score,
        0.0 if not pairs else agreements / len(pairs),
    )


def classify_pair(
    first_root: int,
    first_members: set[int],
    second_root: int,
    second_members: set[int],
) -> str:
    """Classify one aligned pair without conflating root and membership."""
    if int(first_root) % 12 != int(second_root) % 12:
        return "root_differs"
    normalized_first = {int(value) % 12 for value in first_members}
    normalized_second = {int(value) % 12 for value in second_members}
    if normalized_first == normalized_second:
        return "pitch_class_surface_agrees"
    first_intervals = {(value - int(first_root)) % 12 for value in normalized_first}
    second_intervals = {(value - int(second_root)) % 12 for value in normalized_second}
    difference = first_intervals ^ second_intervals
    if difference and difference <= {3, 4}:
        return "root_agrees_third_membership_differs"
    if normalized_first < normalized_second or normalized_second < normalized_first:
        return "root_agrees_extension_or_omission_differs"
    return "root_agrees_membership_differs"


def alignment_is_accepted(
    alignment: RootAlignment, *, excerpt_length: int
) -> bool:
    """Apply the preregistered minimum evidence for a section match."""
    if excerpt_length < MIN_ALIGNED_PAIRS:
        return False
    return (
        len(alignment.pairs) >= MIN_ALIGNED_PAIRS
        and len(alignment.pairs) / excerpt_length >= MIN_EXCERPT_COVERAGE
        and alignment.root_agreement >= MIN_ROOT_AGREEMENT
    )


def classify_name_difference(
    first_name: str | None,
    second_name: str | None,
    first_mode: str | None,
    second_mode: str | None,
    first_shape: int | None,
    second_shape: int | None,
    first_tonic_pc: int | None = None,
    second_tonic_pc: int | None = None,
) -> str:
    """Explain a name comparison after pitch-class membership is compared."""
    if first_name is None or second_name is None:
        return "naming_coverage_differs"
    if first_name == second_name:
        return "melo_name_agrees"
    if first_tonic_pc != second_tonic_pc:
        return "name_differs_tonal_center"
    if first_mode != second_mode:
        return "name_differs_mode"
    if (
        first_shape != second_shape
        or first_name.split(":")[-1] == second_name.split(":")[-1]
    ):
        return "name_differs_function_shape"
    return "name_differs_spelling_or_frontend"
