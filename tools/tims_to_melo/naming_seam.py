# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Format-neutral chord interpretation values shared by every front end."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Literal, Mapping, Protocol, Sequence

from tools.chord_normalizer import tables
from tools.chord_normalizer.adapter import TiMSChordInput
from tools.tims_to_melo.source_frame import normalize_direct_and_via_c


_ROMAN_DEGREES = {"I": 1, "II": 2, "III": 3, "IV": 4, "V": 5, "VI": 6, "VII": 7}


@dataclass(frozen=True)
class ChordInterpretation:
    """One source chord interpreted at the naming boundary."""

    source_global_key_claim: str
    source_local_key_claim: str
    source_function_label: str
    source_local_tonic_ngen: int
    mode: str
    shape_root: str | None
    borrowed_from_mode: str | None
    function_status: str
    native_notes_ngen: tuple[int, ...]
    native_input: dict[str, Any]
    normalizer_result: dict[str, Any]
    transposition_ngen: int
    transposition_equivalent: bool
    naming_field: Literal["inner", "extended"] = "inner"

    def __post_init__(self) -> None:
        if self.naming_field not in {"inner", "extended"}:
            raise ValueError(f"unknown chord-naming field {self.naming_field!r}")


class Reinterpret(Protocol):
    """Re-interpret one chord under the two established override controls."""

    def __call__(
        self,
        *,
        frame_override: tuple[int, str] | None = None,
        shape_root_override: str | None = None,
    ) -> ChordInterpretation: ...


@dataclass(frozen=True)
class NamingChord:
    """One ordered chord plus its stable location and optional tonal context."""

    location: str
    ordinal: int
    interpretation: ChordInterpretation | None
    reinterpret: Reinterpret | None
    tonal_context: Mapping[str, Any] | None = None


@dataclass(frozen=True)
class ChordNeighbourhood:
    """An immutable ordered analysis and the position currently being named."""

    chords: tuple[NamingChord, ...]
    current_position: int

    def __post_init__(self) -> None:
        if not 0 <= self.current_position < len(self.chords):
            raise IndexError("current chord position is outside the analysis")

    @classmethod
    def from_sequence(
        cls, chords: Sequence[NamingChord], current_position: int
    ) -> "ChordNeighbourhood":
        return cls(tuple(chords), current_position)

    @property
    def current(self) -> NamingChord:
        return self.chords[self.current_position]


@dataclass(frozen=True)
class EvidenceResult:
    """A repaired seam value and its complete marker and counter changes."""

    interpretation: ChordInterpretation
    markers: Mapping[str, str]
    counter_bumps: Mapping[str, int]


class ScoreEvidence(Protocol):
    """Optional score-backed stages exposed only through seam values."""

    def surface(self, chord: NamingChord | None, adoption: Any) -> EvidenceResult | None: ...
    def symmetric(self, chord: NamingChord | None) -> EvidenceResult | None: ...
    def field_spelling(self, chord: NamingChord | None) -> EvidenceResult | None: ...
    def recenter(self, chord: NamingChord | None, adoption: Any) -> EvidenceResult | None: ...
    def respell(self, neighbourhood: ChordNeighbourhood | None) -> EvidenceResult | None: ...
    def adopted_reading(self, chord: NamingChord | None, adoption: Any) -> EvidenceResult | None: ...
    def alignment(self, chord: NamingChord | None) -> EvidenceResult | None: ...
    def arpeggiation(self, chord: NamingChord | None) -> EvidenceResult | None: ...
    def markers(self) -> Mapping[str, str]: ...


class _EmptyScoreEvidence:
    """Working absent providers for evidence-free corpora."""

    def surface(self, chord: NamingChord | None, adoption: Any) -> None:
        return None

    def symmetric(self, chord: NamingChord | None) -> None:
        return None

    def field_spelling(self, chord: NamingChord | None) -> None:
        return None

    def recenter(self, chord: NamingChord | None, adoption: Any) -> None:
        return None

    def respell(self, neighbourhood: ChordNeighbourhood | None) -> None:
        return None

    def adopted_reading(self, chord: NamingChord | None, adoption: Any) -> None:
        return None

    def alignment(self, chord: NamingChord | None) -> None:
        return None

    def arpeggiation(self, chord: NamingChord | None) -> None:
        return None

    def markers(self) -> Mapping[str, str]:
        return {}


