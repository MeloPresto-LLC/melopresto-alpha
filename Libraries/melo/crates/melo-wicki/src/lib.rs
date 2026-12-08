//! `melo-wicki` — the syntonic, product-facing Wicki-Hayden button-field.
//!
//! This is MeloPresto's sole shipped button-field: the staggered isomorphic layout
//! named in syntonic `(P8, M5)` terms, with its pane layout and home anchors. It wraps the generic `dt-geometry` projection and the concrete
//! `dt-layouts::NoteLayoutKind::Wicki` matrix, and is free to use the syntonic
//! interval vocabulary (`P8`, `M5`, `M2`, …) that the `dt-*` core may not.

use dt_geometry::{
    Affine2, ButtonFieldProjection, ButtonFieldSpec, ButtonShape, ButtonShapeKind,
    HexCellGeometry, HexFieldPaneRequest, LatticePoint, Vec2,
};

use dt_layouts::NoteLayoutKind;

/// Syntonic interval steps on the lattice, re-exported for product callers that
/// describe the Wicki field in `(P8, M5, M2, …)` terms.
pub use melo_octave::{MAJOR_FIFTH as M5, MAJOR_SECOND as M2, P8};

/// The Wicki-Hayden layout — MeloPresto's syntonic product name for the shipped
/// staggered isomorphic layout (`M2` along the row, `M5` up-right, `P8` two
/// rows up).
pub const WICKI_HAYDEN: NoteLayoutKind = NoteLayoutKind::Wicki;

/// WO2006050575A1, Figures 23–27 give the arrangement. Every ratio below is
/// a ratio of the fingertip width. The outline is the canonical MeloPresto
/// button (`Assets/JiMS Button - Canonical.svg` in the MeloPresto workspace):
/// a base circle with a tip circle above and below it, joined along their
/// common tangents. Spacing is derived from the outline, not stated.
pub const WHOBAWI_ROW_COLUMN_RATIO: f64 = 0.645;
pub const WHOBAWI_CIRCLE_DIAMETER_RATIO: f64 = 0.58;
pub const WHOBAWI_TIP_RADIUS_RATIO: f64 = 0.08682;
pub const WHOBAWI_TIP_CENTER_RATIO: f64 = 0.26046;
/// A button sounds only when the fingertip disk overlaps its outline by at
/// least this much. A touch may therefore sit this far off a button's centre,
/// toward a nearest neighbour, and still sound that button alone.
pub const WHOBAWI_MIN_OVERLAP_RATIO: f64 = 0.20;

/// Centre distance between nearest (diagonal) neighbours: the distance at
/// which a fingertip-wide disk centred on one button exactly touches the
/// neighbour's outline.
pub fn whobawi_neighbor_distance(finger_width: f64) -> Option<f64> {
    let contour = whobawi_contour(finger_width)?;
    let norm = (0.25 + WHOBAWI_ROW_COLUMN_RATIO.powi(2)).sqrt();
    let toward = Vec2::new(0.5 / norm, WHOBAWI_ROW_COLUMN_RATIO / norm);
    let fingertip_radius = finger_width / 2.0;
    // The contour is convex and counter-clockwise about the neighbour's
    // centre, and the disk's centre lies `distance` behind it along `toward`.
    // An edge whose outward normal faces the disk keeps the two apart once
    // `distance * facing - support` reaches the fingertip radius; the nearest
    // such edge sets the touching distance.
    let mut distance = f64::INFINITY;
    for (index, a) in contour.iter().enumerate() {
        let b = contour[(index + 1) % contour.len()];
        let (ex, ey) = (b.x - a.x, b.y - a.y);
        let length = ex.hypot(ey);
        if length == 0.0 {
            continue;
        }
        let (nx, ny) = (ey / length, -ex / length);
        let facing = -(nx * toward.x + ny * toward.y);
        if facing > 0.0 {
            distance = distance.min((fingertip_radius + nx * a.x + ny * a.y) / facing);
        }
    }
    distance.is_finite().then_some(distance)
}

/// How far from the centre of a touch a button's outline may lie and still
/// sound: the fingertip radius less the minimum overlap.
pub fn whobawi_touch_reach(finger_width: f64) -> Option<f64> {
    if !finger_width.is_finite() || finger_width <= 0.0 {
        return None;
    }
    Some(finger_width * (0.5 - WHOBAWI_MIN_OVERLAP_RATIO))
}

pub fn whobawi_spacing(finger_width: f64) -> Option<Vec2> {
    if !finger_width.is_finite() || finger_width <= 0.0 {
        return None;
    }
    let column = whobawi_neighbor_distance(finger_width)?
        / (0.25 + WHOBAWI_ROW_COLUMN_RATIO.powi(2)).sqrt();
    Some(Vec2::new(column, column * WHOBAWI_ROW_COLUMN_RATIO))
}

pub fn whobawi_contour(finger_width: f64) -> Option<Vec<Vec2>> {
    if !finger_width.is_finite() || finger_width <= 0.0 {
        return None;
    }
    let radius = finger_width * WHOBAWI_CIRCLE_DIAMETER_RATIO / 2.0;
    let tip_radius = finger_width * WHOBAWI_TIP_RADIUS_RATIO;
    // The common tangents of the base circle and a tip circle have normals
    // whose angle from the horizontal has this sine.
    let sine = (radius - tip_radius) / (finger_width * WHOBAWI_TIP_CENTER_RATIO);
    let slope = sine / (1.0 - sine * sine).sqrt();
    dt_geometry::tangent_eye_contour(radius, slope, tip_radius, 32)
}

