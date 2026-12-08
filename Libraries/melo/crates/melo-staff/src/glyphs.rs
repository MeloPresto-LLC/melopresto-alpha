//! Rights-clean canonical MeloPresto Staff glyph constructions.
//!
//! Every glyph is defined by the documented geometric rules below on a
//! 1000×1000 design grid (y-down) and stated both as an outline in numbers
//! ([`GlyphOutlineV1`], with its fill and pen width) and as an analytic
//! point-inside predicate. The predicate is the single geometry authority:
//! bounding boxes and orientation checks sample it; the outline states the
//! same rule parameters and adds no geometry of its own. Drawing markup is
//! written outside the Kernel, from the outline.
//!
//! Rights provenance: these shapes are constructed programmatically from the
//! rules in this module. No third-party outline — patent figure, Hex binary,
//! MuseScore asset, or font glyph — was traced, copied, or referenced during
//! construction. The generated glyph files carry the provenance statement;
//! `tools/staff_glyph_export` writes them (`KERN-015`).

// ---------------------------------------------------------------------------
// Documented construction parameters (design grid: 1000×1000, y-down).
//
// Crescent clef (owner construction, 2026-08-13). Built in staff cents and
// mapped onto the design grid at CLEF_UNITS_PER_CENT:
//
// 1. An outer oval, transparent fill, black outline at exactly the
//    Do-line's pen width: one octave (1200 cents) tall, 1600 cents wide,
//    its outline's top and bottom exactly overlying the two bounding
//    Do-lines (variant 3, declared canonical 2026-08-13).
// 2. An inner circle of the same height (diameter 1200 cents), aligned
//    with the oval's top and bottom points.
// 3. Delete the right-hand halves of both. The remaining left semi-ellipse
//    and left semicircle meet exactly at the shared top and bottom points,
//    closing into one crescent whose tips lie on — and point to — the
//    Do-lines. The closed crescent is filled WHITE (it occludes staff
//    lines behind it) and stroked black at the Do-line pen width. The
//    full-width difference (1600 - 1200 = 400 cents) is two 200-cent
//    waist gaps, each equal to the 12-TET line-to-line spacing — the
//    glyph is built from the staff's own lower-level geometry.
const CLEF_UNITS_PER_CENT: f64 = 0.75; // 1200 cents -> 900 design units
const CLEF_OCTAVE_CENTS: f64 = 1200.0;
const CLEF_OUTER_WIDTH_CENTS: f64 = 1600.0;
/// Nominal Do-line pen width, in cents; the clef inherits it exactly.
const DO_LINE_PEN_CENTS: f64 = 20.0;
/// Horn-tip x: chosen so the stroked bounding box is optically centered
/// (outer semi-axis 600 units: bbox from tip-607.5 to tip+7.5).
const CLEF_TIP_X: f64 = 800.0;

/// Vertical semi-axis shared by both arcs: half an octave.
fn clef_half_octave() -> f64 {
    CLEF_OCTAVE_CENTS / 2.0 * CLEF_UNITS_PER_CENT
}
/// The outer oval's horizontal semi-axis: half of 1600 cents.
fn clef_outer_semi_axis() -> f64 {
    CLEF_OUTER_WIDTH_CENTS / 2.0 * CLEF_UNITS_PER_CENT
}
fn clef_pen() -> f64 {
    DO_LINE_PEN_CENTS * CLEF_UNITS_PER_CENT
}

/// The clef's black stroke: within half a pen width of either arc, left of
/// the tips.
fn clef_stroke_contains(x: f64, y: f64) -> bool {
    let (dx, dy) = (x - CLEF_TIP_X, y - 500.0);
    if dx > clef_pen() / 2.0 {
        return false;
    }
    let half_octave = clef_half_octave();
    let outer_a = clef_outer_semi_axis();
    let on_inner_circle = ((dx * dx + dy * dy).sqrt() - half_octave).abs() <= clef_pen() / 2.0;
    // First-order distance to the outer ellipse: |F - 1| / |grad F|.
    let f = (dx / outer_a).powi(2) + (dy / half_octave).powi(2);
    let grad = ((2.0 * dx / (outer_a * outer_a)).powi(2)
        + (2.0 * dy / (half_octave * half_octave)).powi(2))
    .sqrt();
    let on_outer_oval = grad > 0.0 && (f - 1.0).abs() / grad <= clef_pen() / 2.0;
    on_inner_circle || on_outer_oval
}

