# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Immutable, content-checked reuse of finite converter results."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import tempfile


def dependency_key(inputs, execution):
    raw = json.dumps(dict(inputs=inputs, execution=execution), sort_keys=True,
                     separators=(',', ':'), allow_nan=False).encode()
    return hashlib.sha256(raw).hexdigest()


def _files(directory):
    files = {}
    for path in sorted(directory.rglob('*')):
        if path.is_symlink():
            raise ValueError('cache artifacts must not contain symbolic links')
        if path.is_file():
            files[path.relative_to(directory).as_posix()] = hashlib.sha256(path.read_bytes()).hexdigest()
    return files


def cached_result(cache, key, destination, build):
    """Build a fresh destination or copy a fully verified immutable entry.

    A damaged entry remains available for diagnosis. Rebuilding never promotes
    partial artifacts or overwrites previous evidence. The caller publishes the
    destination only after this function succeeds.
    """
    cache, destination = Path(cache), Path(destination)
    if not re.fullmatch('[0-9a-f]{64}', key):
        raise ValueError('cache key must be a SHA-256 identity')
    if destination.exists():
        raise ValueError('cache destination must be new')
    cache.mkdir(parents=True, exist_ok=True)
    entry = cache / key
    damaged = entry.exists() or entry.is_symlink()
    if damaged and not entry.is_symlink():
        try:
            record = json.loads((entry / 'manifest.json').read_text())
            artifacts = entry / 'artifacts'
            valid = (not artifacts.is_symlink() and record['key'] == key
                     and record['schema'] == 'melopresto.finite-cache.v1'
                     and bool(record['files']) and _files(artifacts) == record['files'])
        except (OSError, ValueError, KeyError, TypeError):
            valid = False
        if valid:
            shutil.copytree(artifacts, destination)
            if _files(destination) != record['files']:
                raise ValueError('cache artifacts changed during copying')
            return dict(status='reused', key=key)
    destination.mkdir(parents=True)
    build(destination)
    files = _files(destination)
    if not files:
        raise ValueError('successful conversion produced no cacheable artifacts')
    if damaged:
        return dict(status='rebuilt-invalid-cache', key=key)
    with tempfile.TemporaryDirectory(prefix='.pending-', dir=cache) as temporary:
        pending = Path(temporary) / 'entry'
        pending.mkdir()
        shutil.copytree(destination, pending / 'artifacts')
        if _files(pending / 'artifacts') != files:
            raise ValueError('conversion artifacts changed during cache publication')
        (pending / 'manifest.json').write_text(json.dumps(dict(
            schema='melopresto.finite-cache.v1', key=key, files=files), sort_keys=True) + '\n')
        try:
            os.rename(pending, entry)
        except OSError:
            if not entry.exists():
                raise
            # Another finite run published this immutable key first.
    return dict(status='built', key=key)
