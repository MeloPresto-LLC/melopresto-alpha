// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0
use crate::error::{api_error, json_reply_unwritable, json_unreadable, ApiError, ApiErrorCode};
use crate::{geometry, HexFieldPaneCellDto, LatticePointDto, Vec2Dto, MAX_NGEN, MIN_NGEN};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Cell {
    #[serde(flatten)]
    cell: HexFieldPaneCellDto,
    button_vertices: Vec<Vec2Dto>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pane {
    pane_size: Vec2Dto,
    finger_width_px: f64,
    active_diameter_px: f64,
    cells: Vec<Cell>,
    anchor: ViewportAnchor,
}
#[derive(Debug,Clone,Serialize,Deserialize)]
struct ViewportAnchor {n_per:i32,n_gen:i32,octave:i32,label:String}
/// The lattice note of a view anchor: a note class the Kernel has, in an
/// octave where the instrument has that note.
fn viewport_anchor_point(n_gen:i32,octave:i32)->Option<geometry::LatticePoint>{
    let class=crate::NoteClass::from_nGen(n_gen).ok()?;
    let note=crate::Note::from_class_and_octave(class,crate::OctaveNumber::new(octave)).ok()?;
    let point=note.point();
    crate::dtf0_note_for_period_generator(point.nPer.try_into().ok()?,point.nGen.try_into().ok()?)?;
    Some(point)
}
fn viewport_anchor(n_gen:i32,octave:i32)->Option<ViewportAnchor>{
    let point=viewport_anchor_point(n_gen,octave)?;
    Some(ViewportAnchor{n_per:point.nPer,n_gen,octave,label:crate::note_name_display_label(point.nPer,n_gen,"melo-canonical-solfa").ok()?})
}
/// The octave of a lattice note, when `viewport_anchor_point` accepts the
/// note's class in that octave as a view anchor.
fn viewport_anchor_octave(point:geometry::LatticePoint)->Option<i32>{
    let octave=crate::OctaveNumber::containing(point).ok()?.as_i32();
    (viewport_anchor_point(point.nGen,octave)==Some(point)).then_some(octave)
}
/// A pane's dimensions and calibration, each finite and in its range; the
/// first that is not is named.
fn pane_dimensions_checked(width: f64, height: f64, px_per_mm: f64, finger_width_mm: f64) -> Result<(), ApiError> {
    const DIMENSIONS: &str = "Invalid instrument dimensions or finger calibration";
    let (size_min, size_max) = melo_wicki::WHOBAWI_PANE_SIZE_PX;
    let (density_min, density_max) = melo_wicki::WHOBAWI_PX_PER_MM;
    for (name, value, min, max) in [
        ("width", width, size_min, size_max),
        ("height", height, size_min, size_max),
        ("px_per_mm", px_per_mm, density_min, density_max),
        (
            "finger_width_mm",
            finger_width_mm,
            melo_defaults::FINGERTIP_WIDTH_MIN_MM,
            melo_defaults::FINGERTIP_WIDTH_MAX_MM,
        ),
    ] {
        if !value.is_finite() {
            return Err(api_error!(LayoutPaneNotFinite, DIMENSIONS; name: name));
        }
        if !(min..=max).contains(&value) {
            return Err(api_error!(LayoutPaneOutOfRange, DIMENSIONS; name: name, value: value, min: min, max: max));
        }
    }
    Ok(())
}

/// Non-interactive staff guide. The canonical physical contour is transformed
/// through the same affine map as its center, then the renderer applies only
/// viewport scaling. All 35 spellings remain distinct, including coincidences.
/// The geometry is `melo_wicki::whobawi_staff_guide` (`KERN-003`).
pub fn whobawi_staff_guide_json(state_json:&str,lower_cents:f64,upper_cents:f64)->Result<String, ApiError>{
    const EXTENT: &str = "Invalid staff guide extent";
    const SPAN_MAX: f64 = melo_wicki::WHOBAWI_STAFF_GUIDE_MAX_SPAN_CENTS;
    const BOUND_LIMIT: f64 = melo_wicki::WHOBAWI_STAFF_GUIDE_MAX_BOUND_CENTS;
    for (name, value) in [("lower_cents", lower_cents), ("upper_cents", upper_cents)] {
        if !value.is_finite() {
            return Err(api_error!(LayoutStaffGuideBoundNotFinite, EXTENT; name: name));
        }
    }
    let span = upper_cents - lower_cents;
    if span <= 0. || span > SPAN_MAX {
        return Err(api_error!(LayoutStaffGuideSpanOutOfRange, EXTENT; value: span, min: 0., max: SPAN_MAX));
    }
    for (name, value) in [("lower_cents", lower_cents), ("upper_cents", upper_cents)] {
        if value.abs() > BOUND_LIMIT {
            return Err(api_error!(LayoutStaffGuideBoundOutOfRange, EXTENT;
                name: name, value: value, min: -BOUND_LIMIT, max: BOUND_LIMIT));
        }
    }
    let state=crate::melo_staff_parse_state(state_json)?;
    let mut cells=Vec::new();
    let guide=melo_wicki::whobawi_staff_guide(lower_cents,upper_cents,MIN_NGEN,MAX_NGEN,
        |p,g|state.note_cents_above_extent_lower(p,g).map_err(crate::melo_staff_error),
        |cell|{
            let points:Vec<Vec2Dto>=cell.button_vertices.into_iter().map(Vec2Dto::from).collect();
            cells.push(serde_json::json!({"n_per":cell.n_per,"n_gen":cell.n_gen,"label":crate::note_name_display_label(cell.n_per,cell.n_gen,"melo-canonical-solfa")?,"center":Vec2Dto::from(cell.center),"button_vertices":points}));
            Ok(())
        }).map_err(ApiError::from)?;
    let (affine,period)=(guide.affine,guide.period_cents);
    serde_json::to_string(&serde_json::json!({"cells":cells,"affine":{"xx":affine.xx,"xy":affine.xy,"yx":affine.yx,"yy":affine.yy,"tx":affine.tx,"ty":affine.ty},"period_cents":period})).map_err(json_reply_unwritable)
}

/// A complete single-phone instrument: physical spacing and contours come from
/// melo-wicki. Buttons at the pane edge may be partly cut off by it. Projection is offset; this surface never shears the touch field.
///
/// `width` and `height` describe a virtual screen. It may be larger or smaller
/// than any real screen: the reply holds every button whose centre lies in the
/// rectangle, with the anchor note at the rectangle's centre. A caller that
/// needs buttons beyond a real screen asks for a larger rectangle with the same
/// centre; every button the two rectangles share is then in the same place,
/// offset by half the difference in size.
pub fn whobawi_pane_layout_json(
    width: f64,
    height: f64,
    px_per_mm: f64,
    finger_width_mm: f64,
    mirrored: bool,
    anchor_n_gen:i32,
    anchor_octave:i32,
) -> Result<String, ApiError> {
    pane_dimensions_checked(width, height, px_per_mm, finger_width_mm)?;
    let anchor = viewport_anchor(anchor_n_gen, anchor_octave).ok_or_else(|| {
        api_error!(LayoutPaneAnchorOutsideRegister, "Requested view is outside the instrument's available register";
            n_gen: anchor_n_gen, octave: anchor_octave)
    })?;
    let pane = melo_wicki::whobawi_pane_layout(
        width,
        height,
        px_per_mm,
        finger_width_mm,
        mirrored,
        geometry::LatticePoint::new(anchor.n_per, anchor.n_gen),
        MIN_NGEN,
        MAX_NGEN,
    )
    .map_err(ApiError::from)?;
    let cells = pane
        .cells
        .into_iter()
        .map(|cell| Cell {
            cell: cell.cell.into(),
            button_vertices: cell.button_vertices.into_iter().map(Vec2Dto::from).collect(),
        })
        .collect();
    serde_json::to_string(&Pane {
        pane_size: Vec2Dto {
            x: width,
            y: height,
        },
        finger_width_px: pane.finger_width_px,
        active_diameter_px: pane.active_diameter_px,
        cells,
        anchor,
    })
    .map_err(json_reply_unwritable)
}

/// The view anchors that put every note of a set on a pane (owner decision
/// 2026-11-26 under `KERN-016`). A view anchor is the note class and octave
/// that [`whobawi_pane_layout_json`] puts at the pane's centre. The reply
/// holds each view anchor that function accepts at which its reply has a
/// note-button for every note of `notes_json`, for the pane that `width`,
/// `height`, `px_per_mm`, `finger_width_mm` and `mirrored` describe to it.
///
/// `notes_json` is a list of lattice notes, `[{"nPer":0,"nGen":0}, …]`. A
/// note may be given more than once. An empty list gives every view anchor
/// the layout accepts. The reply is
/// `{"anchors":[{"n_per":…,"n_gen":…,"octave":…,"label":…}, …]}`, each anchor
/// as the layout's reply states its own, in order of note class (`n_gen`)
/// and then octave. The order states no preference: which anchor an app
/// offers a player, and how, is the app's (`KERN-002`). An anchor list that
/// is empty says that no view of this pane shows all the notes.
///
/// A pane the layout refuses is refused with the layout's code. A note whose
/// note class the Kernel does not have is refused with
/// `theory.note_class.out_of_scope`, and a list that cannot be read with
/// `layout.pane_notes.unreadable`. The answer is
/// `melo_wicki::whobawi_pane_view_anchors_for_notes` (`KERN-003`).
pub fn whobawi_pane_view_anchors_for_notes_json(
    width: f64,
    height: f64,
    px_per_mm: f64,
    finger_width_mm: f64,
    mirrored: bool,
    notes_json: &str,
) -> Result<String, ApiError> {
    pane_dimensions_checked(width, height, px_per_mm, finger_width_mm)?;
    let given: Vec<LatticePointDto> = serde_json::from_str(notes_json)
        .map_err(|e| json_unreadable(ApiErrorCode::LayoutPaneNotesUnreadable, &e, "Invalid note list"))?;
    let mut notes = Vec::with_capacity(given.len());
    for note in given {
        notes.push(crate::Note::from_lattice(note.nPer, note.nGen).map_err(ApiError::from)?.point());
    }
    // The candidates are the notes the instrument has that the layout
    // accepts as a view anchor.
    let mut candidates = Vec::new();
    let mut index = 0_u16;
    while let Some(pair) = crate::dtf0_jk_pair(index) {
        let point = geometry::LatticePoint::new(pair.j.into(), pair.k.into());
        if viewport_anchor_octave(point).is_some() {
            candidates.push(point);
        }
        index += 1;
    }
    let anchors: Vec<ViewportAnchor> = melo_wicki::whobawi_pane_view_anchors_for_notes(
        width,
        height,
        px_per_mm,
        finger_width_mm,
        mirrored,
        MIN_NGEN,
        MAX_NGEN,
        &notes,
        &candidates,
    )
    .map_err(ApiError::from)?
    .into_iter()
    .filter_map(|point| viewport_anchor(point.nGen, viewport_anchor_octave(point)?))
    .collect();
    #[derive(Serialize)]
    struct Reply {
        anchors: Vec<ViewportAnchor>,
    }
    serde_json::to_string(&Reply { anchors }).map_err(json_reply_unwritable)
}

/// The notes a fingertip sounds when the centre of its touch is at `(x, y)`.
/// The fingertip is a disk one calibrated fingertip width across. A button
/// sounds when that disk overlaps the button's outline by at least
/// `melo_wicki::WHOBAWI_MIN_OVERLAP_RATIO` of the fingertip width, so a touch
/// that is off-centre by less than that still sounds one note, and a touch
/// between buttons sounds each button it reaches that far into.
pub fn whobawi_touch_hits_json(layout_json: &str, x: f64, y: f64) -> Result<String, ApiError> {
    check_layout_size(layout_json)?;
    let touch = checked_contact(x, y)?;
    let pane = WhobawiPreparedHits::parse_layout(layout_json)?;
    let hits = pane.touch_hits(touch)?;
    #[derive(Serialize)]
    struct Hit {
        lattice_point: LatticePointDto,
        center: Vec2Dto,
        distance: f64,
    }
    serde_json::to_string(
        &hits
            .into_iter()
            .map(|hit| Hit {
                lattice_point: pane.cells[hit.index].lattice_point.into(),
                center: pane.cells[hit.index].center.into(),
                distance: hit.distance,
            })
            .collect::<Vec<_>>(),
    )
    .map_err(json_reply_unwritable)
}

struct TouchCell {
    lattice_point: geometry::LatticePoint,
    center: geometry::Vec2,
    button_vertices: Vec<geometry::Vec2>,
}

/// A pane's geometry kept in memory for repeated touch queries.
pub struct WhobawiPreparedHits {
    finger_width_px: f64,
    cells: Vec<TouchCell>,
}

impl WhobawiPreparedHits {
    pub fn from_layout_json(layout_json: &str) -> Result<Self, ApiError> {
        check_layout_size(layout_json)?;
        Self::parse_layout(layout_json)
    }

    fn parse_layout(layout_json: &str) -> Result<Self, ApiError> {
        const LAYOUT_MAX_BUTTONS: usize = melo_wicki::WHOBAWI_MAX_PANE_BUTTONS as usize;
        let pane: Pane = serde_json::from_str(layout_json).map_err(|e| {
            json_unreadable(ApiErrorCode::LayoutPaneLayoutUnreadable, &e, e.to_string())
        })?;
        if pane.cells.len() > LAYOUT_MAX_BUTTONS {
            return Err(api_error!(LayoutPaneLayoutTooManyButtons, "Contact/pane exceeds bounds";
                value: pane.cells.len(), min: 0, max: LAYOUT_MAX_BUTTONS));
        }
        Ok(Self {
            finger_width_px: pane.finger_width_px,
            cells: pane
                .cells
                .into_iter()
                .map(|cell| TouchCell {
                    lattice_point: cell.cell.lattice_point.into(),
                    center: cell.cell.center.into(),
                    button_vertices: cell.button_vertices.into_iter().map(Into::into).collect(),
                })
                .collect(),
        })
    }

    fn touch_hits(&self, touch: geometry::Vec2) -> Result<Vec<melo_wicki::WhobawiTouchHit>, ApiError> {
        melo_wicki::whobawi_touch_hits_from(self.finger_width_px, touch, self.cells.len(), |index| {
            let cell = &self.cells[index];
            melo_wicki::WhobawiTouchCell {
                lattice_point: cell.lattice_point,
                center: cell.center,
                button_vertices: &cell.button_vertices,
            }
        })
        .map_err(ApiError::from)
    }

    /// Return all hit points in the same nearest-first order as the JSON reply.
    pub fn points(
        &self,
        x: f64,
        y: f64,
    ) -> Result<impl ExactSizeIterator<Item = LatticePointDto> + '_, ApiError> {
        let hits = self.touch_hits(checked_contact(x, y)?)?;
        Ok(hits
            .into_iter()
            .map(|hit| self.cells[hit.index].lattice_point.into()))
    }
}