// Tonic indicator (owner rulings 2026-08-13, final geometry decisions 1b
// and 2b): a HOLLOW vertex-up square — transparent fill, black outline at a
// 10-cent pen (half the Do-line pen) — marking the current tonic (moving
// with the mode). At staff scale it is 130 cents tall against 100-cent
// scale dots, so the underlying dot stays visible through its transparent
// interior. Scale dots themselves are not a MeloPresto glyph: White-set members
// reuse the platform's hollow (half-note-style) head and non-natural
// members reuse the solid notehead triangle/square in their meaning-bearing
// orientations, every dot normalized to 100 cents tall so adjacent
// chromatic locations never collide.
//
// Ring-shift rule (owner decision 2b): the indicator alone shifts toward
// the centroid of the dot it rings by half the centroid offset — one
// twelfth of the dot height (~8 cents) downward over a sharp triangle,
// upward over a flat triangle, and not at all over the vertically
// symmetric lozenge and squares. Noteheads and dots never move: their
// pitch-true placement outranks the ring's interior aesthetics.
//
// In this design tile the indicator is drawn at 1.3x the notehead square's
// edge-up height (matching the 130:100 staff-scale ratio), with the stroke
// at the same 1:13 pen-to-height ratio the 10-cent pen gives at staff
// scale.
const TONIC_HALF_DIAGONAL: f64 = 260.0;
/// Stroke width of the tonic indicator's outline in design units
/// (10-cent pen at the 130-cent indicator scale).
const TONIC_STROKE: f64 = 40.0;
pub const SCALE_DOT_HEIGHT_CENTS: f64 = 100.0;
pub const TONIC_INDICATOR_HEIGHT_CENTS: f64 = 130.0;

/// One glyph's outline, fill, pen width, anchor and size, as numbers on the
/// design grid. A renderer may transform the complete outline; it must not
/// recreate its shape.
#[derive(Debug, Clone, serde::Serialize)]
pub struct GlyphRenderingV1 {
    pub slug: &'static str,
    pub outline: GlyphOutlineV1,
    pub fill: GlyphFillV1,
    /// The outline's pen width in design units; zero for no outline stroke.
    pub stroke_width: f64,
    pub anchor_x: f64,
    pub anchor_y: f64,
    pub design_height: f64,
    pub staff_height_cents: f64,
}

/// A glyph's closed outline on the design grid.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GlyphOutlineV1 {
    /// A closed polygon through `points` in order.
    Polygon { points: Vec<[f64; 2]> },
    /// The crescent: from the tip (`tip_x`, `top_y`) down the left half of an
    /// ellipse with semi-axes `outer_rx` and `ry` to the tip (`tip_x`,
    /// `bottom_y`), and back up the left half of a circle of radius `ry`.
    Crescent { tip_x: f64, top_y: f64, bottom_y: f64, outer_rx: f64, ry: f64 },
}

/// How a glyph's outline is filled: with ink, with paper (it hides what lies
/// behind it), or not at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GlyphFillV1 {
    Black,
    White,
    None,
}

pub fn rendering_glyphs() -> Vec<GlyphRenderingV1> {
    GlyphId::ALL
        .into_iter()
        .map(|glyph| {
            let (anchor_x, anchor_y, design_height, staff_height_cents) = match glyph {
                GlyphId::CrescentClef => (
                    CLEF_TIP_X,
                    CENTER.1 - clef_half_octave(),
                    2.0 * clef_half_octave(),
                    CLEF_OCTAVE_CENTS,
                ),
                GlyphId::TonicIndicator => (
                    CENTER.0,
                    CENTER.1,
                    2.0 * TONIC_HALF_DIAGONAL,
                    TONIC_INDICATOR_HEIGHT_CENTS,
                ),
                GlyphId::NoteheadSharp | GlyphId::NoteheadFlat => (
                    CENTER.0,
                    CENTER.1,
                    2.0 * triangle_half_height(),
                    SCALE_DOT_HEIGHT_CENTS,
                ),
                GlyphId::NoteheadDoubleSharp => (
                    CENTER.0,
                    CENTER.1,
                    2.0 * SQUARE_HALF_SIDE * std::f64::consts::SQRT_2,
                    SCALE_DOT_HEIGHT_CENTS,
                ),
                GlyphId::NoteheadDoubleFlat => (
                    CENTER.0,
                    CENTER.1,
                    2.0 * SQUARE_HALF_SIDE,
                    SCALE_DOT_HEIGHT_CENTS,
                ),
            };
            let (outline, fill, stroke_width) = glyph.outline();
            GlyphRenderingV1 {
                slug: glyph.slug(),
                outline,
                fill,
                stroke_width,
                anchor_x,
                anchor_y,
                design_height,
                staff_height_cents,
            }
        })
        .collect()
}

