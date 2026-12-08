# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Content identities for the actual converter, Kernel and validation sources."""
import hashlib
import importlib.metadata
import json
from pathlib import Path
import platform
import subprocess

ROOT = Path(__file__).resolve().parents[2]
IGNORED = {'__pycache__', '.pytest_cache', 'target', '.git'}


def source_digest(root, members):
    root = Path(root).resolve()
    files = {}
    for member in members:
        path = root / member
        if not path.exists():
            raise ValueError(f'execution source is missing: {path}')
        candidates = path.rglob('*') if path.is_dir() else [path]
        for source in candidates:
            relative = source.relative_to(root)
            if not source.is_file() or any(part in IGNORED for part in relative.parts):
                continue
            files[relative.as_posix()] = hashlib.sha256(source.read_bytes()).hexdigest()
    if not files:
        raise ValueError('execution identity has no source files')
    return hashlib.sha256(json.dumps(files, sort_keys=True, separators=(',', ':')).encode()).hexdigest()


def cache_key(package_sha256, identity):
    material = dict(package_sha256=package_sha256, execution=identity)
    return hashlib.sha256(json.dumps(material, sort_keys=True, separators=(',', ':'), allow_nan=False).encode()).hexdigest()


def execution_identity(schema_root):
    def version(command):
        result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, check=True)
        return (result.stdout + result.stderr).strip()
    runtime = dict(python=platform.python_version(), cargo=version(['cargo', '--version']),
        rustc=version(['rustc', '--version', '--verbose']), xmllint=version(['xmllint', '--version']),
        packages={name: importlib.metadata.version(name) for name in ('lxml', 'jsonschema', 'music21', 'mido', 'harte-library', 'lark', 'jams', 'pandas', 'mir_eval', 'sortedcontainers')})
    return dict(schema='melopresto.execution-identity.v1',
        kernel=source_digest(ROOT, ['Libraries/melo/crates', 'Libraries/melo/Cargo.toml', 'Libraries/melo/Cargo.lock']),
        adapters=source_digest(ROOT, ['tools/musicxml_to_melo', 'tools/tims_to_melo', 'tools/chord_normalizer']),
        schemas=source_digest(ROOT, ['Specs/schemas']),
        musicxml_validation=source_digest(schema_root, ['schema', 'tests/schematron.py', 'tests/validations/melo.xsl']),
        runtime=runtime)
