# MeloPresto Score handoff — the MeloPresto MusicXML extension

## Current reference-repair contract: version 5

The current contract is `urn:melopresto:musicxml:5`; see [the version-5 reference specification](../schema/REFERENCE_V5.md). Its implementation is under verification in the reference and notation repair workstream; the dated acceptance reports below do not certify this repair.

| Transport | Current authority and Score behavior |
|---|---|
| `reference-timeline` | One composition-wide initial spelled pitch, with Middle C = C4, and ordered signed relative key changes at exact score times. Native storage uses `meloReferenceTimelineV1`. |
| `staff-state` | Reference-free `melostaff-v3` configuration; per-staff extents remain distinct. Runtime requests and effective absolute references are computed only. |
| `pitch` | Written lattice identity is preserved; conventional pitch fields are derived. |
| Header tonic pitch | Revises the composition's initial reference, including when selected on another singer or a later system. |
| Key-change pitch annotation | Read-only derived label. The separate modulation editor changes its relative interval only. |

Current test material is `tests/files/melo-reference-v5-*.musicxml` and `tests/files/melo-enrichment-v5-*.musicxml`, with 12-edo (the tuning that divides the octave into 12 equal steps), 7-edo and 5-edo cases and pinned vectors in `tests/vectors/melo_enrichment_v5.json`. The current Score converter delegates to Score's native importer. Numeric reference-only input and later absolute snapshots are refused without modifying their source; the historical fixture list below is not an accepted-input list for current Score.

## Historical version-4 and earlier handoff

Everything below describes the dated implementation and its historical fixture expectations. It does not define current reference authority, current supported input, current rendering policy or the status of the version-5 repair. Preserve these named cases for reproducible historical validation.

Current naming was updated in September 2026. The dated status paragraphs below remain historical reports. Current tool and fixture references follow the renamed repository resources; [saved-data identifiers](../schema/PERSISTED_IDENTIFIERS.md) and original fixture bytes remain unchanged. The [original handoff](../History/Branding/jims-musescore-handoff.md) preserves the pre-migration report. MeloPresto Score retains MuseScore provenance.

**Status (2026-08-24).** The JiMS-MuseScore fork (`melopresto-score`, branch `melo/main`) reads and writes this extension **natively**: File → Open / Import reads `urn:jims:musicxml:1` through `:4` documents (namespace resolved by URI, any prefix), and File → Export writes `urn:jims:musicxml:4`. The converter script that this document originally targeted (`tools/jims/enriched_to_jims_mscx.py` in the fork) is legacy. Authorities are unchanged: the JiMS Kernel (repository `jims`, crate `jims-staff`) owns every derived musical fact; canonical JiMS chord names are transported opaquely; this repository's schema, Schematron and vectors are the interchange contract; the fork consumes and transports.

### What the fork does with each element (verified behaviour)

| Element | Import | Score file (`.mscz`) | Export | Rendered / played? |
|---|---|---|---|---|
| `melo:staff-state` | Kernel-validated; first state → the MeloPresto staff type at tick 0, later states → section carriers | yes | Kernel-canonical, per (part, measure); numbered for multi-staff parts | yes — the whole MeloPresto Staff derives from it |
| `melo:change` | ignored (the fork derives change indicators from the two states through the Kernel) | — | Kernel-written for every later state | yes (change indicators) |
| `melo:chord-name` | exact opaque name in a per-object MeloPresto harmony | yes (`HarmonyType::MELO`) | exact name in one V4 harmony event | yes — shared Harmony placement, no conventional parsing or playback |
| `melo:pitch` | the note's authoritative identity | yes | on every MeloPresto note; a MeloPresto note without one refuses the export | yes (placement, playback) |
| `melo:provenance` | **transported**: fallback profile and every resource (role, uri, media-type, sha-256, text) | yes (`<meloProvenance>`) | written back inside `identification`, before `miscellaneous`, exactly as carried | no — metadata |
| `melo:tuning-trajectory` | **transported**: segments (duration as score time, start/end cents, interpolation, cubic controls) with the direction's tick, staff and placement | yes (`<meloTuningTrajectory>` on the staff) | written back as a `direction` at its measure with an `offset` in the export's own divisions; numeric values as the exact text read | **no** — not drawn as sloped/curved lines and not played; a printed trajectory's staff geometry is a later milestone with the Kernel |
| foreign namespaces | ignored | — | not written | no |