pub fn do_line_pen_cents() -> f64 {
    DO_LINE_PEN_CENTS
}
pub fn tonic_ring_shift_cents(sharp: bool, flat: bool) -> f64 {
    if sharp {
        -SCALE_DOT_HEIGHT_CENTS / 12.0
    } else if flat {
        SCALE_DOT_HEIGHT_CENTS / 12.0
    } else {
        0.0
    }
}

// The four accidental noteheads are NOT four glyphs. They are TWO glyphs —
// one triangle and one square, each roughly lozenge-sized — each used in two
// orientations: vertex-up for the sharp direction, edge-up for the flat
// direction (owner ruling, 2026-08-13). Sides minus two = steps from
// natural; the upper contour (point vs edge) tells sharp-wise from
// flat-wise. The flat notehead is therefore the sharp triangle rotated 180
// degrees, and the double-sharp notehead is the double-flat square rotated
// 45 degrees — same shape, same size, different orientation.

/// The one notehead triangle (base form: vertex up): equilateral, side 460,
/// so its height is 460 * sqrt(3) / 2 (~398.4), bounding box centered.
const TRIANGLE_SIDE: f64 = 460.0;

/// Half the equilateral triangle's height.
fn triangle_half_height() -> f64 {
    TRIANGLE_SIDE * 3.0f64.sqrt() / 4.0
}

/// The one notehead square (base form: edge up): axis-aligned, half-side
/// 200. Rotated 45 degrees it stands on a vertex; its bounding box then
/// grows by the square root of two, which is inherent to rotation, not a
/// size change.
const SQUARE_HALF_SIDE: f64 = 200.0;

const CENTER: (f64, f64) = (500.0, 500.0);

/// The eight canonical MeloPresto Staff glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphId {
    /// Crescent clef; its horns point toward Do (to the right, toward the
    /// staff body, in the design frame).
    CrescentClef,
    /// The tonic indicator: marks the mode's tonic among the scale dots.
    TonicIndicator,
    // Naturals deliberately have NO JiMS notehead (owner ruling 2026-08-13):
    // they use the conventional notation's standard notehead.
    // MeloPresto defines notehead glyphs only for the non-natural sets.
    /// Sharp-set notehead: triangle, vertex up.
    NoteheadSharp,
    /// Flat-set notehead: triangle, vertex down.
    NoteheadFlat,
    /// Double-sharp-set notehead: square, vertex up.
    NoteheadDoubleSharp,
    /// Double-flat-set notehead: square, edge up.
    NoteheadDoubleFlat,
}

impl GlyphId {
    pub const ALL: [Self; 6] = [
        Self::CrescentClef,
        Self::TonicIndicator,
        Self::NoteheadSharp,
        Self::NoteheadFlat,
        Self::NoteheadDoubleSharp,
        Self::NoteheadDoubleFlat,
    ];

