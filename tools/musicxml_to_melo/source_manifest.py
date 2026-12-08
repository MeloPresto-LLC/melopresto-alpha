# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Validate the finite source-toolchain research handoff, without converting music."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re

from jsonschema import Draft202012Validator, ValidationError



class ManifestError(ValueError):
    pass


def _require(condition, message):
    if not condition:
        raise ManifestError(message)


def _resource(record, check_local):
    _require(isinstance(record, dict), "resource must be an object")
    path, digest = record.get('path'), record.get('sha256')
    _require(isinstance(path, str) and path and not any(c in path for c in '*?[]'), 'resource requires a finite path')
    _require(isinstance(digest, str) and re.fullmatch('[0-9a-f]{64}', digest), f'{path}: missing SHA-256 digest')
    if check_local:
        file = Path(path)
        _require(file.is_file(), f'missing source: {file}')
        with file.open('rb') as stream:
            _require(hashlib.file_digest(stream, 'sha256').hexdigest() == digest, f'stale source digest: {file}')


def validate_handoff(directory: Path, *, check_local: bool = False) -> dict:
    schema_path = Path(__file__).resolve().parents[2] / 'Specs/schemas/source-toolchain-handoff-v1.schema.json'
    validator = Draft202012Validator(json.loads(schema_path.read_text()))
    documents = {}
    for filename, schema in (
        ('source-capabilities.json', 'melopresto.source-capabilities.v1'),
        ('policy-evidence.json', 'melopresto.toolchain-policy-evidence.v1'),
        ('pilot-manifest.json', 'melopresto.toolchain-pilots.v1'),
    ):
        value = json.loads((directory / filename).read_text())
        try:
            validator.validate(value)
        except ValidationError as error:
            raise ManifestError(f'{filename}: schema validation failed: {error.message}') from error
        _require(value.get('schema') == schema, f'{filename}: wrong schema')
        _require(value.get('evidence'), f'{filename}: unsourced handoff')
        for record in value['evidence']:
            _resource(record, check_local)
        documents[filename] = value
    inventory = documents['source-capabilities.json']
    policies = documents['policy-evidence.json']
    manifest = documents['pilot-manifest.json']
    _require(inventory.get('scope') and inventory.get('formats'), 'inventory needs an explicit search scope and formats')
    corpora = inventory.get('corpora', [])
    _require(corpora and len({c['id'] for c in corpora}) == len(corpora), 'missing or duplicate corpus identity')
    for corpus in corpora:
        _require(corpus.get('path') and corpus.get('coverage') and corpus.get('consumer'), f"{corpus['id']}: unsourced or unmapped corpus")
        _require(set(corpus['format_counts']).issubset(inventory['formats']), f"{corpus['id']}: unclassified format")
    _require(policies.get('policy_version') == manifest.get('policy_version'), 'pilot and policy versions differ')
    for policy in policies.get('policies', []):
        _require(policy.get('sources'), f"{policy.get('id')}: unsourced policy")
    _require(manifest.get('bulk_conversion') is False, 'bulk conversion is forbidden')
    pilots = manifest.get('pilots', [])
    _require(pilots and len({p['id'] for p in pilots}) == len(pilots), 'missing or duplicate pilot identity')
    for pilot in pilots:
        _require(pilot.get('artifacts'), f"{pilot['id']}: missing source artifacts")
        for record in pilot['artifacts']:
            _resource(record, check_local)
        _require(pilot.get('stage') in {'B', 'C', 'D', 'E'}, f"{pilot['id']}: unknown stage")
        _require(type(pilot.get('allow_conversion')) is bool, f"{pilot['id']}: no explicit conversion disposition")
        if pilot['allow_conversion']:
            _require(pilot.get('selected_decisions') and pilot.get('notation_oracle'), f"{pilot['id']}: conversion requires frozen decisions and notation oracle")
    return {'corpora': len(corpora), 'formats': len(inventory['formats']), 'pilots': len(pilots), 'runnable_pilots': sum(p['allow_conversion'] for p in pilots), 'local_hashes_checked': check_local, 'distance_metric_required': policies['distance_semantics'].get('metric_required_for_construction', False)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest-directory', type=Path, default=Path(__file__).resolve().parents[2] / 'Plans/Source_to_Melo_Toolchain')
    parser.add_argument('--check-local', action='store_true')
    args = parser.parse_args()
    print(json.dumps(validate_handoff(args.manifest_directory, check_local=args.check_local), indent=2))


if __name__ == '__main__':
    main()
