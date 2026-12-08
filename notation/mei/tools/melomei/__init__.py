"""melomei — the MeloPresto MEI (Music Encoding Initiative) direct reference path.

Deterministic conversion between one canonical MeloPresto MusicXML version 5 file
plus its per-work structured review slice and one self-contained MeloPresto MEI
file, plus the shared semantic-snapshot extractor used to prove parity.
See spec/MAPPING.md for the normative carrier table.
"""

MEI_NS = "http://www.music-encoding.org/ns/mei"
XML_NS = "http://www.w3.org/XML/1998/namespace"
JM_NS = "urn:melopresto:mei:1"     # MeloPresto MEI wrapper namespace (this repo)
JX_NS = "urn:melopresto:musicxml:5"  # MeloPresto MusicXML extension namespace (verbatim embeds)


SCHEMA_URL = "https://music-encoding.org/schema/5.1/mei-CMN.rng"
MEI_VERSION = "5.1"

TOOL_NAME = "melo2mei"
TOOL_VERSION = "2.0.0"
