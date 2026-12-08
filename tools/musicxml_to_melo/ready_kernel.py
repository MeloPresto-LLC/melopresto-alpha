# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Invoke the shared public Kernel derivation seam without musical arithmetic."""

from functools import lru_cache
from copy import deepcopy
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def _command(argument):
    completed = subprocess.run([
        'cargo', 'run', '--quiet', '--locked', '--offline', '--manifest-path',
        str(ROOT / 'Libraries/melo/Cargo.toml'), '-p', 'melo-musicxml-conversion', '--example',
        'melo_ready', '--', argument,
    ], cwd=ROOT, capture_output=True, text=True)
    if completed.returncode:
        raise ValueError('Kernel refused Melo-Ready derivation: ' + completed.stderr.strip())
    return json.loads(completed.stdout)


def default_configuration():
    """Canonical authoring seed; callers still select tuning and mode explicitly."""
    return deepcopy(_default_configuration())


@lru_cache(maxsize=1)
def _default_configuration():
    return _command('default-configuration')


def derive(request):
    with tempfile.TemporaryDirectory(prefix='melo-ready-kernel-') as directory:
        path = Path(directory) / 'request.json'
        path.write_text(json.dumps(request, allow_nan=False))
        return _command(str(path))
