# Licensing and attribution

MeloPresto-authored code and schema additions in this repository are under the [Apache License 2.0](LICENSE). That license does not replace the terms of upstream material, fixture scores, or analyses. See [fixture provenance and notices](fixtures/NOTICE.md) for the data.

| Material | Provenance and terms |
| --- | --- |
| `vendor/mei/*.rng` | Unmodified Music Encoding Initiative (MEI) 5.1 schemas; [Educational Community License 2.0](LICENSES/ECL-2.0.txt). See [the upstream version and hashes](vendor/mei/PROVENANCE.md). |
| `schema/mei-melo.rng` | Modified by MeloPresto from the official MEI 5.1 Common Music Notation schema. The generator changes the `mei_extMeta` rule to require one MeloPresto `jm:record` and refer to the separate MeloPresto extension schema. Upstream MEI material remains under the [Educational Community License 2.0](LICENSES/ECL-2.0.txt); MeloPresto’s original additions are under [Apache 2.0](LICENSE). |
| `schema/mei-official.sch`, `schema/mei-official.sch.xsl` | The former extracts MEI’s official Schematron rules without changing them; the latter compiles those rules into a stylesheet. The upstream MEI rules remain under the [Educational Community License 2.0](LICENSES/ECL-2.0.txt). |
| `tools/transpile.xsl` | SchXslt2 by David Maus, under the MIT License. The original copyright notice and license text remain in the file. |
