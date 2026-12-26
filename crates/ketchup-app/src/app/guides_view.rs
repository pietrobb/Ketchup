//! The construction guides of the document in the viewport: dashed endless lines and small
//! crosses over the model, and the points every tool snaps to on them (R1223og-SN-G2). A
//! guide is no part: what names one here is never selected, moved or turned. A click on one
//! picks it as an annotation is picked (`picked_mark`).

use super::annotations_view::{PICK_REACH_POINTS, distance_to_segment};
use super::directions::is_on_edge;
use super::screen_projector::ScreenProjector;
use super::section::clip_segment;
use super::transform::travel_along;
use crate::*;
use ketchup_model::guide::Guide;
use ketchup_model::tolerance::MAX_COORDINATE_MM;

const DASH: f32 = 5.0;
const GAP: f32 = 4.0;
/// How many guides are painted with dashes of that length; more get longer ones, so that as
/// many dashes are painted at most.
const FINELY_DASHED: f32 = 200.0;
/// Half the size of the cross of a guide point, in points on screen.
const CROSS: f32 = 5.0;
/// How far a guide line goes both ways from the point it was put through, in millimetres:
/// from anywhere in the model past its other end.
const HALF_LENGTH_MM: f64 = 4.0 * MAX_COORDINATE_MM;

/// What a snap on a guide references: its place in the document's list, good for the frame
/// it was found in, and no definition and no occurrence.
const fn guide_reference(index: u32) -> SelectionId {
    SelectionId {
        definition_id: DefinitionId(0),
        instance_path: InstancePath::root(OccurrenceId(0)),
        element: ElementId::Guide { index },
    }
}

/// The place in the document's list of the guide `reference` names, if it names one.
pub(crate) const fn guide_of(reference: &SelectionId) -> Option<u32> {
    match reference.element {
        ElementId::Guide { index } => Some(index),
        _ => None,
    }
}

/// Whether `reference` names a drawing or a guide, which give points but are no parts.
pub(crate) const fn names_no_part(reference: &SelectionId) -> bool {
    matches!(
        reference.element,
        ElementId::Underlay { .. } | ElementId::Guide { .. }
    )
}

/// A point of a guide near the pointer.
pub(crate) struct GuideSnap {
    /// The guide, or the edge of the part it crosses there.
    pub(crate) reference: SelectionId,
    pub(crate) kind: SnapKind,
    pub(crate) point: Vec3,
    /// The direction of the guide when the point is just anywhere on it.
    pub(crate) along: Option<Vec3>,
}

/// A guide as it is seen: a line cut to the view, or a point, as is a line seen end-on.
enum Seen {
    Line([Pos2; 2]),
    Cross(Pos2),
}

impl Seen {
    fn arms(at: Pos2) -> [[Pos2; 2]; 2] {
        [Vec2::new(CROSS, 0.0), Vec2::new(0.0, CROSS)].map(|arm| [at - arm, at + arm])
    }

    /// Paints it with dashes `stretch` times as long.
    fn paint(&self, painter: &egui::Painter, stroke: Stroke, stretch: f32) {
        match self {
            Self::Line(ends) => {
                painter.extend(egui::Shape::dashed_line(
                    ends,
                    stroke,
                    DASH * stretch,
                    GAP * stretch,
                ));
            }
            Self::Cross(at) => {
                for arm in Self::arms(*at) {
                    painter.line_segment(arm, stroke);
                }
            }
        }
    }

    fn distance(&self, pointer: Pos2) -> f32 {
        match self {
            Self::Line(ends) => distance_to_segment(pointer, *ends),
            Self::Cross(at) => {
                let [a, b] = Self::arms(*at).map(|arm| distance_to_segment(pointer, arm));
                a.min(b)
            }
        }
    }
}

/// The two far ends of a guide line.
fn ends(through_mm: [f64; 3], along: [f64; 3]) -> [Vec3; 2] {
    let (through, half) = (Vec3::from(through_mm), Vec3::from(along) * HALF_LENGTH_MM);
    [through - half, through + half]
}

/// The point of the line `a` nearest to `b`.
fn nearest_to(a: &Ray, b: &Ray) -> Option<Vec3> {
    travel_along(b, a.origin, a.direction).map(|travel| a.origin + a.direction * travel)
}

/// Where the lines `a` and `b` cross, a point of `a`.
fn crossing(a: &Ray, b: &Ray) -> Option<Vec3> {
    nearest_to(a, b).filter(|point| {
        length(cross(*point - b.origin, b.direction)) <= DEFAULT_LINEAR_TOLERANCE_MM
    })
}

impl KetchupApp {
    /// The guides of the document while they are shown.
    pub(crate) fn shown_guides(&self) -> Vec<Guide> {
        if self.view.contains(ViewFlag::Guides) {
            self.document.current().guides().to_vec()
        } else {
            Vec::new()
        }
    }

    /// The part of the line between `ends` that is seen in `rect`, on screen.
    pub(crate) fn seen_segment(
        &self,
        projector: &ScreenProjector,
        rect: Rect,
        ends: [Vec3; 2],
    ) -> Option<[Pos2; 2]> {
        let kept = match &self.section {
            Some(section) => clip_segment(section, ends)?,
            None => ends,
        };
        projector.cut_to(rect, kept)
    }

    /// Paints the guides and the annotations, both over the model: a guide behind a wall is
    /// still where the user put it, and is snapped to there.
    pub(crate) fn paint_marks(&self, painter: &egui::Painter, rect: Rect) {
        self.paint_guides(painter, rect);
        self.paint_annotations(painter, rect);
    }

