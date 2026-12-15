//! Where the views of a sheet lie: in rows, as the set lays them out, or where the user
//! placed them, which the document keeps between exports (permit roadmap WP-1.9).

use super::{DrawnView, ProjectView, SCALES, SheetKind, SheetViews, VIEW_PAD_MM, extent};
use crate::title_block::{SheetFormat, TITLE_BLOCK_MM, drawing_area};
use serde::{Deserialize, Serialize};

/// A view of the set by what it shows, not by where the set puts it: a place kept by it
/// holds while sheets come and go before its sheet between exports.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ViewId {
    Situation,
    /// The plan of storey `storey` (0 the lowest).
    Plan {
        storey: usize,
    },
    LongitudinalSection,
    CrossSection,
    Front,
    Back,
    Left,
    Right,
    /// Detail `detail` (an index into the details, from 0), on a sheet of details or
    /// beside its section.
    Detail {
        detail: usize,
    },
}

/// The id of `view` on a sheet of `kind`; none for a view the set does not lay out, a
/// shop drawing.
pub(super) fn view_id(kind: SheetKind, view: &DrawnView) -> Option<ViewId> {
    if let Some(detail) = view.detail {
        return Some(ViewId::Detail { detail });
    }
    Some(match (kind, view.view) {
        (SheetKind::Situation, _) | (_, ProjectView::Situation) => ViewId::Situation,
        (SheetKind::Plan { storey }, _) => ViewId::Plan { storey },
        (_, ProjectView::LongitudinalSection) => ViewId::LongitudinalSection,
        (_, ProjectView::CrossSection) => ViewId::CrossSection,
        (_, ProjectView::Front) => ViewId::Front,
        (_, ProjectView::Back) => ViewId::Back,
        (_, ProjectView::Left) => ViewId::Left,
        (_, ProjectView::Right) => ViewId::Right,
        (_, ProjectView::Plan | ProjectView::Shop) => return None,
    })
}

/// Where the user places view `view`: the top left corner of its room (the view with its
/// dimensions and title) `at_mm` whole millimetres right of and below its sheet's top
/// left corner.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ViewPlace {
    pub view: ViewId,
    pub at_mm: [i32; 2],
}

/// The farthest a view's corner is placed from its sheet's, in millimetres: past A0.
pub const FARTHEST_PLACE_MM: i32 = 10_000;

impl ViewPlace {
    /// View `view` placed at `at_mm`, rounded to whole millimetres and kept from 0 to
    /// [`FARTHEST_PLACE_MM`]; none for a coordinate that is not a number.
    #[must_use]
    pub fn rounded(view: ViewId, at_mm: [f64; 2]) -> Option<Self> {
        let whole = |value: f64| {
            let kept = value.clamp(0.0, f64::from(FARTHEST_PLACE_MM));
            format!("{kept:.0}").parse::<i32>().ok()
        };
        let [x, y] = at_mm.map(whole);
        Some(Self {
            view,
            at_mm: [x?, y?],
        })
    }
}

/// The scale 1:`scale` the user gives view `view` of its own, one of [`SCALES`]: a plan, a
/// section or an elevation drawn at it on its sheet of the set's scale. A detail keeps its
/// own ([`super::DetailView::scale`]), the site plan its sheet's.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ViewScale {
    pub view: ViewId,
    pub scale: u32,
}

/// The scale `scales` gives view `id` of its own: the first given for it, when it is a
/// plan, a section or an elevation and the scale a standard one.
pub(super) fn asked_scale(scales: &[ViewScale], id: ViewId) -> Option<u32> {
    let first = scales.iter().find(|scale| scale.view == id)?;
    let own = !matches!(id, ViewId::Situation | ViewId::Detail { .. });
    (own && SCALES.contains(&first.scale)).then_some(first.scale)
}

/// The indices of the scales of `scales` that scale no view: of a view the set does not
/// lay out (in `laid`), of a detail or the site plan, off [`SCALES`], or of a view an
/// earlier scale is given for.
pub(super) fn unused_scales(scales: &[ViewScale], laid: &[ViewId]) -> Vec<usize> {
    scales
        .iter()
        .enumerate()
        .filter(|(index, scale)| {
            !laid.contains(&scale.view)
                || asked_scale(scales, scale.view).is_none()
                || scales[..*index]
                    .iter()
                    .any(|earlier| earlier.view == scale.view)
        })
        .map(|(index, _)| index)
        .collect()
}

/// How a view came to lie where it does.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// In its row, as the set lays the views out.
    Rows,
    /// Where the user placed it.
    Placed,
    /// In its row: its place runs off the drawing area above the title block.
    OffDrawingArea,
    /// In its row: its place overlaps the room of another view.
    OverlapsView,
}

/// Where a view lies on its sheet: the top left corner of its room, in page
/// millimetres, the width and height of the room, and how it came to lie there.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ViewPlacing {
    pub at_mm: [f64; 2],
    pub size_mm: [f64; 2],
    pub how: Placement,
}

/// The paper a view takes on a sheet at 1:`scale` (at its own when it has one) with its
/// dimensions and title: width, height.
fn room(view: &DrawnView, scale: u32) -> [f64; 2] {
    let [width, height] = extent(view);
    let (pad, scale) = (2.0 * view.pad_mm(), view.paper_scale(scale));
    [width / scale + pad, height / scale + pad]
}

