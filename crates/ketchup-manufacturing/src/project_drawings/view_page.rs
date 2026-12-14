//! One view drawn on its sheet, each run of marks it adds named by what it shows, so a CAD
//! drawing of the sheet can put the view in model space at 1:1 with its marks on layers of
//! their own ([`PlacedView`]).

use std::ops::Range;

use std::sync::Arc;

use ketchup_model::drawing_pens::{PenRole, PenTable};
use ketchup_model::sheet_pdf::{Anchor, Mark, Page, SheetFont, Stroke};
use ketchup_model::underlay::hatch_pattern::{
    MAX_DRAWN_DASHES, PatternError, PatternLine, band_pieces, pattern_pieces,
};

use super::{
    CUT_STROKE_MM, DIMENSION_GAP_MM, DrawnView, EDGE_COLOR, EDGE_STROKE_MM, Hatch, Item,
    ProjectView, UNDERLAY_COLOR, VIEW_PAD_MM, VIEW_TITLE_MM, buildups, compass, details,
    dimension_chains, floor_level, levels, openings, overall_dimensions, room_dimensions, rooms,
    scale_bar, section_marks, situation, visible,
};

// Page millimetres: the gap from a view's title to its graphic scale, and how far the
// number at the end of the scale reaches past it at most ("500 m" centred on the end).
const SCALE_BAR_GAP_MM: f64 = 8.0;
const SCALE_BAR_END_TEXT_MM: f64 = 5.0;

/// What a run of a view's marks shows.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum MarkRole {
    /// The lines of an underlay drawing beneath a plan.
    Underlay,
    /// Edges and faces of the solids seen beyond the cut, and their threads.
    Visible,
    /// The parts the cutting plane passes through: fill and outline.
    Cut,
    /// The lines of the hatches of their materials.
    Hatch,
    /// Thread lines drawn over a cut.
    OnCut,
    /// The program's texts, dimensions, leaders and lines.
    Annotation,
    /// The boxed marks of windows and doors, or the position numbers of a shop drawing.
    Mark,
    /// Level marks of a section or an elevation.
    Level,
    /// The overall dimensions of the view.
    Dimension,
    /// The view's title, which belongs on paper.
    Title,
}

/// A view as it lies on its sheet: `marks` of the sheet's page are its own, drawn at
/// 1:`scale` with its model corner `min` (view millimetres) at `origin` (page millimetres,
/// y down).
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedView {
    pub view: ProjectView,
    pub origin: [f64; 2],
    pub min: [f64; 2],
    /// The horizontal world directions of a plan's right and up; `None` for a view whose
    /// up is the world's z.
    pub plan_axes: Option<[[f64; 2]; 2]>,
    pub marks: Vec<(MarkRole, Range<usize>)>,
    /// The floor level a plan marks inside it, when its walls enclose room for it.
    pub floor_level: Option<String>,
    /// The metres of the graphic scale a plan draws beside its title.
    pub scale_bar_m: Option<f64>,
}

impl PlacedView {
    /// The view millimetres of the page point `point`.
    #[must_use]
    pub fn view_point(&self, point: [f64; 2], scale: f64) -> [f64; 2] {
        [
            self.min[0] + (point[0] - self.origin[0]) * scale,
            self.min[1] + (self.origin[1] - point[1]) * scale,
        ]
    }
}

/// The lines of a hatch, in paper millimetres from the page's origin, inside `loops`
/// (page millimetres, y down), at most `budget` of them; or why there are none to draw.
/// The pattern is laid with y up, so its 45° rises to the right on paper as drawn.
pub(super) fn hatch_lines(
    loops: &[Vec<[f64; 2]>],
    lines: &[PatternLine],
    budget: usize,
) -> Result<Vec<[[f64; 2]; 2]>, PatternError> {
    let flip = |[x, y]: [f64; 2]| [x, -y];
    let rings = loops
        .iter()
        .map(|ring| ring.iter().copied().map(flip).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let pieces = pattern_pieces(&rings, lines, budget)?;
    Ok(pieces.into_iter().map(|piece| piece.map(flip)).collect())
}

/// Records the marks `page` gains, run by run.
struct Runs<'a> {
    page: &'a mut Page,
    runs: Vec<(MarkRole, Range<usize>)>,
}

