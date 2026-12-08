# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Verify source integrity and score links inside a Melo-Ready package.

These are transport checks, not a verdict on musical completeness or Kernel
validity. The full boundary validator must perform the remaining checks before
allowing the shared final writer to publish notation.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
from urllib.parse import unquote, urlsplit

from .ready_time import index_musicxml


class PackageError(ValueError):
    """Source bytes or interpretation links do not match the package claim."""


def _require(condition, message):
    if not condition:
        raise PackageError(message)


def _object(pairs):
    result = {}
    for key, value in pairs:
        _require(key not in result, f'duplicate JSON field {key}')
        result[key] = value
    return result


def _canonical(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'), allow_nan=False)


def _nonfinite(value):
    raise PackageError(f'nonfinite JSON number {value}')


def _local_member(directory: Path, uri: str) -> Path:
    parsed = urlsplit(uri)
    _require(not parsed.scheme and not parsed.netloc and not parsed.query and not parsed.fragment, 'package member must use a relative artifact path')
    relative = Path(unquote(parsed.path))
    _require(not relative.is_absolute() and '..' not in relative.parts, 'resource path escapes package')
    resolved = (directory / relative).resolve()
    _require(resolved.is_relative_to(directory), 'resource symlink escapes package')
    _require(resolved.is_file(), f'package member is missing: {uri}')
    return resolved


def verify_score_package(directory: Path, *, external_resources: dict[str, Path] | None = None) -> dict:
    directory = directory.resolve()
    manifest_path = _local_member(directory, 'melo-ready.json')
    manifest_bytes = manifest_path.read_bytes()
    try:
        document = json.loads(manifest_bytes, object_pairs_hook=_object, parse_constant=_nonfinite)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise PackageError(f'invalid package JSON: {error}') from error
    _require(isinstance(document, dict) and document.get('schema') == 'melopresto.melo-ready.v1', 'wrong Melo-Ready package schema')
    resources = document.get('resources')
    _require(isinstance(resources, list) and resources, 'package requires source resources')
    external_resources = external_resources or {}
    ids = set()
    score_resource = None
    score_bytes = None
    for resource in resources:
        _require(isinstance(resource, dict), 'resource must be an object')
        identifier = resource.get('id')
        _require(isinstance(identifier, str) and identifier, 'resource requires identity')
        _require(identifier not in ids, f'duplicate resource {identifier}')
        ids.add(identifier)
        role, uri, digest = (resource.get(key) for key in ('role', 'uri', 'sha256'))
        _require(isinstance(role, str) and role and isinstance(uri, str) and uri, 'resource needs role and URI')
        _require(isinstance(digest, str) and re.fullmatch('[0-9a-f]{64}', digest), 'resource requires a SHA-256 digest')
        producer = resource.get('producer')
        _require(isinstance(producer, dict) and all(isinstance(producer.get(key), str) and producer[key] for key in ('name', 'version')), 'resource requires named, versioned producer')
        if role == 'standard-score':
            _require(score_resource is None, 'package requires exactly one standard score')
            path = _local_member(directory, uri)
            _require(path == _local_member(directory, 'score.musicxml'), 'standard score must bind package score.musicxml')
            score_resource = identifier
            score_bytes = path.read_bytes()
            actual = hashlib.sha256(score_bytes).hexdigest()
        else:
            parsed = urlsplit(uri)
            if parsed.scheme or parsed.netloc:
                _require(identifier in external_resources, f'external resource {identifier} needs explicit local binding')
                path = Path(external_resources[identifier])
                _require(path.is_file(), f'external resource is unavailable: {identifier}')
            else:
                path = _local_member(directory, uri)
            with path.open('rb') as stream:
                actual = hashlib.file_digest(stream, 'sha256').hexdigest()
        _require(actual == digest, f'stale resource digest: {identifier}')
    _require(set(external_resources).issubset(ids), 'external binding names an absent resource')
    _require(score_bytes is not None, 'package requires a standard-score resource')
    anchors = document.get('anchors')
    _require(isinstance(anchors, dict) and anchors.get('score_resource_id') == score_resource, 'anchors must bind the standard score_resource_id')
    score = index_musicxml(score_bytes)
    _require(_canonical(anchors.get('score_map')) == _canonical(score.to_json()), 'stale or incomplete exact score map')
    roles = document.get('roles')
    _require(isinstance(roles, dict), 'package requires explicit melody and staff roles')
    melody = roles.get('melody_note_ids')
    _require(isinstance(melody, list) and melody and all(isinstance(n, str) for n in melody), 'package requires explicit melody note identities')
    _require(len(set(melody)) == len(melody), 'duplicate melody note identity')
    notes = {n.id: n for n in score.notes}
    _require(all(n in notes and notes[n].kind == 'pitch' for n in melody), 'melody identity does not resolve to a pitched note')
    _require(roles.get('unpitched') == 'preserve', 'unpitched events require explicit preservation')
    staves = roles.get('staves')
    _require(isinstance(staves, list), 'package requires explicit staff assignments')
    assignments = []
    for staff in staves:
        _require(isinstance(staff, dict), 'staff assignment must be an object')
        _require(staff.get('target_instrument') == 'jammer', 'target notation must use the jammer')
        _require(isinstance(staff.get('part'), str) and type(staff.get('staff')) is int and staff['staff'] > 0, 'invalid staff assignment identity')
        assignments.append((staff['part'], staff['staff']))
    _require(len(set(assignments)) == len(assignments), 'duplicate staff assignments')
    _require(set(assignments) == {(n.part, n.staff) for n in score.notes}, 'staff assignments do not cover the source score exactly')
    return {'schema': 'melopresto.melo-ready-score-checks.v1',
            'package_sha256': hashlib.sha256(manifest_bytes).hexdigest(),
            'score_sha256': hashlib.sha256(score_bytes).hexdigest(),
            'resources': len(resources), 'note_events': len(score.notes), 'melody_notes': len(melody),
            'checks': ['resource-digests', 'exact-score-map', 'melody-and-staff-links']}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--package', required=True, type=Path)
    args = parser.parse_args()
    print(json.dumps(verify_score_package(args.package), indent=2))


if __name__ == '__main__':
    main()