@dataclass(frozen=True)
class NamingEvidence:
    """Optional adjudication and score evidence supplied beside a neighbourhood."""

    adjudications: Any | None = None
    score: ScoreEvidence | None = None

    @classmethod
    def empty(cls) -> "NamingEvidence":
        return cls(adjudications=None, score=_EmptyScoreEvidence())

    def __post_init__(self) -> None:
        if self.score is None:
            object.__setattr__(self, "score", _EmptyScoreEvidence())


def mode_relative_numeral(
    root_ngen: int, tonic_ngen: int, mode: str, numeral: str
) -> str:
    """Spell an analytical root as the nearest degree of an active mode."""
    mode_tonic = tables.class_ngen(tables.mode_tonic(mode))
    native_root = root_ngen - tonic_ngen + mode_tonic
    best: tuple[int, int, int] | None = None
    best_degree = 1
    best_alteration = 0
    for degree in range(1, 8):
        base = tables.class_ngen(
            tables.degree_syllable(tables.mode_tonic(mode), degree)
        )
        for alteration in range(-2, 3):
            distance = abs(native_root - (base + 7 * alteration))
            candidate = (distance, abs(alteration), degree * 10 + alteration + 2)
            if best is None or candidate < best:
                best = candidate
                best_degree = degree
                best_alteration = alteration
    accidental = (
        "#" * best_alteration
        if best_alteration > 0
        else "b" * -best_alteration
    )
    roman = next(
        token for token, degree in _ROMAN_DEGREES.items() if degree == best_degree
    )
    return accidental + (roman if numeral.isupper() else roman.lower())


#: The status of a shape root that no source states and a Kernel rule chose,
#: by the rule the Kernel reports (`shape_root_from`).
KERNEL_RULE_STATUS = {
    "next-chord": "kernel_rule_next_chord",
    "parallel-mode": "kernel_rule_parallel_mode",
    "fifths-above-tonic": "kernel_rule_fifths_above_tonic",
}
#: The status of a chord that takes the `?@` note-list name: no source states
#: the shape root and no Kernel rule chooses one.
NOTE_LIST_STATUS = "shape_root_not_established"
KERNEL_STATUSES = frozenset({*KERNEL_RULE_STATUS.values(), NOTE_LIST_STATUS})
#: The status a converter gives when the source states no shape root. The
#: Kernel then names the chord, and `interpret_chord` records how.
SHAPE_ROOT_NOT_STATED = "shape_root_not_stated"


def source_application_base(interpretation: "ChordInterpretation | None") -> int | None:
    """A chord's application base as the source spells it (TiMS stack of fifths)."""
    if interpretation is None:
        return None
    native = interpretation.native_input
    base = native.get("application_base_ngen")
    if base is None:
        base = native.get("analytical_root_ngen")
    if base is None and interpretation.normalizer_result.get("folds", 0) == 0:
        root = interpretation.normalizer_result.get("analytical_root")
        base = None if root is None else tables.extended_class_ngen(root)
    if base is None:
        return None
    frame_offset = interpretation.source_local_tonic_ngen - tables.class_ngen(tables.mode_tonic(interpretation.mode))
    return int(base) + frame_offset


def next_chord_contexts(interpretations: Sequence["ChordInterpretation | None"]) -> list[tuple[int | None, int | None]]:
    """Next non-repeated chord's application base and bass, in source coordinates.

    Repeats have the same application base and members. Unreadable chords are
    passed over. Both values always come from the same following chord.
    """
    chords = []
    for interpretation in interpretations:
        base = source_application_base(interpretation)
        if interpretation is None or base is None:
            chords.append(None)
            continue
        native = interpretation.native_input
        offset = interpretation.source_local_tonic_ngen - tables.class_ngen(tables.mode_tonic(interpretation.mode))
        notes = tuple(sorted(int(note) + offset for note in native.get("notes_ngen", ())))
        bass = native.get("bass_ngen")
        chords.append((base, notes, None if bass is None else int(bass) + offset))
    found = [(None, None)] * len(chords)
    following = None
    found_for_following = (None, None)
    for index in range(len(chords) - 1, -1, -1):
        own = chords[index]
        if own is None:
            continue
        if following is not None:
            found[index] = found_for_following if following[:2] == own[:2] else (following[0], following[2])
        following, found_for_following = own, found[index]
    return found


