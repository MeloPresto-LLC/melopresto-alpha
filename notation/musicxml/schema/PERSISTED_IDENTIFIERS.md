# MeloPresto MusicXML: preserved data identifiers

## Current reference contract: version 5

The reference repair introduces `urn:melopresto:musicxml:5`, defined by [melo-v5.xsd](melo-v5.xsd). A score stores one `reference-timeline` after identification and before defaults/parts. Its initial pitch retains step, alteration and octave, with Middle C = C4. Later changes store signed lattice intervals at exact rational score times. Each `staff-state` stores only reference-free configuration (`melostaff-v3`); it cannot contain a reference, MIDI number, computed request or absolute later destination. [Version 5 contract](REFERENCE_V5.md) defines the storage and refusal policy.

The existing `melo.xsd` remains the historical version-4 schema; its fixtures retain their original namespace and meaning. The combined MusicXML schema accepts the appropriate extension at existing positions for historical validation, but a version-5 composition cannot mix version-4 authority into its data. This does not authorize converting older numeric references into guessed spelling.

## Historical naming records — superseded

The following paragraphs quote earlier policy. The version-5 contract above supersedes their claims about current writers and stored reference fields; the 2026-09-11 paragraph records the intervening namespace decision.

The September 2026 naming migration changes current tool, schema-resource and document names while explicitly preserving the existing saved-score contract. `urn:jims:musicxml:4` remains the namespace consumed and produced by the Kernel, Score, this schema and the MEI embedding. No new namespace, filename suffix, compatibility wrapper or music theory is introduced.

The XML prefix `jims` is retained in fixtures and validation expressions, including canonicalized vector fragments. Prefix spelling is not a public product name. Existing namespace versions 1–3 and invalid-version fixtures remain as historical and rejection evidence; frozen V2/V3 checks still extract the exact old schema paths from their original commits.

Fallback metadata fields with existing `jims-` names remain unchanged in the stylesheet. Their names identify the established lossy-projection and reference records; explanatory display text now uses MeloPresto. Existing fixture filenames, Kernel vector contents, contract IDs and their recorded generator/commit provenance remain unchanged. The renamed oracles compare against those original vectors.

Schematron pattern IDs are stable diagnostic references. Schema element/type names and all namespace-qualified score fields retain their existing meanings. The only schema-resource lookup change is the current `musicxml.xsd` import from `jims.xsd` to `melo.xsd`; historical schemas keep their original lookup paths. Any future saved-data identifier transition requires a separately specified versioned conversion and recovery proof.

Original extension and handoff documents are preserved byte-for-byte in `History/Branding`. Dated revision and milestone paragraphs retained in current documents are historical reports, not new claims of implementation status. Current tool entry points are `tests/melo-test.sh`, the `tests/melo_*.py` oracles, and the `schema/melo-*` resources. Regenerate `tests/validations/melo.xsl` from `tests/validations/melo.sch`; generated validation code is never edited directly.

## Superseded on 2026-09-11

Owner decision 2026-09-11 (2a) supersedes the prefix-retention statement above: the extension namespace is now `urn:melopresto:musicxml:N` and the element prefix `melo`, in every writer across the Kernel, the fork, the converter tools, and this schema. The retired `urn:jims:musicxml:N` spelling is a read-only compatibility generation: `schema/melo-to-standard.xsl` strips it, the harness readers normalize it, and `tests/files/jims-namespace-retired-generation.musicxml` pins it against the schema generation that defined it. Schema element and type local names, Schematron pattern ids, and all persisted score fields keep their existing meanings.

## Superseded on 2026-11-19

Owner decision 2026-11-19 supersedes the 2026-09-11 statement that the earlier `urn:jims:musicxml:N` spelling is still read: every identifier that carried the project's earlier name now carries `melo` (fixture files `tests/files/melo-*.musicxml`, `melostaff-*` contract names, `MeloStaff` labels), and no reader accepts the earlier spellings. A document in `urn:jims:musicxml:N` is treated exactly as a document in any unknown namespace (case `earlier-namespace-unknown` in `tests/melo-test.sh`). The frozen V2 and V3 checks still read their original schema and fixture paths from the commits that defined them.