Two consequences worth stating plainly:

- **A stock MuseScore build silently destroys `melo:*` content on resave** (it reads the standard fallback pitch and drops the unknown namespace when it writes). The fork therefore warns once per session, the first time a score carrying a MeloPresto staff is saved, that only the MeloPresto-enabled build and MeloPresto MusicXML preserve the data ("don't show again" is a preference). Round-tripping through a stock build is not supported and never was.
- **Trajectories and provenance survive the fork but are not interpreted by it.** A file from another MeloPresto-aware producer keeps its trajectories and provenance through import → save → export; nothing in the fork's rendering or playback uses them yet.

### Multi-part documents (owner rule 2026-08-19)

Several MeloPresto parts are allowed (SATB in MeloPresto Staff), a MeloPresto part beside stock parts is allowed, and **every MeloPresto part carries one shared `melo:staff-state` timeline** — the same exact score times, including offsets within measures, with the same states, **except for the per-staff field `melo:extent`, which the comparison omits** (owner ruling 2026-08-22, corrected in Milestone 10). Each SATB voice has its own drawn extent. By contrast, `melo:tonic-ambit` is one song-wide melody fact derived from the score-wide `melo:melody-part`; every MeloPresto part repeats the same tonic-ambit value. Extent and tonic ambit are both serialized, exported, imported, and round-tripped in each MeloPresto part, but only extent may differ. Every shared musical fact must match, tonic ambit and `melo:reference` included. The Schematron pattern `melo-shared-timeline` enforces field equality and the exact-time semantic check compares MusicXML cursor positions; a Kernel-canonicalizing reader such as the fork may equate spellings like `700` and `700.0`, and Kernel-written exports are always canonical. The excluded set is the Kernel's own `MELO_STAFF_STATE_PER_STAFF_FIELDS`, reached through the projection op `melo_musicxml_shared_state_v3_xml`; the fork compares what that op hands it and never decides field-by-field itself. The fork refuses to import a document whose MeloPresto parts differ in a shared musical field or exact change position (the message names the parts) and refuses to export a score whose MeloPresto parts have drifted apart. Staves within one part keep the V1 contract (`melo-multi-staff`: independent numbered states per staff).

A melody is **tonic-centered** when it reaches well below and well above a tonic in roughly comparable measure. The balance may be quite uneven. The tonic need not be the midpoint, and no particular span is required. **Tonic-bounded** means every other case. Such a melody often lies mainly between successive tonics and may extend beyond either or both.

### Real-world document shape

Every fixture here now carries its MusicXML DOCTYPE (`-//Recordare//DTD MusicXML 4.0|4.1 Partwise//EN`, `http://www.musicxml.org/dtds/partwise.dtd`), as every export from MuseScore, Finale or Sibelius does. The harness resolves that DTD **offline** through `schema/catalog.xml` — `xmllint` via `XML_CATALOG_FILES`, Saxon (`schematron.py`, `transform.py`, `transpile.py`) via `set_catalog` — so validating a real export never depends on musicxml.org (which now redirects the DTD URL). Set `XML_CATALOG_FILES` to override the catalog.

### What the renderer does (the historical consumer contract)

The rendering duties below are what the fork implements for `melo:staff-state` and `melo:pitch`; the trajectory bullet describes the intended rendering that is **not yet implemented** (see the table above).

