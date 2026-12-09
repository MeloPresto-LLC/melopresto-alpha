# Converter fixture rights

Keep music, editions, recordings and analytical annotations checked into the public converter test tree to documented public-domain material or CC0-1.0. A public-domain composition does not by itself clear a modern arrangement, transcription, recording or annotation. Verify the exact edition and the source of the analysis separately.

| Input | Provenance and rights |
| --- | --- |
| `tools/tests/fixtures/stock_musicxml_c_major.musicxml` | Original test exercise; CC0-1.0 in the file. |
| `notation/musicxml/tests/files/accidentals.musicxml` | Original synthetic vector, one test note for each accidental value/SMuFL identifier under test. No performance or third-party arrangement; CC0-1.0 in the file. |
| Five `openscore-lieder-*` MEI fixture packages | Exact edition and analysis Git object IDs in [MEI fixture notices](../notation/mei/fixtures/NOTICE.md); CC0-1.0. |

This is a list of verified converter inputs, not a blanket license for the repository. Test external adapters with synthetic data where practical. Keep external corpora and local analysis receipts out of release commits unless their rights and attribution have been checked. Before committing a new input or derivative, record its SHA-256, source URL or author, input rights, and output rights. Treat imported analyses and embedded copies of source files as separate materials.

Do not add a software-license claim to underlying public-domain music or relabel an inherited license. Existing CC0 OpenScore derivatives stay CC0-1.0. For original MeloPresto contributions that are eligible for licensing, follow the [project's FOSS policy](../LICENSE) and retain third-party notices. Do not publish analysis receipts containing local paths, or publish a synthetic adapter smoke result that incorrectly claims an upstream corpus as its source.
