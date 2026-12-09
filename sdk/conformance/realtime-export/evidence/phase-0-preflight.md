<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# Receiver preflight observations

Public excerpt of the original receiver preflight. These are historical observations for the recorded receiver versions, not measurements of the current Alpha builds.

## FluidSynth

FluidSynth 2.6.0 received a three-note MIDI 1 file and rendered non-silent stereo audio.

## JS80P

JS80P 4.1.1 was installed and its plug-in signature and version confirmed. This preflight did not establish applied MPE audio behavior.

## Melo-enabled MuseScore

The modified MuseScore 4.7.4 checkout at source revision `c80253ec97f7fb59a340c002ad62a0daff01b323` launched and rendered the MIDI proof to non-silent stereo audio. This observation does not apply to an unmodified MuseScore build.

## SuperCollider

SuperCollider 3.14.1 independently decoded an OSC 1.0 test message and reproduced its integer, floating-point and string values exactly.

## Surge XT

Surge XT 1.3.4 launched and its MPE mode was enabled and confirmed. This did not test the response to a pitch-range request.
