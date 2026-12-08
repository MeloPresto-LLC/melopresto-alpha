//! Automated glyph contract — the rights-clean canonical MeloPresto Staff glyph set.
//! Verifies nonempty rendering, expected bounding boxes and orientation,
//! before and independent of Jim's visual acceptance gate. The generated
//! glyph files and their checks belong to `tools/staff_glyph_export`.

use melo_staff::glyphs::*;

const RASTER: u32 = 256;

// The measuring tools below sample `GlyphId::contains`; they are test code,
// not Kernel functions (`KERN-006`, `KERN-015`).

/// Axis-aligned bounding box on the design grid, from the predicate.
#[derive(Debug, Clone, Copy, PartialEq)]
struct DesignBox {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

/// Measure a glyph's occupied bounding box by sampling its predicate on a
/// unit lattice of pixel centers.
fn measured_bounding_box(glyph: GlyphId) -> DesignBox {
    let (mut min_x, mut min_y) = (f64::MAX, f64::MAX);
    let (mut max_x, mut max_y) = (f64::MIN, f64::MIN);
    for yi in 0..1000 {
        for xi in 0..1000 {
            let (x, y) = (xi as f64 + 0.5, yi as f64 + 0.5);
            if glyph.contains(x, y) {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    DesignBox {
        min_x,
        min_y,
        max_x,
        max_y,
    }
}

/// Rasterize one glyph into a `size`×`size` monochrome byte grid
/// (255 = ink, 0 = ground) by sampling the predicate at pixel centers.
fn rasterize(glyph: GlyphId, size: u32) -> Vec<u8> {
    let scale = 1000.0 / f64::from(size);
    let mut pixels = Vec::with_capacity((size * size) as usize);
    for row in 0..size {
        let y = (f64::from(row) + 0.5) * scale;
        for col in 0..size {
            let x = (f64::from(col) + 0.5) * scale;
            pixels.push(if glyph.contains(x, y) { 255 } else { 0 });
        }
    }
    pixels
}

fn ink_count(pixels: &[u8]) -> usize {
    pixels.iter().filter(|value| **value > 127).count()
}

/// Ink width of one raster row, in pixels.
fn row_width(pixels: &[u8], size: u32, row: u32) -> usize {
    let start = (row * size) as usize;
    ink_count(&pixels[start..start + size as usize])
}

// ------------------------------------------------------------- completeness

#[test]
fn glyph_set_is_complete_and_distinctly_named() {
    assert_eq!(GlyphId::ALL.len(), 6, "the canonical set has six glyphs");
    let mut slugs: Vec<&str> = GlyphId::ALL.iter().map(|glyph| glyph.slug()).collect();
    slugs.sort_unstable();
    slugs.dedup();
    assert_eq!(slugs.len(), 6, "slugs are distinct");
}

// --------------------------------------------------------------- rendering

#[test]
fn every_glyph_renders_nonempty_ink() {
    let total = (RASTER * RASTER) as usize;
    for glyph in GlyphId::ALL {
        let pixels = rasterize(glyph, RASTER);
        assert_eq!(pixels.len(), total, "{}: full raster", glyph.slug());
        let ink = ink_count(&pixels);
        assert!(
            ink > total / 50,
            "{}: renders visible ink, got {ink} pixels",
            glyph.slug()
        );
        assert!(
            ink < total,
            "{}: does not flood the whole tile",
            glyph.slug()
        );
    }
}

// ----------------------------------------------------------- bounding boxes

#[test]
fn bounding_boxes_are_centered_and_sized_for_engraving() {
    for glyph in GlyphId::ALL {
        let bounds = measured_bounding_box(glyph);
        let width = bounds.max_x - bounds.min_x;
        let height = bounds.max_y - bounds.min_y;
        if glyph == GlyphId::CrescentClef {
            // The clef spans exactly one octave by construction (owner
            // ruling 2026-08-13): 900 design units plus one pen width.
            assert!(
                (895.0..=935.0).contains(&height),
                "clef spans the octave frame, got {height}"
            );
            assert!(width >= 300.0 && width <= 900.0, "clef width {width}");
            continue;
        }
        assert!(
            width >= 300.0 && width <= 900.0,
            "{}: width {width} within engraving band",
            glyph.slug()
        );
        assert!(
            height >= 300.0 && height <= 900.0,
            "{}: height {height} within engraving band",
            glyph.slug()
        );
        let center_x = 0.5 * (bounds.min_x + bounds.max_x);
        let center_y = 0.5 * (bounds.min_y + bounds.max_y);
        assert!(
            (center_x - 500.0).abs() <= 60.0 && (center_y - 500.0).abs() <= 60.0,
            "{}: optically centered, got ({center_x}, {center_y})",
            glyph.slug()
        );
    }
    // Notehead family shares one size band. The band allows the square
    // root of two, because the double-sharp IS the double-flat square
    // rotated 45 degrees (owner ruling 2026-08-13: two shapes, two
    // orientations, not four glyphs) and rotation grows the bounding box
    // by exactly that factor.
    let heights: Vec<f64> = [
        GlyphId::NoteheadSharp,
        GlyphId::NoteheadFlat,
        GlyphId::NoteheadDoubleSharp,
        GlyphId::NoteheadDoubleFlat,
    ]
    .into_iter()
    .map(|glyph| {
        let bounds = measured_bounding_box(glyph);
        bounds.max_y - bounds.min_y
    })
    .collect();
    let max = heights.iter().cloned().fold(f64::MIN, f64::max);
    let min = heights.iter().cloned().fold(f64::MAX, f64::min);
    assert!(
        max / min <= 1.45,
        "notehead heights within one band: {heights:?}"
    );
}

// ------------------------------------------------- two shapes, two rotations

#[test]
fn accidental_noteheads_are_two_shapes_in_two_orientations() {
    // The flat notehead is the sharp triangle rotated 180 degrees: pixel
    // (r, c) of one equals pixel (N-1-r, N-1-c) of the other, exactly,
    // because pixel centers map onto pixel centers under a 180-degree turn.
    let sharp = rasterize(GlyphId::NoteheadSharp, RASTER);
    let flat = rasterize(GlyphId::NoteheadFlat, RASTER);
    let n = RASTER as usize;
    for row in 0..n {
        for col in 0..n {
            assert_eq!(
                flat[row * n + col],
                sharp[(n - 1 - row) * n + (n - 1 - col)],
                "flat is the sharp triangle rotated 180 degrees ({row}, {col})"
            );
        }
    }
    // The double-sharp notehead is the double-flat square rotated 45
    // degrees: same square, so the ink area is preserved (within raster
    // aliasing at the rotated edges).
    let dsharp = ink_count(&rasterize(GlyphId::NoteheadDoubleSharp, RASTER)) as f64;
    let dflat = ink_count(&rasterize(GlyphId::NoteheadDoubleFlat, RASTER)) as f64;
    assert!(
        (dsharp - dflat).abs() / dflat < 0.015,
        "one square in two orientations preserves area: {dsharp} vs {dflat}"
    );
}

// -------------------------------------------------------------- orientation

#[test]
fn orientations_match_the_settled_shape_rules() {
    // Sharp: vertex up — narrow near the top, wide near the bottom.
    let sharp = rasterize(GlyphId::NoteheadSharp, RASTER);
    assert!(
        row_width(&sharp, RASTER, RASTER * 35 / 100) < row_width(&sharp, RASTER, RASTER * 65 / 100),
        "sharp triangle points up"
    );
    // Flat: vertex down — wide near the top, narrow near the bottom.
    let flat = rasterize(GlyphId::NoteheadFlat, RASTER);
    assert!(
        row_width(&flat, RASTER, RASTER * 35 / 100) > row_width(&flat, RASTER, RASTER * 65 / 100),
        "flat triangle points down"
    );
    // Double-sharp: square vertex-up — mid row much wider than near-apex row.
    let dsharp = rasterize(GlyphId::NoteheadDoubleSharp, RASTER);
    assert!(
        row_width(&dsharp, RASTER, RASTER / 2) > 2 * row_width(&dsharp, RASTER, RASTER * 3 / 10),
        "double-sharp square stands on a vertex"
    );
    // Double-flat: square edge-up — constant width from top band to bottom band.
    let dflat = rasterize(GlyphId::NoteheadDoubleFlat, RASTER);
    let top = row_width(&dflat, RASTER, RASTER * 35 / 100);
    let bottom = row_width(&dflat, RASTER, RASTER * 65 / 100);
    assert!(
        (top as i64 - bottom as i64).unsigned_abs() <= 2,
        "double-flat square stands on an edge: top {top}, bottom {bottom}"
    );
    // Crescent clef: horns point toward Do (rightward): ink mass sits left of
    // center, and the rightmost occupied column band splits into two disjoint
    // horn runs with a gap between them.
    let clef = rasterize(GlyphId::CrescentClef, RASTER);
    let (mut left_ink, mut right_ink) = (0usize, 0usize);
    for row in 0..RASTER {
        for col in 0..RASTER {
            if clef[(row * RASTER + col) as usize] > 127 {
                if col < RASTER / 2 {
                    left_ink += 1;
                } else {
                    right_ink += 1;
                }
            }
        }
    }
    assert!(
        left_ink > right_ink,
        "crescent body sits opposite its horns"
    );
    let rightmost = (0..RASTER)
        .rev()
        .find(|col| (0..RASTER).any(|row| clef[(row * RASTER + col) as usize] > 127))
        .expect("clef has ink");
    let probe = rightmost.saturating_sub(2);
    let mut runs = 0u32;
    let mut in_run = false;
    for row in 0..RASTER {
        let ink = clef[(row * RASTER + probe) as usize] > 127;
        if ink && !in_run {
            runs += 1;
        }
        in_run = ink;
    }
    assert!(
        runs >= 2,
        "the crescent's rightmost band shows two horns, got {runs} run(s)"
    );
}

// ----------------------------------------------- deterministic regeneration