- Parse `melo:staff-state`; call the Kernel (via `melo-api` JSON seams: `melo_staff_state_v1_staff_lines_json`, `melo_staff_state_v1_scale_dots_json`, `melo_staff_state_v1_note_placement_json`, `melo_staff_state_v1_fallback_pitch_json`, `melo_staff_trajectory_v1_generator_cents_at`) for every derived quantity.
- Derive staff locations from the selected MOS embedding at the active generator cents; translate all locations and notes relative to Do. Lines and the spaces between them are both staff locations (12-edo: Do/Re/Mi on line-locations, Fa in the space above, So/La/Ti on higher spaces). Drawn full-width lines follow the first-approximation rule (owner ruling 2026-08-13): solid RED Do-lines at the period boundaries (0 and 1200 cents) and one dashed YELLOW mid-octave line at exactly 600 cents — geometric, tied to no note class; Si and Le align with it in 12-edo only and slide off it in other tunings while the line stays put. Colors nod to Guido d'Arezzo's red F-line and yellow C-line. Full staff-line and ledger-line treatment is deferred until the basic MeloPresto Staff renders properly — ask Jim before extending it.
- Evaluate tuning across horizontal score time: static per `melo:staff-state`, continuous per `melo:tuning-trajectory` (anchored by standard direction offset and divisions); printed continuous tuning means sloped/curved line trajectories, not playback-only data.
- Draw scale dots per shown staff by reusing noteheads: platform hollow (half-note-style) head for White Note members, solid MeloPresto triangle/square otherwise, every dot normalized to 100 cents tall; repeat the stack on every shown staff; draw collision stacks front-to-back in ascending |nGen| order, all members retained.
- Draw the tonic indicator (hollow vertex-up square, 130 cents, 10-cent pen) over the mode-selected tonic member's dot, shifting the ring alone one twelfth of the dot height toward a triangle dot's centroid (down over sharps, up over flats); dots and noteheads never move off their pitch-true placement.
- Draw the crescent clef from its construction (outer oval 1600 x 1200 cents, inner circle 1200, white fill, Do-line pen, tips on the Do-lines); the time signature may kern into the concave tip space.
- Reuse MuseScore's existing notehead/chord collision and displacement layout unchanged; MeloPresto supplies only each note's semantic head class and vertical ordinate.

### Explicit non-authorities

Never treat as authoritative: standard fallback `pitch` (a Kernel-derived compatibility projection), fixed `staff-lines`, any serialized drawing coordinate, XML document order as collision z-order, or MuseScore's own display displacement. The Schematron profile rejects fixed-staff-lines claims outright.

### Fixture map

Every fixture below ships in `tests/files/`; validate with `tests/melo-test.sh --all` plus `tests/test.sh`.

#### Valid scores and their expected rendering