fn check_layout_size(layout_json: &str) -> Result<(), ApiError> {
    const LAYOUT_MAX_BYTES: usize = melo_wicki::WHOBAWI_PANE_LAYOUT_MAX_BYTES;
    if layout_json.len() > LAYOUT_MAX_BYTES {
        return Err(api_error!(LayoutPaneLayoutTooLarge, "Invalid contact";
            value: layout_json.len(), min: 0, max: LAYOUT_MAX_BYTES));
    }
    Ok(())
}

fn checked_contact(x: f64, y: f64) -> Result<geometry::Vec2, ApiError> {
    for (name, value) in [("x", x), ("y", y)] {
        if !value.is_finite() {
            return Err(api_error!(LayoutContactNotFinite, "Invalid contact"; name: name));
        }
    }
    Ok(geometry::Vec2::new(x, y))
}

/// Each `melo-wicki` layout refusal has one code; the message is the
/// `melo-wicki` sentence.
impl From<melo_wicki::WhobawiPaneError> for ApiError {
    fn from(error: melo_wicki::WhobawiPaneError) -> Self {
        use melo_wicki::WhobawiPaneError as E;
        let message = error.to_string();
        match error {
            E::FingerWidth { finger_width_px } => {
                api_error!(LayoutPaneFingerWidthUnusable, message; finger_width_px: finger_width_px)
            }
            E::TooManyCells { buttons, max } => {
                api_error!(LayoutPaneTooManyButtons, message; value: buttons, min: 0., max: max)
            }
            E::Contour { finger_width_px } => {
                api_error!(LayoutPaneContourUnusable, message; finger_width_px: finger_width_px)
            }
        }
    }
}

