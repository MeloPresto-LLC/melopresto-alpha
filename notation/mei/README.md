# mei-melo — the MeloPresto MEI customization and lossless direct path

This repository is the MeloPresto-owned MEI (Music Encoding Initiative) customization for the MusicXML-to-MeloPresto Project: a project profile of MEI 5.1 Common Music Notation (CMN), a versioned MeloPresto extension namespace, generated validation schemas, a controlled vocabulary, a deterministic reference converter, and the semantic-parity oracles that prove losslessness. It implements `MEI_SEMANTIC_PARITY_EXECUTION_FINAL.md`.

## What a MeloPresto MEI file is

A MeloPresto MEI file is a **valid, unmodified MEI 5.1 CMN document** (it validates against the official `mei-CMN.rng`, vendored hash-pinned under `vendor/mei/`). Native MEI carries everything it can express exactly: notation, lyrics, titles, SATB (Soprano, Alto, Tenor, Bass) labels, chord names as typed `harm` with `startid`/`tstamp`, conventional part extents as `ambitus`, typed annotations for tonic ambit, melody part, tonal-state timing, modulation-versus-tonicization adjudications and focused review, plus `sourceDesc`, `respStmt`, `appInfo`, taxonomies, and `revisionDesc`. The irreducibly MeloPresto-specific remainder — exact lattice identities, complete staff-state records, exact rational timing, and the structured review record — lives as validated, typed XML (Extensible Markup Language) in one `extMeta` `jm:record` (`urn:melopresto:mei:1`), embedding verbatim elements of the MeloPresto MusicXML extension (`urn:melopresto:musicxml:5`) and cross-linked to the native carriers by `xml:id`. `spec/MAPPING.md` is the normative carrier table with one authority per fact; `spec/field-inventory.json` is the closed field inventory.

## Layout

[Current identifiers](spec/PERSISTED_IDENTIFIERS.md) names the version-5 source and MEI wrapper contracts. The converter refuses version-4 source analysis.

- `customization/` — sources: ODD (One Document Does-it-all) profile, MeloPresto extension RelaxNG, Schematron, taxonomy.
- `schema/` — GENERATED validation artifacts (`make schemas`); never hand-edited.
- `vendor/mei/` — official MEI 5.1 schemas, verbatim, ECL-2.0 (Educational Community License 2.0), hash-pinned (`PROVENANCE.md`).
- `spec/` — mapping specification and closed field inventory.
- `tools/` — converter (`melo2mei.py`), snapshot/parity oracle (`parity.py`), full validator (`validate_mei.py`), generators.
- `fixtures/works/` — ten finite positive works (five OpenScore Lieder songs, three synthetic works, one voice-and-piano work, and one generated-chord-evidence work); `fixtures/negative/` — generated single-defect files that must fail validation.

## Commands

```bash
make schemas          # regenerate schema/ from sources (hash-verifies vendored MEI)
make test             # customization + fixtures + negative fixtures + field inventory
make parity-fixtures  # direct semantic parity over the adversarial fixtures
make parity-corpus    # direct semantic parity over the fixed 100 works
```

`make parity-corpus` consumes the conversion plan's release manifest via `CORPUS_MANIFEST=`; the default points at `PRODUCTION_100_RESULTS.json` and is labelled PROVISIONAL until the release manifest lands.

Tool versions of record: Python 3.13, lxml (libxml2 20913 — also the xmllint RelaxNG engine), saxonche 13.0.0 (SaxonC HE) driving the vendored schxslt2 `transpile.xsl` (MIT, David Maus).

## Semantic parity

`tools/parity.py` proves losslessness per work: MeloPresto MusicXML + review slice → MEI → (validation: RelaxNG, the official MEI 5.1 Schematron layer extracted from `mei-CMN.rng`, the profile's own Schematron, exact projection checks) → semantic snapshot extracted from the MEI **alone**, deep-equal to the snapshot of the sources. Every official MEI content rule is fatal, including the ones MEI marks as warnings; the profile is designed to raise none. Byte equality is never the oracle. Visual layout (print/defaults/credits/fonts) and playback configuration (MIDI (Musical Instrument Digital Interface) channels/programs) are declared non-semantic in the inventory and are reported, not silently dropped.

## License

Original MeloPresto code and schema additions are under the [Apache License 2.0](LICENSE). Existing MEI and SchXslt2 terms are unchanged. See [licensing and attribution](NOTICE.md) for details, including the modified MEI validation schema, and [fixture notices](fixtures/NOTICE.md) for data provenance.

## Chord bass selectors

The existing Melo chord-name carrier uses `/1` through `/7` for exact chord-shape modal degrees, with the shape transplanted onto its construction base. An exceptional bass outside that mode, and the bass of a symmetric shape, is a simple interval name measured from the application base (`Ti:m3³/d7`); a note syllable is never a bass. `Re:So7/3` therefore selects Fi. Schematron checks suffix spelling, while the naming Kernel owns musical resolution; no separate MEI interpretation or namespace change is introduced.

## Version-5 analytical boundary

The converter requires one spelled composition reference and relative key history from Melo-MusicXML version 5. The converter refuses version-4 staff references. Supply `--melo-ready` and `--conversion-receipt` to retain the complete candidate stack and selected analysis in the associated MEI document.

`make test` checks ten finite works, the independent MEI reader, malformed analytical values, schema rejection controls and the closed field inventory. `fixtures/packages/` retains nine selected Melo-Ready packages with original source notation and analysis. `tools/refresh_fixture_outputs.py --core-root /path/to/melopresto` regenerates only the selected packages through the common final writer. The five OpenScore Lieder packages retain the corpus’s automatic harmonic analysis and the resulting conversion record; see [fixture notices](fixtures/NOTICE.md).

The direct reader and writer preserve exact tuplet timing, including nested native MEI tuplets, and connect time-adjacent ties across voices and staves within the same source part. The converter refuses ambiguous or missing tie endpoints. Multi-staff source parts retain native brace groups. `tools/parity.py --musicxml <score> --melo-ready <manifest> --conversion-receipt <receipt> --out <directory>` checks one complete work without selecting a corpus.
