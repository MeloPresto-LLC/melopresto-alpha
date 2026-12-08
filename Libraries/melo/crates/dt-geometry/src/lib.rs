//! `dt-geometry` — renderer-neutral button-field geometry for rank-2 lattices.
//!
//! Generic geometry over `(nPer, nGen)` lattice coordinates: note-layout
//! positions, button-field projection, hex cell geometry, pane
//! layout, and hit-testing. A note-layout is supplied as a [`NoteLayout`]
//! value (a pair of lattice <-> position maps); concrete layout instances live
//! in `dt-layouts`. No tuning, pitch-naming, or pedagogy vocabulary.
//!
//! It must not draw pixels, own widgets, or call platform APIs. Platforms
//! consume this geometry and render it themselves.

pub use dt_lattice::{LatticePoint, LatticeVec};
mod affine;
pub use affine::Affine2;

/// A renderer-neutral 2D coordinate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Integer position in a note-layout. Layout-relative, not a pixel position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoteLayoutPosition {
    pub row: i32,
    pub column: i32,
}

impl NoteLayoutPosition {
    pub const fn new(row: i32, column: i32) -> Self {
        Self { row, column }
    }
}

/// A note-layout as a pair of pure lattice <-> position maps. This is the
/// generic value type a button-field projects through; concrete layout
/// instances supply the two maps from `dt-layouts`. The geometry layer never
/// needs to know which layout it is.
///
/// A note-layout is not a touch surface: it knows nothing of button size,
/// pixels, hit testing, finger width, or shear.
#[derive(Clone, Copy)]
pub struct NoteLayout {
    lattice_for: fn(NoteLayoutPosition) -> LatticePoint,
    position_for: fn(LatticePoint) -> NoteLayoutPosition,
}

impl NoteLayout {
    pub const fn new(
        lattice_for: fn(NoteLayoutPosition) -> LatticePoint,
        position_for: fn(LatticePoint) -> NoteLayoutPosition,
    ) -> Self {
        Self {
            lattice_for,
            position_for,
        }
    }

    pub fn lattice_point_for_position(self, position: NoteLayoutPosition) -> LatticePoint {
        (self.lattice_for)(position)
    }

    pub fn position_for_lattice_point(self, point: LatticePoint) -> NoteLayoutPosition {
        (self.position_for)(point)
    }
}

impl core::fmt::Debug for NoteLayout {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NoteLayout").finish_non_exhaustive()
    }
}

impl PartialEq for NoteLayout {
    fn eq(&self, other: &Self) -> bool {
        core::ptr::fn_addr_eq(self.lattice_for, other.lattice_for)
            && core::ptr::fn_addr_eq(self.position_for, other.position_for)
    }
}

/// A concrete button-field built from a note-layout.
///
/// A button-field maps the abstract layout to physical or rendered geometry:
/// button-center spacing, row offset, button shape and size, mirroring, and
/// later hit-testing. It still does not draw anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonFieldSpec {
    pub note_layout: NoteLayout,
    pub center_spacing: Vec2,
    pub row_offset: f64,
    pub button_shape: ButtonShape,
}

impl ButtonFieldSpec {
    pub const fn new(
        note_layout: NoteLayout,
        center_spacing: Vec2,
        row_offset: f64,
        button_shape: ButtonShape,
    ) -> Self {
        Self {
            note_layout,
            center_spacing,
            row_offset,
            button_shape,
        }
    }

    pub fn center_for_position(
        self,
        projection: ButtonFieldProjection,
        position: NoteLayoutPosition,
    ) -> Vec2 {
        match projection {
            ButtonFieldProjection::Layout => Vec2::new(
                position.column as f64 * self.center_spacing.x
                    + position.row.rem_euclid(2) as f64 * self.row_offset,
                -(position.row as f64) * self.center_spacing.y,
            ),
            ButtonFieldProjection::RegularPitch {
                period_cents,
                generator_cents,
            } => {
                let point = self.note_layout.lattice_point_for_position(position);
                self.regular_pitch_center_for_lattice_point(period_cents, generator_cents, point)
            }
        }
    }

    pub fn cell_geometry(
        self,
        projection: ButtonFieldProjection,
        position: NoteLayoutPosition,
    ) -> HexCellGeometry {
        let lattice_point = self.note_layout.lattice_point_for_position(position);
        let center = self.center_for_position(projection, position);
        let vertices = hex_vertices(center, self.button_shape.size);
        let bounds = HexFieldBounds::from_vertices(vertices);
        HexCellGeometry {
            lattice_point,
            layout_position: position,
            center,
            vertices,
            bounds,
        }
    }

