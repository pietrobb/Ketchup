//! Detail views (permit roadmap WP-1.9): a crop of a section drawn again at a finer
//! scale of its own, 1:5 to 1:20, on a sheet of details after the elevations, a sheet
//! per scale so its title block states the scale of every view on it; or beside its
//! section, on the sheet of the sections, whose title block then states both scales.

use super::{DrawnView, Item, Polyline, ProjectView, clip_to_box, openings};
use ketchup_model::sheet_pdf::{Mark, Page, Stroke};

/// The scales 1:N a detail may be drawn at.
pub const DETAIL_SCALES: [u32; 3] = [5, 10, 20];

/// A crop of a section the set draws again at a scale of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailView {
    /// The section it crops: [`ProjectView::LongitudinalSection`] or
    /// [`ProjectView::CrossSection`].
    pub section: ProjectView,
    /// The lower-left and upper-right corners of the crop in the section's view
    /// millimetres, as its [`super::PlacedView::view_point`] reads them: up is the
    /// world's z; along is, for the longitudinal section, the world's x (y when the
    /// model is longer in y than in x), for the cross section the world's -y (x when
    /// the model is longer in y).
    pub corners: [[f64; 2]; 2],
    /// The scale 1:N, one of [`DETAIL_SCALES`].
    pub scale: u32,
    /// The caption under the detail; "Detail n" (n from 1, in the order given) when blank.
    pub title: String,
    /// Drawn on the sheet of the section it crops, at its own scale, rather than on a
    /// sheet of details.
    pub beside_section: bool,
}

/// Why a detail cannot be drawn; `detail` is its index in the order given.
#[derive(Clone, Debug, PartialEq)]
pub enum DetailError {
    /// It crops a view that is not a section.
    NotASection { detail: usize, view: ProjectView },
    /// Its scale is not one of [`DETAIL_SCALES`].
    Scale { detail: usize, scale: u32 },
    /// Its corners enclose no area.
    EmptyCrop { detail: usize },
    /// The section draws nothing inside its corners.
    NothingInCrop { detail: usize },
}

impl std::fmt::Display for DetailError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotASection { detail, view } => write!(
                formatter,
                "detail {} crops the {view:?} view, which is not a section",
                detail + 1
            ),
            Self::Scale { detail, scale } => write!(
                formatter,
                "detail {} is at 1:{scale}; a detail is drawn at 1:5, 1:10 or 1:20",
                detail + 1
            ),
            Self::EmptyCrop { detail } => write!(
                formatter,
                "the corners of detail {} enclose no area",
                detail + 1
            ),
            Self::NothingInCrop { detail } => write!(
                formatter,
                "the section draws nothing inside the corners of detail {}",
                detail + 1
            ),
        }
    }
}

impl std::error::Error for DetailError {}

impl DetailView {
    /// Whether this detail can be drawn, `detail` its index.
    ///
    /// # Errors
    /// The first of [`DetailError::NotASection`], [`DetailError::Scale`] and
    /// [`DetailError::EmptyCrop`] it runs into.
    pub fn check(&self, detail: usize) -> Result<(), DetailError> {
        if !matches!(
            self.section,
            ProjectView::LongitudinalSection | ProjectView::CrossSection
        ) {
            return Err(DetailError::NotASection {
                detail,
                view: self.section,
            });
        }
        if !DETAIL_SCALES.contains(&self.scale) {
            return Err(DetailError::Scale {
                detail,
                scale: self.scale,
            });
        }
        let [low, high] = self.corners;
        if (0..2).any(|axis| {
            !low[axis].is_finite() || !high[axis].is_finite() || high[axis] <= low[axis]
        }) {
            return Err(DetailError::EmptyCrop { detail });
        }
        Ok(())
    }

    /// Its caption, `own` when it has none of its own.
    #[must_use]
    pub fn caption(&self, own: String) -> String {
        if self.title.trim().is_empty() {
            own
        } else {
            self.title.trim().to_owned()
        }
    }
}