/// The corner of each view of `sheet` laid in its rows at 1:`scale` on `format`, each
/// row under the one before, its views left to right.
fn in_rows(sheet: &SheetViews, format: SheetFormat, scale: u32) -> Vec<[f64; 2]> {
    let [[left, mut top], _] = drawing_area(format);
    let mut corners = vec![[left, top]; sheet.views.len()];
    for row in &sheet.rows {
        let mut x = left;
        let mut row_height: f64 = 0.0;
        for &index in row {
            let [width, height] = room(&sheet.views[index], scale);
            corners[index] = [x, top];
            x += width;
            row_height = row_height.max(height);
        }
        top += row_height;
    }
    corners
}

/// Whether `view` with its room's corner at `at` keeps to the drawing area of `format`
/// above the title block: all of its room but the bare paper below what it draws.
fn inside(view: &DrawnView, at: [f64; 2], format: SheetFormat, scale: u32) -> bool {
    let [[left, top], [right, bottom]] = drawing_area(format);
    let [width, height] = room(view, scale);
    at[0] >= left
        && at[1] >= top
        && at[0] + width <= right
        && at[1] + height - view.spare_below_mm() <= bottom - TITLE_BLOCK_MM[1]
}

/// Whether the rooms of `a` at `at_a` and of `b` at `at_b` overlap; touching is not.
fn overlap(a: &DrawnView, at_a: [f64; 2], b: &DrawnView, at_b: [f64; 2], scale: u32) -> bool {
    let (size_a, size_b) = (room(a, scale), room(b, scale));
    (0..2).all(|axis| {
        at_a[axis] < at_b[axis] + size_b[axis] && at_b[axis] < at_a[axis] + size_a[axis]
    })
}

/// Where each view of `sheet` lies at 1:`scale` on `format`: at `places[i]`, the place
/// asked for view `i`, when that keeps to the drawing area above the title block and
/// clear of every other view, else in its row. A view laid in its row stays where the
/// rows put it, so a place that overlaps it, or another place asked for an earlier view,
/// is not taken.
pub(super) fn lay_out(
    sheet: &SheetViews,
    format: SheetFormat,
    scale: u32,
    places: &[Option<[f64; 2]>],
) -> Vec<ViewPlacing> {
    let views = &sheet.views;
    let mut laid = in_rows(sheet, format, scale)
        .into_iter()
        .zip(views)
        .map(|(at_mm, view)| ViewPlacing {
            at_mm,
            size_mm: room(view, scale),
            how: Placement::Rows,
        })
        .collect::<Vec<_>>();
    for (index, place) in places.iter().enumerate().take(views.len()) {
        if let Some(at) = place {
            laid[index].how = if inside(&views[index], *at, format, scale) {
                Placement::Placed
            } else {
                Placement::OffDrawingArea
            };
        }
    }
    let at = |laid: &[ViewPlacing], index: usize| match laid[index].how {
        Placement::Placed => places[index].unwrap_or(laid[index].at_mm),
        _ => laid[index].at_mm,
    };
    // Taking a place back lays that view in its row, where it may overlap a place kept
    // so far: look again until no place overlaps anything.
    while let Some(clash) = (0..views.len()).find(|&index| {
        laid[index].how == Placement::Placed
            && (0..views.len()).any(|other| {
                other != index
                    && (laid[other].how != Placement::Placed || other < index)
                    && overlap(
                        &views[index],
                        at(&laid, index),
                        &views[other],
                        at(&laid, other),
                        scale,
                    )
            })
    }) {
        laid[clash].how = Placement::OverlapsView;
    }
    for index in 0..views.len() {
        laid[index].at_mm = at(&laid, index);
    }
    laid
}

/// The places `places` asks for the views of a sheet with the ids `ids`, by view, in page
/// millimetres; the first asked for a view counts.
pub(super) fn asked_places(places: &[ViewPlace], ids: &[Option<ViewId>]) -> Vec<Option<[f64; 2]>> {
    ids.iter()
        .map(|id| {
            let place = places.iter().find(|place| Some(place.view) == *id)?;
            Some(place.at_mm.map(f64::from))
        })
        .collect()
}

/// The indices of the places of `places` that place no view: of a view the set does not
/// lay out (in `laid`), or of a view an earlier place already places.
pub(super) fn unused_places(places: &[ViewPlace], laid: &[ViewId]) -> Vec<usize> {
    places
        .iter()
        .enumerate()
        .filter(|(index, place)| {
            !laid.contains(&place.view)
                || places[..*index]
                    .iter()
                    .any(|earlier| earlier.view == place.view)
        })
        .map(|(index, _)| index)
        .collect()
}

/// The page point a view's drawing is placed at (as [`super::draw_view_on_page`] takes
/// it) when its room's corner is `at`: inside its pad, half the usual pad above it.
pub(super) fn origin(view: &DrawnView, at: [f64; 2], scale: u32) -> [f64; 2] {
    let pad = view.pad_mm();
    let height = extent(view)[1] / view.paper_scale(scale);
    [at[0] + pad, at[1] + pad - VIEW_PAD_MM / 2.0 + height]
}
