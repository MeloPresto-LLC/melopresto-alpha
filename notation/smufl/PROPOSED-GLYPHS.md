# Proposed additions to Standard Music Font Layout (SMuFL)

MeloPresto proposes two glyphs for discussion. This is a draft proposal, not an amendment to SMuFL, a published assignment, or a request already sent to the maintainers.

| Local name | Proposed character | Local private-use codepoint |
|---|---|---|
| `meloCrescentClef` | MeloPresto crescent clef. The two horns point to the Do lines of a complete octave, so a reader can identify the period boundaries. | U+F400 |
| `meloTonicIndicator` | MeloPresto tonic indicator. A hollow, diamond-oriented outline surrounds the scale dot identifying the tonic; it leaves the dot readable. | U+F401 |

The local codepoints are used by the MeloPresto Music font, not proposed as permanent codepoints. A partial crescent is an engraving operation applied to a complete form, not a separate glyph. The tonic indicator is the overlay alone, not a collection of combined indicator-and-dot glyphs. The four named accidental-class noteheads reuse glyph names already defined by SMuFL. This proposal does not request new entries for them, scale dots, guides, text, or staff layout.

The geometry is generated from the `melo-staff` source; `staff-glyph-export` generates the inspectable Scalable Vector Graphics (SVG) assets. The MeloPresto Score font metadata and generator record how that source is used. The glyph source records first-party construction with no third-party outlines copied. Final specimen and typography review, the public license for the generated font and geometry, and the rights-holder contribution statement remain open. The root source manifest identifies exact inputs.

The [SMuFL contribution guide](https://github.com/w3c-cg/smufl/blob/gh-pages/CONTRIBUTING.md) describes adding glyphs through canonical range data and regenerating the metadata. Proposed symbols have no agreed range or permanent names and codepoints; those are for maintainer review. Nothing in the inherited Score `fonts/smufl` JSON is changed by this draft.
