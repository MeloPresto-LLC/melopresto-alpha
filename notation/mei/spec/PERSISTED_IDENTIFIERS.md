# Current MeloPresto interchange identifiers

The source boundary requires `urn:melopresto:musicxml:5`. The MEI (Music Encoding Initiative) evidence wrapper uses `urn:melopresto:mei:1`. The version-5 composition reference timeline replaces separate staff references. Positive fixtures now derive from the finite Melo-Ready packages; the converter refuses version-4 analysis.

`customization/melo-taxonomy.xml` owns category identifiers. Original editorial source records retain the source schema name `melo.satb100-editorial-review-register.v1`, expert statements and artifact identities. Such evidence names identify original research, not current musical authority.

The executable entry point is `tools/melo2mei.py`; the implementation package is `tools/melomei`. `make schemas` generates validation artifacts from `customization/`. Fixture filenames and internal snapshot keys remain implementation handles; the namespace, selected analysis and source digests establish the musical contract.
