# MeloPresto MEI mapping specification (version-5 source boundary, 2026-09-17)

This document is the normative mapping between the MusicXML-to-MeloPresto Project's per-work record — one canonical MeloPresto MusicXML version 5 file plus its per-work slice of the structured review register (`melo.satb100-editorial-review-register.v1`) — and one self-contained MeloPresto MEI (Music Encoding Initiative) file. It implements the semantic mapping contract of `MEI_SEMANTIC_PARITY_EXECUTION_FINAL.md`.

## Profile

A MeloPresto MEI file is a valid MEI 5.1 Common Music Notation (CMN) document: it validates against the unmodified official `mei-CMN.rng` (vendored under `vendor/mei/` with recorded SHA-256 (Secure Hash Algorithm 256-bit) digests). All MeloPresto-specific structured data lives in one `extMeta` element directly under `meiHead` — the standards-sanctioned container for well-formed non-MEI XML (Extensible Markup Language) — in the versioned wrapper namespace `urn:melopresto:mei:1` (prefix `jm` below), embedding verbatim elements of the already-versioned MeloPresto MusicXML extension namespace `urn:melopresto:musicxml:5` (prefix `jx`) where those elements already carry the exact fact. Cross-namespace Schematron rules plus the deterministic Python validator (both run by `make test`) enforce links, cardinality, timing, uniqueness, and native-projection agreement. The ODD (One Document Does-it-all) source `customization/melo-mei.odd` documents this profile in MEI's own customization language.

## Identifier scheme

Deterministic `xml:id`s: staffDef `sd-<n>`; note `n-<part>-<k>` (k = 1-based document order of note/rest events in that part); measure `m-<k>`; harm `h-<k>`; tonal-state annot `st-<part>-<k>`; adjudication annot `adj-<k>`; focused-review annot `fr-<k>`; melody annot `mel-1`; ambit annot `amb-1`; source `src-<key>`; responsibility agent `resp-<key>`; application `app-<key>`. Every pointer in the file resolves internally; the validator rejects broken identifiers.

## Timing

Exact score time is authoritative in the MeloPresto records as rational quarter-note offsets from the start of the containing measure (attribute `off`, form `p/q`), with the measure identified by `measure` (its 1-based document index) — mirroring the exact-position contract of `the common Melo-Ready writer`. The native `tstamp` on the corresponding control event or annotation is the standard projection (`tstamp = 1 + offset-in-beats` under the governing meter); Schematron proves projection agreement. `startid` is used instead of `tstamp` whenever a note or rest attack exists at exactly that part and offset (the Pull-Request-19 rule, preserved).

## Carrier table (authority per fact)

