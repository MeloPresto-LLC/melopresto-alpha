# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Reuse Score's native-score export without a lossy MIDI intermediary."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from .ready_package import _require
from .ready_time import index_musicxml


def score_process_environment():
    """Use the platform shipped by macOS Score; honor an explicit Qt selection."""
    env = dict(os.environ)
    env.setdefault('QT_QPA_PLATFORM', 'cocoa' if sys.platform == 'darwin' else 'offscreen')
    env.setdefault('QT_QUICK_BACKEND', 'software')
    env.setdefault('QT_QUICK_CONTROLS_STYLE', 'Basic')
    return env


def normalize(source, output, executable, *, midi_options=None):
    source, output, executable = Path(source).resolve(), Path(output), Path(executable).resolve()
    source_hash = hashlib.sha256(source.read_bytes()).hexdigest()
    binary_hash = hashlib.sha256(executable.read_bytes()).hexdigest()
    _require(not output.exists(), 'normalization output must be new')
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.normalize-', dir=output.parent) as temporary:
        pending = Path(temporary) / 'score.musicxml'
        command = [str(executable), '-t', '-o', str(pending), str(source)]
        if midi_options is not None:
            options = Path(temporary) / 'midi-options.xml'
            options.write_bytes(midi_options)
            command[1:1] = ['-M', str(options)]
        env = score_process_environment()
        result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=180)
        _require(result.returncode == 0 and pending.is_file(),
                 'native score normalization failed: ' + result.stderr[-2000:])
        contents = pending.read_bytes()
        exact = index_musicxml(contents)
        _require(hashlib.sha256(source.read_bytes()).hexdigest() == source_hash
                 and hashlib.sha256(executable.read_bytes()).hexdigest() == binary_hash,
                 'source or Score executable changed during normalization')
        os.replace(pending, output)
    return dict(source_sha256=source_hash, output_sha256=hashlib.sha256(contents).hexdigest(),
                executable_sha256=binary_hash, executable=str(executable),
                source=str(source), normalizer='MeloPresto Score native-to-MusicXML',
                midi_options_sha256=None if midi_options is None else hashlib.sha256(midi_options).hexdigest(),
                pitched_notes=sum(n.kind == 'pitch' for n in exact.notes),
                source_note_table_validation='adapter must check independently')


def source_ranges(source, directory, executable, catalog):
    """Ask the actual Score importer for source part ranges, not pitch theory."""
    from .dcml_ready import native_empty_ranges
    source,directory,executable,catalog=map(Path,(source,directory,executable,catalog))
    _require(not directory.exists(),'range preparation output must be new')
    original=source.read_bytes()
    hashes={name:hashlib.sha256(p.read_bytes()).hexdigest()
        for name,p in [('source',source),('executable',executable),('catalog',catalog)]}
    directory.mkdir(parents=True)
    native=directory/'source.mscx'
    result=subprocess.run([str(executable.resolve()),'-t','-o',str(native.resolve()),str(source.resolve())],
        env=score_process_environment(),
        capture_output=True,text=True,timeout=180)
    (directory/'import.log').write_text(result.stdout+result.stderr)
    _require(result.returncode==0 and native.is_file(),'Score source-range preparation failed')
    ranges=native_empty_ranges(native,catalog,index_musicxml(original))
    _require(all(hashlib.sha256(p.read_bytes()).hexdigest()==hashes[name]
        for name,p in [('source',source),('executable',executable),('catalog',catalog)]),
        'source-range preparation input changed')
    receipt=dict(schema='melopresto.source-range-preparation.v1',input_hashes=hashes,
        native_sha256=hashlib.sha256(native.read_bytes()).hexdigest(),
        ranges=[dict(part=p,staff=s,**v) for (p,s),v in ranges.items()],
        scope='Source instrument range metadata only; shared Kernel derives silent-span anchors; target remains jammer notation')
    return ranges,receipt