- `melo-chord-bass-exception.musicxml` — an exceptional interval bass (`/d7`) is preserved exactly.
- `melo-chord-name-v4.musicxml` — one canonical `!So7/3` MeloPresto chord name in a timed harmony event; the fork preserves its exact text and uses ordinary Harmony placement without conventional parsing.
- `melo-12tet-chromatic.musicxml` — All five accidental classes: platform head for the natural, triangle vertex-up/down for sharp/flat, square vertex-up/edge-up for double-sharp/double-flat.
- `melo-12tet-diatonic.musicxml` — White Do-mode, 5L2S at 700 cents: 12 lines, all seven dots on distinct locations, tonic ring on Do's dot. First target of milestone 1.
- `melo-31tet.musicxml` — 12L7S embedding at the 31-edo generator: 31 locations; boundary identities nGen +-17 in play. First target of milestone 2.
- `melo-collision-720.musicxml` — Rational tuning: identities nGen 2 and -3 share one ordinate; render one location, both identities retained, chord/collision layout is MuseScore's own.
- `melo-foreign-namespace.musicxml` — Transform-only: proves foreign namespaces survive projection; renderers ignore foreign content.
- `melo-grey-collection.musicxml` — Collection rotated three fifths flatward (Grey parallel minor): dots re-evaluate hollow-vs-solid; tonic ring stays over Do because mode-rotation is 0.
- `melo-mid-score-state-change.musicxml` — Static generator change between measures: staff lines and note ordinates re-derive at the change point.
- `melo-mid-bar-state-change.musicxml` — Exact-time state change between the second and third quarter notes of one measure: the new state applies only from that position onward and round-trips as a mid-bar `attributes` event.
- `melo-mode-change-v2.musicxml` — V2 mid-score mode change (Do-mode to La-mode at a measure boundary): only `mode-rotation` differs between the two staff-state spans, each span declares its own `tonic-ambit`, and the tonic indicator relocates — the M2 convention, delivered live in the fork's Milestone-2 acceptance set.
- `melo-multi-staff.musicxml` — Two staves with independent numbered states; staff targeting resolves per staff.
- `melo-multi-part-shared.musicxml` — Two MeloPresto parts (Soprano, Alto) carrying one shared state timeline: Do-mode at bar 1, La-mode at bar 2 in both. Valid; the fork imports both parts as MeloPresto Staves and round-trips them (owner rule 2026-08-19).
- `melo-multi-part-perstaff-differs.musicxml` — Four MeloPresto parts (SATB) sharing one musical timeline and one tonic ambit while carrying distinct two-bound `melo:extent` values. Valid under the Milestone-10 extent-only narrowing; this is the shape MuseScore's "SATB (MeloPresto Staff)" Choral template exports.
- `melo-satb-frere-jacques.musicxml` — “Frère Jacques” as a finite four-entry SATB round on MeloPresto Staves: Soprano, Alto, Tenor, and Bass enter two measures apart, each carrying the same 32-note melody and shared Do-mode musical state while retaining its own So-to-La staff extent.
- `melo-multi-part-mixed.musicxml` — A MeloPresto part beside a stock part. Valid; the stock part carries no `melo:` content on export.
- `melo-provenance.musicxml` — Source/master/arrangement resources with digest; strict fallback profile in force. The fork transports it verbatim through import, `.mscz` and export.
- `melo-reference-hertz.musicxml` — Re0 bound to 293.665 Hz.
- `melo-reference-none.musicxml` — No absolute reference: placement-only staff; fallback pitch used the inferred Re0-to-D4 anchor (metadata says so).
- `melo-reference-pitch-class.musicxml` — Re0 bound to pitch class 2.
- `melo-reference-pitch.musicxml` — Re0 bound to key number 62.
- `melo-trajectory-cubic.musicxml` — Printed cubic-Bezier tuning curve (two normalized controls): curved line trajectories. Part of milestone 3; today the fork transports it (import, `.mscz`, export) without drawing it.
- `melo-trajectory-linear.musicxml` — Printed linear tuning ramp: staff lines become sloped trajectories over the direction's divisions span. Part of milestone 3; today the fork transports it without drawing it.
- `melo-reference-none-explicit.musicxml` — V3: the placement-only reference written explicitly as `melo:none` (the Kernel serializes a reference on every V3 state); projects as the inferred Re0-to-D4 anchor exactly like an absent reference.

#### V3 change events (owner decisions 1a/2a/3a/4a, 2026-08-16)