| # | Project fact (source field) | Carrier in MeloPresto MEI | Authority |
|---|---|---|---|
| 1 | Notes, rests, voices, chords, grace notes, dots, tuplets, ties, accidentals, fermatas, measures, barlines and repeats, clefs, key and time signatures, divisions | Native MEI CMN body (`note`, `rest`, `chord`, `tuplet`, `tie`, `fermata`, `measure`, `barLine`/`measure/@right`, `staffDef` attributes) | Native MEI |
| 2 | Lyrics (verse number, syllabic, text, extend) | Native `verse`/`syl` (`@wordpos`, `@con`) | Native MEI |
| 3 | Work title, movement title, composer, catalogue | Native `fileDesc/titleStmt` (`title`, `composer`), `workList/work` (`title`, `identifier`). When MusicXML has a work title but no movement title, the work title fills the display-facing main title with `@corresp="#work-title"` pointing to the work-list title; the reader retains the absence of a movement title. | Native MEI |
| 4 | SATB (Soprano, Alto, Tenor, Bass) part names and abbreviations | Native `staffDef/label` and `labelAbbr` | Native MEI |
| 5 | MeloPresto chord name and its exact timing | Native `harm` with `@type="melo-chord-name"`, `@startid` on-attack or `@tstamp` between attacks; exact offset kept in `jm:harmony/jm:event/@off` | `harm` text is authoritative for the name (validated by the MeloPresto chord grammar); the `jm` event is authoritative for exact rational timing |
| 6 | Conventional part extent | Native `ambitus` (two `ambNote`) under the part's `staffDef` | Standard projection; must agree with fact 7 via the observed lattice-to-pitch join (Kernel-written standard pitches; never re-derived arithmetic) |
| 7 | Exact MeloPresto extent, scale, collection rotation, mode rotation, generator and period cents, the optional Tone Diamond point (`tone-diamond` with `x` and `y`, directly after `period-cents`), embedding — the staff configuration, including mid-bar states | Verbatim `jx:staff-state` inside `jm:state` (with `@off`, `@measure`, `@annot` link) under `jm:part` in `extMeta` | The `jx:staff-state` record |
| 8 | Standard visibility and timing of each tonal state | Native `annot` `@type="melo-tonal-state"` in the containing `measure`, `@staff`, `@tstamp`/`@startid`; the `jm:state` record links to it by `@annot` (the annot carries no `@corresp`, because MEI's own linking rule resolves `@corresp` only against MEI-namespace targets, and the record lives in `extMeta`) | Native `annot` for standard timing and visibility; `jm:state/@annot` for the link; `jm:state/@off` for exact time |
| 9 | Work-level tonic ambit | Native `annot` `@type="melo-tonic-ambit"` (exactly one per work, in `score`), content constrained to `tonic-bounded`/`tonic-centered` | The typed native assertion; every embedded `jx:tonic-ambit` copy inside fact-7 records must equal it (Schematron) |
| 10 | Melody-part designation | Native `annot` `@type="melo-melody-part"` (optional, in `score`), `@plist` to exactly one `staffDef`, content constrained to the SATB set | The typed native assertion with its pointer |
| 11 | MeloPresto note lattice identity (`n-per`, `n-gen` per note) | Verbatim `jx:pitch` inside `jm:note/@ref` entries under `jm:part` | The `jx:pitch` record; each must resolve to exactly one native note whose `@pname`/`@oct`/accidental equal the Kernel-written conventional projection carried in the source (alter 0 and absent alter are one value) |
| 12 | Modulation-versus-tonicization decision: category | Native `annot` `@type="melo-adjudication"` with `@class` naming one category of the declared taxonomy (`modulation`, `tonicization`, `ambiguous`, `insufficient-evidence`) | Native `@class` |
| 13 | Decision: reviewer prose notes, review result, timing, links, responsibility, evidence pointers | The same native `annot`: text content (notes), `@resp` to `respStmt` agent, `@tstamp`/`@startid`, `@plist` to the affected state annot when one was emitted, `ptr` children to evidence | Native `annot` |
| 14 | Decision: exact fields — `transition_id`, `confidence`, `reasons` codes, `prior_state`, `proposed_state`, `operational_action`, `ambiguity_class`, `emitted_marker`, `changed_from_frozen`, `changed_from_earlier_research`, `offset_quarter_notes`, `source_location`, `output_location`, `source_analysis`, `visual_review_receipt`, `future_focused_review_reason`, `audit_history`, `musical_review.result`, `musical_review.reviewer` | `jm:adjudication` record in `extMeta`, `@annot`-linked to fact 12's annot | The `jm:adjudication` record; no field of facts 12–13 is repeated here |
| 15 | Focused-review flag, locations, reasons | Native `annot` `@type="melo-focused-review"` in `score` (reasons as text) plus `jm:focused-review` structured record for exact locations | Native annot for flag and reasons; `jm` record for structured locations |
| 16 | Sources and hashes (score, analysis, and `jx:provenance` resources): path or URI (Uniform Resource Identifier), SHA-256, revision, media type | Native `sourceDesc/source/bibl` with typed `identifier` children (`@type` = `uri`, `sha-256`, `revision`, `media-type`, `xml-sha-256`, `package-member`, `source-name`) | Native `sourceDesc` |
| 17 | Source supplements MEI cannot type: MeloPresto provenance `role`, `fallback-profile`, free text; rights strings | `jm:source-supplement` entries referencing the `source` ids | The `jm` supplement |
| 18 | Responsibility and artificial-intelligence participation | Native `titleStmt/respStmt` with `persName`/`corpName` `@role` (`owner`, `reviewer`, `converter`, `source-analyst`, …); annots point via `@resp`; no entry implies an AI service authored the original music | Native `respStmt` |
| 19 | Encoding method and versions (converter, schema, this tool), manifest and decision-record hashes | Native `encodingDesc/appInfo/application` (name, `@version`) with `identifier`-typed hashes in `projectDesc` paragraphs where prose, `jm:encoding-supplement` for exact hash fields | Native for versions; `jm` for exact hash fields |
| 20 | Revision history: audit entries, lyric restoration status, editorial score corrections | Native `revisionDesc/change` (`@isodate`, `@resp`, prose) plus `jm:audit` records for exact `field`/`prior_value`/`new_value` payloads | Native for date, agent, prose reason; `jm:audit` for exact values |
| 21 | Work-level review facts: `review_status`, `release_classification`, `confidence`, `blockers`, `limitations`, `focused_review.flag/reasons/locations`, the eleven `findings` sections, `title` identity block, `native` verification block, `output` hashes, `source.rights` | `jm:review` record mirroring the register schema's field names one-to-one (scalars as attributes or text, arrays as repeated elements, prose strings as element text) | The `jm:review` record |
| 22 | Alternative or disputed readings and virtual-coin decisions | Fact 12's taxonomy (`ambiguous` records `ambiguity_class`); `audit_history` (facts 14/20) preserves adjudication method and superseded values | As facts 12/14/20 |
| 23 | `jx:tuning-trajectory` | Verbatim embedding under the owning `jm:part` | The verbatim `jx` record; the profile transports trajectories, while common-converter trajectory acceptance remains a separate construction requirement |
| 24 | Spelled opening reference and ordered relative key changes | Exactly one version-5 `jx:reference-timeline` under `jm:musicxml` | The composition timeline; staff configurations contain no separate reference |
| 25 | Complete candidate stack, decision revisions, selected outcomes, source identities, tools and policies | Typed `jm:review` work member `selected_analysis`, containing the complete Melo-Ready manifest and the conversion receipt | The selected manifest specifies operational choices; original review records retain expert disagreement |

### Tonic ambit

A melody is **tonic-centered** when it reaches well below and well above a tonic in roughly comparable measure. The balance may be quite uneven. The tonic need not be the midpoint, and no particular span is required. **Tonic-bounded** means every other case. Such a melody often lies mainly between successive tonics and may extend beyond either or both.

In Beethoven’s *Bitten*, the melody ranges from E4 to F♯5. Only one note rises above E5, so the melody is tonic-bounded. In Chaminade’s *Souhait*, the melody reaches down to B3 and up to E5 around A4. Both sides are substantial, so the melody is tonic-centered.

The work-level annotation and all staff-state copies carry the same musical judgment. Each staff retains its own extent.

## Explicitly external (not per-work MEI content)

Batch and corpus aggregates, per the plan's requirement 8: the review register's `plan`, `population`, `completeness`, `baseline_reconfirmation`, `repositories`, and `lyric_restoration` top-level sections; per-work conversion telemetry (`conversion-report.json` alignment metrics, elapsed times); `PRODUCTION_100_RESULTS.json`; PDF (Portable Document Format) and MuseScore-file evidence artifacts themselves (their paths and hashes ARE carried, per facts 16 and 21). Visual layout (`print`, `defaults`, credits, fonts, margins) is a non-semantic layout difference, reported separately by the parity tools and never counted as semantic loss.

## Closed field inventory

The machine-readable closed inventory — every MeloPresto MusicXML version 5 field and every per-work review-register field, each assigned to a carrier row above or named as an explicit gap — is `spec/field-inventory.json`, generated by `tools/field_inventory.py` and checked by `make test` (a register or extension field that appears in source data but not in the inventory fails the build). The current finite gate checks the version-5 fixtures and associated review slices. The field inventory classifies fields; semantic parity tests must separately demonstrate preservation. The finite multi-staff fixture and full Chausson specimen pass direct semantic parity. Continuous-tuning acceptance through the common converter and Score remains construction work.

## Semantic snapshot

`tools/melomei/snapshot.py` extracts one canonical JSON (JavaScript Object Notation) snapshot from either representation: (a) MeloPresto MusicXML + review slice, or (b) the MeloPresto MEI file alone. The snapshot contains every fact of the carrier table in normalized form (rational offsets as `p/q` strings, alter `0` ≡ absent, key order sorted). Parity = deep equality of the two snapshots. Byte equality of XML is explicitly not the oracle.

## Generated chord evidence

An exact harmony event under `jm:musicxml/jm:harmony/jm:event` may contain one `jm:chord-evidence` element. Its text is the same `melo.chord-evidence.v1` JSON (JavaScript Object Notation) record carried by MusicXML; its required `origin` is `generated` or `manual`. The event's `harm` pointer binds the evidence to the corresponding chord-name object. Generated evidence must name that object exactly. Manual evidence retains the original derivation as history.

The reference readers preserve this record in the harmony model and include it in semantic snapshots. They reject malformed JSON, unknown origins, duplicate carriers, and a generated-name mismatch. The Kernel owns the public evidence schema and musical validation; Score additionally checks the actual sounding interval and refuses stale generated exports. The MEI schema and reference transport checks alone do not certify a musical analysis. Chord annotations may reference a note inside a chord; Score resolves that note's containing chord for timing.

## Selected-analysis binding

The converter accepts `--melo-ready` with `--conversion-receipt`. The converter requires matching manifest and final MusicXML SHA-256 digests and a successful common-boundary receipt before attaching the complete analysis. MEI preserves the original expert records, every candidate and revision, and the adopted decisions. Final Melo-MusicXML carries only the selected notation. The typed evidence reader rejects duplicate object members, missing member names, unrelated namespaces, invalid booleans and nonfinite numbers.

Melo-Ready and the composition reference timeline use whole-note time. Chord evidence uses absolute quarter-note time. MEI state and harmony records use quarter-note offsets within the indexed measure. Each boundary changes units explicitly.

## Physical staves and rhythm

Each physical staff has one native staff definition. A brace groups physical staves from one source part; repeated `jm:part/@part-id` values retain the original part identity. Snapshots compare source-part group membership and staff order independently of arbitrary source identifiers. The owning staff supplies the identity for a staff configuration, so an optional MusicXML `staff-state/@number` does not create a separate analytical difference.

Tuplets retain exact performed duration and written note type. The reader multiplies nested MEI tuplet ratios; the writer groups consecutive events with the same total ratio and respects explicit source start/stop boundaries. Source tuplet bracket styling and nested bracket presentation remain in the original notation resource. Ties require an explicit endpoint at the start note's exact end time within the same source part; voice or physical-staff changes do not break the connection. Missing or equally preferred endpoints cause refusal.

An absent lyric syllabic value and `single` encode the same one-syllable word. Beam grouping, slurs and ornaments currently remain in the original MusicXML resource and the common writer's final MusicXML; the direct MEI snapshot does not certify those fields. Native MEI preservation of slurs and ornaments needs separate coverage before claiming complete expressive-notation parity.

## Empty-span range evidence

The optional paired `jm:part/@min-pitch-a` and `@max-pitch-a` attributes preserve source range settings used by the Kernel for silent staff spans. Both attributes carry integer MIDI (Musical Instrument Digital Interface) keys in 0–127, with the lower bound no greater than the upper bound. Source-range metadata does not change the jammer target notation. Score writes and restores both values; the independent reader retains both values and rejects malformed bounds. When Melo-Ready supplies `empty_span_range`, validation checks the native MEI values against the selected inputs.

A conversion receipt may provide `extent_projections`: exact state times, structural endpoints and Kernel-derived conventional spellings. The independent writer uses a projection only after matching the source part, physical staff, state time and endpoints. A sounding-note match must agree with the receipt. The projection allows native MEI ambitus bounds during silence and across held-note reference changes without duplicating Kernel arithmetic. The complete selected-analysis review carrier preserves the receipt.

Cross-staff voice transport keeps each source part/voice in one MEI layer. The earliest source occurrence selects the owning staff; native `@staff` on moved notes/chords/rests selects the displayed staff. Original note IDs and physical staff state/evidence records remain unchanged. Multi-staff part names label the enclosing `staffGrp`, so Score creates one part containing the grouped staves. The reader returns moved events to the displayed staff for physical-notation comparison. An empty physical staff uses timing spaces rather than invented source notes. The Score importer fills implicit voice gaps with standard invisible gap rests while preserving global layer identity. A single chord distributed across multiple physical staves requires separate per-note cross-staff support and receives an explicit diagnostic.