impl From<melo_wicki::WhobawiTouchError> for ApiError {
    fn from(error: melo_wicki::WhobawiTouchError) -> Self {
        use melo_wicki::WhobawiTouchError as E;
        let message = error.to_string();
        match error {
            E::FingerWidth { finger_width_px } => {
                api_error!(LayoutPaneLayoutFingerWidthUnusable, message; finger_width_px: finger_width_px)
            }
            E::Contour { index } => api_error!(LayoutPaneLayoutContourNotCanonical, message; index: index),
        }
    }
}

/// A staff-guide refusal; `Caller` carries the `ApiError` of the staff call
/// that failed, unchanged.
impl From<melo_wicki::WhobawiStaffGuideError<ApiError>> for ApiError {
    fn from(error: melo_wicki::WhobawiStaffGuideError<ApiError>) -> Self {
        use melo_wicki::WhobawiStaffGuideError as E;
        let message = error.to_string();
        match error {
            E::Spacing => api_error!(LayoutStaffGuideSpacingUnusable, message),
            E::Contour => api_error!(LayoutStaffGuideContourUnusable, message),
            E::DegenerateBasis => api_error!(LayoutStaffGuideBasisDegenerate, message),
            E::Period => api_error!(LayoutStaffGuidePeriodNotPositive, message),
            E::Caller(error) => error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guide_maps_complete_contours_and_all_35_identities_to_staff_at_each_tuning(){
        let mut request=melo_staff::StaffRequestV3::standard_diatonic_for_tonic(melo_staff::SpelledPitch::new('C', 0, 4).unwrap(),0).unwrap();
        for generator in [680.,700.,720.] {
            request.retune(generator).unwrap();
            let state=request.resolve().unwrap();
            let text=serde_json::to_string(&request).unwrap();
            let result:serde_json::Value=serde_json::from_str(&whobawi_staff_guide_json(&text,0.,1200.).unwrap()).unwrap();
            let cells=result["cells"].as_array().unwrap();
            let classes:std::collections::BTreeSet<_>=cells.iter().map(|c|c["n_gen"].as_i64().unwrap()).collect();
            assert_eq!(classes,(MIN_NGEN as i64..=MAX_NGEN as i64).collect());
            let transform=&result["affine"];
            assert!(transform["yx"].as_f64().unwrap().abs()>0.1,"Guide must shear the full eye, not only move its center");
            let contour=melo_wicki::whobawi_contour(100.).unwrap();
            for cell in cells {
                let p=cell["n_per"].as_i64().unwrap() as i32;let g=cell["n_gen"].as_i64().unwrap() as i32;
                let cx=cell["center"]["x"].as_f64().unwrap();let cy=cell["center"]["y"].as_f64().unwrap();
                assert!((cy-state.note_cents_above_extent_lower(p,g).unwrap()).abs()<1e-8);
                let vertices=cell["button_vertices"].as_array().unwrap();assert_eq!(vertices.len(),132);
                for(point,original)in vertices.iter().zip(&contour){
                    let x=cx+transform["xx"].as_f64().unwrap()*original.x+transform["xy"].as_f64().unwrap()*original.y;
                    let y=cy+transform["yx"].as_f64().unwrap()*original.x+transform["yy"].as_f64().unwrap()*original.y;
                    assert!((point["x"].as_f64().unwrap()-x).abs()<1e-8);
                    assert!((point["y"].as_f64().unwrap()-y).abs()<1e-8);
                }
            }
        }
    }
    #[test]
    fn centered_finger_selects_one_note_and_bridges_select_pairs_and_triads() {
        let json = whobawi_pane_layout_json(1000.0, 700.0, 4.0, 18.0, false,0,0).unwrap();
        let pane: Pane = serde_json::from_str(&json).unwrap();
        let find = |p, g| {
            pane.cells
                .iter()
                .find(|c| c.cell.lattice_point.nPer == p && c.cell.lattice_point.nGen == g)
                .unwrap()
                .cell
                .center
        };
        let root = find(0, 0);
        let fifth = find(0, 1);
        let fourth = find(1, -1);
        let count = |x, y| {
            serde_json::from_str::<Vec<serde_json::Value>>(
                &whobawi_touch_hits_json(&json, x, y).unwrap(),
            )
            .unwrap()
            .len()
        };
        assert_eq!(pane.finger_width_px, 72.0);
        assert_eq!(count(root.x, root.y), 1);
        assert_eq!(count((root.x + fifth.x) / 2.0, (root.y + fifth.y) / 2.0), 2);
        assert_eq!(
            count((root.x + fourth.x) / 2.0, (root.y + fourth.y) / 2.0),
            2
        );
        // The three buttons of a sus4 triad sound from the middle of their triangle.
        assert_eq!(
            count(
                (root.x + fifth.x + fourth.x) / 3.0,
                (root.y + fifth.y + fourth.y) / 3.0
            ),
            3
        );
    }
    #[test]
    fn prepared_hits_match_ordered_json_hits_for_both_pane_orientations() {
        #[derive(Deserialize)]
        struct JsonHit {
            lattice_point: LatticePointDto,
        }

        for mirrored in [false, true] {
            let json = whobawi_pane_layout_json(1000.0, 700.0, 4.0, 18.0, mirrored, 0, 0).unwrap();
            let pane: Pane = serde_json::from_str(&json).unwrap();
            let prepared = WhobawiPreparedHits::from_layout_json(&json).unwrap();
            let center = |n_per, n_gen| {
                pane.cells
                    .iter()
                    .find(|cell| {
                        let point = cell.cell.lattice_point;
                        point.nPer == n_per && point.nGen == n_gen
                    })
                    .unwrap()
                    .cell
                    .center
            };
            let root = center(0, 0);
            let fifth = center(0, 1);
            let fourth = center(1, -1);
            for (x, y, count) in [
                (-1000.0, -1000.0, 0),
                (root.x, root.y, 1),
                ((root.x + fifth.x) / 2.0, (root.y + fifth.y) / 2.0, 2),
                (
                    (root.x + fifth.x + fourth.x) / 3.0,
                    (root.y + fifth.y + fourth.y) / 3.0,
                    3,
                ),
                (root.x, root.y, 1),
            ] {
                let json_hits = whobawi_touch_hits_json(&json, x, y).unwrap();
                let expected: Vec<_> = serde_json::from_str::<Vec<JsonHit>>(&json_hits)
                    .unwrap()
                    .into_iter()
                    .map(|hit| hit.lattice_point)
                    .collect();
                let actual: Vec<_> = prepared.points(x, y).unwrap().collect();
                assert_eq!(actual.len(), count);
                assert_eq!(actual, expected);
            }
        }
    }
    #[test]
    fn a_larger_virtual_screen_keeps_every_shared_button_in_place() {
        // The rectangle is a virtual screen: three times the size with the
        // same centre returns more buttons, and every button the two share
        // sits where it did, offset by half the difference in size.
        let (width, height) = (680.0, 400.0);
        let layout = |w: f64, h: f64| -> Pane {
            serde_json::from_str(&whobawi_pane_layout_json(w, h, 96.0 / 25.4, 18.0, false, 0, 0).unwrap())
                .unwrap()
        };
        let real = layout(width, height);
        let virtual_screen = layout(3.0 * width, 3.0 * height);
        assert!(virtual_screen.cells.len() > real.cells.len());
        for cell in &real.cells {
            let same = virtual_screen
                .cells
                .iter()
                .find(|c| c.cell.lattice_point == cell.cell.lattice_point)
                .expect("every button on the real screen is on the larger virtual screen");
            assert!((same.cell.center.x - width - cell.cell.center.x).abs() < 1e-9);
            assert!((same.cell.center.y - height - cell.cell.center.y).abs() < 1e-9);
            for (far, near) in same.button_vertices.iter().zip(&cell.button_vertices) {
                assert!((far.x - width - near.x).abs() < 1e-9);
                assert!((far.y - height - near.y).abs() < 1e-9);
            }
        }
    }
    #[test]
    fn off_center_touch_sounds_one_note_until_the_minimum_overlap_is_reached() {
        let json = whobawi_pane_layout_json(1000.0, 700.0, 4.0, 18.0, false, 0, 0).unwrap();
        let pane: Pane = serde_json::from_str(&json).unwrap();
        let find = |p, g| {
            pane.cells
                .iter()
                .find(|c| c.cell.lattice_point.nPer == p && c.cell.lattice_point.nGen == g)
                .unwrap()
                .cell
                .center
        };
        let root = find(0, 0);
        let hits = |x: f64, y: f64| -> Vec<(i64, i64)> {
            serde_json::from_str::<Vec<serde_json::Value>>(
                &whobawi_touch_hits_json(&json, x, y).unwrap(),
            )
            .unwrap()
            .iter()
            .map(|hit| {
                (
                    hit["lattice_point"]["nPer"].as_i64().unwrap(),
                    hit["lattice_point"]["nGen"].as_i64().unwrap(),
                )
            })
            .collect()
        };
        let fw = pane.finger_width_px;
        let allowance = melo_wicki::WHOBAWI_MIN_OVERLAP_RATIO * fw;
        // Toward each of the four nearest neighbours, a touch just inside the
        // allowance sounds the root alone and a touch just past it adds
        // exactly that neighbour.
        for (p, g) in [(0, 1), (1, -1), (0, -1), (-1, 1)] {
            let neighbor = find(p, g);
            let (dx, dy) = (neighbor.x - root.x, neighbor.y - root.y);
            let length = dx.hypot(dy);
            assert!((length - melo_wicki::whobawi_neighbor_distance(fw).unwrap()).abs() < 1e-9);
            let at = |t: f64| hits(root.x + dx / length * t, root.y + dy / length * t);
            assert_eq!(at(allowance - 0.01 * fw), vec![(0, 0)], "toward ({p}, {g})");
            let both = at(allowance + 0.01 * fw);
            assert_eq!(both.len(), 2, "toward ({p}, {g}): {both:?}");
            assert!(both.contains(&(0, 0)) && both.contains(&(p as i64, g as i64)));
        }
        // Along the row and straight up or down, the same displacement still
        // sounds the root alone.
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            assert_eq!(
                hits(root.x + dx * (allowance - 0.01 * fw), root.y + dy * (allowance - 0.01 * fw)),
                vec![(0, 0)]
            );
        }
        assert!(whobawi_touch_hits_json(&json, f64::NAN, 0.0).is_err());
    }
    #[test]
    fn phone_center_press_sounds_one_note_at_fractional_and_rounded_coordinates() {
        let json=whobawi_pane_layout_json(1080.,1969.,420./25.4,18.,false,0,0).unwrap();
        for offset in [-1.,-0.5,0.,0.5,1.] {
            let hits:serde_json::Value=serde_json::from_str(&whobawi_touch_hits_json(&json,540.,984.5+offset).unwrap()).unwrap();
            // A press that is a pixel or less off the exact centre, as a
            // rounded UI test coordinate is, sounds the centre note alone.
            assert_eq!(hits.as_array().unwrap().len(),1,"Offset {offset}: {hits}");
            assert_eq!(hits[0]["lattice_point"]["nPer"],0);
            assert_eq!(hits[0]["lattice_point"]["nGen"],0);
        }
    }
    #[test]
    fn a_button_that_is_mostly_on_the_screen_is_shown() {
        // Owner report, 2026-11-12: a phone 1080 x 2520 px at 422.03 dpi,
        // fingertip width 19.96 mm. Fa and Ti sit one and a half columns from
        // the centre, with four fifths of each button's width on the screen,
        // and were left out.
        let px_per_mm = 422.03 / 25.4;
        let fw_mm = 19.96;
        let pane: Pane = serde_json::from_str(
            &whobawi_pane_layout_json(1080.0, 2520.0, px_per_mm, fw_mm, false, 0, 0).unwrap(),
        )
        .unwrap();
        let cell = |p: i32, g: i32| {
            pane.cells
                .iter()
                .find(|c| c.cell.lattice_point.nPer == p && c.cell.lattice_point.nGen == g)
        };
        // Fa0 is three fifths below Re0 and two periods up; Ti0 three fifths above, one period down.
        let fa = cell(2, -3).expect("Fa0 on the pane");
        let ti = cell(-1, 3).expect("Ti0 on the pane");
        for edge_button in [fa, ti] {
            let xs: Vec<f64> = edge_button.button_vertices.iter().map(|v| v.x).collect();
            let (min, max) = (xs.iter().cloned().fold(f64::INFINITY, f64::min), xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
            let visible = (max.min(1080.0) - min.max(0.0)) / (max - min);
            assert!(visible > 0.75 && visible < 0.85, "visible share of width {visible}");
        }
        // The row above Re0 therefore holds the four notes Fa So La Ti.
        let re = cell(0, 0).unwrap().cell.center;
        let row_above: Vec<_> = pane
            .cells
            .iter()
            .filter(|c| c.cell.center.y < re.y - 1.0 && c.cell.center.y > re.y - 0.7 * pane.finger_width_px)
            .collect();
        assert_eq!(row_above.len(), 4);
    }

    #[test]
    fn a_button_belongs_exactly_when_its_center_is_on_the_pane() {
        // Fingertip width 72 px. The M2 neighbours of Re0 sit one column to
        // its left and right, so they belong once the pane is two columns wide.
        let fw = 72.0;
        let column = melo_wicki::whobawi_spacing(fw).unwrap().x;
        let limit = 2.0 * column;
        let layout = |width: f64| -> Pane {
            serde_json::from_str(&whobawi_pane_layout_json(width, 700.0, 4.0, 18.0, false, 0, 0).unwrap())
                .unwrap()
        };
        let has_m2_neighbors = |pane: &Pane| {
            let has = |p, g| {
                pane.cells
                    .iter()
                    .any(|c| c.cell.lattice_point.nPer == p && c.cell.lattice_point.nGen == g)
            };
            (has(-1, 2), has(1, -2))
        };
        assert_eq!(has_m2_neighbors(&layout(limit - 0.5)), (false, false));
        assert_eq!(has_m2_neighbors(&layout(limit + 0.5)), (true, true));

        // Every button's centre is on the pane, and edge buttons cross the edge.
        let width = limit + 0.5;
        let pane = layout(width);
        let mut crossing = 0;
        for cell in &pane.cells {
            let c = cell.cell.center;
            assert!(c.x >= -1e-6 && c.x <= width + 1e-6 && c.y >= -1e-6 && c.y <= 700.0 + 1e-6);
            if cell.button_vertices.iter().any(|v| v.x < 0.0 || v.x > width || v.y < 0.0 || v.y > 700.0) {
                crossing += 1;
            }
        }
        assert!(crossing > 0, "the M2 neighbours' outlines should cross the side edges");

        // A half-visible button still sounds: a touch just inside the edge, on
        // its visible half, reaches it.
        let json = whobawi_pane_layout_json(width, 700.0, 4.0, 18.0, false, 0, 0).unwrap();
        let edge = pane
            .cells
            .iter()
            .find(|c| c.cell.lattice_point.nPer == -1 && c.cell.lattice_point.nGen == 2)
            .unwrap()
            .cell
            .center;
        let inside_x = if edge.x < width / 2.0 { edge.x + 0.1 * fw } else { edge.x - 0.1 * fw };
        let hits: serde_json::Value =
            serde_json::from_str(&whobawi_touch_hits_json(&json, inside_x, edge.y).unwrap()).unwrap();
        assert_eq!(hits.as_array().unwrap().len(), 1);
        assert_eq!(hits[0]["lattice_point"]["nGen"], 2);
    }

    #[test]
    fn mirroring_preserves_identity_and_contours() {
        let parse = |mirrored| {
            serde_json::from_str::<Pane>(
                &whobawi_pane_layout_json(1000.0, 700.0, 4.0, 18.0, mirrored,0,0).unwrap(),
            )
            .unwrap()
        };
        let a = parse(false);
        let b = parse(true);
        for (a, b) in a.cells.iter().zip(&b.cells) {
            assert_eq!(a.cell.lattice_point, b.cell.lattice_point);
            for (a, b) in a.button_vertices.iter().zip(&b.button_vertices) {
                assert!((a.x + b.x - 1000.0).abs() < 1e-8);
                assert_eq!(a.y, b.y);
            }
        }
    }
    #[test]
    fn every_note_class_is_reachable_at_full_physical_button_size(){
        for g in MIN_NGEN..=MAX_NGEN {
            let pane:Pane=serde_json::from_str(&whobawi_pane_layout_json(360.,700.,3.,18.,false,g,0).unwrap()).unwrap();
            let center=pane.cells.iter().find(|c|c.cell.lattice_point.nGen==g && c.cell.lattice_point.nPer==pane.anchor.n_per).unwrap();
            assert_eq!(center.cell.center,Vec2Dto{x:180.,y:350.});
            assert_eq!(pane.finger_width_px,54.);
            let note=crate::dtf0_note_for_period_generator(pane.anchor.n_per as i16,g as i16).unwrap();
            let identity=crate::dtf0_jk_pair(note).unwrap();assert_eq!(identity.k,i16::try_from(g).unwrap());
        }
    }
    /// Checks one refusal: its code, its fields in order and its message.
    fn refused(result: Result<String, ApiError>, code: &str, fields: serde_json::Value, message: &str) {
        let error = result.unwrap_err();
        assert_eq!(error.code_text(), code, "{error:?}");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&error.fields_json()).unwrap(), fields, "{code}");
        assert_eq!(error.message(), message, "{code}");
    }