    /// Stable kebab-case identifier used for asset filenames.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::CrescentClef => "crescent-clef",
            Self::TonicIndicator => "tonic-indicator",
            Self::NoteheadSharp => "notehead-sharp",
            Self::NoteheadFlat => "notehead-flat",
            Self::NoteheadDoubleSharp => "notehead-double-sharp",
            Self::NoteheadDoubleFlat => "notehead-double-flat",
        }
    }

    /// The analytic point-inside predicate on the 1000×1000 design grid —
    /// the single geometry authority for this glyph.
    pub fn contains(self, x: f64, y: f64) -> bool {
        let (cx, cy) = CENTER;
        match self {
            Self::CrescentClef => clef_stroke_contains(x, y),
            // Hollow diamond: ink is the stroke band around the L1 contour
            // |dx| + |dy| = HALF_DIAGONAL; a Euclidean pen of width w reads
            // as an L1 band of half-width w/2 * sqrt(2) on 45-degree edges.
            Self::TonicIndicator => {
                let l1 = (x - cx).abs() + (y - cy).abs();
                (l1 - TONIC_HALF_DIAGONAL).abs() <= TONIC_STROKE / 2.0 * std::f64::consts::SQRT_2
            }
            Self::NoteheadSharp => triangle_contains(x, y),
            // The flat notehead is the sharp triangle rotated 180 degrees:
            // test the point rotated 180 degrees about the center.
            Self::NoteheadFlat => triangle_contains(2.0 * cx - x, 2.0 * cy - y),
            // The double-sharp notehead is the double-flat square rotated 45
            // degrees: test the point rotated -45 degrees about the center.
            Self::NoteheadDoubleSharp => {
                let (dx, dy) = (x - cx, y - cy);
                let root_half = std::f64::consts::FRAC_1_SQRT_2;
                square_contains(cx + (dx + dy) * root_half, cy + (dy - dx) * root_half)
            }
            Self::NoteheadDoubleFlat => square_contains(x, y),
        }
    }

    /// The glyph's outline, fill and pen width, in design units.
    fn outline(self) -> (GlyphOutlineV1, GlyphFillV1, f64) {
        let (cx, cy) = CENTER;
        let filled = |points: Vec<(f64, f64)>| {
            (GlyphOutlineV1::Polygon { points: points.into_iter().map(|(x, y)| [x, y]).collect() }, GlyphFillV1::Black, 0.0)
        };
        match self {
            // The outer left semi-ellipse down and the inner left semicircle
            // back up, closed: the crescent, white fill, Do-line pen.
            Self::CrescentClef => {
                let half_octave = clef_half_octave();
                (
                    GlyphOutlineV1::Crescent {
                        tip_x: CLEF_TIP_X,
                        top_y: 500.0 - half_octave,
                        bottom_y: 500.0 + half_octave,
                        outer_rx: clef_outer_semi_axis(),
                        ry: half_octave,
                    },
                    GlyphFillV1::White,
                    clef_pen(),
                )
            }
            Self::TonicIndicator => (
                GlyphOutlineV1::Polygon {
                    points: vec![
                        [cx, cy - TONIC_HALF_DIAGONAL],
                        [cx + TONIC_HALF_DIAGONAL, cy],
                        [cx, cy + TONIC_HALF_DIAGONAL],
                        [cx - TONIC_HALF_DIAGONAL, cy],
                    ],
                },
                GlyphFillV1::None,
                TONIC_STROKE,
            ),
            Self::NoteheadSharp => filled(triangle_points(0.0)),
            Self::NoteheadFlat => filled(triangle_points(180.0)),
            Self::NoteheadDoubleSharp => filled(square_points(45.0)),
            Self::NoteheadDoubleFlat => filled(square_points(0.0)),
        }
    }

}

/// The one notehead triangle, base form (vertex up), as a predicate.
fn triangle_contains(x: f64, y: f64) -> bool {
    let (cx, cy) = CENTER;
    let half_height = triangle_half_height();
    // At height fraction t from apex (cy - half_height) to base
    // (cy + half_height), the half-width grows 0 -> SIDE / 2.
    let t = (y - (cy - half_height)) / (2.0 * half_height);
    (0.0..=1.0).contains(&t) && (x - cx).abs() <= (TRIANGLE_SIDE / 2.0) * t
}

/// The one notehead square, base form (edge up), as a predicate.
fn square_contains(x: f64, y: f64) -> bool {
    let (cx, cy) = CENTER;
    (x - cx).abs() <= SQUARE_HALF_SIDE && (y - cy).abs() <= SQUARE_HALF_SIDE
}

/// The triangle's vertices rotated `degrees` about the center.
fn triangle_points(degrees: f64) -> Vec<(f64, f64)> {
    let (cx, cy) = CENTER;
    let half_height = triangle_half_height();
    rotate_points(
        &[
            (cx, cy - half_height),
            (cx + TRIANGLE_SIDE / 2.0, cy + half_height),
            (cx - TRIANGLE_SIDE / 2.0, cy + half_height),
        ],
        degrees,
    )
}

/// The square's vertices rotated `degrees` about the center.
fn square_points(degrees: f64) -> Vec<(f64, f64)> {
    let (cx, cy) = CENTER;
    rotate_points(
        &[
            (cx - SQUARE_HALF_SIDE, cy - SQUARE_HALF_SIDE),
            (cx + SQUARE_HALF_SIDE, cy - SQUARE_HALF_SIDE),
            (cx + SQUARE_HALF_SIDE, cy + SQUARE_HALF_SIDE),
            (cx - SQUARE_HALF_SIDE, cy + SQUARE_HALF_SIDE),
        ],
        degrees,
    )
}