The six Milestone-5 acceptance pieces of the MuseScore fork, Kernel-enriched into V3 (`cargo run -p melo-api --example musicxml_v3 -- enrich <source.musicxml> <timeline.json>` in repository `melopresto`; the timelines live beside the fork's `jims-evidence/m5-acceptance/<piece>/`). Each carries two full `melo:staff-state`s; the second is followed immediately, in the same `attributes`, by the Kernel-written `melo:change`. The renderer draws the change indicator from the two STATES through the Kernel's `change_indicator` (bridge op `change_indicator`); it never reads `melo:change` to build the indicator and never diffs states itself. `melo:change` is the human- and validator-readable summary: `kind` (key, mode, scale — fixed order), `key-change` (lattice delta of Do0 to XxN and the true direction of the reference shift), `mode-change` (old/new tonic re-centred nGen and canonical label), `scale-change` (old/new collection rotation). Agreement with the states is checked only against the Kernel-pinned tuples in `tests/vectors/melo_change_events_v3.json` (`tests/melo_change_events.py`).

- `melo-v3-m5-mode.musicxml` — mode change Do-mode to La-mode at measure 2: `kind` mode; tonic Do (nGen -2) to La (nGen 1). Indicator: two tonic indicators, arrow down (fewest degrees), no dots.
- `melo-v3-m5-key-up.musicxml` — key change Do0 to So0 at measure 2 (reference key-number 62 to 55): `key-change` n-per 0, n-gen 1, direction up. Indicator: dots Do and So, arrow up, no tonic indicator.
- `melo-v3-m5-key-down.musicxml` — key change Do0 to So-1 (62 to 67): `key-change` n-per -1, n-gen 1, direction down. Indicator: dots Do (upper Do-line) and So, arrow down.
- `melo-v3-m5-scale.musicxml` — scale change (Grey-notes parallel minor, collection rotation 0 to -3): `scale-change` old 0, new -3. Indicator: the new labelled stack with the tonic indicator on Do, no arrows.
- `melo-v3-m5-key-mode.musicxml` — the owner's worked example (key + mode; 62 to 53 with mode-rotation 5): `kind` key then mode; `key-change` n-per -1, n-gen 3, up; `mode-change` Do (nGen -2) to La (nGen 1). Note that the key vector's n-gen (3, three generator steps) and the tonic identity's nGen (La = 1 on the re-centred chain) are different quantities. Indicator: dots Do and La each wrapped by a tonic indicator, ONE arrow up (key trumps mode).
- `melo-v3-m5-syshead.musicxml` — mode change La-mode back to Do-mode at measure 6 of a 16-measure piece (a system head in the fork's layout): the fork draws the courtesy indicator at the end of the preceding system; the MusicXML carries only the states and the summary — layout is never serialized.

#### Invalid fixtures and the rule each proves

- `melo-chord-bass-degree-double-invalid.musicxml` — repeated bass selector; reject.
- `melo-chord-bass-degree-eight-invalid.musicxml` — degree 8 is outside the simple 1–7 range; reject.
- `melo-chord-bass-degree-zero-invalid.musicxml` — degree 0 is outside the simple 1–7 range; reject.
- `melo-chord-bass-syllable-invalid.musicxml` — a note syllable (`/Le`) is never a bass; reject.
- `melo-chord-name-tilde-invalid.musicxml` — uses the superseded `~` silent-root marker; V4 rejects it without a compatibility alias.
- `melo-fixed-lines-invalid.musicxml` — claims standard fixed staff-lines beside a melo:staff-state (Schematron).
- `melo-namespace-invalid.musicxml` — unknown MeloPresto element (XSD): temperament identity is deliberately not representable in v1.
- `melo-ngen-boundary-high-invalid.musicxml` — n-gen 18 exceeds the 35-class vocabulary (XSD).
- `melo-ngen-boundary-low-invalid.musicxml` — n-gen -18 exceeds the 35-class vocabulary (XSD).
- `melo-period-invalid.musicxml` — period 1201 violates the version-1 1200-cent constraint (Schematron).
- `melo-provenance-invalid-digest.musicxml` — malformed sha-256 (XSD).
- `melo-provenance-invalid-role.musicxml` — unknown resource role (XSD).
- `melo-reference-conflict-invalid.musicxml` — two reference forms at once (XSD choice).
- `melo-staff-target-mismatch-invalid.musicxml` — note targets a staff no numbered state covers (Schematron).
- `melo-trajectory-discontinuous-invalid.musicxml` — cents jump at a shared segment endpoint (Schematron).
- `melo-multi-part-divergent-invalid.musicxml` — two MeloPresto parts whose bar-1 states differ (generator 700 vs 696.578): XSD passes, the `melo-shared-timeline` Schematron rule fails naming part P2; the fork refuses the import (owner rule 2026-08-19).
- `melo-trajectory-invalid-controls.musicxml` — control time outside [0,1] (XSD).
- `melo-trajectory-invalid-duration.musicxml` — zero segment duration (XSD).
- `melo-reference-none-multiple-invalid.musicxml` — `melo:none` beside a second reference form (XSD choice).
- `melo-change-stale-invalid.musicxml` — a state was hand-corrupted (mode-rotation) while its `melo:change` was left stale: XSD and Schematron pass, the Kernel-pinned tuple oracle rejects it (owner decision 1a).
- `melo-change-direction-invalid.musicxml` — flipped key-change direction: tuple oracle rejects it.
- `melo-change-kind-order-invalid.musicxml` — `kind` mode listed before key (Schematron).
- `melo-change-kind-duplicate-invalid.musicxml` — `kind` key repeated (Schematron).
- `melo-change-missing-child-invalid.musicxml` — `kind` key listed without its `key-change` (Schematron).
- `melo-change-placement-invalid.musicxml` — `melo:change` before the state it summarizes (XSD sequence; the Schematron placement rule also fires).
- `melo-change-terrain-invalid.musicxml` — indicator terrain element inside the summary (XSD): terrain is never serialized.

### The three downstream visual milestones

Automated evidence precedes each human review: the Kernel contract suites (`cargo test -p melo-staff --test musicxml_contract`, `--test glyph_contract`), this fork's `melo-test.sh --all` (V3 change events: cases `change-events-v3`, `change-events-invalid`, `v2-projection`, `namespace-v3-audit`, `reference-explicit-none`), plus renderer-side screen captures or pixel comparisons of the fixtures named below. Only after that automated evidence does Jim review by eye.

1. **First complete 12-edo MeloPresto Staff** — render `melo-12tet-diatonic.musicxml` and `melo-12tet-chromatic.musicxml`: 12 locations, clef tips on the Do-lines, dots and tonic ring correct, five head classes correct.
2. **First non-12-edo MeloPresto Staff** — render `melo-31tet.musicxml` and `melo-collision-720.musicxml`: 31 locations respectively merged collision locations with retained identities; line count and ordinates respond to tuning; Do remains the origin.
3. **Continuous-tuning MeloPresto Staff** — render `melo-trajectory-linear.musicxml` and `melo-trajectory-cubic.musicxml`: sloped and curved staff-line trajectories through score time, each notehead positioned from the tuning at its own anchor.

Status 2026-08-19: milestones 1 and 2 are delivered and owner-accepted in the fork (MeloStaff M1–M8: 12-edo and non-12-edo staves, stacked staves, change indicators, editing, playback, octave-band elision). Milestone 3 — drawing sloped/curved trajectories — is not implemented; the fork transports `melo:tuning-trajectory` losslessly so no document is harmed in the meantime.

### Bass suffixes

Melo chord names use `/1` through `/7` for the exact degree of the declared shape mode, transplanted onto the construction base. For example, `Re:So7/3` places Fi in the bass. A simple interval name measured from the application base (`/d7`) writes an exceptional bass outside that mode, or the bass of a symmetric construction; a note syllable is never a bass. The schema checks suffix spelling; MeloPresto’s Kernel validates the modal relationship. Score delegates that validation through its existing bridge.

### Namespace generations (2026-09-11)

Owner decision 2026-09-11 (2a): the extension is written as `urn:melopresto:musicxml:4` with the `melo:` prefix. Documents in the retired `urn:jims:musicxml:4` generation remain readable by every reader (the Kernel, the fork's importer, the converter tools, and this harness); `files/jims-namespace-retired-generation.musicxml` is the retained retired-generation fixture, validated against the schema generation that defined it (`RETIRED_NS_COMMIT` in `tests/melo-test.sh`) and projected by `schema/melo-to-standard.xsl` like any current document. Writers never emit the retired spelling.

Owner decision 2026-11-19 supersedes the readability statement above: no reader accepts the earlier `urn:jims:musicxml:N` spelling. A document in it is treated exactly as a document in any unknown namespace: the schema refuses its elements, `schema/melo-to-standard.xsl` keeps them as foreign content, and the harness readers find no MeloPresto content in it (case `earlier-namespace-unknown` in `tests/melo-test.sh`). The retired-generation fixture was deleted.
