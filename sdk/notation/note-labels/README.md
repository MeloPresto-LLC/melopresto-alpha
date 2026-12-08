<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto Note-Label Packs

Note-label packs are Software Development Kit (SDK) data for displaying the 35 canonical MeloPresto note-class names in a chosen notation tradition. The Kernel owns the semantic identities `CanonicalNoteClassName::{Fu..Tw}` under the `31NoteClassNames` contract. Applications choose a pack when they need user-facing labels.

Each pack maps the same 35 canonical keys to one preferred display label. Packs do not define new note classes, aliases, parsers, pitch systems, or concert-pitch spellings. They are relative, movable displays keyed to MeloPresto `m5`, the major-fifth generator coordinate.

## Layout

```text
sdk/notation/note-labels/
  schemas/note-label-pack.schema.json
  schemas/pronunciation-profile.schema.json
  packs/*.json
  pronunciations/*.json
  tools/validate_note_label_packs.py
```

Run the offline validator after adding or editing packs:

```sh
python3 sdk/notation/note-labels/tools/validate_note_label_packs.py
```

## Adding A Pack

1. Start from the `31NoteClassNames` keys in `m5` order: `Fu Du Su Ru Lu Mu Tu Fe De Se Ra Le Me Te Fa Do So Re La Mi Ti Fi Di Si Ri Li My Ty Fy Dy Sy Ry Ly Mw Tw`.
2. Provide exactly one display label for each key.
3. Keep labels one-to-one within the pack.
4. Use `pitch_model: "relative-movable"`.
5. Add source notes and rights metadata.
6. For JavaScript Object Notation (JSON) files, add a `.license` sidecar with Software Package Data Exchange (SPDX) file text.

If a tradition is incomplete, ambiguous, fixed-pitch-only, or source-risky, add it to `RESEARCH_GAPS.md` instead of guessing.

## Singing Pronunciation Profiles

A display pack is not pronunciation data. A tradition becomes available for singing only when a separate `melo.pronunciation-profile.v1` document names its live display-pack identifier, supplies exactly one International Phonetic Alphabet (IPA) sequence for every live canonical note class, declares provenance and rights, marks MeloPresto extrapolations explicitly, and passes the Rust validator.

The first singing profile is `pronunciations/melo-canonical-solfa.json`. Other display packs remain display-only until a complete pronunciation profile is added; applications enumerate validated profiles rather than maintaining their own tradition lists.
