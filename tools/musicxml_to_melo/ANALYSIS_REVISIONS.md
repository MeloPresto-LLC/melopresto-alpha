<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Edited-score analytical revisions

An edit begins a new source edition. The existing source adapter and analytical reader must produce a complete replacement Melo-Ready package. The replacement must select every required configuration, tuning trajectory, tonal outcome and harmony against the edited score's exact occurrences. The revision binder does not treat old decisions as valid merely because note IDs still match.

`python -m tools.musicxml_to_melo.ready_revision --previous PREVIOUS_PACKAGE --revised REANALYZED_PACKAGE --output NEW_PACKAGE --reason REASON` validates both packages for the same work and movement, archives the previous manifest and all declared artifacts, and adds digest-bound lineage evidence to the replacement. The archive preserves earlier candidates, selected decisions, disagreements, associated MEI and any earlier revision archives. Resource producers and versions remain intact. Both input packages remain untouched. Self-contained local resources are required; resolve remote evidence before invoking the binder.

The normal `ready_writer.convert_package` then derives and emits Melo-MusicXML from the replacement package. The final writer records the revision evidence alongside the other provenance resources. The existing MEI route can consult the same archived artifacts. No new musical analysis engine or writer exists here.

The binder accepts source edits and analysis-only corrections. A tuning-only revision retains the complete selected curve; the binder never substitutes 12-edo (the tuning that divides the octave into 12 equal steps) for a replacement's selected tuning. A same-source, same-analysis request fails as a no-op. An unrelated work, stale resource hash, incomplete replacement, concurrently changed input or existing output fails before publication.

The four portable revision tests cover a real G4-to-A4 melody edit, preservation of lyrics and previous bytes, stale inputs, wrong work identity, unchanged analysis, output protection, concurrent edits, tuning-only revisions and nested revision history. The finite edited-melody pilot additionally exercises the shared writer, native/archive/vector round trip, source-derived paint inspection and both MEI return paths. This package-level revision path does not add an interactive Score editing command or claim to infer an editor's intent.