    /// Where `guide` is seen in `rect`.
    fn see_guide(&self, projector: &ScreenProjector, rect: Rect, guide: &Guide) -> Option<Seen> {
        match guide {
            Guide::Line { through_mm, along } => self
                .seen_segment(projector, rect, ends(*through_mm, *along))
                .map(|seen| {
                    if seen[0].distance(seen[1]) < 1.0 {
                        Seen::Cross(seen[0])
                    } else {
                        Seen::Line(seen)
                    }
                }),
            Guide::Point { at_mm } => self
                .seen_segment(projector, rect, [Vec3::from(*at_mm); 2])
                .map(|[at, _]| Seen::Cross(at)),
        }
    }

    /// Paints the guides, the picked one in the selection colour.
    fn paint_guides(&self, painter: &egui::Painter, rect: Rect) {
        let guides = self.shown_guides();
        if guides.is_empty() {
            return;
        }
        // Every dash is a shape of its own, a hundred to a guide.
        let stretch = u16::try_from(guides.len())
            .map_or(1.0, |count| (f32::from(count) / FINELY_DASHED).max(1.0));
        let palette = self.palette();
        let picked = self.picked_guide();
        let projector = self.screen_projector(rect);
        for guide in guides {
            let stroke = if picked == Some(guide) {
                Stroke::new(1.5_f32, palette.accent)
            } else {
                Stroke::new(1.0_f32, palette.dim)
            };
            if let Some(seen) = self.see_guide(&projector, rect, &guide) {
                seen.paint(painter, stroke, stretch);
            }
        }
    }

    /// Paints `guide` alone, as the guides are, in `color`.
    pub(crate) fn paint_guide(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        guide: &Guide,
        color: Color32,
    ) {
        if let Some(seen) = self.see_guide(&self.screen_projector(rect), rect, guide) {
            seen.paint(painter, Stroke::new(1.0_f32, color), 1.0);
        }
    }

    /// The shown guides near enough to `pointer` for a click to pick, the nearest first.
    pub(crate) fn guides_under(&self, pointer: Pos2, rect: Rect) -> Vec<Guide> {
        let projector = self.screen_projector(rect);
        let mut near = (self.shown_guides().into_iter())
            .filter_map(|guide| {
                let distance = self.see_guide(&projector, rect, &guide)?.distance(pointer);
                (distance <= PICK_REACH_POINTS).then_some((distance, guide))
            })
            .collect::<Vec<_>>();
        near.sort_by(|(a, _), (b, _)| a.total_cmp(b));
        near.into_iter().map(|(_, guide)| guide).collect()
    }

    /// The straight line of the guide `reference` names, from far end to far end.
    pub(crate) fn segment_of_guide(&self, reference: &SelectionId) -> Option<[Vec3; 2]> {
        let named = guide_of(reference)?;
        let document = self.document.current();
        let (_, guide) = (0..)
            .zip(document.guides())
            .find(|(index, _)| *index == named)?;
        match guide {
            Guide::Line { through_mm, along } => Some(ends(*through_mm, *along)),
            Guide::Point { .. } => None,
        }
    }

    /// The points of the shown guides within `reach_px` of the pointer: anywhere on a line,
    /// a guide point, and where a line crosses another one or one of `edges`, the straight
    /// pieces of edges found near the pointer.
    pub(crate) fn guide_snaps(
        &self,
        pointer: Pos2,
        rect: Rect,
        reach_px: f32,
        edges: &[(&SelectionId, [Vec3; 2])],
    ) -> Vec<GuideSnap> {
        let projector = self.screen_projector(rect);
        let mut near = Vec::new();
        let mut snaps = Vec::new();
        for (index, guide) in (0..).zip(self.shown_guides()) {
            let reference = guide_reference(index);
            match guide {
                Guide::Point { at_mm } => snaps.push(GuideSnap {
                    reference,
                    kind: SnapKind::Endpoint,
                    point: at_mm.into(),
                    along: None,
                }),
                Guide::Line { through_mm, along } => {
                    let line = Ray {
                        origin: through_mm.into(),
                        direction: along.into(),
                    };
                    let on_screen = self.seen_segment(&projector, rect, ends(through_mm, along));
                    let Some(at) = on_screen.and_then(|seen| nearest_on(seen, pointer)) else {
                        continue;
                    };
                    if at.distance(pointer) > reach_px {
                        continue;
                    }
                    // The place on screen is not affine in perspective: its ray says where.
                    if let Some(point) =
                        (self.view_ray(at, rect)).and_then(|ray| nearest_to(&line, &ray))
                    {
                        snaps.push(GuideSnap {
                            reference: reference.clone(),
                            kind: SnapKind::Edge,
                            point,
                            along: Some(line.direction),
                        });
                    }
                    near.push((reference, line));
                }
            }
        }
        for (index, (reference, line)) in near.iter().enumerate() {
            let others = (near[index + 1..].iter())
                .filter_map(|(_, other)| Some((reference, crossing(line, other)?)));
            let on_edges = edges.iter().filter_map(|(edge, ends)| {
                let along = Ray {
                    origin: ends[0],
                    direction: (ends[1] - ends[0]).normalized()?,
                };
                // A point of the edge, which what is measured from its part follows.
                let point = crossing(&along, line)?;
                is_on_edge(*ends, point).then_some((*edge, point))
            });
            snaps.extend(others.chain(on_edges).map(|(reference, point)| GuideSnap {
                reference: reference.clone(),
                kind: SnapKind::Intersection,
                point,
                along: None,
            }));
        }
        snaps
    }
}

/// The point of a line on screen nearest to `pointer`; `None` for one seen end-on, which does
/// not say how deep.
fn nearest_on([from, to]: [Pos2; 2], pointer: Pos2) -> Option<Pos2> {
    let way = to - from;
    (way.length() >= 1.0)
        .then(|| from + way * ((pointer - from).dot(way) / way.length_sq()).clamp(0.0, 1.0))
}
