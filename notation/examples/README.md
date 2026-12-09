# One synthetic work, three exchange forms

All files here come from MeloPresto's first-party structural fixture **Synthetic 003: Tone Diamond point exercise**. The [original conventional fixture](fixtures/packages/melo-synthetic-003/score.musicxml) supplies the synthetic notes. The [enriched original](fixtures/works/melo-synthetic-003.melo.musicxml) adds the version 5 notation and tuning data and is authoritative for this example. Its embedded provenance points to the conventional fixture and records its SHA-256 (Secure Hash Algorithm, 256-bit) fingerprint; the fingerprint was independently checked.

- **[Ordinary MusicXML projection](outputs/synthetic-003.lossy.musicxml):** the current projection removes the MeloPresto extension elements and retains conventional pitch and timing. The result says that its semantics were removed. This is an intentionally lossy output, not a second authority, a round trip, or a reconstruction of the original conventional fixture.
- **[MeloPresto MEI conversion](fixtures/works/synthetic-003.melo.mei):** generated directly from the enriched original. The converter and independent reader found no notation-data differences in this synthetic specimen. It is not a projection from the ordinary MusicXML file and is not proof about layout, playback, or Score-mediated conversion.

Source for both input files: MeloPresto's MEI source revision `7c22da4d77085758ac35e7dbc77d797ec3059cd5`, under the matching `fixtures/` paths. Projection source: the Melo-MusicXML source revision `2ced6226317f0fc5d74db6e9fb64792d951d36a4`, `schema/melo-to-standard.xsl`. The test checked the output against the pinned unmodified MusicXML schema as well as checking the notes and loss marker. No corpus score, commercial font, third-party engraving, or externally sourced analytical annotations are in this example folder. Keep the source credit and its embedded evidence with either derivative. This review does not assign new licensing terms.

## Validate the enriched example

From the Alpha source root, with `xmllint` and [the Schematron checker’s Python dependency](../../docs/CONVERT.md#validate-the-generated-file) installed:

```sh
example=notation/examples/fixtures/works/melo-synthetic-003.melo.musicxml
XML_CATALOG_FILES="$PWD/notation/musicxml/schema/catalog.xml" \
  xmllint --noout --schema notation/musicxml/schema/musicxml.xsd "$example"
python notation/musicxml/tests/schematron.py notation/musicxml/tests/validations/melo.xsl "$example"
```
