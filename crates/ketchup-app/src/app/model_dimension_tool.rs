//! The Dimension tool on the model itself, as in SketchUp (CENTAURY 16438): in a document
//! with parts and no drawing, a click on the first point of a part, one on the second and
//! one where the dimension line goes put a dimension of the document between the two
//! points, their true distance, one Undo step. It is an annotation, no part, so the
//! program driving the model stays and keeps it when it is applied again. Each end clicked
//! on a part follows it from then on (R1223og-SN-2).

use crate::app::annotations_view::paint_drawn_annotation;
use crate::app::underlay_snapping::underlay_of;
use crate::*;
use ketchup_model::annotation::anchor::{DimensionAnchors, NoAnchor, anchor_at};
use ketchup_model::annotation::{Annotation, AnnotationMark, DimensionLayout};
use ketchup_model::tolerance::MIN_DIMENSION_MM;

/// The text height of a dimension drawn by hand, in millimetres on paper, as a program's.
const TEXT_HEIGHT_MM: f64 = 2.5;

/// How near a part's corner or edge, in pixels, a click of the tool snaps to it, as a hover.
const SNAP_PIXELS: f32 = 12.0;

/// How far apart on screen, in pixels, two snaps count as one behind the other.
const STACKED_PIXELS: f32 = 4.0;

fn world(point: Vec3) -> [f64; 3] {
    [point.x, point.y, point.z]
}

impl KetchupApp {
    /// Whether the Dimension or Aligned dimension tool has parts to dimension.
    pub(crate) fn has_a_model_to_dimension(&self) -> bool {
        matches!(
            self.active_tool,
            ActiveTool::UnderlayDimension | ActiveTool::UnderlayAlignedDimension
        ) && self.document.current().occurrences().next().is_some()
    }

    /// Whether the Dimension or Aligned dimension tool dimensions the model, not a drawing:
    /// what the first point was clicked on decides, or before it what is pointed at
    /// (R1223og-SN-5).
    pub(crate) fn dimensions_the_model(&self) -> bool {
        self.has_a_model_to_dimension()
            && if self.gesture.underlay_dimension.is_empty() {
                self.points_at_a_part()
            } else {
                self.gesture.dimensions_model
            }
    }

