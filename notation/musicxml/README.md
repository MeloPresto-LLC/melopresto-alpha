# Melo-MusicXML version 5

Melo-MusicXML adds a versioned extension to MusicXML for exact note identities, reference-pitch changes, and MeloPresto notation state. The source draft's `schema/REFERENCE_V5.md` describes the current `urn:melopresto:musicxml:5` contract; `schema/musicxml.xsd` is the combined XML Schema, and `docs/melopresto-score-handoff.md` maps the extension to the notation application. These are draft MeloPresto additions to the MusicXML specification, not W3C (World Wide Web Consortium) approval.

For an ordinary MusicXML reader, the projection copies the already-recorded conventional notes and display fallback. It does **not** recalculate pitch or preserve exactly how MeloPresto identifies the notes, tuning, reference changes, or staff state. The output labels itself lossy. Use the enriched source for editing and for conversion to MeloPresto MEI.

## Licensing

The [Apache License 2.0](LICENSE) applies only to MeloPresto’s original contributions. The underlying MusicXML 4.1 Draft and all other third-party material retain their existing terms; see [NOTICE](NOTICE) for source attribution and the scope of the changes.

## Run the tests from this source draft
Use Bash, Python 3.13 with SaxonC HE 13.0.0 (the transformer), `jq` (the JSON query utility), and `xmllint` (the XML validator). The shell tests use only the file-only source draft and its pinned test baselines. No private Git checkout is required.

```sh
cd tests
bash melo-test.sh --all
```

The expected result is 49 passed and zero failed. The pinned earlier schema inputs are strictly test witnesses; version 5 is the authoring format. The separate upstream full-suite runner requires an additional public upstream test collection and is not required for this check. See the [worked projection and source provenance](../examples/README.md).