    #[test]
    fn each_refused_pane_request_names_its_cause() {
        use serde_json::json;
        let dims = "Invalid instrument dimensions or finger calibration";
        let pane = |w: f64, h: f64, ppmm: f64, fw: f64, g: i32, octave: i32| {
            whobawi_pane_layout_json(w, h, ppmm, fw, false, g, octave)
        };
        refused(pane(f64::NAN, 700., 4., 18., 0, 0), "layout.pane.not_finite", json!({"name": "width"}), dims);
        refused(pane(1000., f64::INFINITY, 4., 18., 0, 0), "layout.pane.not_finite", json!({"name": "height"}), dims);
        refused(pane(0.5, 700., 4., 18., 0, 0), "layout.pane.out_of_range",
            json!({"name": "width", "value": 0.5, "min": 1.0, "max": 16384.0}), dims);
        refused(pane(1000., 20000., 4., 18., 0, 0), "layout.pane.out_of_range",
            json!({"name": "height", "value": 20000.0, "min": 1.0, "max": 16384.0}), dims);
        refused(pane(1000., 700., 0.1, 18., 0, 0), "layout.pane.out_of_range",
            json!({"name": "px_per_mm", "value": 0.1, "min": 0.5, "max": 40.0}), dims);
        refused(pane(1000., 700., 4., f64::NAN, 0, 0), "layout.pane.not_finite", json!({"name": "finger_width_mm"}), dims);
        refused(pane(1000., 700., 4., 31., 0, 0), "layout.pane.out_of_range",
            json!({"name": "finger_width_mm", "value": 31.0,
                "min": melo_defaults::FINGERTIP_WIDTH_MIN_MM, "max": melo_defaults::FINGERTIP_WIDTH_MAX_MM}), dims);
        refused(pane(360., 700., 3., 18., MAX_NGEN + 1, 0), "layout.pane.anchor_outside_register",
            json!({"n_gen": MAX_NGEN + 1, "octave": 0}), "Requested view is outside the instrument's available register");
        let error = pane(16384., 16384., 0.5, 8., 0, 0).unwrap_err();
        assert_eq!(error.code_text(), "layout.pane.too_many_buttons");
        assert_eq!(error.message(), "Instrument pane exceeds 4096 cells");
        assert_eq!(error.field("max"), Some(&json!(4096.0)));
        assert!(error.field("value").unwrap().as_f64().unwrap() > 4096.0);
    }