/// The part of the polygon `points` inside the box `min`..`max` (Sutherland–Hodgman):
/// a convex box keeps a single polygon, empty when nothing of it is inside.
fn polygon_in_box(points: &[[f64; 2]], min: [f64; 2], max: [f64; 2]) -> Polyline {
    let mut kept = points.to_vec();
    for (axis, bound, below) in [
        (0, min[0], false),
        (0, max[0], true),
        (1, min[1], false),
        (1, max[1], true),
    ] {
        let inside = |point: &[f64; 2]| {
            if below {
                point[axis] <= bound
            } else {
                point[axis] >= bound
            }
        };
        let input = std::mem::take(&mut kept);
        for (index, current) in input.iter().enumerate() {
            let previous = input[(index + input.len() - 1) % input.len()];
            let crossing = |from: [f64; 2], to: [f64; 2]| {
                let t = (bound - from[axis]) / (to[axis] - from[axis]);
                [
                    from[0] + (to[0] - from[0]) * t,
                    from[1] + (to[1] - from[1]) * t,
                ]
            };
            match (inside(&previous), inside(current)) {
                (true, true) => kept.push(*current),
                (true, false) => kept.push(crossing(previous, *current)),
                (false, true) => {
                    kept.push(crossing(previous, *current));
                    kept.push(*current);
                }
                (false, false) => {}
            }
        }
    }
    kept
}

/// The ring `ring` (closed: its last point repeats its first) cut to the box, closed
/// again; `None` when nothing of it is inside.
fn ring_in_box(ring: &[[f64; 2]], min: [f64; 2], max: [f64; 2]) -> Option<Polyline> {
    let open = match ring {
        [first, .., last] if first == last => &ring[..ring.len() - 1],
        _ => ring,
    };
    let mut kept = polygon_in_box(open, min, max);
    if kept.len() < 3 {
        return None;
    }
    kept.push(kept[0]);
    Some(kept)
}

/// The pieces of the polyline `points` inside the box, each a line of its own.
fn lines_in_box(points: &[[f64; 2]], min: [f64; 2], max: [f64; 2]) -> Vec<[[f64; 2]; 2]> {
    points
        .windows(2)
        .filter_map(|pair| clip_to_box(pair[0], pair[1], min, max))
        .collect()
}

/// Frames the crop `[low, high]` of a detail on the section it is taken from, within
/// what the section draws, `[min, max]`, with `stroke`, and marks it at its upper-left
/// corner with `number` boxed as a window's mark is (`painted` as there); `at` takes a
/// view point to the page. A crop reaching past the section is framed where it lies on
/// it; one beside it is not framed.
pub(super) fn draw_crop(
    page: &mut Page,
    ([low, high], number): &([[f64; 2]; 2], String),
    [min, max]: [[f64; 2]; 2],
    at: impl Fn([f64; 2]) -> [f64; 2],
    stroke: &Stroke,
    painted: bool,
) {
    let low = [low[0].max(min[0]), low[1].max(min[1])];
    let high = [high[0].min(max[0]), high[1].min(max[1])];
    if high[0] <= low[0] || high[1] <= low[1] {
        return;
    }
    page.marks.push(Mark::Line {
        points: [low, [high[0], low[1]], high, [low[0], high[1]]]
            .into_iter()
            .map(&at)
            .collect(),
        closed: true,
        stroke: stroke.clone(),
    });
    openings::draw_mark(page, at([low[0], high[1]]), number, painted);
}