/// Build a Wicki-Hayden button-field with explicit geometry.
pub fn wicki_button_field(
    center_spacing: Vec2,
    row_offset: f64,
    button_shape: ButtonShape,
) -> ButtonFieldSpec {
    ButtonFieldSpec::new(
        WICKI_HAYDEN.layout(),
        center_spacing,
        row_offset,
        button_shape,
    )
}

/// The number of vertices in a button outline from [`whobawi_contour`].
const WHOBAWI_CONTOUR_VERTICES: usize = 132;

/// The most buttons [`whobawi_pane_layout`] lays out in one pane. A larger
/// pane is refused before any button is computed.
pub const WHOBAWI_MAX_PANE_BUTTONS: f64 = 4096.0;

/// The width and the height in pixels of a pane that `melo-api` lays out:
/// the least and the most (decision 1a of 2026-11-20).
pub const WHOBAWI_PANE_SIZE_PX: (f64, f64) = (1.0, 16384.0);

/// The pixels per millimetre of a pane that `melo-api` lays out: the least
/// and the most (decision 1a of 2026-11-20).
pub const WHOBAWI_PX_PER_MM: (f64, f64) = (0.5, 40.0);

/// The most bytes of a pane layout's text that `melo-api` reads to answer a
/// touch (decision 1a of 2026-11-20).
pub const WHOBAWI_PANE_LAYOUT_MAX_BYTES: usize = 8 * 1024 * 1024;

/// The widest extent of a staff guide in cents, upper bound less lower bound
/// (decision 1a of 2026-11-20).
pub const WHOBAWI_STAFF_GUIDE_MAX_SPAN_CENTS: f64 = 24000.0;

/// The largest magnitude in cents of either bound of a staff guide's extent
/// (decision 1a of 2026-11-20).
pub const WHOBAWI_STAFF_GUIDE_MAX_BOUND_CENTS: f64 = 1e8;

/// Why [`whobawi_pane_layout`] cannot lay a pane out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WhobawiPaneError {
    /// The fingertip width in pixels gives no button spacing.
    FingerWidth { finger_width_px: f64 },
    /// The pane would hold about `buttons` buttons, more than `max`
    /// (`WHOBAWI_MAX_PANE_BUTTONS`, 4096).
    TooManyCells { buttons: f64, max: f64 },
    /// The fingertip width in pixels gives no button outline.
    Contour { finger_width_px: f64 },
}

impl std::fmt::Display for WhobawiPaneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FingerWidth { .. } => f.write_str("Invalid finger width"),
            Self::TooManyCells { max, .. } => write!(f, "Instrument pane exceeds {max} cells"),
            Self::Contour { .. } => f.write_str("Invalid contour"),
        }
    }
}

impl std::error::Error for WhobawiPaneError {}

/// One button of a pane: its tiling cell and its outline, in pane pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct WhobawiPaneCell {
    pub cell: HexCellGeometry,
    pub button_vertices: Vec<Vec2>,
}

/// A laid-out pane of buttons.
#[derive(Debug, Clone, PartialEq)]
pub struct WhobawiPane {
    pub finger_width_px: f64,
    pub active_diameter_px: f64,
    pub cells: Vec<WhobawiPaneCell>,
}

/// Lay the button-field out on a rectangle `width` by `height` pixels with the
/// note at `anchor` at the rectangle's centre. The rectangle is a virtual
/// screen: it may be larger or smaller than any real screen, and the pane
/// holds every button whose centre lies in it, for note classes
/// `n_gen_min..=n_gen_max`. A button at the edge keeps its whole outline.
/// `mirrored` reflects the field left to right.
#[allow(clippy::too_many_arguments)]
pub fn whobawi_pane_layout(
    width: f64,
    height: f64,
    px_per_mm: f64,
    finger_width_mm: f64,
    mirrored: bool,
    anchor: LatticePoint,
    n_gen_min: i32,
    n_gen_max: i32,
) -> Result<WhobawiPane, WhobawiPaneError> {
    let fw = px_per_mm * finger_width_mm;
    let spacing = whobawi_spacing(fw).ok_or(WhobawiPaneError::FingerWidth { finger_width_px: fw })?;
    let buttons = width / spacing.x * height / spacing.y;
    if buttons > WHOBAWI_MAX_PANE_BUTTONS {
        return Err(WhobawiPaneError::TooManyCells { buttons, max: WHOBAWI_MAX_PANE_BUTTONS });
    }
    let contour = whobawi_contour(fw).ok_or(WhobawiPaneError::Contour { finger_width_px: fw })?;
    // A button belongs to the pane when its centre is on the pane, which puts
    // at least half of its width and half of its height on the screen. Its
    // whole outline is still returned and still hit-tested, so a fingertip on
    // the visible part plays it.
    let margin = Vec2::ZERO;
    let field = wicki_button_field(
        spacing,
        spacing.x / 2.0,
        ButtonShape::new(
            ButtonShapeKind::Whobawi,
            Vec2::new(
                WHOBAWI_CIRCLE_DIAMETER_RATIO * fw,
                WHOBAWI_CIRCLE_DIAMETER_RATIO * fw,
            ),
        ),
    );
    let layout = field.pane_layout_with_center_margin(
        HexFieldPaneRequest {
            pane_size: Vec2::new(width, height),
            anchor_lattice: anchor,
            anchor_position: Vec2::new(width / 2.0, height / 2.0),
            n_gen_min,
            n_gen_max,
        },
        margin,
    );
    let mirror = |point: Vec2| Vec2 {
        x: if mirrored { width - point.x } else { point.x },
        y: point.y,
    };
    let cells = layout
        .cells
        .into_iter()
        .map(|geometry| {
            let button_vertices = contour
                .iter()
                .map(|point| mirror(geometry.center.translate(*point)))
                .collect();
            let mut cell = geometry;
            cell.center = mirror(geometry.center);
            cell.vertices = geometry.vertices.map(mirror);
            let min_x = cell
                .vertices
                .iter()
                .map(|p| p.x)
                .fold(f64::INFINITY, f64::min);
            let max_x = cell
                .vertices
                .iter()
                .map(|p| p.x)
                .fold(f64::NEG_INFINITY, f64::max);
            cell.bounds.min.x = min_x;
            cell.bounds.max.x = max_x;
            WhobawiPaneCell {
                cell,
                button_vertices,
            }
        })
        .collect();
    Ok(WhobawiPane {
        finger_width_px: fw,
        active_diameter_px: WHOBAWI_CIRCLE_DIAMETER_RATIO * fw,
        cells,
    })
}