    /// The point of a part under `pointer` that a click of the Dimension tool on the model
    /// measures to, and that part: the marked one, or with no edge near that of the face
    /// there; none for the third click, which only places the dimension line.
    pub(crate) fn model_dimension_click(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<(Vec3, Option<InstancePath>)> {
        if !self.dimensions_the_model() || self.gesture.underlay_dimension.len() >= 2 {
            return None;
        }
        let on = |snap: &SnapResult| {
            let on_a_part = underlay_of(&snap.reference).is_none();
            let part = on_a_part.then(|| snap.reference.instance_path.clone());
            (snap.position_mm, part)
        };
        let near = self.model_dimension_snap(pointer, rect);
        let marked = || self.marked_snap().map(on);
        near.as_ref().map(on).or_else(marked).or_else(|| {
            let pick = self.pick_result_at_screen(pointer, rect, 0.0)?.primary;
            Some((pick.position_mm, Some(pick.reference.instance_path)))
        })
    }

    /// Keeps the part the next point of a dimension is clicked on, for the point that is
    /// clicked now.
    pub(crate) fn note_dimensioned_part(&mut self, part: Option<InstancePath>) {
        let clicked = self.gesture.underlay_dimension.len();
        if clicked < 2 {
            self.gesture.dimension_parts.resize(clicked, None);
            self.gesture.dimension_parts.push(part);
        }
    }

    /// The parts the two points clicked are on, for the dimension to follow; an end on none
    /// stays where it is. `None` while such a part is being evaluated, as what is at the point
    /// is not known then.
    fn dimension_anchors(&self, points_mm: [[f64; 3]; 2]) -> Option<DimensionAnchors> {
        let snapshot = self.document.current();
        let bodies = self.bodies_to_measure(&snapshot);
        let mut anchors = DimensionAnchors::default();
        let ends = [&mut anchors.from, &mut anchors.to];
        for ((end, point), part) in
            (ends.into_iter().zip(points_mm)).zip(&self.gesture.dimension_parts)
        {
            let Some(part) = part else { continue };
            *end = match anchor_at(&snapshot, &bodies, part, point) {
                Ok(anchor) => Some(anchor),
                Err(NoAnchor::NotEvaluated) if self.awaits_bodies(&snapshot) => return None,
                Err(NoAnchor::NotEvaluated | NoAnchor::Nothing) => None,
            };
        }
        Some(anchors)
    }

    /// The corner or edge of a part near `pointer` the Dimension tool measures to and marks.
    /// Of corners that lie one behind another on screen, as the top and bottom corner of a
    /// part seen from above, the one in view.
    pub(crate) fn model_dimension_snap(&self, pointer: Pos2, rect: Rect) -> Option<SnapResult> {
        if !self.dimensions_the_model() || self.gesture.underlay_dimension.len() >= 2 {
            return None;
        }
        let snaps = self.scene_snaps_near(pointer, rect, SNAP_PIXELS);
        let rank = snaps.iter().map(|(_, snap)| snap.score().kind_rank).min()?;
        let snaps = snaps
            .into_iter()
            .filter(|(_, snap)| snap.score().kind_rank == rank)
            .collect::<Vec<_>>();
        let nearest = snaps
            .iter()
            .map(|(distance, _)| *distance)
            .fold(f32::INFINITY, f32::min);
        let forward = Vec3::new(
            -f64::from(self.camera.yaw.sin() * self.camera.pitch.sin()),
            -f64::from(self.camera.yaw.cos() * self.camera.pitch.sin()),
            -f64::from(self.camera.pitch.cos()),
        );
        snaps
            .into_iter()
            .filter(|(distance, _)| *distance <= nearest + STACKED_PIXELS)
            .map(|(_, snap)| snap)
            .min_by(|a, b| {
                let depth = |snap: &SnapResult| point_depth(snap.position_mm, forward);
                depth(a).total_cmp(&depth(b))
            })
    }

    /// The way the line of a dimension from `from` to `to` is set off where the ground is
    /// seen from its edge: across the view, so it can be put where the pointer is; `None`
    /// where the level way every other dimension has does (R1223og-SN-4).
    fn dimension_set_off(&self, from: [f64; 3], to: [f64; 3]) -> Option<[f64; 3]> {
        let facing = Vec3::from(self.plane_facing_view()?.normal);
        let level = DimensionLayout::new(from, to, 0.0, None);
        let across = cross(facing, Vec3::from(level.along));
        // Measured straight into the view, it has no way across it.
        if length(across) <= APPROXIMATION {
            return None;
        }
        let across = across * (1.0 / length(across));
        let same = dot(across, Vec3::from(level.across)).abs() >= 1.0 - ROUNDING;
        (!same).then(|| across.to_array())
    }

    /// Where the third click of the Dimension tool on the model puts the dimension line: a
    /// corner to line up with, or the point under the pointer in the plane the dimension
    /// is drawn in.
    pub(crate) fn dimension_line_point_at_screen(&self, pointer: Pos2, rect: Rect) -> Option<Vec3> {
        let [first, second] = self.gesture.underlay_dimension.get(..2)? else {
            return None;
        };
        if !self.dimensions_the_model() {
            return None;
        }
        if let Some(marked) = self.marked_point() {
            return Some(marked);
        }
        if self.plane_facing_view().is_none() {
            return self.screen_to_plane(pointer, rect, first.z);
        }
        let (from, to) = (world(*first), world(*second));
        let layout = DimensionLayout::new(from, to, 0.0, self.dimension_set_off(from, to));
        let frame = WorkplaneFrame {
            origin_mm: from,
            x_axis: layout.along,
            y_axis: layout.across,
            normal: cross(Vec3::from(layout.along), Vec3::from(layout.across)).to_array(),
        };
        self.screen_to_workplane(pointer, rect, frame)
    }

    /// The ways along and across the line of a dimension of the model from `first` to
    /// `second`.
    pub(crate) fn model_dimension_axes(&self, first: Vec3, second: Vec3) -> [Vec3; 2] {
        let (from, to) = (world(first), world(second));
        let layout = DimensionLayout::new(from, to, 0.0, self.dimension_set_off(from, to));
        [layout.along, layout.across].map(Vec3::from)
    }

    /// The dimension of the two points clicked with its line through `point`; none before
    /// both are clicked or when they lie on one spot.
    fn model_dimension_through(&self, point: Vec3) -> Option<Annotation> {
        let [first, second] = self.gesture.underlay_dimension.get(..2)? else {
            return None;
        };
        let (from_mm, to_mm) = (world(*first), world(*second));
        let across = self.dimension_set_off(from_mm, to_mm);
        let layout = DimensionLayout::new(from_mm, to_mm, 0.0, across);
        if layout.value_mm < MIN_DIMENSION_MM {
            return None;
        }
        let offset_mm = dot(point - *first, Vec3::from(layout.across));
        let snapshot = self.document.current();
        let taken = |name: &str| snapshot.annotations().iter().any(|a| a.name == name);
        let name = (1_u64..)
            .map(|number| {
                self.catalog.format(
                    "model-dimension-name",
                    &BTreeMap::from([("number", number.to_string())]),
                )
            })
            .find(|name| !taken(name))?;
        Some(Annotation {
            name,
            tags: BTreeSet::new(),
            mark: AnnotationMark::Dimension {
                from_mm,
                to_mm,
                offset_mm,
                height_mm: TEXT_HEIGHT_MM,
                across,
                anchors: None,
            },
        })
    }

    /// The third click of the Dimension tool on the model at `point`: puts the dimension
    /// into the document as one Undo step and readies the tool for the next one.
    pub(crate) fn draw_model_dimension(&mut self, point: Vec3) -> bool {
        let Some((value, mut dimension)) = self
            .model_dimension_through(point)
            .and_then(|dimension| Some((dimension.text()?, dimension)))
        else {
            self.digest = self.catalog.text("digest-underlay-dimension-points-apart");
            return false;
        };
        let mut follows = false;
        if let AnnotationMark::Dimension {
            from_mm,
            to_mm,
            anchors,
            ..
        } = &mut dimension.mark
        {
            let Some(found) = self.dimension_anchors([*from_mm, *to_mm]) else {
                self.digest = self.catalog.text("digest-model-dimension-wait");
                return false;
            };
            let ends = found.ends().count();
            follows = ends == 2;
            *anchors = (ends > 0).then(|| Box::new(found));
        }
        self.gesture.underlay_dimension.clear();
        self.status_key = "status-underlay-dimension-first";
        let mut annotations = self.document.current().annotations().to_vec();
        annotations.push(dimension);
        let batch = CommandBatch::new(vec![CanonicalCommand::SetAnnotations { annotations }]);
        match self.apply_batch_with_work_recovery(&batch) {
            Ok(()) => {
                self.digest = self.catalog.format(
                    if follows {
                        "digest-model-dimension-drawn"
                    } else {
                        "digest-model-dimension-drawn-fixed"
                    },
                    &BTreeMap::from([("value", value)]),
                );
                true
            }
            Err(error) => {
                self.digest = error.to_string();
                false
            }
        }
    }

    /// With both points clicked, the dimension the next click at `cursor` would put, in
    /// green.
    pub(crate) fn paint_model_dimension_preview(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        cursor: Vec3,
    ) -> bool {
        let Some(dimension) = self.model_dimension_through(cursor) else {
            return false;
        };
        let value = dimension.text();
        let Some(drawn) = self.drawn_annotation(painter.ctx(), rect, &dimension, value) else {
            return false;
        };
        paint_drawn_annotation(painter, drawn, Color32::from_rgb(40, 190, 70));
        true
    }
}