    #[test]
    fn each_refused_touch_names_its_cause() {
        use serde_json::json;
        let layout = whobawi_pane_layout_json(300., 200., 3., 18., false, 0, 0).unwrap();
        refused(whobawi_touch_hits_json(&layout, f64::NAN, 1.), "layout.contact.not_finite", json!({"name": "x"}), "Invalid contact");
        refused(whobawi_touch_hits_json(&layout, 1., f64::NEG_INFINITY), "layout.contact.not_finite", json!({"name": "y"}), "Invalid contact");
        let huge = " ".repeat(8 * 1024 * 1024 + 1);
        refused(whobawi_touch_hits_json(&huge, 1., 1.), "layout.pane_layout.too_large",
            json!({"value": 8 * 1024 * 1024 + 1, "min": 0, "max": 8 * 1024 * 1024}), "Invalid contact");
        let unreadable = serde_json::from_str::<Pane>("{").unwrap_err();
        refused(whobawi_touch_hits_json("{", 1., 1.), "layout.pane_layout.unreadable",
            json!({"line": 1, "column": 1, "detail": "EOF while parsing an object"}), &unreadable.to_string());
        let mut pane: Pane = serde_json::from_str(&layout).unwrap();
        let mut one = pane.cells[0].clone();
        one.button_vertices.truncate(1);
        pane.cells = vec![one; 4097];
        refused(whobawi_touch_hits_json(&serde_json::to_string(&pane).unwrap(), 1., 1.), "layout.pane_layout.too_many_buttons",
            json!({"value": 4097, "min": 0, "max": 4096}), "Contact/pane exceeds bounds");
        let mut pane: Pane = serde_json::from_str(&layout).unwrap();
        pane.finger_width_px = 0.;
        refused(whobawi_touch_hits_json(&serde_json::to_string(&pane).unwrap(), 1., 1.), "layout.pane_layout.finger_width_unusable",
            json!({"finger_width_px": 0.0}), "Invalid finger width");
        let mut pane: Pane = serde_json::from_str(&layout).unwrap();
        pane.cells[1].button_vertices.truncate(3);
        refused(whobawi_touch_hits_json(&serde_json::to_string(&pane).unwrap(), 1., 1.), "layout.pane_layout.contour_not_canonical",
            json!({"index": 1}), "Invalid canonical eye contour");
    }