fn rotate_points(points: &[(f64, f64)], degrees: f64) -> Vec<(f64, f64)> {
    let (cx, cy) = CENTER;
    let radians = degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    points
        .iter()
        .map(|(x, y)| {
            let (dx, dy) = (x - cx, y - cy);
            (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Milestone 5 — connector glyphs (owner notation rulings 2026-08-16).
//
// The change-indicator ARROW is a connector: its shaft spans two staff
// ordinates the change-indicator model provides, so it cannot be a fixed
// font glyph like the six `GlyphId`s. Only its HEAD has a fixed
// construction; the shaft is a straight stroke between the two endpoint
// centroids, and the head sits at the `to` end pointing along the arrow's
// direction. Same Kernel-owned analytic-construction discipline
// (`ARCH-004`: the geometry kernel computes, never renders).
// ---------------------------------------------------------------------------

/// Connector glyph identities (a sibling of `GlyphId`, not part of the
/// fixed font inventory).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ConnectorGlyphId {
    /// The head of a change-indicator arrow: a SOLID (filled) triangle at
    /// the `to` end of a straight shaft (owner ruling 2026-08-16).
    ChangeArrowHead,
}

impl ConnectorGlyphId {
    /// All connector glyphs.
    pub const ALL: [Self; 1] = [Self::ChangeArrowHead];

    /// Stable kebab-case identifier.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::ChangeArrowHead => "change-arrow-head",
        }
    }

    /// Pen width in cents at staff scale — HEAVIER than the tonic
    /// indicator's 10-cent pen (owner ruling at the M5 gate, 2026-08-16:
    /// the first cut at 6 cents was barely visible).
    pub const fn pen_cents(self) -> f64 {
        match self {
            Self::ChangeArrowHead => 12.0,
        }
    }

    /// Head height (apex to the stroke ends along the shaft), in cents.
    pub const fn head_height_cents(self) -> f64 {
        match self {
            Self::ChangeArrowHead => 110.0,
        }
    }

    /// Half the head's width at the stroke ends, in cents.
    pub const fn head_half_width_cents(self) -> f64 {
        match self {
            Self::ChangeArrowHead => 60.0,
        }
    }

    /// Analytic point-inside predicate for the HEAD on the 1000×1000 design
    /// grid: apex at (500, 500), the shaft arriving from below (an upward
    /// arrow), one cent = one grid unit; the filled triangle (apex + base
    /// corners) plus half a pen width of edge tolerance.
    pub fn contains(self, x: f64, y: f64) -> bool {
        match self {
            Self::ChangeArrowHead => {
                let pen = self.pen_cents();
                let h = self.head_height_cents();
                let w = self.head_half_width_cents();
                let apex = (500.0, 500.0);
                let left = (500.0 - w, 500.0 + h);
                let right = (500.0 + w, 500.0 + h);
                point_in_triangle(x, y, apex, left, right)
                    || segment_distance(x, y, apex, left) <= pen / 2.0
                    || segment_distance(x, y, apex, right) <= pen / 2.0
                    || segment_distance(x, y, left, right) <= pen / 2.0
            }
        }
    }
}

/// Point-in-triangle by half-plane signs.
fn point_in_triangle(x: f64, y: f64, a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> bool {
    let sign = |p: (f64, f64), q: (f64, f64)| (x - q.0) * (p.1 - q.1) - (p.0 - q.0) * (y - q.1);
    let d1 = sign(a, b);
    let d2 = sign(b, c);
    let d3 = sign(c, a);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

/// Distance from `(x, y)` to the segment `a`–`b`.
fn segment_distance(x: f64, y: f64, a: (f64, f64), b: (f64, f64)) -> f64 {
    let (ax, ay) = a;
    let (bx, by) = b;
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= f64::EPSILON {
        0.0
    } else {
        (((x - ax) * dx + (y - ay) * dy) / len2).clamp(0.0, 1.0)
    };
    let (px, py) = (ax + t * dx, ay + t * dy);
    ((x - px).powi(2) + (y - py).powi(2)).sqrt()
}