    pub fn cells(
        self,
        projection: ButtonFieldProjection,
        range: HexFieldRange,
    ) -> Vec<HexCellGeometry> {
        let mut cells = Vec::new();
        for row in range.min_row..=range.max_row {
            for column in range.min_column..=range.max_column {
                cells.push(self.cell_geometry(projection, NoteLayoutPosition::new(row, column)));
            }
        }
        cells
    }

    /// Origin-rooted like [`Self::cells`]: position (0, 0) sits at the
    /// coordinate origin. A caller rendering through the anchored pane API
    /// ([`Self::complete_pane_layout`]) must hit-test in that layout's own
    /// cells, not here - composing the two coordinate models silently offsets
    /// every hit by the pane anchor.
    pub fn hit_test(
        self,
        projection: ButtonFieldProjection,
        range: HexFieldRange,
        point: Vec2,
    ) -> Option<HexHitResult> {
        let mut best: Option<HitCandidate> = None;
        for cell in self.cells(projection, range) {
            if !point_in_hex(point, cell.center, self.button_shape.size) {
                continue;
            }

            let distance_sq = point.distance_sq(cell.center);
            let tie_key = (
                cell.lattice_point.nGen,
                cell.lattice_point.nPer,
                cell.layout_position.row,
                cell.layout_position.column,
            );
            let hit = HexHitResult {
                lattice_point: cell.lattice_point,
                layout_position: cell.layout_position,
                center: cell.center,
                point,
            };

            match &best {
                None => best = Some((distance_sq, tie_key, hit)),
                Some((best_distance, best_key, _))
                    if distance_sq + HIT_EPSILON < *best_distance
                        || ((distance_sq - *best_distance).abs() <= HIT_EPSILON
                            && tie_key < *best_key) =>
                {
                    best = Some((distance_sq, tie_key, hit));
                }
                _ => {}
            }
        }
        best.map(|(_, _, hit)| hit)
    }

    /// Anchored: `request.anchor_lattice` is placed at `request.anchor_position`
    /// inside the pane, unlike the origin-rooted [`Self::cells`]/[`Self::hit_test`]
    /// pair. Render and hit-test within ONE of the two models.
    pub fn complete_pane_layout(self, request: HexFieldPaneRequest) -> HexFieldPaneLayout {
        self.pane_layout_matching(request, |_, vertices| {
            vertices_fit_pane(vertices, request.pane_size)
        })
    }

    pub fn pane_layout_with_center_margin(
        self,
        request: HexFieldPaneRequest,
        margin: Vec2,
    ) -> HexFieldPaneLayout {
        self.pane_layout_matching(request, |center, _| {
            center_fits_pane_margin(center, request.pane_size, margin)
        })
    }

    fn pane_layout_matching(
        self,
        request: HexFieldPaneRequest,
        mut keep_cell: impl FnMut(Vec2, [Vec2; 6]) -> bool,
    ) -> HexFieldPaneLayout {
        let vertices = wicki_voronoi_vertices(Vec2::ZERO, self.center_spacing);
        let vertex_radius_x = vertices
            .iter()
            .map(|vertex| vertex.x.abs())
            .fold(0.0_f64, f64::max);
        let vertex_radius_y = vertices
            .iter()
            .map(|vertex| vertex.y.abs())
            .fold(0.0_f64, f64::max);
        let min_n_gen = request.n_gen_min.max(
            request.anchor_lattice.nGen
                + ((-request.anchor_position.x - vertex_radius_x) * 2.0 / self.center_spacing.x)
                    .floor() as i32
                - 1,
        );
        let max_n_gen = request.n_gen_max.min(
            request.anchor_lattice.nGen
                + ((request.pane_size.x - request.anchor_position.x + vertex_radius_x) * 2.0
                    / self.center_spacing.x)
                    .ceil() as i32
                + 1,
        );
        let min_axis = (request.anchor_position.y - request.pane_size.y - vertex_radius_y)
            / self.center_spacing.y;
        let max_axis = (request.anchor_position.y + vertex_radius_y) / self.center_spacing.y;
        let mut cells = Vec::new();

        for n_gen in min_n_gen..=max_n_gen {
            let delta_n_gen = n_gen - request.anchor_lattice.nGen;
            let min_n_per = request.anchor_lattice.nPer
                + ((min_axis - delta_n_gen as f64) / 2.0).floor() as i32
                - 1;
            let max_n_per = request.anchor_lattice.nPer
                + ((max_axis - delta_n_gen as f64) / 2.0).ceil() as i32
                + 1;

            for n_per in min_n_per..=max_n_per {
                let lattice_point = LatticePoint::new(n_per, n_gen);
                let center = self.pane_center_for_lattice_point(
                    lattice_point,
                    request.anchor_lattice,
                    request.anchor_position,
                );
                let vertices = wicki_voronoi_vertices(center, self.center_spacing);
                if !keep_cell(center, vertices) {
                    continue;
                }
                let layout_position = self.note_layout.position_for_lattice_point(lattice_point);
                cells.push(HexCellGeometry {
                    lattice_point,
                    layout_position,
                    center,
                    vertices,
                    bounds: HexFieldBounds::from_vertices(vertices),
                });
            }
        }

        cells.sort_by_key(|cell| {
            (
                cell.layout_position.row,
                cell.layout_position.column,
                cell.lattice_point.nGen,
                cell.lattice_point.nPer,
            )
        });

        HexFieldPaneLayout {
            pane_size: request.pane_size,
            anchor_lattice: request.anchor_lattice,
            anchor_position: request.anchor_position,
            cells,
        }
    }

