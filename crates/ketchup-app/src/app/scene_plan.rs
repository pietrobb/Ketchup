//! The plan of the GPU scene: of the document, or of the document with the exact solid an open
//! tool previews in place of the committed one.
use super::exact_candidate::ExactCandidate;
use super::sweep_tool::SweepPreview;
use super::thread_display::thread_lines;
use crate::drawn_shape::DrawnShapePreview;
use crate::program_evaluation::Lookup;
use crate::renderer::FaceColors;
use crate::*;
use ketchup_application::threads::thread_cylinders;
use std::rc::Rc;

/// The plan of the document with the solid an open tool previews.
pub(crate) struct PreviewPlan {
    solid: Rc<ExactCandidate>,
    /// The exact results of the document it was built over.
    results_stamp: u64,
    plan: Arc<InstancedRenderPlan>,
    awaits_program: bool,
}

impl KetchupApp {
    /// The plan the GPU scene draws of `snapshot`, the document: with the solid the open
    /// tool previews in place of the committed one, if there is one.
    pub(crate) fn scene_plan(&mut self, snapshot: &Snapshot) -> Arc<InstancedRenderPlan> {
        if let Some(plan) = self.preview_scene_plan() {
            return plan;
        }
        self.render.preview_plan = None;
        match self.render.plan.as_ref() {
            Some(plan)
                if plan.is_same_revision(snapshot)
                    && plan.matches_exact_results(snapshot, &self.exact.results)
                    && self.plan_fits_the_view(plan, self.render.plan_awaits_program) =>
            {
                Arc::clone(plan)
            }
            _ => self.rebuild_render_plan(snapshot),
        }
    }

    /// The plan with the solid the open tool previews, built again only for another solid;
    /// the geometry of every other part is the one drawn before.
    fn preview_scene_plan(&mut self) -> Option<Arc<InstancedRenderPlan>> {
        let solid = Rc::clone(self.live_preview_solid()?);
        let results_stamp = self.exact.results.contents_stamp();
        if let Some(preview) = &self.render.preview_plan
            && Rc::ptr_eq(&preview.solid, &solid)
            && preview.results_stamp == results_stamp
            && self.plan_fits_the_view(&preview.plan, preview.awaits_program)
        {
            return Some(Arc::clone(&preview.plan));
        }
        let results = match solid.render_over(&self.exact.results) {
            Ok(results) => results,
            Err(error) => {
                ketchup_rejection::log!("preview not drawn: {}", error.causes().join(": "));
                self.exact.live.clear();
                return None;
            }
        };
        let (plan, awaits_program) =
            self.build_render_plan(&solid.document.current(), Some(&results));
        self.render.preview_plan = Some(PreviewPlan {
            solid,
            results_stamp,
            plan: Arc::clone(&plan),
            awaits_program,
        });
        Some(plan)
    }

    /// The solid previewed for the scene painted without the GPU, which draws the parts of
    /// the document and this one is none yet.
    pub(crate) fn project_previewed_part(
        &self,
        rect: Rect,
        forward: Vec3,
        faces: &mut Vec<ProjectedFace>,
    ) {
        let sweep = (self.tool_preview.get::<SweepPreview>())
            .map(|preview| (preview.occurrence_id, preview.definition_id));
        let grown = (self.tool_preview.get::<DrawnShapePreview>())
            .and_then(DrawnShapePreview::grown_outline);
        let Some(((occurrence_id, definition_id), solid)) =
            sweep.or(grown).zip(self.live_preview_solid())
        else {
            return;
        };
        let placed = (solid.document.current())
            .world_transform_for_occurrence(occurrence_id)
            .zip(solid.package(definition_id));
        let Some((world, package)) = placed else {
            return;
        };
        let corner = |index: u32| {
            let vertex = &package.vertices()[screen_projector::mesh_index(index)];
            transform_model_point(world, Vec3::from(vertex.position_mm))
        };
        for (index, triangle) in package.triangles().iter().enumerate() {
            let corners = triangle.vertex_indices.map(corner);
            let normal = triangle_normal(corners);
            let front = point_depth(normal, forward) < 0.0;
            if !front && !self.paints_back_faces() {
                continue;
            }
            let Some(polygon) = self.section_polygon(&corners, rect) else {
                continue;
            };
            let depths = corners.map(|corner| point_depth(corner, forward));
            faces.push(ProjectedFace {
                selection: SelectionId {
                    definition_id,
                    instance_path: InstancePath::root(occurrence_id),
                    element: ElementId::TopologicalFace(
                        package.triangle_face_ordinal(index).unwrap_or(0),
                    ),
                },
                polygon,
                color: self.section_face_color(front, face_color_from_normal(normal)),
                depth: depths.into_iter().sum::<f64>() / 3.0,
                previewed: true,
                out_of_context: false,
            });
        }
    }

    /// Whether `plan` paints its faces as the view asks and lacks no program threads that
    /// could be drawn now.
    fn plan_fits_the_view(&self, plan: &InstancedRenderPlan, awaits_program: bool) -> bool {
        let evaluated = || {
            self.document.current_rule_program().is_some_and(|program| {
                matches!(self.program_evaluations.try_get(program), Lookup::Ready(_))
            })
        };
        plan.face_colored() == self.view.contains(ViewFlag::DraftAnalysis)
            && !(awaits_program && evaluated())
    }

    /// The instanced plan of `snapshot` with its threads drawn.
    pub(crate) fn rebuild_render_plan(&mut self, snapshot: &Snapshot) -> Arc<InstancedRenderPlan> {
        let (plan, awaits_program) = self.build_render_plan(snapshot, None);
        self.render.plan = Some(Arc::clone(&plan));
        self.render.plan_awaits_program = awaits_program;
        plan
    }

    /// The plan of `snapshot` drawn with `results`, or the document's own, and whether it
    /// waits for the program's evaluation to draw the outside threads of program parts.
    fn build_render_plan(
        &mut self,
        snapshot: &Snapshot,
        results: Option<&ExactResultRegistry>,
    ) -> (Arc<InstancedRenderPlan>, bool) {
        let (threads, awaits_program) = match self.document_threads(snapshot) {
            Some(threads) => (threads, false),
            None => (thread_cylinders(snapshot, None), true),
        };
        let lines = thread_lines(&threads);
        let plan = Arc::new(InstancedRenderPlan::from_snapshot_with_lines(
            snapshot,
            results.unwrap_or(&self.exact.results),
            &lines,
            self.view
                .contains(ViewFlag::DraftAnalysis)
                .then_some(super::draft::draft_face_rgb as FaceColors),
            self.file.container_data.blobs(),
            &mut self.render.cache,
        ));
        (plan, awaits_program)
    }
}