impl Runs<'_> {
    fn draw(&mut self, role: MarkRole, draw: impl FnOnce(&mut Page)) {
        let start = self.page.marks.len();
        draw(self.page);
        let end = self.page.marks.len();
        if end > start {
            self.runs.push((role, start..end));
        }
    }
}

/// How a view is drawn: painted far to near, or with `visible` its visible
/// lines (no face fill); `on_paper` keeps what only paper shows, the pixels of
/// an image underlay and the white behind a boxed mark, which a DXF carries
/// neither of; every kind of line with its pen in `pens`.
#[derive(Clone, Copy)]
pub(super) struct HowDrawn<'a> {
    pub visible: Option<&'a [visible::VisibleLine]>,
    pub on_paper: bool,
    pub pens: &'a PenTable,
}

/// Draws one view with its lower-left model corner at `origin` (page mm), as
/// `how` says. Returns where the view lies and its runs of marks.
pub(super) fn draw_view_on_page(
    page: &mut Page,
    view: &DrawnView,
    title: &str,
    origin: [f64; 2],
    scale: f64,
    how: HowDrawn<'_>,
) -> PlacedView {
    let HowDrawn {
        visible,
        on_paper,
        pens,
    } = how;
    let at = |point: [f64; 2]| {
        [
            origin[0] + (point[0] - view.min[0]) / scale,
            origin[1] - (point[1] - view.min[1]) / scale,
        ]
    };
    let edge = Stroke {
        color: EDGE_COLOR,
        ..pens.stroke(PenRole::VisibleEdge)
    };
    // A line drawn as an edge or a cut outline takes that role's pen; a thread's root
    // keeps its own, thinner width.
    let thread_line = |page: &mut Page, points: &[[f64; 2]], width_mm: f64| {
        let role = if width_mm == EDGE_STROKE_MM {
            Some(PenRole::VisibleEdge)
        } else if width_mm == CUT_STROKE_MM {
            Some(PenRole::CutOutline)
        } else {
            None
        };
        let stroke = role.map_or_else(|| Stroke::solid(width_mm), |role| pens.stroke(role));
        page.line(
            points.iter().map(|point| at(*point)).collect(),
            Stroke {
                color: EDGE_COLOR,
                ..stroke
            },
        );
    };
    let mut runs = Runs {
        page,
        runs: Vec::new(),
    };
    // First, so the model is drawn over it; a DXF holds no pixels.
    runs.draw(MarkRole::Underlay, |page| {
        let [corner, opposite] = [view.min, view.max].map(at);
        for (image, corners) in view
            .images
            .iter()
            .filter(|_| on_paper)
            .filter_map(|laid| Some((laid.image.as_ref()?, &laid.corners)))
        {
            page.marks.push(Mark::Image {
                image: Arc::clone(image),
                corners: corners.map(at),
                clip: Some([
                    [corner[0].min(opposite[0]), corner[1].min(opposite[1])],
                    [corner[0].max(opposite[0]), corner[1].max(opposite[1])],
                ]),
            });
        }
        for [a, b] in &view.underlay {
            page.line(
                vec![at(*a), at(*b)],
                Stroke {
                    color: UNDERLAY_COLOR,
                    ..pens.stroke(PenRole::Underlay)
                },
            );
        }
    });
    runs.draw(MarkRole::Visible, |page| {
        if let Some(lines) = visible {
            for line in lines {
                thread_line(page, &line.points, line.width_mm);
            }
        }
        for item in view.items.iter().filter(|_| visible.is_none()) {
            match item {
                Item::Face { points, color } => page.marks.push(Mark::Fill {
                    loops: vec![points.iter().map(|point| at(*point)).collect()],
                    color: *color,
                    // A hairline of the face colour closes the seams between pieces.
                    outline: Some(Stroke {
                        width_mm: 0.05,
                        color: *color,
                        dash_mm: Vec::new(),
                    }),
                }),
                Item::Edge([a, b]) => page.line(vec![at(*a), at(*b)], edge.clone()),
                Item::Thread { points, width_mm } => thread_line(page, points, *width_mm),
            }
        }
    });
    let mut hatching = Vec::new();
    runs.draw(MarkRole::Cut, |page| {
        let mut budget = MAX_DRAWN_DASHES;
        for (loops, color, hatch) in &view.cuts {
            let loops = loops
                .iter()
                .map(|polyline| polyline.iter().map(|point| at(*point)).collect::<Vec<_>>())
                .collect::<Vec<_>>();
            let outline = pens.stroke(PenRole::CutOutline);
            let hatch = hatch.as_ref().map(|named| &named.hatch);
            let drawn = match hatch {
                Some(Hatch::Lines(lines)) => Some(hatch_lines(&loops, lines, budget)),
                Some(Hatch::Band) => Some(band_pieces(&loops, budget)),
                _ => None,
            };
            // A hatch too dense to draw on a sheet leaves the cut its colour, as no hatch does.
            let lines = match drawn {
                Some(Ok(lines)) => Some(lines),
                Some(Err(
                    PatternError::StackedLines
                    | PatternError::TooManyLines { .. }
                    | PatternError::TooManyDashes { .. },
                ))
                | None => None,
            };
            let fill = match (hatch, &lines) {
                (Some(Hatch::Solid | Hatch::Membrane), _) => Some([0, 0, 0]),
                // White paper under the hatch; a DXF has no white, only the outline.
                (_, Some(_)) => on_paper.then_some([255, 255, 255]),
                (_, None) => Some(color.map(|channel| channel / 2)),
            };
            if let Some(lines) = lines {
                budget -= lines.len();
                hatching.extend(lines);
            }
            match fill {
                Some(color) => page.marks.push(Mark::Fill {
                    loops,
                    color,
                    outline: Some(outline),
                }),
                None => page
                    .marks
                    .extend(loops.into_iter().map(|points| Mark::Line {
                        points,
                        closed: true,
                        stroke: outline.clone(),
                    })),
            }
        }
    });
    runs.draw(MarkRole::Hatch, |page| {
        for [a, b] in hatching {
            page.line(vec![a, b], pens.stroke(PenRole::Hatch));
        }
    });
    runs.draw(MarkRole::OnCut, |page| {
        for item in view.on_cut.iter().filter(|_| visible.is_none()) {
            if let Item::Thread { points, width_mm } = item {
                thread_line(page, points, *width_mm);
            }
        }
    });
    runs.draw(MarkRole::Annotation, |page| {
        if let Some(annotations) = &view.annotations {
            annotations.draw(page, at);
        }
    });
    runs.draw(MarkRole::Mark, |page| {
        for (point, mark) in &view.marks {
            openings::draw_mark(page, at(*point), mark, on_paper);
        }
        for (point, lines) in &view.opening_sizes {
            openings::draw_size(page, at(*point), lines);
        }
        for cross in &view.grid {
            situation::draw_cross(page, cross, at(cross.at));
        }
        // A plan's decimal mark is its scale bar's.
        if let Some(separator) = view.scale_bar {
            rooms::draw_room_labels(page, &view.named_rooms.measured, at, separator);
        }
        for callout in &view.callouts {
            buildups::draw_callout(
                page,
                callout,
                at,
                scale,
                &pens.stroke(PenRole::Dimension),
                on_paper,
            );
        }
    });
    runs.draw(MarkRole::Level, |page| {
        let levels = view
            .levels
            .iter()
            .map(|(height, text)| (at([view.min[0], *height])[1], text.clone()))
            .collect::<Vec<_>>();
        levels::draw_levels(
            page,
            at(view.max)[0],
            [at(view.max)[1], at(view.min)[1]],
            &levels,
        );
    });
    let mut floor_level = None;
    runs.draw(MarkRole::Level, |page| {
        let (Some(text), Some((low, high))) = (&view.floor_level, view.solids) else {
            return;
        };
        let cuts = view
            .cuts
            .iter()
            .flat_map(|(loops, ..)| loops)
            .map(|points| points.iter().map(|point| at(*point)).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        if floor_level::draw_floor_level(page, &cuts, [at(low), at(high)], text) {
            floor_level = Some(text.clone());
        }
    });
    let chain_room = view.chain_room_mm();
    runs.draw(MarkRole::Mark, |page| {
        if let Some(arrow) = &view.north {
            // In the room right of the view's top and its chains, which a plan leaves free.
            let [right, top] = at(view.max);
            compass::draw_north_arrow(
                page,
                [right + chain_room + VIEW_PAD_MM / 2.0, top + 7.0],
                arrow,
            );
        }
        for mark in &view.sections {
            section_marks::draw_section_mark(
                page,
                mark,
                [view.min, view.max],
                at,
                &pens.stroke(PenRole::Axis),
                chain_room,
            );
        }
        for crop in &view.detail_crops {
            details::draw_crop(
                page,
                crop,
                [view.min, view.max],
                at,
                &pens.stroke(PenRole::Axis),
                on_paper,
            );
        }
    });
    let [outer_left, outer_bottom] = at(view.min);
    let [outer_right, outer_top] = at(view.max);
    // Overall width below the view and overall height on its left, outside
    // whatever the view draws; a plan's chains instead on every side.
    let below = outer_bottom + chain_room.max(DIMENSION_GAP_MM);
    runs.draw(MarkRole::Dimension, |page| {
        if !view.chains.is_empty() {
            dimension_chains::draw_chains(
                page,
                &view.chains,
                [outer_left, outer_top, outer_right, outer_bottom],
                at,
                &pens.stroke(PenRole::Dimension),
            );
            room_dimensions::draw_room_dimensions(
                page,
                &view.rooms.dimensions,
                at,
                &pens.stroke(PenRole::Dimension),
            );
        } else if let Some((low, high)) = view.solids {
            overall_dimensions(
                page,
                [at(low), at(high)],
                [high[0] - low[0], high[1] - low[1]],
                [below, outer_left - DIMENSION_GAP_MM],
                &pens.stroke(PenRole::Dimension),
            );
        }
    });
    let mut scale_bar_m = None;
    runs.draw(MarkRole::Title, |page| {
        let title_at = [outer_left, below + DIMENSION_GAP_MM];
        page.marks.push(Mark::Text {
            at: title_at,
            text: title.to_owned(),
            height_mm: VIEW_TITLE_MM,
            anchor: Anchor::Start,
            angle_deg: 0.0,
            bold: true,
        });
        let Some(separator) = view.scale_bar else {
            return;
        };
        // On the title's line after it, up to half the pad right of the view, which keeps
        // clear of the next view; the last part's number reaches past the bar's end.
        let start =
            outer_left + SheetFont::standard().width_mm(title, VIEW_TITLE_MM) + SCALE_BAR_GAP_MM;
        let room = outer_right + chain_room + VIEW_PAD_MM / 2.0 - SCALE_BAR_END_TEXT_MM - start;
        if let Some(bar) = scale_bar::bar_for(scale, room) {
            scale_bar::draw_scale_bar(
                page,
                [start, title_at[1]],
                bar,
                scale,
                separator,
                &pens.stroke(PenRole::Dimension),
            );
            scale_bar_m = Some(bar.0);
        }
    });
    let horizontal = |axis: [f64; 3]| [axis[0], axis[1]];
    PlacedView {
        view: view.view,
        origin,
        min: view.min,
        plan_axes: (view.view == ProjectView::Plan)
            .then(|| [horizontal(view.frame.right), horizontal(view.frame.up)]),
        marks: runs.runs,
        floor_level,
        scale_bar_m,
    }
}
