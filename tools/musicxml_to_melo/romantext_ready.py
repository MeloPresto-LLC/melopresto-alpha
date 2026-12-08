# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""RomanText plus an aligned full score enters the common analytical boundary."""
from pathlib import Path
from lxml import etree
from .ready_package import _require
from .ready_time import index_musicxml


def build_package(source: Path, analysis_path: Path, directory: Path, *, work_id: str,
                  melody_part: str, policy_version: str, frozen: dict | None = None,
                  generator_cents: float = 700.0, period_cents: float = 1200.0,
                  adjudication_decisions=(), adjudication_mode='literal-source',
                  additional_resources=(), source_preparation=None):
    """Read one finite work; explicit source adoption is the unfrozen policy.

    Frozen fixtures retain the original expert records as evidence. A repaired
    transition records a new endpoint-bound revision and revalidates successors.
    """
    import music21
    from music21 import converter
    from .preanalyzed_satb import (_parse_source, _measure_spans, _reconcile_analysis_timing,
        _analysis_events, _analysis_pitch_transposition, _align_scaled_events_to_score,
        _verify_analysis_alignment, _seed_unannotated_prelude, _state_timeline, published_function)
    source, analysis_path, directory = Path(source), Path(analysis_path), Path(directory)
    _require(not directory.exists() or not any(directory.iterdir()), 'Melo-Ready package destination must be empty')
    tree, member, _ = _parse_source(source)
    source_bytes = etree.tostring(tree, encoding='utf-8', xml_declaration=True)
    exact = index_musicxml(source_bytes)
    melody = [n.id for n in exact.notes if n.part == melody_part and n.kind == 'pitch']
    _require(melody, 'explicit melody part has no pitched source notes')
    score = converter.parse(source, forceSource=True)
    analysis = converter.parse(analysis_path, format='romanText')
    spans = _measure_spans(score, len(tree.getroot().find('part').findall('measure')))
    events, timing = _reconcile_analysis_timing(score, analysis, spans, _analysis_events(analysis), allow_terminal_continuation=True)
    events, pitch_alignment = _analysis_pitch_transposition(score, events)
    events, harmonic_alignment = _align_scaled_events_to_score(score, events, timing)
    alignment = _verify_analysis_alignment(score, spans, events, timing)
    state_events, prelude = _seed_unannotated_prelude(score, events)
    alignment['harmonic_pitch_alignment'] = pitch_alignment
    if harmonic_alignment is not None:
        alignment['scaled_harmonic_alignment'] = harmonic_alignment
    if prelude is not None:
        alignment['analysis_unannotated_prelude'] = prelude
    from .analysis_ready import build_event_package
    return build_event_package(source, analysis_path, directory, events,
        work_id=work_id, melody_part=melody_part, policy_version=policy_version,
        reader='RomanText', reader_version=music21.__version__, state_events=state_events,
        alignment=alignment, diagnostics=dict(timing=timing, pitch_alignment=pitch_alignment,
            harmonic_alignment=harmonic_alignment, prelude=prelude), frozen=frozen,
        generator_cents=generator_cents, period_cents=period_cents,
        adjudication_decisions=adjudication_decisions, adjudication_mode=adjudication_mode,
        additional_resources=additional_resources, source_preparation=source_preparation)
