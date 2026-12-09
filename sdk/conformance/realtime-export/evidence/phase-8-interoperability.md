<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# Receiver interoperability observations

Public excerpt of the original interoperability report. These measurements describe the receiver builds used for that test, not new tests of the current Alpha.

## JS80P

JS80P 4.1.1 at `ff33389ea991736f83a6505322780eeef453b6b7` applied per-note pitch, channel pressure, control changes 74, 1 and 11, and clean release. The recorded audio measured -0.1929 cents of pitch error and contained zero-valued samples after release.

## Surge XT

Surge XT 1.3.4 rendered the MPE lifecycle and release. The host path ignored incoming Registered Parameter Number pitch-range setup, so the receiver profile records the observed fixed two-semitone bend range instead.
