//! The Dimension tool on the model itself, as in SketchUp (CENTAURY 16438): in a document
//! with parts and no drawing, a click on the first point of a part, one on the second and
//! one where the dimension line goes put a dimension of the document between the two
//! points, their true distance, one Undo step. It is an annotation, no part, so the
//! program driving the model stays and keeps it when it is applied again.

use crate::app::annotations_view::paint_drawn_annotation;
use crate::*;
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
    /// Whether the Dimension or Aligned dimension tool dimensions the model, not a drawing:
    /// the document has parts and no drawing to draw into.
    pub(crate) fn dimensions_the_model(&self) -> bool {
        matches!(
            self.active_tool,
            ActiveTool::UnderlayDimension | ActiveTool::UnderlayAlignedDimension
        ) && self.underlay_draw_target().is_none()
            && !self.has_drawing_to_draw_into()
            && self.document.current().occurrences().next().is_some()
    }

    /// The point of a part under `pointer` that a click of the Dimension tool on the model
    /// measures to, snapped to its corners and edges; none for the third click, which only
    /// places the dimension line. Of corners that lie one behind another on screen, as the
    /// top and bottom corner of a part seen from above, the one in view.
    pub(crate) fn model_dimension_point_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<Vec3> {
        if !self.dimensions_the_model() || self.gesture.underlay_dimension.len() >= 2 {
            return None;
        }
        let snaps = self.scene_snaps_near(pointer, rect, SNAP_PIXELS);
        let Some(rank) = snaps.iter().map(|(_, snap)| snap.score().kind_rank).min() else {
            // With no visible edge, measure the face under the cursor, not the ground plane.
            return self
                .pick_result_at_screen(pointer, rect, 0.0)
                .map(|pick| pick.primary.position_mm);
        };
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
            .map(|(_, snap)| snap.position_mm)
            .min_by(|a, b| point_depth(*a, forward).total_cmp(&point_depth(*b, forward)))
    }

    /// The dimension of the two points clicked with its line through `point`; none before
    /// both are clicked or when they lie on one spot.
    fn model_dimension_through(&self, point: Vec3) -> Option<Annotation> {
        let [first, second] = self.gesture.underlay_dimension.get(..2)? else {
            return None;
        };
        let (from_mm, to_mm) = (world(*first), world(*second));
        let layout = DimensionLayout::new(from_mm, to_mm, 0.0);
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
            },
        })
    }

    /// The third click of the Dimension tool on the model at `point`: puts the dimension
    /// into the document as one Undo step and readies the tool for the next one.
    pub(crate) fn draw_model_dimension(&mut self, point: Vec3) -> bool {
        let Some((value, dimension)) = self
            .model_dimension_through(point)
            .and_then(|dimension| Some((dimension.text()?, dimension)))
        else {
            self.digest = self.catalog.text("digest-underlay-dimension-points-apart");
            return false;
        };
        self.gesture.underlay_dimension.clear();
        self.status_key = "status-underlay-dimension-first";
        let mut annotations = self.document.current().annotations().to_vec();
        annotations.push(dimension);
        let batch = CommandBatch::new(vec![CanonicalCommand::SetAnnotations { annotations }]);
        match self.apply_batch_with_work_recovery(&batch) {
            Ok(()) => {
                self.digest = self.catalog.format(
                    "digest-model-dimension-drawn",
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
        let Some(drawn) = self.drawn_annotation(painter.ctx(), rect, &dimension) else {
            return false;
        };
        paint_drawn_annotation(painter, drawn, Color32::from_rgb(40, 190, 70));
        true
    }
}