    fn regular_pitch_center_for_lattice_point(
        self,
        period_cents: f64,
        beta_cents: f64,
        point: LatticePoint,
    ) -> Vec2 {
        let cell_w = self.center_spacing.x;
        let cell_h = self.center_spacing.y;
        Vec2::new(
            point.nGen as f64 * cell_w / 2.0,
            -((point.nPer as f64 * period_cents + point.nGen as f64 * beta_cents) * 2.0 * cell_h
                / period_cents),
        )
    }

    fn pane_center_for_lattice_point(
        self,
        point: LatticePoint,
        anchor_lattice: LatticePoint,
        anchor_position: Vec2,
    ) -> Vec2 {
        let delta = point - anchor_lattice;
        anchor_position.translate(Vec2::new(
            delta.nGen as f64 * self.center_spacing.x / 2.0,
            -((2 * delta.nPer + delta.nGen) as f64) * self.center_spacing.y,
        ))
    }
}

/// Button shape and size on a button-field.
///
/// Shape size is independent of center spacing; buttons need not fill the
/// space between centers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonShape {
    pub kind: ButtonShapeKind,
    pub size: Vec2,
}

impl ButtonShape {
    pub const fn new(kind: ButtonShapeKind, size: Vec2) -> Self {
        Self { kind, size }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ButtonShapeKind {
    Whobawi,
    Hexagon,
    Circle,
}

/// A button-field display projection. Layout geometry preserves the physical
/// button arrangement: alternate rows offset by `row_offset` (odd rows
/// shifted, even rows aligned), so a period step - two rows up, same column -
/// sits directly above its origin. Regular-pitch geometry aligns vertical
/// position with the pitch generated by the period and generator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ButtonFieldProjection {
    Layout,
    RegularPitch {
        period_cents: f64,
        generator_cents: f64,
    },
}

/// Musical role of a lane in a Moment-of-Symmetry scale and its embedding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IsotoneLaneRole {
    Scale,
    Embedding,
}

/// Stable lane identity. Its vertical position is derived from the live tuning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IsotoneLaneIdentity {
    pub n_gen: i32,
    pub role: IsotoneLaneRole,
}

/// A lane identity reduced into one period at the current tuning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProjectedIsotoneLane {
    pub lattice_point: LatticePoint,
    pub role: IsotoneLaneRole,
}

/// One visible horizontal line. Multiple lane identities may coincide at a
/// degenerate tuning and separate again when the tuning moves away.
#[derive(Debug, Clone, PartialEq)]
pub struct IsotoneLine {
    pub normalized_ordinate: f64,
    pub lanes: Vec<ProjectedIsotoneLane>,
}

/// Why an isotone lane definition or its projection was refused, with the
/// values it judged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IsotoneLaneError {
    ZeroScaleStepCount { large_steps: u16, small_steps: u16 },
    NonCoprimeScaleStepCounts { large_steps: u16, small_steps: u16 },
    InvalidPeriod { period_cents: f64 },
    InvalidGenerator { generator_cents: f64 },
    InvalidCoincidenceEpsilon { coincidence_epsilon: f64 },
}