def next_application_bases(interpretations: Sequence["ChordInterpretation | None"]) -> list[int | None]:
    """Application bases from the shared paired next-chord context."""
    return [base for base, _ in next_chord_contexts(interpretations)]


def function_shape(
    *,
    numeral: str,
    mode: str,
    source_species: str,
    relative_root: bool = False,
    diminished: bool = False,
    half_diminished: bool = False,
    augmented: bool = False,
    seventh_shape: bool = False,
) -> tuple[str | None, str | None, str]:
    """Translate format-neutral functional evidence into a MeloPresto shape claim."""
    token = numeral.lstrip("#b")
    accidental = numeral[: len(numeral) - len(token)]
    degree = _ROMAN_DEGREES.get(token.upper())
    if degree is None:
        return None, None, "contested"
    if diminished or half_diminished:
        status = (
            "source_stated_applied_function"
            if relative_root
            else "source_stated_half_diminished_function"
            if half_diminished
            else "source_stated_diminished_function"
        )
        return "Ti", None, status
    if relative_root and token == "V":
        return "So", None, "source_stated_applied_function"
    if augmented:
        return None, None, "source_stated_augmented_triad"
    if seventh_shape:
        return "So", None, "source_stated_seventh_shape"
    native = tables.degree_syllable(tables.mode_tonic(mode), degree)
    native_stack = tables.canonical_stack_ngen(native, 5)
    native_intervals = tuple(
        (7 * (note - native_stack[0])) % 12 for note in native_stack[1:]
    )
    native_species = {
        (4, 7): "major",
        (3, 7): "minor",
        (3, 6): "diminished",
        (4, 8): "augmented",
    }.get(native_intervals, "other")
    if not accidental and source_species == native_species:
        return native, None, "deterministically_derived"
    # The source states no shape root for this chord. The Kernel's rules for an
    # unstated shape root name it (`melo_chord::normalize`), so that one place
    # chooses the shape root for every converter and every app.
    return None, None, SHAPE_ROOT_NOT_STATED


def interpret_chord(
    source: TiMSChordInput,
    *,
    source_global_key_claim: str,
    source_local_key_claim: str,
    source_function_label: str,
    source_local_tonic_ngen: int,
    mode: str,
    shape_root: str | None,
    borrowed_from_mode: str | None,
    function_status: str,
    source_function_claimed: bool,
) -> ChordInterpretation:
    """Run the shared adapter and Naming Core tail for one native source input."""
    proof = normalize_direct_and_via_c(source)
    result = proof.direct_result
    symmetric = (
        result.get("kind") == "Named"
        and any(marker in str(result.get("identity", "")) for marker in (":m3", ":M3"))
    )
    source_field_crossing = result.get("detail") == (
        "legacy-source-field-crossing-changes-lattice-intervals"
    )
    kernel_names_the_chord = shape_root is None and (
        function_status == SHAPE_ROOT_NOT_STATED or not source_function_claimed
    )
    if symmetric:
        function_status = "symmetric_no_shape_root"
    elif kernel_names_the_chord and result.get("kind") == "Named" and result.get("shape_root_from") in KERNEL_RULE_STATUS:
        function_status = KERNEL_RULE_STATUS[result["shape_root_from"]]
    elif kernel_names_the_chord and result.get("kind") == "DocumentedUnknown":
        function_status = NOTE_LIST_STATUS
    elif (
        shape_root is None
        and source_function_claimed
        and not source_field_crossing
        and function_status
        not in {"source_stated_augmented_triad", "symmetric_no_shape_root", SHAPE_ROOT_NOT_STATED}
    ):
        result = {
            "kind": "InsufficientInterpretation",
            "field": "shape_root",
            "candidates": (),
            "folds": proof.direct_result.get("folds", 0),
            "detail": "published chromatic or special function awaits reviewed MeloPresto mapping",
        }
    return ChordInterpretation(
        source_global_key_claim=source_global_key_claim,
        source_local_key_claim=source_local_key_claim,
        source_function_label=source_function_label,
        source_local_tonic_ngen=source_local_tonic_ngen,
        mode=mode,
        shape_root=shape_root,
        borrowed_from_mode=borrowed_from_mode,
        function_status=function_status,
        native_notes_ngen=tuple(proof.direct_input["notes_ngen"]),
        native_input=proof.direct_input,
        normalizer_result=result,
        transposition_ngen=proof.transposition_ngen,
        transposition_equivalent=proof.equivalent,
    )