/// The view anchors, among `candidates`, at which [`whobawi_pane_layout`]
/// gives every note of `notes` a button: the notes all have their button's
/// centre on the pane when the anchor is at the pane's centre. The pane
/// arguments and the note classes `n_gen_min..=n_gen_max` are those of
/// [`whobawi_pane_layout`], and a pane it refuses is refused the same way.
///
/// The anchors come in order of note class (`nGen`) and then octave (`nPer`),
/// each once; the order states no preference among them (`KERN-002`). No
/// notes gives every candidate. A note outside `n_gen_min..=n_gen_max` has a
/// button on no pane, so it gives no anchor.
///
/// The pane is laid out once. Which buttons a pane holds depends on a
/// button's lattice offset from the anchor and on the note-class range, and
/// on nothing else about the anchor, so the offsets one pane holds answer
/// for every candidate.
#[allow(clippy::too_many_arguments)]
pub fn whobawi_pane_view_anchors_for_notes(
    width: f64,
    height: f64,
    px_per_mm: f64,
    finger_width_mm: f64,
    mirrored: bool,
    n_gen_min: i32,
    n_gen_max: i32,
    notes: &[LatticePoint],
    candidates: &[LatticePoint],
) -> Result<Vec<LatticePoint>, WhobawiPaneError> {
    let origin = LatticePoint::new(0, 0);
    let pane = whobawi_pane_layout(
        width,
        height,
        px_per_mm,
        finger_width_mm,
        mirrored,
        origin,
        i32::MIN,
        i32::MAX,
    )?;
    let held: std::collections::BTreeSet<(i64, i64)> = pane
        .cells
        .iter()
        .map(|cell| (i64::from(cell.cell.lattice_point.nPer), i64::from(cell.cell.lattice_point.nGen)))
        .collect();
    let mut anchors: Vec<LatticePoint> = if notes
        .iter()
        .all(|note| (n_gen_min..=n_gen_max).contains(&note.nGen))
    {
        candidates
            .iter()
            .filter(|anchor| {
                notes.iter().all(|note| {
                    held.contains(&(
                        i64::from(note.nPer) - i64::from(anchor.nPer),
                        i64::from(note.nGen) - i64::from(anchor.nGen),
                    ))
                })
            })
            .copied()
            .collect()
    } else {
        Vec::new()
    };
    anchors.sort_by_key(|anchor| (anchor.nGen, anchor.nPer));
    anchors.dedup();
    Ok(anchors)
}

/// One button offered to [`whobawi_touch_hits`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WhobawiTouchCell<'a> {
    pub lattice_point: LatticePoint,
    pub center: Vec2,
    pub button_vertices: &'a [Vec2],
}

/// One button a fingertip reaches: its place in the offered buttons and the
/// distance from the centre of the touch to the button's centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WhobawiTouchHit {
    pub index: usize,
    pub distance: f64,
}

/// Why [`whobawi_touch_hits`] cannot answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WhobawiTouchError {
    /// The fingertip width in pixels gives no reach.
    FingerWidth { finger_width_px: f64 },
    /// The outline of the button at `index` among the offered cells is not
    /// the canonical outline.
    Contour { index: usize },
}

impl std::fmt::Display for WhobawiTouchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FingerWidth { .. } => f.write_str("Invalid finger width"),
            Self::Contour { .. } => f.write_str("Invalid canonical eye contour"),
        }
    }
}

impl std::error::Error for WhobawiTouchError {}

/// The buttons a fingertip sounds when the centre of its touch is at `touch`.
/// The fingertip is a disk one calibrated fingertip width across. A button
/// sounds when that disk overlaps the button's outline by at least
/// [`WHOBAWI_MIN_OVERLAP_RATIO`] of the fingertip width, so a touch that is
/// off-centre by less than that still sounds one note, and a touch between
/// buttons sounds each button it reaches that far into. Nearest first; ties
/// by note class, then by period.
pub fn whobawi_touch_hits(
    finger_width_px: f64,
    touch: Vec2,
    cells: &[WhobawiTouchCell<'_>],
) -> Result<Vec<WhobawiTouchHit>, WhobawiTouchError> {
    whobawi_touch_hits_from(finger_width_px, touch, cells.len(), |index| cells[index])
}

/// The same hit test with cells borrowed from caller-owned storage by index.
pub fn whobawi_touch_hits_from<'a>(
    finger_width_px: f64,
    touch: Vec2,
    cell_count: usize,
    cell_at: impl Fn(usize) -> WhobawiTouchCell<'a>,
) -> Result<Vec<WhobawiTouchHit>, WhobawiTouchError> {
    let radius = whobawi_touch_reach(finger_width_px)
        .ok_or(WhobawiTouchError::FingerWidth { finger_width_px })?;
    let mut hits = Vec::new();
    for index in 0..cell_count {
        let cell = cell_at(index);
        if cell.button_vertices.len() != WHOBAWI_CONTOUR_VERTICES {
            return Err(WhobawiTouchError::Contour { index });
        }
        if dt_geometry::disk_overlaps_polygon(touch, radius, cell.button_vertices) {
            hits.push((touch.distance_sq(cell.center), index));
        }
    }
    hits.sort_by(|a, b| {
        a.0.total_cmp(&b.0).then_with(|| {
            let a = cell_at(a.1).lattice_point;
            let b = cell_at(b.1).lattice_point;
            (a.nGen, a.nPer).cmp(&(b.nGen, b.nPer))
        })
    });
    Ok(hits
        .into_iter()
        .map(|(distance, index)| WhobawiTouchHit {
            index,
            distance: distance.sqrt(),
        })
        .collect())
}