impl core::fmt::Display for IsotoneLaneError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::ZeroScaleStepCount { .. } => "the large and small step counts must both be greater than zero",
            Self::NonCoprimeScaleStepCounts { .. } => "the large and small step counts must have no common factor",
            Self::InvalidPeriod { .. } => "the period must be finite and greater than zero cents",
            Self::InvalidGenerator { .. } => "the generator must be a finite number of cents",
            Self::InvalidCoincidenceEpsilon { .. } => "the coincidence tolerance must be finite and not negative",
        })
    }
}

/// Finite generator-span definition used to derive tuning-responsive isotone
/// lines. This mirrors Hex's light MOS lanes and dark embedding lanes without
/// retaining any screen coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsotoneLaneDefinition {
    lanes: Vec<IsotoneLaneIdentity>,
}

impl IsotoneLaneDefinition {
    pub fn mos_embedding(large_steps: u16, small_steps: u16) -> Result<Self, IsotoneLaneError> {
        if large_steps == 0 || small_steps == 0 {
            return Err(IsotoneLaneError::ZeroScaleStepCount { large_steps, small_steps });
        }
        if greatest_common_divisor(large_steps, small_steps) != 1 {
            return Err(IsotoneLaneError::NonCoprimeScaleStepCounts { large_steps, small_steps });
        }

        // The u16 inputs bound the embedding range to ~+/-98_303, four orders
        // inside i32; this compile-time proof replaces a provably-dead runtime
        // check and breaks the build if the parameter types ever widen.
        const _: () = assert!(3 * (u16::MAX as i64) < i32::MAX as i64);
        let large_steps = u32::from(large_steps);
        let small_steps = u32::from(small_steps);
        let scale_count = large_steps + small_steps;
        let embedding_count = scale_count + large_steps;
        let scale_min = -(scale_count as i64 / 2);
        let scale_max = scale_min + scale_count as i64 - 1;
        let embedding_min = -(embedding_count as i64 / 2);
        let embedding_max = embedding_min + embedding_count as i64 - 1;
        let lanes = (embedding_min..=embedding_max)
            .map(|n_gen| IsotoneLaneIdentity {
                n_gen: n_gen as i32,
                role: if (scale_min..=scale_max).contains(&n_gen) {
                    IsotoneLaneRole::Scale
                } else {
                    IsotoneLaneRole::Embedding
                },
            })
            .collect();
        Ok(Self { lanes })
    }

    pub fn lanes(&self) -> &[IsotoneLaneIdentity] {
        &self.lanes
    }

    pub fn lines_in_period(
        &self,
        period_cents: f64,
        generator_cents: f64,
        coincidence_epsilon: f64,
    ) -> Result<Vec<IsotoneLine>, IsotoneLaneError> {
        if !period_cents.is_finite() || period_cents <= 0.0 {
            return Err(IsotoneLaneError::InvalidPeriod { period_cents });
        }
        if !generator_cents.is_finite() {
            return Err(IsotoneLaneError::InvalidGenerator { generator_cents });
        }
        if !coincidence_epsilon.is_finite() || coincidence_epsilon < 0.0 {
            return Err(IsotoneLaneError::InvalidCoincidenceEpsilon { coincidence_epsilon });
        }

        let ratio = generator_cents / period_cents;
        let mut projected = self
            .lanes
            .iter()
            .map(|lane| {
                let raw_periods = lane.n_gen as f64 * ratio;
                let mut lower_period = raw_periods.floor();
                let mut ordinate = raw_periods - lower_period;
                if ordinate <= coincidence_epsilon {
                    ordinate = 0.0;
                } else if 1.0 - ordinate <= coincidence_epsilon {
                    lower_period += 1.0;
                    ordinate = 0.0;
                }
                (
                    ordinate,
                    ProjectedIsotoneLane {
                        lattice_point: LatticePoint::new(-(lower_period as i32), lane.n_gen),
                        role: lane.role,
                    },
                )
            })
            .collect::<Vec<_>>();
        projected.sort_by(|left, right| left.0.total_cmp(&right.0));

        let mut lines: Vec<IsotoneLine> = Vec::new();
        for (ordinate, lane) in projected {
            if let Some(line) = lines.last_mut() {
                if (ordinate - line.normalized_ordinate).abs() <= coincidence_epsilon {
                    line.lanes.push(lane);
                    continue;
                }
            }
            lines.push(IsotoneLine {
                normalized_ordinate: ordinate,
                lanes: vec![lane],
            });
        }
        Ok(lines)
    }
}

