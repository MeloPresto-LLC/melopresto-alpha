# MeloPresto Staff canonical glyph assets

Generated files — do not hand-edit (`GEN-001`).

Regenerate with: `cargo run -p staff-glyph-export (writes crates/melo-staff/assets/glyphs/)`

## Provenance

Constructed programmatically for the JiMS Foundation, 2026-08-13, from the documented geometric rules in melo-staff/src/glyphs.rs (tool: this Rust source; author of record: Jim Plamondon, JiMS Foundation; construction executed by Claude under owner direction). No third-party outline was traced or copied.

## Construction rules

- **Crescent clef (horns point to Do)** (`crescent-clef.svg`): An octave-tall outer oval (1200 cents tall, 1600 cents wide, outline at the Do-line pen width, top and bottom overlying the Do-lines) and an inner circle of diameter 1200 cents; right halves deleted; the left semi-ellipse and left semicircle close into a crescent, filled white, stroked black, whose tips lie on and point to the Do-lines.
- **Tonic indicator (marks the current tonic)** (`tonic-indicator.svg`): Hollow vertex-up square: black outline (10-cent pen), transparent fill, 130 cents tall at staff scale against 100-cent scale dots, so the underlying dot shows through; over a triangle dot the ring alone shifts one twelfth of the dot height toward the triangle's centroid.
- **Sharp notehead** (`notehead-sharp.svg`): The notehead triangle: equilateral, side 460, bounding box centered; vertex-up orientation: one step sharp-wise from natural.
- **Flat notehead** (`notehead-flat.svg`): The same notehead triangle rotated 180 degrees (edge-up orientation): one step flat-wise from natural. Not a separate glyph.
- **Double-sharp notehead** (`notehead-double-sharp.svg`): The same notehead square rotated 45 degrees (vertex-up orientation): two steps sharp-wise from natural. Not a separate glyph.
- **Double-flat notehead** (`notehead-double-flat.svg`): The notehead square (half-side 200), edge-up orientation: two steps flat-wise from natural.
