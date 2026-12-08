# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Score MIDI reconstruction plus independent, explicit source-note matching."""
from pathlib import Path
import hashlib
from tempfile import TemporaryDirectory

from .midi_source import read_performance, verify_notation
from .native_source import normalize as normalize_native
from .pop909_ready import MIDI_OPTIONS
from .ready_package import _require
from .ready_time import index_musicxml


def normalize(source,output,executable,*,track_parts,onset_tolerance,end_tolerance,
              repeated_note_policy='refuse',midi_options=MIDI_OPTIONS):
    source,output=Path(source),Path(output)
    _require(not output.exists(),'MIDI normalization output must be new')
    original=source.read_bytes()
    performance=read_performance(source,repeated_note_policy=repeated_note_policy)
    with TemporaryDirectory(prefix='melo-symbolic-midi-') as temporary:
        pending=Path(temporary)/'score.musicxml'
        receipt=normalize_native(source,pending,executable,midi_options=midi_options)
        contents=pending.read_bytes()
        comparison=verify_notation(performance,index_musicxml(contents),track_parts,
            onset_tolerance=onset_tolerance,end_tolerance=end_tolerance)
        receipt.update(source_attacks=len(performance.notes),comparison=comparison,
            source_sha256=hashlib.sha256(original).hexdigest(),
            source_note_table_validation='Every source attack matched under the recorded onset and release tolerances',
            normalizer='MeloPresto Score MIDI-to-MusicXML with independent source performance comparison',
            track_parts={str(k):v for k,v in track_parts.items()},midi_options=midi_options.decode(),
            repeated_note_policy=repeated_note_policy,
            performance_evidence='Original MIDI retains velocities, tempo changes, controllers and expressive timing; notation durations describe key release')
        _require(source.read_bytes()==original,'MIDI source changed during normalization')
        output.write_bytes(contents)
    return receipt
