# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Stream and replay every displayed analytical and performed chord proof."""
from __future__ import annotations
import argparse
from collections import Counter
from pathlib import Path
from .canonical_records import _write_json, naming_provenance
from .chord_evidence import harmonic_event, validate_evidence
from .stream_rows import rows


def audit(records):
    counts, failures = Counter(), []
    for row in records:
        counts['rows'] += 1
        counts['corpus:' + row['corpus_id']] += 1
        proof = row.get('chord_evidence')
        counts['observation:' + (proof or {}).get('observation_status', 'unavailable')] += 1
        if not proof:
            continue
        counts['analytical_spans'] += 1
        counts['source_spans_with_additions'] += bool(proof['analysis']['declared_additions'])
        events = [harmonic_event(proof)]
        for performed in proof['performed']:
            counts['performed_intervals'] += 1
            counts['performed_result:' + performed['result']['kind']] += 1
            disagreements = performed['evidence']['disagreements']
            counts['intervals_with_membership_difference'] += bool(disagreements['declared_only_members'] or disagreements['observed_only_members'])
            counts['intervals_with_bass_difference'] += bool(disagreements['bass_differs'])
            events.append(performed)
        for event in events:
            if not event.get('name'):
                continue
            try:
                validate_evidence(event['evidence'], expected_name=event['name'])
                counts['validated_named_events'] += 1
            except (ValueError, KeyError, TypeError) as error:
                failures.append(dict(token_id=row['token_id'], event_id=event.get('id'), error=str(error)))
    return dict(schema='melo.chord-evidence-corpus-audit.v1', counts=dict(sorted(counts.items())),
                failures=failures, private_source_rows_committed=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--canonical-chords', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = audit(rows(args.canonical_chords))
    result['naming_provenance'] = naming_provenance()
    _write_json(args.output, result)
    print(result['counts'], 'failures:', len(result['failures']))
    return bool(result['failures'])


if __name__ == '__main__':
    raise SystemExit(main())
