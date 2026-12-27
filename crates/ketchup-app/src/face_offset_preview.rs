//! The exact preview of a Push/Pull on an exact face: the offset body is
//! evaluated in the background while the user drags or types, drawn as a
//! swept guide until it arrives, and committed with its exact result.
use super::*;
use crate::planar_push_pull::planar_face;

pub(super) struct FaceOffsetDragMesh {
    pub(super) definition_id: DefinitionId,
    pub(super) caps: Vec<[Vec3; 3]>,
    pub(super) walls: Vec<[Vec3; 4]>,
    pub(super) distance_mm: f64,
}

impl KetchupApp {
    /// Whether the open preview is a Push/Pull of a picked face of an evaluated body, whose
    /// exact solid is asked for. A bare polygon profile previews as its own prism.
    pub(super) fn previews_face_offset(&self) -> bool {
        self.tool_preview
            .get::<EphemeralBoxPreview>()
            .is_some_and(|preview| preview.plan.source.topological_reference.is_some())
    }

    /// The document with the face moved and the shape it belongs to.
    pub(super) fn face_offset_edit(&self) -> Option<(Snapshot, DefinitionId)> {
        let preview = self.tool_preview.get::<EphemeralBoxPreview>()?;
        let proposal = self.push_pull.smart_proposal.as_ref()?;
        let definition_id = preview.plan.source.target.definition_id;
        Some((proposal.preview(&self.document)?, definition_id))
    }

    pub(super) fn report_face_offset_failure(&mut self, refusal: &Rejection) {
        ketchup_rejection::log!("Push/Pull refused: {}", refusal.causes().join(": "));
        self.status_key = "status-preview";
        self.digest = self.catalog.format(
            "digest-push-pull-exact-failed",
            &BTreeMap::from([("reason", refusal.reason_text().to_owned())]),
        );
    }

    /// The status line of a Push/Pull of `distance_mm` that is committed.
    pub(super) fn exact_value_digest(&self, distance_mm: f64) -> String {
        self.with_outline_at_the_edge(self.catalog.format(
            "digest-exact-value-applied",
            &BTreeMap::from([("value", format_signed_mm(distance_mm))]),
        ))
    }

    /// The shape the open Push/Pull preview changes, for a part no program line owns.
    pub(super) fn push_pull_changed_shape(&self) -> Option<DefinitionId> {
        if let Some(preview) = self.tool_preview.get::<EphemeralBoxPreview>() {
            return Some(preview.plan.source.target.definition_id);
        }
        self.tool_preview
            .get::<drawn_shape::DrawnShapePreview>()?
            .changed_definition()
    }

    /// Confirms an exact-face Push/Pull with its exact offset; one that is still being
    /// evaluated is confirmed by the frame that finds it done. A preview whose
    /// evaluation failed (a worker that timed out on a loaded machine) is evaluated
    /// again.
    pub(super) fn confirm_face_offset_preview(&mut self) -> bool {
        if !self.has_preview() {
            return false;
        }
        let preview = self.tool_preview.get::<EphemeralBoxPreview>().cloned();
        let Some(((snapshot, definition_id), preview)) = self.face_offset_edit().zip(preview)
        else {
            self.status_key = "error-preview-stale";
            return false;
        };
        let evaluation = match self.calculated_candidate(snapshot.clone(), definition_id) {
            Ok(Some(evaluation)) => evaluation,
            Ok(None) => {
                self.status_key = "error-preview-stale";
                return false;
            }
            Err(refusal) => {
                if !self.report_calculating(&refusal) {
                    self.report_face_offset_failure(&refusal);
                }
                return false;
            }
        };
        if let Some(failure) = evaluation.failure.clone() {
            let refusal = self.exact_refusal(&evaluation, failure);
            self.report_face_offset_failure(&refusal);
            return false;
        }
        let target = preview.plan.source.target.clone();
        let distance_mm = f64::from_bits(preview.plan.distance_mm_bits);
        let face = self
            .selected_planar_face(&target)
            .map(|face| (preview.plan.source.clone(), face));
        let rule_program = match self.rewrite_program_push_pull(&preview.plan.source, distance_mm) {
            Ok(source) => source,
            Err(error) => {
                self.digest = error.reason_text().to_owned();
                return false;
            }
        };
        let Some(proposal) = self.push_pull.smart_proposal.take() else {
            return false;
        };
        if self
            .commit_candidate(&snapshot, Some(&evaluation), move |document| {
                proposal
                    .commit(document)
                    .map_err(|error| failed("face_offset.commit", error))?;
                if let Some(source) = rule_program {
                    document
                        .bind_rule_program(source)
                        .map_err(|error| failed("face_offset.bind_program", error))?;
                }
                Ok(())
            })
            .is_err()
        {
            return false;
        }
        self.clear_ephemeral_edit_state();
        self.start_scene_part_snaps();
        // The pushed face stays selected, as a box face does: on the exact
        // result it is the face moved by the distance along its normal.
        let moved = face.as_ref().and_then(|(_, face)| {
            self.exact_face_on_plane(
                &target,
                face.normal,
                dot(face.origin, face.normal) + distance_mm,
            )
        });
        match moved {
            Some((selection, topological)) => {
                self.selection.clear();
                self.selection
                    .select_topological(selection.clone(), topological, false);
                self.remember_push_pull(selection, face, distance_mm);
            }
            None => {
                self.remember_push_pull(target, face, distance_mm);
                self.selection.clear();
            }
        }
        self.render.plan = None;
        self.status_key = "status-ready";
        self.digest = self.exact_value_digest(distance_mm);
        self.note_changed_copies_of([&definition_id]);
        true
    }

