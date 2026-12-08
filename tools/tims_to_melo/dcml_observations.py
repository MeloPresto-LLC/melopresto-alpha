# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Decode note-table observations without choosing chord membership or bass."""

from fractions import Fraction

from tools.chord_normalizer.adapter import TiMSChordInput, to_melo_chord_input
from tools.tims_to_melo.chord_evidence import ObservationIndex, ObservedNote


def written_offset(row):
    """Written-score time includes every notated ending, as the native score does."""
    return row.get("quarterbeats_all_endings") or row.get("quarterbeats")


class DcmlObservations:
    def __init__(self, load_notes):
        self.load_notes = load_notes
        self.frames = {}

    def __call__(self, interpretation):
        if interpretation is None:
            return None
        frame = (interpretation.source_local_tonic_ngen, interpretation.mode)
        if frame not in self.frames:
            rows = self.load_notes()
            if not rows:
                self.frames[frame] = None
                return None
            notes = []
            for index, row in enumerate(rows):
                duration = Fraction(row['duration_qb'])
                # Grace notes have no metrical interval; their source rows are
                # retained, but they do not establish a sustained bass claim.
                if duration == 0:
                    continue
                start = Fraction(written_offset(row))
                native = to_melo_chord_input(TiMSChordInput(
                    (int(row['tpc']),), frame[0], frame[1]))
                notes.append(ObservedNote(str(index), start, start + duration,
                    native.notes_ngen[0], None, float(row['midi'])))
            self.frames[frame] = ObservationIndex(notes)
        return self.frames[frame]
