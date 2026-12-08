# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Run the unchanged corpus parser with an isolated, pinned dependency set."""
import importlib.metadata
import json
import os
from pathlib import Path
import subprocess
import sys

from .execution_identity import source_digest
from .ready_package import _require


def runtime_identity(runtime=None):
    path = Path(runtime or os.environ.get('MELO_HARMALYSIS_RUNTIME',
        str(Path(sys.prefix) / 'melo-tool-runtimes/harmalysis-0.9.1'))).resolve()
    versions = {d.metadata['Name']: d.version for d in importlib.metadata.distributions(path=[str(path)])}
    expected = {'harmalysis': '0.9.1', 'lark-parser': '0.8.9'}
    _require(all(versions.get(k) == v for k, v in expected.items()),
             'Harmalysis requires the isolated pinned runtime; install harmalysis-requirements.txt into MELO_HARMALYSIS_RUNTIME')
    return dict(path=str(path), versions=expected, sha256=source_digest(path, ['harmalysis', 'lark']))


def interpret(labels, *, runtime=None):
    _require(labels and all(isinstance(s, str) and s for s in labels), 'Harmalysis needs a finite nonempty label sequence')
    identity = runtime_identity(runtime)
    worker = Path(__file__).with_name('harmalysis_worker.py')
    env = dict(os.environ, PYTHONPATH=identity['path'], PYTHONNOUSERSITE='1')
    result = subprocess.run([sys.executable, str(worker)], input=json.dumps(labels),
        capture_output=True, text=True, env=env, timeout=60)
    _require(result.returncode == 0, 'Harmalysis interpretation failed: ' + result.stderr.strip())
    parsed = json.loads(result.stdout)
    _require(len(parsed) == len(labels), 'Harmalysis lost source labels')
    _require(runtime_identity(runtime) == identity, 'Harmalysis runtime changed during interpretation')
    return parsed, identity