    pub(super) fn face_offset_drag_mesh(&self) -> Option<FaceOffsetDragMesh> {
        let preview = self.tool_preview.get::<EphemeralBoxPreview>()?;
        let source = &preview.plan.source;
        let reference = source.topological_reference.as_ref()?;
        if !self.has_preview() || self.live_preview_solid().is_some() {
            return None;
        }
        let world_face = self.selected_planar_face(&source.target)?;
        let snapshot = self.document.current();
        let package = self
            .exact
            .topology_results
            .get_render(&snapshot, source.target.definition_id)?;
        let local_face = planar_face(package, reference, Transform::identity())?;
        let distance_mm = f64::from_bits(preview.plan.distance_mm_bits);
        let offset = local_face.normal * (distance_mm / world_face.local_to_world_scale);
        let point = |index: u32| {
            let [x, y, z] = package.vertices()[index as usize].position_mm;
            Vec3::new(x, y, z)
        };
        let mut caps = Vec::new();
        let mut edges = BTreeMap::<[u32; 2], ([u32; 2], usize)>::new();
        for (index, triangle) in package.triangles().iter().enumerate() {
            if package.topological_reference_for_triangle(index) != Some(reference) {
                continue;
            }
            caps.push(triangle.vertex_indices.map(|index| point(index) + offset));
            let [a, b, c] = triangle.vertex_indices;
            for edge in [[a, b], [b, c], [c, a]] {
                let mut key = edge;
                key.sort_unstable();
                edges.entry(key).or_insert((edge, 0)).1 += 1;
            }
        }
        // Sweep the actual tessellated face, including inner wires. Interior
        // triangulation edges are not walls. This is the same prism operand as
        // OCCT Fuse/Cut, not a claim that the Boolean result is already evaluated.
        let walls = edges
            .into_values()
            .filter(|(_, uses)| *uses == 1)
            .map(|(edge, _)| {
                let [a, b] = edge.map(point);
                [a, b, b + offset, a + offset]
            })
            .collect();
        Some(FaceOffsetDragMesh {
            definition_id: source.target.definition_id,
            caps,
            walls,
            distance_mm,
        })
    }

    pub(super) fn paint_face_offset_guide(&self, painter: &egui::Painter, rect: Rect) {
        let Some(mesh) = self.face_offset_drag_mesh() else {
            return;
        };
        let color = if mesh.distance_mm > 0.0 {
            Color32::from_rgb(80, 206, 190)
        } else {
            Color32::from_rgb(240, 130, 90)
        };
        let forward = Vec3::new(
            f64::from(self.camera.yaw.sin() * self.camera.pitch.sin()),
            f64::from(self.camera.yaw.cos() * self.camera.pitch.sin()),
            -f64::from(self.camera.pitch.cos()),
        );
        let mut surfaces = Vec::new();
        let mut outlines = Vec::new();
        for occurrence in self
            .document
            .current()
            .scene_query()
            .into_iter()
            .filter(|item| item.visible && item.definition_id == mesh.definition_id)
        {
            let world = |p| transform_model_point(occurrence.transform, p);
            for cap in &mesh.caps {
                surfaces.push((cap.map(world).to_vec(), 110));
            }
            for wall in &mesh.walls {
                let points = wall.map(world);
                surfaces.push((points.to_vec(), 45));
                outlines.extend([[points[2], points[3]], [points[0], points[3]]]);
            }
        }
        let depth = |points: &[Vec3]| {
            points.iter().map(|p| point_depth(*p, forward)).sum::<f64>() / points.len() as f64
        };
        surfaces.sort_by(|(a, _), (b, _)| depth(b).total_cmp(&depth(a)));
        let mut fill = egui::Mesh::default();
        for (points, alpha) in surfaces {
            let projected = points
                .iter()
                .map(|p| self.project(*p, rect))
                .collect::<Vec<_>>();
            if projected_polygon_has_area(&projected) {
                super::viewport_feedback::add_filled_polygon(
                    &mut fill,
                    &projected,
                    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha),
                );
            }
        }
        if !fill.indices.is_empty() {
            painter.add(egui::Shape::mesh(fill));
        }
        for edge in outlines {
            painter.line_segment(
                edge.map(|p| self.project(p, rect)),
                Stroke::new(2.0_f32, color),
            );
        }
    }
}