    #[test]
    fn each_refused_staff_guide_extent_names_its_cause() {
        use serde_json::json;
        let extent = "Invalid staff guide extent";
        refused(whobawi_staff_guide_json("{}", f64::NAN, 1200.), "layout.staff_guide_bound.not_finite", json!({"name": "lower_cents"}), extent);
        refused(whobawi_staff_guide_json("{}", 0., f64::INFINITY), "layout.staff_guide_bound.not_finite", json!({"name": "upper_cents"}), extent);
        refused(whobawi_staff_guide_json("{}", 100., 100.), "layout.staff_guide_span.out_of_range",
            json!({"value": 0.0, "min": 0.0, "max": 24000.0}), extent);
        refused(whobawi_staff_guide_json("{}", 0., 30000.), "layout.staff_guide_span.out_of_range",
            json!({"value": 30000.0, "min": 0.0, "max": 24000.0}), extent);
        refused(whobawi_staff_guide_json("{}", 2e8, 2e8 + 100.), "layout.staff_guide_bound.out_of_range",
            json!({"name": "lower_cents", "value": 2e8, "min": -1e8, "max": 1e8}), extent);
        refused(whobawi_staff_guide_json("{}", 1e8 - 100., 1e8 + 100.), "layout.staff_guide_bound.out_of_range",
            json!({"name": "upper_cents", "value": 1e8 + 100., "min": -1e8, "max": 1e8}), extent);
    }