fn greatest_common_divisor(mut left: u16, mut right: u16) -> u16 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HexFieldRange {
    pub min_row: i32,
    pub max_row: i32,
    pub min_column: i32,
    pub max_column: i32,
}

impl HexFieldRange {
    pub const fn new(min_row: i32, max_row: i32, min_column: i32, max_column: i32) -> Self {
        Self {
            min_row,
            max_row,
            min_column,
            max_column,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HexFieldBounds {
    pub min: Vec2,
    pub max: Vec2,
}

impl HexFieldBounds {
    pub fn from_vertices(vertices: [Vec2; 6]) -> Self {
        let mut min = vertices[0];
        let mut max = vertices[0];
        for vertex in vertices.iter().copied().skip(1) {
            min.x = min.x.min(vertex.x);
            min.y = min.y.min(vertex.y);
            max.x = max.x.max(vertex.x);
            max.y = max.y.max(vertex.y);
        }
        Self { min, max }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HexCellGeometry {
    pub lattice_point: LatticePoint,
    pub layout_position: NoteLayoutPosition,
    pub center: Vec2,
    pub vertices: [Vec2; 6],
    pub bounds: HexFieldBounds,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HexHitResult {
    pub lattice_point: LatticePoint,
    pub layout_position: NoteLayoutPosition,
    pub center: Vec2,
    pub point: Vec2,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HexFieldPaneRequest {
    pub pane_size: Vec2,
    pub anchor_lattice: LatticePoint,
    pub anchor_position: Vec2,
    pub n_gen_min: i32,
    pub n_gen_max: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HexFieldPaneLayout {
    pub pane_size: Vec2,
    pub anchor_lattice: LatticePoint,
    pub anchor_position: Vec2,
    pub cells: Vec<HexCellGeometry>,
}

const HIT_EPSILON: f64 = 1.0e-9;

/// The most rows, and the most columns, a hex-field range may span. A larger
/// range is refused before any cell is computed (decision 1a of 2026-11-20).
pub const HEX_FIELD_MAX_CELLS_PER_AXIS: i64 = 4096;

/// The largest magnitude of a row or a column of a note layout position. A
/// larger one is refused, because the layout's integer arithmetic would
/// overflow (decision 1a of 2026-11-20).
pub const NOTE_LAYOUT_MAX_POSITION_MAGNITUDE: u32 = 65_536;

/// Circle sides joined by four tangent segments and circular tip fillets.
/// The adjacency-axis slope defines the tangent normals. All dimensions are
/// renderer-neutral. Samples include every tangency and each arc midpoint.
pub fn tangent_eye_contour(
    radius: f64,
    axis_slope: f64,
    fillet: f64,
    arc_steps: usize,
) -> Option<Vec<Vec2>> {
    if !radius.is_finite()
        || !axis_slope.is_finite()
        || !fillet.is_finite()
        || radius <= 0.0
        || axis_slope <= 1.0
        || fillet <= 0.0
        || fillet >= radius
        || !(4..=256).contains(&arc_steps)
        || arc_steps % 2 != 0
    {
        return None;
    }
    let theta = axis_slope.atan();
    let tip_center = (radius - fillet) / theta.sin();
    let pi = core::f64::consts::PI;
    let arcs = [
        (Vec2::ZERO, radius, -theta, theta),
        (Vec2::new(0.0, tip_center), fillet, theta, pi - theta),
        (Vec2::ZERO, radius, pi - theta, pi + theta),
        (
            Vec2::new(0.0, -tip_center),
            fillet,
            pi + theta,
            2.0 * pi - theta,
        ),
    ];
    let mut points = Vec::with_capacity(4 * (arc_steps + 1));
    for (center, r, start, end) in arcs {
        for step in 0..=arc_steps {
            let angle = start + (end - start) * step as f64 / arc_steps as f64;
            points.push(center.translate(Vec2::new(r * angle.cos(), r * angle.sin())));
        }
    }
    Some(points)
}

/// Positive-area disk/polygon overlap. Merely touching a neighbor's tangent
/// must not activate it. Rendering and contact use the same sampled contour.
pub fn disk_overlaps_polygon(center: Vec2, radius: f64, polygon: &[Vec2]) -> bool {
    if polygon.len() < 3
        || !radius.is_finite()
        || radius <= 0.0
        || !center.x.is_finite()
        || !center.y.is_finite()
    {
        return false;
    }
    let mut inside = false;
    let threshold = (radius - HIT_EPSILON).max(0.0).powi(2);
    for index in 0..polygon.len() {
        let a = polygon[index];
        let b = polygon[(index + 1) % polygon.len()];
        if !a.x.is_finite() || !a.y.is_finite() {
            return false;
        }
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let length = dx * dx + dy * dy;
        let t = if length == 0.0 {
            0.0
        } else {
            (((center.x - a.x) * dx + (center.y - a.y) * dy) / length).clamp(0.0, 1.0)
        };
        if center.distance_sq(Vec2::new(a.x + t * dx, a.y + t * dy)) < threshold {
            return true;
        }
        if (a.y > center.y) != (b.y > center.y)
            && center.x < (b.x - a.x) * (center.y - a.y) / (b.y - a.y) + a.x
        {
            inside = !inside;
        }
    }
    inside
}
type HitCandidate = (f64, (i32, i32, i32, i32), HexHitResult);

impl Vec2 {
    pub fn distance_sq(self, rhs: Self) -> f64 {
        let dx = self.x - rhs.x;
        let dy = self.y - rhs.y;
        dx * dx + dy * dy
    }

    pub fn translate(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }

    pub fn relative_to(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

fn hex_vertices(center: Vec2, size: Vec2) -> [Vec2; 6] {
    let half_w = size.x / 2.0;
    let quarter_w = size.x / 4.0;
    let half_h = size.y / 2.0;
    [
        center.translate(Vec2::new(half_w, 0.0)),
        center.translate(Vec2::new(quarter_w, half_h)),
        center.translate(Vec2::new(-quarter_w, half_h)),
        center.translate(Vec2::new(-half_w, 0.0)),
        center.translate(Vec2::new(-quarter_w, -half_h)),
        center.translate(Vec2::new(quarter_w, -half_h)),
    ]
}

fn wicki_voronoi_vertices(center: Vec2, spacing: Vec2) -> [Vec2; 6] {
    let half_w = spacing.x / 2.0;
    let side_y = spacing.y / 2.0 - spacing.x * spacing.x / (8.0 * spacing.y);
    let tip_y = spacing.y / 2.0 + spacing.x * spacing.x / (8.0 * spacing.y);
    [
        center.translate(Vec2::new(-half_w, -side_y)),
        center.translate(Vec2::new(0.0, -tip_y)),
        center.translate(Vec2::new(half_w, -side_y)),
        center.translate(Vec2::new(half_w, side_y)),
        center.translate(Vec2::new(0.0, tip_y)),
        center.translate(Vec2::new(-half_w, side_y)),
    ]
}

fn vertices_fit_pane(vertices: [Vec2; 6], pane_size: Vec2) -> bool {
    vertices.iter().all(|vertex| {
        vertex.x >= -HIT_EPSILON
            && vertex.y >= -HIT_EPSILON
            && vertex.x <= pane_size.x + HIT_EPSILON
            && vertex.y <= pane_size.y + HIT_EPSILON
    })
}

fn center_fits_pane_margin(center: Vec2, pane_size: Vec2, margin: Vec2) -> bool {
    center.x >= margin.x - HIT_EPSILON
        && center.y >= margin.y - HIT_EPSILON
        && center.x <= pane_size.x - margin.x + HIT_EPSILON
        && center.y <= pane_size.y - margin.y + HIT_EPSILON
}

fn point_in_hex(point: Vec2, center: Vec2, size: Vec2) -> bool {
    hex_distance_fraction(point, center, size) <= 1.0 + HIT_EPSILON
}

fn hex_distance_fraction(point: Vec2, center: Vec2, size: Vec2) -> f64 {
    let dx = (point.x - center.x).abs() / (size.x / 2.0);
    let dy = (point.y - center.y).abs() / (size.y / 2.0);
    dy.max(dx + dy / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const CELL_W: f64 = 100.0;
    const CELL_H: f64 = 86.60254037844386;

    // A trivial bijective layout for geometry tests: row/column map straight to
    // nPer/nGen. The geometry math under test does not depend on the specific
    // layout, only that it is a consistent lattice <-> position bijection.
    fn id_lattice(position: NoteLayoutPosition) -> LatticePoint {
        LatticePoint::new(position.row, position.column)
    }
    fn id_position(point: LatticePoint) -> NoteLayoutPosition {
        NoteLayoutPosition::new(point.nPer, point.nGen)
    }
    fn test_layout() -> NoteLayout {
        NoteLayout::new(id_lattice, id_position)
    }
    fn test_spec() -> ButtonFieldSpec {
        ButtonFieldSpec::new(
            test_layout(),
            Vec2::new(CELL_W, CELL_H),
            CELL_W / 2.0,
            ButtonShape::new(ButtonShapeKind::Hexagon, Vec2::new(CELL_W, CELL_H)),
        )
    }

    #[test]
    fn note_layout_value_round_trips_through_its_maps() {
        let layout = test_layout();
        for point in [
            LatticePoint::new(0, 0),
            LatticePoint::new(3, -5),
            LatticePoint::new(-2, 4),
        ] {
            let position = layout.position_for_lattice_point(point);
            assert_eq!(layout.lattice_point_for_position(position), point);
        }
    }

    #[test]
    fn layout_projection_stacks_period_steps_vertically() {
        // Alternate rows offset by row_offset (odd rows shifted, even rows
        // aligned), so a period step - two rows up, same column - sits
        // directly above its origin rather than shearing sideways.
        let spec = test_spec();
        let home =
            spec.center_for_position(ButtonFieldProjection::Layout, NoteLayoutPosition::new(2, 5));
        let period_up =
            spec.center_for_position(ButtonFieldProjection::Layout, NoteLayoutPosition::new(4, 5));
        assert!(
            (period_up.x - home.x).abs() < 1.0e-9,
            "a period step must stack vertically, got dx = {}",
            period_up.x - home.x
        );
        assert!((home.y - period_up.y - 2.0 * CELL_H).abs() < 1.0e-9);
    }

    #[test]
    fn layout_projection_center_follows_the_grid() {
        let spec = test_spec();
        let center =
            spec.center_for_position(ButtonFieldProjection::Layout, NoteLayoutPosition::new(1, 2));
        // column * spacing.x + (row parity) * row_offset ; -(row) * spacing.y
        assert!((center.x - (2.0 * CELL_W + 1.0 * CELL_W / 2.0)).abs() < 1.0e-9);
        assert!((center.y + CELL_H).abs() < 1.0e-9);
    }

    #[test]
    fn period_cents_parameter_drives_the_regular_pitch_axis() {
        // Srutal-style case: a 600-cent period must place the regular pitch axis
        // differently from the 1200-cent default, proving period_cents is used.
        let spec = test_spec();
        let position = NoteLayoutPosition::new(2, 1); // -> lattice (nPer=2, nGen=1)
        let beta = 700.0;
        let default_period = spec.center_for_position(
            ButtonFieldProjection::RegularPitch {
                period_cents: 1200.0,
                generator_cents: beta,
            },
            position,
        );
        let generic_1200 = spec.center_for_position(
            ButtonFieldProjection::RegularPitch {
                period_cents: 1200.0,
                generator_cents: beta,
            },
            position,
        );
        let half_period = spec.center_for_position(
            ButtonFieldProjection::RegularPitch {
                period_cents: 600.0,
                generator_cents: beta,
            },
            position,
        );
        // default == explicit 1200
        assert!((default_period.y - generic_1200.y).abs() < 1.0e-12);
        // 600 differs on the pitch axis but not on x
        assert!(
            (half_period.y - generic_1200.y).abs() > 1.0e-6,
            "period_cents must change the regular pitch axis"
        );
        assert!((half_period.x - generic_1200.x).abs() < 1.0e-12);
    }

    #[test]
    fn diatonic_mos_embedding_produces_twelve_dynamic_lanes() {
        let definition = IsotoneLaneDefinition::mos_embedding(5, 2).unwrap();
        assert_eq!(definition.lanes().len(), 12);
        assert_eq!(
            definition
                .lanes()
                .iter()
                .filter(|lane| lane.role == IsotoneLaneRole::Scale)
                .count(),
            7
        );
        assert_eq!(
            definition
                .lanes()
                .iter()
                .filter(|lane| lane.role == IsotoneLaneRole::Embedding)
                .count(),
            5
        );

        let lines = definition.lines_in_period(1200.0, 700.0, 1.0e-12).unwrap();
        assert_eq!(lines.len(), 12);
        for (index, line) in lines.iter().enumerate() {
            assert!((line.normalized_ordinate - index as f64 / 12.0).abs() < 1.0e-12);
        }
    }

    #[test]
    fn coincident_lane_identities_merge_and_split_with_tuning() {
        let definition = IsotoneLaneDefinition::mos_embedding(5, 2).unwrap();
        let seven_tet = definition
            .lines_in_period(1200.0, 1200.0 * 4.0 / 7.0, 1.0e-12)
            .unwrap();
        let nearby = definition
            .lines_in_period(1200.0, 1200.0 * 4.0 / 7.0 + 0.01, 1.0e-12)
            .unwrap();

        assert_eq!(seven_tet.len(), 7);
        assert_eq!(nearby.len(), 12);
        assert!(seven_tet.iter().any(|line| line.lanes.len() > 1));
    }

    #[test]
    fn thirty_one_tone_embedding_produces_thirty_one_lines() {
        let definition = IsotoneLaneDefinition::mos_embedding(12, 7).unwrap();
        let lines = definition
            .lines_in_period(1200.0, 1200.0 * 18.0 / 31.0, 1.0e-12)
            .unwrap();

        assert_eq!(definition.lanes().len(), 31);
        assert_eq!(lines.len(), 31);
    }

    proptest! {
        #[test]
        fn regular_pitch_projection_tracks_normalized_pitch(
            n_per in -10_000i32..=10_000,
            n_gen in -10_000i32..=10_000,
            period_cents in 1.0f64..10_000.0,
            generator_cents in -10_000.0f64..10_000.0,
        ) {
            let spec = test_spec();
            let point = LatticePoint::new(n_per, n_gen);
            let center = spec.center_for_position(
                ButtonFieldProjection::RegularPitch {
                    period_cents,
                    generator_cents,
                },
                test_layout().position_for_lattice_point(point),
            );
            let normalized_vertical_position = -center.y / (2.0 * CELL_H);
            let normalized_regular_pitch =
                (n_per as f64 * period_cents + n_gen as f64 * generator_cents)
                    / period_cents;
            let tolerance = normalized_regular_pitch.abs().max(1.0) * 8.0 * f64::EPSILON;

            prop_assert!(
                (normalized_vertical_position - normalized_regular_pitch).abs() <= tolerance,
                "point={point:?}, period={period_cents}, generator={generator_cents}, vertical={normalized_vertical_position}, pitch={normalized_regular_pitch}",
            );
        }
    }

    #[test]
    fn hit_test_round_trips_a_cell_center() {
        let spec = test_spec();
        let range = HexFieldRange::new(0, 3, 0, 3);
        let position = NoteLayoutPosition::new(1, 2);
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
                .expect("a cell center must hit its own cell");
            assert_eq!(hit.lattice_point, cell.lattice_point);
        }
    }

    #[test]
    fn pane_layout_excludes_clipped_cells() {
        let spec = test_spec();
        let request = HexFieldPaneRequest {
            pane_size: Vec2::new(800.0, 360.0),
            anchor_lattice: LatticePoint::new(0, 0),
            anchor_position: Vec2::new(400.0, 187.2),
            n_gen_min: -10,
            n_gen_max: 10,
        };
        let layout = spec.complete_pane_layout(request);
        assert!(layout
            .cells
            .iter()
            .all(|cell| vertices_fit_pane(cell.vertices, layout.pane_size)));
        assert!(layout
            .cells
            .iter()
            .any(|cell| cell.lattice_point == LatticePoint::new(0, 0)));
    }

    #[test]
    fn pane_layout_with_center_margin_allows_clipped_cells() {
        let spec = test_spec();
        let request = HexFieldPaneRequest {
            pane_size: Vec2::new(800.0, 360.0),
            anchor_lattice: LatticePoint::new(0, 0),
            anchor_position: Vec2::new(400.0, 187.2),
            n_gen_min: -10,
            n_gen_max: 10,
        };
        let margin = Vec2::new(12.0, 12.0);
        let complete = spec.complete_pane_layout(request);
        let edge_allowed = spec.pane_layout_with_center_margin(request, margin);
        assert!(edge_allowed.cells.len() > complete.cells.len());
        assert!(edge_allowed
            .cells
            .iter()
            .all(|cell| center_fits_pane_margin(cell.center, edge_allowed.pane_size, margin)));
        assert!(edge_allowed
            .cells
            .iter()
            .any(|cell| !vertices_fit_pane(cell.vertices, edge_allowed.pane_size)));
    }
}