/// Why [`whobawi_staff_guide`] cannot answer. `Caller` carries an error from
/// one of the caller's two functions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhobawiStaffGuideError<E> {
    Spacing,
    Contour,
    DegenerateBasis,
    Period,
    Caller(E),
}

impl<E: std::fmt::Display> std::fmt::Display for WhobawiStaffGuideError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Spacing => f.write_str("Invalid guide spacing"),
            Self::Contour => f.write_str("Invalid guide contour"),
            Self::DegenerateBasis => f.write_str("Degenerate guide basis"),
            Self::Period => f.write_str("Invalid guide period"),
            Self::Caller(error) => error.fmt(f),
        }
    }
}

impl<E: std::fmt::Debug + std::fmt::Display> std::error::Error for WhobawiStaffGuideError<E> {}

/// One button of a staff guide: its note, and its centre and outline at staff
/// heights.
#[derive(Debug, Clone, PartialEq)]
pub struct WhobawiStaffGuideCell {
    pub n_per: i32,
    pub n_gen: i32,
    pub center: Vec2,
    pub button_vertices: Vec<Vec2>,
}

/// The map a staff guide applies to the button-field, and the staff height of
/// one period.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WhobawiStaffGuide {
    pub affine: Affine2,
    pub period_cents: f64,
}