/// `view` cut to `corners`: what it draws of the model inside them and its level
/// marks there. The dimensions, marks and annotations of the whole section are left
/// to it, as the crop does not show what they measure.
///
/// # Errors
/// [`DetailError::NothingInCrop`] (as detail `detail`) when nothing of the model is
/// inside the corners.
pub(super) fn cropped(
    mut view: DrawnView,
    [min, max]: [[f64; 2]; 2],
    detail: usize,
) -> Result<DrawnView, DetailError> {
    let threads = |points: &[[f64; 2]], width_mm: f64| {
        lines_in_box(points, min, max)
            .into_iter()
            .map(move |line| Item::Thread {
                points: line.to_vec(),
                width_mm,
            })
            .collect::<Vec<_>>()
    };
    view.items = std::mem::take(&mut view.items)
        .into_iter()
        .flat_map(|item| match item {
            Item::Face { points, color } => {
                let points = polygon_in_box(&points, min, max);
                if points.len() < 3 {
                    Vec::new()
                } else {
                    vec![Item::Face { points, color }]
                }
            }
            Item::Edge([a, b]) => clip_to_box(a, b, min, max)
                .map(Item::Edge)
                .into_iter()
                .collect(),
            Item::Thread { points, width_mm } => threads(&points, width_mm),
        })
        .collect();
    let (mut cuts, mut cut_solids) = (Vec::new(), Vec::new());
    for ((loops, color, hatch), solid) in std::mem::take(&mut view.cuts)
        .into_iter()
        .zip(std::mem::take(&mut view.cut_solids))
    {
        let loops = loops
            .iter()
            .filter_map(|ring| ring_in_box(ring, min, max))
            .collect::<Vec<_>>();
        if !loops.is_empty() {
            cuts.push((loops, color, hatch));
            cut_solids.push(solid);
        }
    }
    view.cuts = cuts;
    view.cut_solids = cut_solids;
    view.on_cut = std::mem::take(&mut view.on_cut)
        .into_iter()
        .flat_map(|item| match item {
            Item::Thread { points, width_mm } => threads(&points, width_mm),
            other @ (Item::Face { .. } | Item::Edge(_)) => vec![other],
        })
        .collect();
    if view.items.is_empty() && view.cuts.is_empty() {
        return Err(DetailError::NothingInCrop { detail });
    }
    view.levels
        .retain(|(height, _)| (min[1]..=max[1]).contains(height));
    view.underlay = std::mem::take(&mut view.underlay)
        .into_iter()
        .filter_map(|[a, b]| clip_to_box(a, b, min, max))
        .collect();
    view.chains.clear();
    view.rooms = super::room_dimensions::Rooms::default();
    view.named_rooms = super::rooms::PlanRooms::default();
    view.annotations = None;
    view.images.clear();
    view.marks.clear();
    view.opening_sizes.clear();
    view.floor_level = None;
    view.scale_bar = None;
    view.north = None;
    view.facing = None;
    view.sections.clear();
    view.grid.clear();
    // No overall dimensions: the crop's width measures nothing of the model.
    view.solids = None;
    view.min = min;
    view.max = max;
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_polygon_is_cut_to_the_box_and_one_outside_it_is_gone() {
        let square = [[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]];
        let kept = polygon_in_box(&square, [0.0, 0.0], [20.0, 20.0]);
        let mut corners = kept.clone();
        corners.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        assert_eq!(
            corners,
            vec![[0.0, 0.0], [0.0, 10.0], [10.0, 0.0], [10.0, 10.0]]
        );
        assert!(polygon_in_box(&square, [20.0, 20.0], [30.0, 30.0]).is_empty());
        let ring = [[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, -10.0]];
        let closed = ring_in_box(&ring, [0.0, -20.0], [20.0, 20.0]).unwrap();
        assert_eq!(closed.first(), closed.last());
    }

    #[test]
    fn a_detail_is_checked_for_its_section_scale_and_corners() {
        let detail = DetailView {
            section: ProjectView::CrossSection,
            corners: [[0.0, 0.0], [500.0, 400.0]],
            scale: 10,
            title: String::new(),
            beside_section: false,
        };
        assert_eq!(detail.check(0), Ok(()));
        let elevation = DetailView {
            section: ProjectView::Front,
            ..detail.clone()
        };
        assert_eq!(
            elevation.check(1),
            Err(DetailError::NotASection {
                detail: 1,
                view: ProjectView::Front
            })
        );
        let coarse = DetailView {
            scale: 50,
            ..detail.clone()
        };
        assert_eq!(
            coarse.check(0),
            Err(DetailError::Scale {
                detail: 0,
                scale: 50
            })
        );
        let flat = DetailView {
            corners: [[0.0, 0.0], [500.0, 0.0]],
            ..detail
        };
        assert_eq!(flat.check(2), Err(DetailError::EmptyCrop { detail: 2 }));
    }
}