    #[test]
    fn every_melo_wicki_layout_error_has_one_code_and_its_sentence() {
        use melo_wicki::{WhobawiPaneError as P, WhobawiStaffGuideError as G, WhobawiTouchError as T};
        let cases: Vec<(ApiError, &str, &str)> = vec![
            (P::FingerWidth { finger_width_px: 0. }.into(), "layout.pane.finger_width_unusable", "Invalid finger width"),
            (P::TooManyCells { buttons: 5000., max: 4096. }.into(), "layout.pane.too_many_buttons", "Instrument pane exceeds 4096 cells"),
            (P::Contour { finger_width_px: 0. }.into(), "layout.pane.contour_unusable", "Invalid contour"),
            (T::FingerWidth { finger_width_px: 0. }.into(), "layout.pane_layout.finger_width_unusable", "Invalid finger width"),
            (T::Contour { index: 2 }.into(), "layout.pane_layout.contour_not_canonical", "Invalid canonical eye contour"),
            (G::<ApiError>::Spacing.into(), "layout.staff_guide.spacing_unusable", "Invalid guide spacing"),
            (G::<ApiError>::Contour.into(), "layout.staff_guide.contour_unusable", "Invalid guide contour"),
            (G::<ApiError>::DegenerateBasis.into(), "layout.staff_guide.basis_degenerate", "Degenerate guide basis"),
            (G::<ApiError>::Period.into(), "layout.staff_guide.period_not_positive", "Invalid guide period"),
        ];
        for (error, code, message) in cases {
            assert_eq!((error.code_text(), error.message()), (code, message));
        }
        let caller = crate::error::api_error!(LayoutContactNotFinite, "from the caller"; name: "x");
        assert_eq!(ApiError::from(G::Caller(caller.clone())), caller);
    }

    #[test]
    fn a_view_anchor_that_names_no_note_is_refused(){
        // The app chooses which view to ask for; the Kernel refuses a view
        // centred on a note class it does not have.
        for g in [MIN_NGEN-1,MAX_NGEN+1] {
            assert!(whobawi_pane_layout_json(360.,700.,3.,18.,false,g,0).is_err());
        }
        assert!(whobawi_pane_layout_json(360.,700.,3.,18.,false,0,i32::MAX).is_err());
    }
}