/// Non-interactive staff guide. `cents(nPer, nGen)` is a note's staff height.
/// The canonical physical contour is transformed through the same affine map
/// as its centre, which sends each button's height to its note's staff
/// height. `cell` receives, note class by note class, every button whose
/// staff height lies in `lower_cents..=upper_cents`. All note classes in
/// `n_gen_min..=n_gen_max` remain distinct, including coincidences.
pub fn whobawi_staff_guide<E>(
    lower_cents: f64,
    upper_cents: f64,
    n_gen_min: i32,
    n_gen_max: i32,
    mut cents: impl FnMut(i32, i32) -> Result<f64, E>,
    mut cell: impl FnMut(WhobawiStaffGuideCell) -> Result<(), E>,
) -> Result<WhobawiStaffGuide, WhobawiStaffGuideError<E>> {
    use WhobawiStaffGuideError::Caller;
    let spacing = whobawi_spacing(100.).ok_or(WhobawiStaffGuideError::Spacing)?;
    let contour = whobawi_contour(100.).ok_or(WhobawiStaffGuideError::Contour)?;
    let field = wicki_button_field(
        spacing,
        spacing.x / 2.,
        ButtonShape::new(ButtonShapeKind::Whobawi, spacing),
    );
    let physical = |p, g| {
        field.center_for_position(
            ButtonFieldProjection::Layout,
            field.note_layout.position_for_lattice_point(LatticePoint::new(p, g)),
        )
    };
    let source = [physical(0, 0), physical(1, 0), physical(0, 1)];
    let destination = [
        Vec2::new(source[0].x, cents(0, 0).map_err(Caller)?),
        Vec2::new(source[1].x, cents(1, 0).map_err(Caller)?),
        Vec2::new(source[2].x, cents(0, 1).map_err(Caller)?),
    ];
    let affine = Affine2::between_frames(source, destination)
        .ok_or(WhobawiStaffGuideError::DegenerateBasis)?;
    let period = cents(1, 0).map_err(Caller)? - cents(0, 0).map_err(Caller)?;
    if period <= 0. {
        return Err(WhobawiStaffGuideError::Period);
    }
    for g in n_gen_min..=n_gen_max {
        let base = cents(0, g).map_err(Caller)?;
        let first = ((lower_cents - base) / period).ceil() as i32;
        let last = ((upper_cents - base) / period).floor() as i32;
        for p in first..=last {
            let origin = physical(p, g);
            let center = affine.apply(origin);
            let button_vertices = contour
                .iter()
                .map(|point| affine.apply(origin.translate(*point)))
                .collect();
            cell(WhobawiStaffGuideCell {
                n_per: p,
                n_gen: g,
                center,
                button_vertices,
            })
            .map_err(Caller)?;
        }
    }
    Ok(WhobawiStaffGuide {
        affine,
        period_cents: period,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dt_geometry::{
        HexFieldRange, LatticeVec, NoteLayoutPosition,
    };

    /// The historical prototype phone geometry these tests were written
    /// against (13.5 x 8.7 mm cells, 8.1 mm hexes at 160 dpi). Test fixture
    /// only: the live instrument layout takes its spacing from
    /// `whobawi_spacing` at the player's fingertip width.
    fn phone_spec() -> ButtonFieldSpec {
        let px_per_mm = 160.0 / 25.4;
        wicki_button_field(
            Vec2::new(13.5 * px_per_mm, 8.7 * px_per_mm),
            13.5 * px_per_mm / 2.0,
            ButtonShape::new(
                ButtonShapeKind::Hexagon,
                Vec2::new(8.1 * px_per_mm, 8.1 * px_per_mm),
            ),
        )
    }

    const CELL_W: f64 = 100.0;
    const CELL_H: f64 = 86.60254037844386;

    fn pt(v: LatticeVec) -> LatticePoint {
        LatticePoint::new(v.nPer, v.nGen)
    }

    fn regular_spec() -> ButtonFieldSpec {
        wicki_button_field(
            Vec2::new(CELL_W, CELL_H),
            CELL_W / 2.0,
            ButtonShape::new(ButtonShapeKind::Hexagon, Vec2::new(CELL_W, CELL_H)),
        )
    }

    fn prototype_pane_request(width: f64, height: f64) -> HexFieldPaneRequest {
        HexFieldPaneRequest {
            pane_size: Vec2::new(width, height),
            anchor_lattice: LatticePoint::new(0, 0),
            anchor_position: Vec2::new(width * 0.5, height * 0.52),
            n_gen_min: -10,
            n_gen_max: 10,
        }
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1.0e-9,
            "actual {actual}, expected {expected}"
        );
    }

    #[test]
    fn wicki_hayden_layout_preserves_melo_sim_home_anchors() {
        let layout = WICKI_HAYDEN;
        assert_eq!(
            layout.lattice_point_for_position(NoteLayoutPosition::new(1, 4)),
            LatticePoint::new(0, -1)
        );
        assert_eq!(
            layout.lattice_point_for_position(NoteLayoutPosition::new(2, 5)),
            LatticePoint::new(0, 0)
        );
        assert_eq!(
            layout.lattice_point_for_position(NoteLayoutPosition::new(3, 5)),
            LatticePoint::new(0, 1)
        );
        assert_eq!(
            layout.lattice_point_for_position(NoteLayoutPosition::new(4, 6)),
            LatticePoint::new(0, 2)
        );
    }

    #[test]
    fn wicki_neighbors_match_syntonic_interval_steps() {
        // The product layer is allowed syntonic vocabulary: confirm the Wicki
        // field places the melo-octave interval steps where the names say.
        let layout = WICKI_HAYDEN;
        let home = layout.position_for_lattice_point(LatticePoint::new(0, 0));
        // P8 (the period) sits two rows up at the same column.
        let p8_pos = layout.position_for_lattice_point(pt(P8));
        assert_eq!(p8_pos.row - home.row, 2);
        assert_eq!(p8_pos.column, home.column);
        // M5 sits one row up at the same column (up-right once the row
        // stagger is projected); M2 sits one column along the same row.
        let m5_pos = layout.position_for_lattice_point(pt(M5));
        assert_eq!(m5_pos.row - home.row, 1);
        assert_eq!(m5_pos.column, home.column);
        let m2_pos = layout.position_for_lattice_point(pt(M2));
        assert_eq!(m2_pos.row, home.row);
        assert_eq!(m2_pos.column - home.column, 1);
        // Each interval step round-trips through the layout.
        for v in [P8, M5, M2] {
            let point = pt(v);
            assert_eq!(
                layout.lattice_point_for_position(layout.position_for_lattice_point(point)),
                point
            );
        }
    }

    #[test]
    fn regular_pitch_basis_matches_melo_sequencer_invariants() {
        let spec = regular_spec();
        for beta in [700.0, 696.58, 685.71] {
            let projection = ButtonFieldProjection::RegularPitch {
                period_cents: 1200.0,
                generator_cents: beta,
            };
            let origin = LatticePoint::new(0, 0);
            let p8 = pt(P8);
            let m5 = pt(M5);
            let m2 = pt(M2);

            let origin_center = spec
                .center_for_position(projection, WICKI_HAYDEN.position_for_lattice_point(origin));
            let p8_delta = spec
                .center_for_position(projection, WICKI_HAYDEN.position_for_lattice_point(p8))
                .relative_to(origin_center);
            let m5_delta = spec
                .center_for_position(projection, WICKI_HAYDEN.position_for_lattice_point(m5))
                .relative_to(origin_center);
            let m2_delta = spec
                .center_for_position(projection, WICKI_HAYDEN.position_for_lattice_point(m2))
                .relative_to(origin_center);

            assert_close(p8_delta.x, 0.0);
            assert_close(p8_delta.y, -2.0 * CELL_H);
            assert_close(m5_delta.x, CELL_W / 2.0);
            assert_close(m5_delta.y, -beta * CELL_H / 600.0);
            assert_close(m2_delta.x, CELL_W);
            assert_close(m2_delta.y, -(2.0 * beta - 1200.0) * CELL_H / 600.0);
        }
    }

    #[test]
    fn hit_testing_round_trips_cell_centers_in_both_modes() {
        let spec = regular_spec();
        let range = HexFieldRange::new(1, 4, 0, 10);
        let position = NoteLayoutPosition::new(2, 5);
        for projection in [
            ButtonFieldProjection::Layout,
            ButtonFieldProjection::RegularPitch {
                period_cents: 1200.0,
                generator_cents: 696.58,
            },
        ] {
            let cell = spec.cell_geometry(projection, position);
            let hit = spec
                .hit_test(projection, range, cell.center)
                .expect("center should hit");
            assert_eq!(hit.lattice_point, LatticePoint::new(0, 0));
        }
    }

    #[test]
    fn outside_hits_return_none_and_boundary_ties_are_deterministic() {
        let spec = regular_spec();
        let range = HexFieldRange::new(2, 2, 5, 6);
        let left = spec.cell_geometry(ButtonFieldProjection::Layout, NoteLayoutPosition::new(2, 5));
        let right =
            spec.cell_geometry(ButtonFieldProjection::Layout, NoteLayoutPosition::new(2, 6));
        let boundary = Vec2::new((left.center.x + right.center.x) / 2.0, left.center.y);
        let hit = spec
            .hit_test(ButtonFieldProjection::Layout, range, boundary)
            .expect("shared edge should hit deterministically");
        assert_eq!(hit.lattice_point, LatticePoint::new(0, 0));
        assert!(spec
            .hit_test(
                ButtonFieldProjection::Layout,
                range,
                Vec2::new(-10_000.0, -10_000.0)
            )
            .is_none());
    }

    #[test]
    fn complete_pane_layout_centers_re0() {
        let layout = phone_spec().complete_pane_layout(prototype_pane_request(800.0, 360.0));
        let re0 = layout
            .cells
            .iter()
            .find(|cell| cell.lattice_point == LatticePoint::new(0, 0))
            .expect("Re0 is present");
        assert_close(re0.center.x, 400.0);
        assert_close(re0.center.y, 187.2);
    }

    #[test]
    fn complete_pane_layout_matches_throwaway_regression_counts() {
        let spec = phone_spec();
        let cases = [
            (800.0, 360.0, 43),
            (844.0, 390.0, 43),
            (915.0, 412.0, 57),
            (1024.0, 768.0, 126),
            (1280.0, 800.0, 137),
            (1194.0, 834.0, 147),
            (360.0, 800.0, 45),
            (390.0, 844.0, 49),
            (412.0, 915.0, 53),
            (768.0, 1024.0, 145),
            (800.0, 1280.0, 187),
            (834.0, 1194.0, 170),
        ];
        for (width, height, expected) in cases {
            let layout = spec.complete_pane_layout(prototype_pane_request(width, height));
            assert_eq!(layout.cells.len(), expected, "{width} x {height}");
        }
    }

    /// Unit vector from a button to its upper-right (nearest) neighbour.
    fn toward_neighbor() -> Vec2 {
        let norm = (0.25 + WHOBAWI_ROW_COLUMN_RATIO.powi(2)).sqrt();
        Vec2::new(0.5 / norm, WHOBAWI_ROW_COLUMN_RATIO / norm)
    }

    #[test]
    fn contour_is_the_canonical_button_outline() {
        // Points of the path in `Assets/JiMS Button - Canonical.svg`, drawn at
        // a fingertip width of 1000 units: the two ends of one tangent flat.
        let contour = whobawi_contour(1000.0).unwrap();
        assert_eq!(contour.len(), 132);
        assert_eq!(contour.len(), WHOBAWI_CONTOUR_VERTICES);
        for (x, y) in [(181.4466, 226.2236), (54.3214, 328.1867)] {
            for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                let nearest = contour
                    .iter()
                    .map(|p| (p.x - sx * x).hypot(p.y - sy * y))
                    .fold(f64::INFINITY, f64::min);
                assert!(nearest < 1e-3, "({x}, {y}) is {nearest} from the contour");
            }
        }
        let max_x = contour.iter().map(|p| p.x).fold(0.0, f64::max);
        let max_y = contour.iter().map(|p| p.y).fold(0.0, f64::max);
        assert!((max_x - 290.0).abs() < 1e-9);
        assert!((max_y - (260.46 + 86.82)).abs() < 1e-9);
    }

    #[test]
    fn centered_fingertip_exactly_touches_its_nearest_neighbors() {
        let distance = whobawi_neighbor_distance(1.0).unwrap();
        let sine = (WHOBAWI_CIRCLE_DIAMETER_RATIO / 2.0 - WHOBAWI_TIP_RADIUS_RATIO)
            / WHOBAWI_TIP_CENTER_RATIO;
        let off_axis = (2.0 * WHOBAWI_ROW_COLUMN_RATIO).atan() - sine.asin();
        let expected = (0.5 + WHOBAWI_CIRCLE_DIAMETER_RATIO / 2.0) / off_axis.cos();
        assert!((distance - expected).abs() < 1e-12, "{distance} vs {expected}");
        assert!((distance - 0.79011).abs() < 1e-5);

        let toward = toward_neighbor();
        let neighbor_at = |d: f64| -> Vec<Vec2> {
            whobawi_contour(1.0)
                .unwrap()
                .into_iter()
                .map(|p| p.translate(Vec2::new(d * toward.x, d * toward.y)))
                .collect()
        };
        assert!(!dt_geometry::disk_overlaps_polygon(Vec2::ZERO, 0.5, &neighbor_at(distance)));
        assert!(dt_geometry::disk_overlaps_polygon(
            Vec2::ZERO,
            0.5,
            &neighbor_at(distance - 1e-6)
        ));

        let spacing = whobawi_spacing(1.0).unwrap();
        assert!((spacing.y / spacing.x - WHOBAWI_ROW_COLUMN_RATIO).abs() < 1e-12);
        assert!(((spacing.x / 2.0).hypot(spacing.y) - distance).abs() < 1e-12);
    }

    #[test]
    fn touch_reach_leaves_the_minimum_overlap_inside_the_fingertip() {
        assert_eq!(WHOBAWI_MIN_OVERLAP_RATIO, 0.20);
        assert!((whobawi_touch_reach(18.0).unwrap() - 18.0 * 0.30).abs() < 1e-12);
        assert!(whobawi_touch_reach(0.0).is_none());
        assert!(whobawi_touch_reach(f64::NAN).is_none());
    }

    #[test]
    fn a_pane_holds_its_anchor_at_the_centre_and_mirrors_left_to_right() {
        let anchor = LatticePoint::new(0, 0);
        let plain = whobawi_pane_layout(680.0, 400.0, 6.0, 18.0, false, anchor, -17, 17).unwrap();
        let mirrored = whobawi_pane_layout(680.0, 400.0, 6.0, 18.0, true, anchor, -17, 17).unwrap();
        assert_eq!(plain.finger_width_px, 108.0);
        assert_eq!(plain.active_diameter_px, WHOBAWI_CIRCLE_DIAMETER_RATIO * 108.0);
        assert_eq!(plain.cells.len(), mirrored.cells.len());
        let home = plain.cells.iter().find(|cell| cell.cell.lattice_point == anchor).unwrap();
        assert!((home.cell.center.x - 340.0).abs() < 1e-9 && (home.cell.center.y - 200.0).abs() < 1e-9);
        for (a, b) in plain.cells.iter().zip(&mirrored.cells) {
            assert_eq!(a.cell.lattice_point, b.cell.lattice_point);
            assert_eq!(b.cell.center.x, 680.0 - a.cell.center.x);
            assert_eq!(b.cell.center.y, a.cell.center.y);
            assert_eq!(a.button_vertices.len(), WHOBAWI_CONTOUR_VERTICES);
            assert!(b.cell.bounds.min.x <= b.cell.center.x && b.cell.center.x <= b.cell.bounds.max.x);
        }
        assert_eq!(
            whobawi_pane_layout(16384.0, 16384.0, 0.5, 8.0, false, anchor, -17, 17),
            Err(WhobawiPaneError::TooManyCells { buttons: 16384.0 / whobawi_spacing(4.0).unwrap().x * 16384.0 / whobawi_spacing(4.0).unwrap().y, max: 4096.0 })
        );
        assert_eq!(
            whobawi_pane_layout(680.0, 400.0, 6.0, 0.0, false, anchor, -17, 17),
            Err(WhobawiPaneError::FingerWidth { finger_width_px: 0.0 })
        );
        assert_eq!(WhobawiPaneError::TooManyCells { buttons: 5000.0, max: 4096.0 }.to_string(), "Instrument pane exceeds 4096 cells");
        assert_eq!(WhobawiPaneError::FingerWidth { finger_width_px: 0.0 }.to_string(), "Invalid finger width");
        assert_eq!(WhobawiPaneError::Contour { finger_width_px: 0.0 }.to_string(), "Invalid contour");
    }

    #[test]
    fn a_touch_at_a_buttons_centre_sounds_that_button_first() {
        let anchor = LatticePoint::new(0, 0);
        let pane = whobawi_pane_layout(680.0, 400.0, 6.0, 18.0, false, anchor, -17, 17).unwrap();
        let offered: Vec<_> = pane
            .cells
            .iter()
            .map(|cell| WhobawiTouchCell {
                lattice_point: cell.cell.lattice_point,
                center: cell.cell.center,
                button_vertices: &cell.button_vertices,
            })
            .collect();
        let hits = whobawi_touch_hits(pane.finger_width_px, Vec2::new(340.0, 200.0), &offered).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(offered[hits[0].index].lattice_point, anchor);
        assert!(hits[0].distance < 1e-9);
        assert_eq!(
            whobawi_touch_hits(0.0, Vec2::ZERO, &offered),
            Err(WhobawiTouchError::FingerWidth { finger_width_px: 0.0 })
        );
        assert_eq!(WhobawiTouchError::FingerWidth { finger_width_px: 0.0 }.to_string(), "Invalid finger width");
        assert_eq!(WhobawiTouchError::Contour { index: 0 }.to_string(), "Invalid canonical eye contour");
        let short = [WhobawiTouchCell {
            button_vertices: &pane.cells[0].button_vertices[..3],
            ..offered[0]
        }];
        assert_eq!(
            whobawi_touch_hits(pane.finger_width_px, Vec2::ZERO, &short),
            Err(WhobawiTouchError::Contour { index: 0 })
        );
    }

    #[test]
    fn a_staff_guide_puts_each_button_at_its_notes_staff_height() {
        let height = |p: i32, g: i32| f64::from(p) * 1200.0 + f64::from(g) * 696.578;
        let mut cells = Vec::new();
        let guide = whobawi_staff_guide(
            0.0,
            2400.0,
            -17,
            17,
            |p, g| Ok::<f64, ()>(height(p, g)),
            |cell| {
                cells.push(cell);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(guide.period_cents, 1200.0);
        assert!(cells.iter().any(|cell| (cell.n_per, cell.n_gen) == (0, 0)));
        for cell in &cells {
            let cents = height(cell.n_per, cell.n_gen);
            assert!((0.0..=2400.0).contains(&cents));
            assert!((cell.center.y - cents).abs() < 1e-8);
            assert_eq!(cell.button_vertices.len(), WHOBAWI_CONTOUR_VERTICES);
        }
        assert_eq!(
            whobawi_staff_guide(0.0, 1.0, -17, 17, |_, _| Ok::<f64, ()>(0.0), |_| Ok(())),
            Err(WhobawiStaffGuideError::Period)
        );
        assert_eq!(
            whobawi_staff_guide(0.0, 1.0, -17, 17, |_, _| Err("no height"), |_| Ok(())),
            Err(WhobawiStaffGuideError::Caller("no height"))
        );
        assert_eq!(WhobawiStaffGuideError::<&str>::Spacing.to_string(), "Invalid guide spacing");
        assert_eq!(WhobawiStaffGuideError::<&str>::Contour.to_string(), "Invalid guide contour");
        assert_eq!(WhobawiStaffGuideError::<&str>::DegenerateBasis.to_string(), "Degenerate guide basis");
        assert_eq!(WhobawiStaffGuideError::<&str>::Period.to_string(), "Invalid guide period");
        assert_eq!(WhobawiStaffGuideError::Caller("no height").to_string(), "no height");
    }

    /// The panes the view-anchor tests ask about: width, height, pixels per
    /// millimetre, fingertip width in millimetres, mirrored.
    const ANCHOR_PANES: [(f64, f64, f64, f64, bool); 3] = [
        (548.5714285714286, 246.8571428571429, 96.0 / 25.4, 18.0, false),
        (300.0, 420.0, 3.0, 11.5, true),
        (1000.0, 700.0, 4.0, 18.0, true),
    ];

    fn anchor_candidates() -> Vec<LatticePoint> {
        (-17..=17)
            .flat_map(|n_gen| (-4..=4).map(move |n_per| LatticePoint::new(n_per, n_gen)))
            .collect()
    }

    #[test]
    fn view_anchors_for_notes_are_the_candidates_whose_pane_holds_every_note() {
        let note_sets: [&[(i32, i32)]; 9] = [
            &[],
            &[(0, 0)],
            &[(0, 0), (0, 1), (1, -1)],
            &[(-1, 1), (0, -2), (-1, 3), (0, 0), (-1, 5), (-2, 7), (-1, -3)],
            &[(0, 0), (3, 0)],
            &[(-4, 17), (-3, 16)],
            &[(3, -17), (3, -16)],
            &[(0, 5), (0, 6)],
            &[(0, 0), (0, 0)],
        ];
        let candidates = anchor_candidates();
        for (width, height, px_per_mm, finger, mirrored) in ANCHOR_PANES {
            for (n_gen_min, n_gen_max) in [(-17, 17), (-3, 5)] {
                // The notes each candidate's own pane holds, by note class and then period.
                let mut panes: Vec<(LatticePoint, Vec<LatticePoint>)> = candidates
                    .iter()
                    .map(|anchor| {
                        let pane = whobawi_pane_layout(
                            width, height, px_per_mm, finger, mirrored, *anchor, n_gen_min, n_gen_max,
                        )
                        .unwrap();
                        (*anchor, pane.cells.iter().map(|cell| cell.cell.lattice_point).collect())
                    })
                    .collect();
                panes.sort_by_key(|(anchor, _)| (anchor.nGen, anchor.nPer));
                for notes in note_sets {
                    let notes: Vec<LatticePoint> =
                        notes.iter().map(|(n_per, n_gen)| LatticePoint::new(*n_per, *n_gen)).collect();
                    let expected: Vec<LatticePoint> = panes
                        .iter()
                        .filter(|(_, held)| notes.iter().all(|note| held.contains(note)))
                        .map(|(anchor, _)| *anchor)
                        .collect();
                    assert_eq!(
                        whobawi_pane_view_anchors_for_notes(
                            width, height, px_per_mm, finger, mirrored, n_gen_min, n_gen_max, &notes, &candidates,
                        ),
                        Ok(expected),
                        "{width} {height} {n_gen_min}..={n_gen_max} {notes:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn view_anchors_come_by_note_class_then_octave_each_once() {
        let (width, height, px_per_mm, finger, mirrored) = ANCHOR_PANES[0];
        let given = [(1, 2), (0, 0), (-1, 2), (0, 0), (0, -3), (5, -3), (1, 2)].map(|(p, g)| LatticePoint::new(p, g));
        let every = whobawi_pane_view_anchors_for_notes(width, height, px_per_mm, finger, mirrored, -17, 17, &[], &given);
        assert_eq!(every, Ok([(0, -3), (5, -3), (0, 0), (-1, 2), (1, 2)].map(|(p, g)| LatticePoint::new(p, g)).to_vec()));
        // A note at the far end of `i32` is on no pane, and asking is safe.
        let far = [LatticePoint::new(i32::MAX, 17), LatticePoint::new(i32::MIN, -17)];
        assert_eq!(
            whobawi_pane_view_anchors_for_notes(width, height, px_per_mm, finger, mirrored, -17, 17, &far, &given),
            Ok(vec![])
        );
        // A note outside the note classes asked for has no button on any pane.
        let outside = [LatticePoint::new(0, 18)];
        assert_eq!(
            whobawi_pane_view_anchors_for_notes(width, height, px_per_mm, finger, mirrored, -17, 17, &outside, &given),
            Ok(vec![])
        );
    }

    #[test]
    fn view_anchors_refuse_a_pane_as_the_layout_does() {
        let origin = LatticePoint::new(0, 0);
        for (width, height, px_per_mm, finger) in
            [(1000.0, 700.0, 4.0, 0.0), (1000.0, 700.0, 4.0, f64::NAN), (16384.0, 16384.0, 0.5, 8.0)]
        {
            let by_layout = whobawi_pane_layout(width, height, px_per_mm, finger, false, origin, -17, 17).unwrap_err();
            assert_eq!(
                whobawi_pane_view_anchors_for_notes(width, height, px_per_mm, finger, false, -17, 17, &[], &[origin])
                    .map_err(|error| error.to_string()),
                Err(by_layout.to_string())
            );
        }
    }
}
