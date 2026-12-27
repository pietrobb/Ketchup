//! Fillet, Chamfer and Shell: what a click picks while one of them is the tool, and the edit
//! previewed for the picks and the value of the value box. The solid of that edit is drawn by
//! `live_exact_preview`.
use super::screen_projector::mesh_index;
use super::tool_snaps::is_flat_shape;
use crate::*;

/// What is picked for a finish of `kind`.
const fn picks_of(kind: GeneralFinishKind) -> TopologicalElementKind {
    match kind {
        GeneralFinishKind::Shell => TopologicalElementKind::Face,
        GeneralFinishKind::Fillet | GeneralFinishKind::Chamfer => TopologicalElementKind::Edge,
    }
}

impl KetchupApp {
    /// Which of the three tools is active.
    pub(crate) fn finish_kind(&self) -> Option<GeneralFinishKind> {
        match self.active_tool {
            ActiveTool::Shell => Some(GeneralFinishKind::Shell),
            ActiveTool::Fillet => Some(GeneralFinishKind::Fillet),
            ActiveTool::Chamfer => Some(GeneralFinishKind::Chamfer),
            _ => None,
        }
    }

    /// Whether the active tool takes edges of a solid and nothing else.
    pub(crate) fn picks_solid_edges(&self) -> bool {
        self.finish_kind().map(picks_of) == Some(TopologicalElementKind::Edge)
    }

    /// Backspace in Shell, Fillet or Chamfer edits the value the box shows for the next edge or
    /// face, as it does once a value is being typed, and does not delete the part.
    pub(crate) fn edit_finish_value(&mut self, context: &egui::Context, typing: bool) {
        let edits = !typing
            && self.finish_kind().is_some()
            && context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace));
        if edits {
            self.value_box.input.pop();
            self.value_box.focus = true;
            self.preview_typed_value();
        }
    }

    /// Whether edges or faces are picked in one of the three tools.
    pub(crate) fn finish_picks_open(&self) -> bool {
        self.finish_kind().is_some() && !self.selection.topological.is_empty()
    }

    /// Starts the tool just chosen: it offers a value and takes over what is selected when it
    /// can work on that.
    pub(crate) fn begin_finish_tool(&mut self) {
        let Some(kind) = self.finish_kind() else {
            return;
        };
        let offered = if kind == GeneralFinishKind::Shell {
            "2"
        } else {
            "1"
        };
        self.offer_finish_value(offered.to_owned());
        if self
            .selected_general_finish_target(picks_of(kind))
            .is_none()
        {
            self.selection.clear_faces();
        }
        self.refresh_general_finish_preview();
    }

    fn offer_finish_value(&mut self, value: String) {
        self.value_box.input.clone_from(&value);
        self.solid_tools.finish_offer = value;
    }

    /// The edge a click of Fillet or Chamfer takes at `pointer` where `nearest` is the nearest
    /// one. Where parts lie flush their edges are one line: it is the edge of the part already
    /// picked on, otherwise of the part pointed at, which Tab changes.
    pub(crate) fn finish_edge_snap(
        &self,
        nearest: SnapResult,
        pointer: Pos2,
        rect: Rect,
    ) -> SnapResult {
        /// How much farther, in points, an edge may lie and still be the same line.
        const SAME_LINE: f32 = 0.5;
        if !self.picks_solid_edges() || nearest.kind != SnapKind::Edge {
            return nearest;
        }
        let picked = (self.selection.topological.first()).map(|(picked, _)| &picked.instance_path);
        let pointed = (self.hover.target.as_ref()).map(|hit| &hit.instance_path);
        let near = self.scene_snaps_near(pointer, rect, 8.0);
        let reach = (near.iter())
            .filter(|(_, snap)| snap.reference == nearest.reference)
            .map(|(distance, _)| *distance)
            .fold(f32::INFINITY, f32::min)
            + SAME_LINE;
        let of = |part: Option<&InstancePath>| {
            (near.iter())
                .filter(|(distance, snap)| {
                    snap.kind == SnapKind::Edge
                        && *distance <= reach
                        && Some(&snap.reference.instance_path) == part
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, snap)| snap.clone())
        };
        of(picked).or_else(|| of(pointed)).unwrap_or(nearest)
    }

    /// The edge or face a click takes now.
    fn hovered_finish_pick(&self) -> Option<&SelectionId> {
        if self.picks_solid_edges() {
            let snap = self.hover.snap.as_ref()?;
            return (snap.kind == SnapKind::Edge).then_some(&snap.reference);
        }
        self.hover.target.as_ref().filter(|hit| {
            matches!(
                hit.element,
                ElementId::Face { .. } | ElementId::TopologicalFace(_)
            )
        })
    }

    /// Adds what is under the pointer to the picks, or takes it back when it is one of them.
    /// A click that takes nothing says why and leaves the picks.
    pub(crate) fn press_finish_tool(&mut self, pointer: Pos2, rect: Rect) {
        let Some(hit) = (self.hovered_finish_pick().or(self.hover.target.as_ref())).cloned() else {
            return;
        };
        if self.refuse_face_out_of_reach(&hit.instance_path) {
            return;
        }
        let takes = self.hovered_finish_pick() == Some(&hit);
        let picked =
            (takes.then(|| self.topological_selection_at_screen(pointer, rect, &hit))).flatten();
        let Some(picked) = picked else {
            self.digest = self.catalog.text(self.no_finish_pick_key(&hit));
            return;
        };
        let other_part = (self.selection.topological.first())
            .is_some_and(|(first, _)| first.instance_path != hit.instance_path);
        if other_part || !self.selection.select_topological(hit, picked, true) {
            self.digest = self.catalog.text(if other_part {
                "error-finish-other-part"
            } else {
                "error-finish-too-many"
            });
            return;
        }
        self.end_transform_correction();
        if self.finish_picks_open() {
            self.refresh_general_finish_preview();
        } else {
            self.tool_preview.close::<GeneralFinishPreview>();
            self.status_key = "status-ready";
            self.say_active_tool();
        }
    }

    /// Why a click on `hit` picks nothing.
    fn no_finish_pick_key(&self, hit: &SelectionId) -> &'static str {
        self.unpickable_key(hit)
            .unwrap_or_else(|| self.finish_asks_for_key())
    }

    /// Why the part of `hit` has no edges or faces to pick now; `None` when it has.
    pub(crate) fn unpickable_key(&self, hit: &SelectionId) -> Option<&'static str> {
        let snapshot = self.document.current();
        let definition = snapshot.definition(hit.definition_id);
        let is_mesh = (definition.iter())
            .flat_map(|definition| definition.feature_ids())
            .filter_map(|id| snapshot.feature(*id))
            .any(|feature| matches!(feature.kind(), FeatureKind::MeshBody(_)));
        if is_mesh {
            return Some("error-finish-mesh");
        }
        let calculated = (self.topology_results_for_snapshot(&snapshot))
            .is_some_and(|results| results.get_render(&snapshot, hit.definition_id).is_some());
        (definition.is_some() && !calculated && !is_flat_shape(&snapshot, hit.definition_id))
            .then_some("status-exact-pending")
    }

    /// What to click first.
    pub(crate) fn finish_asks_for_key(&self) -> &'static str {
        if self.picks_solid_edges() {
            "digest-finish-pick-edge"
        } else {
            "digest-finish-pick-face"
        }
    }

    /// Drops the picks and their preview; the tool goes on with the value it offered.
    pub(crate) fn drop_finish_picks(&mut self) -> bool {
        let open = self.finish_picks_open();
        if open {
            self.tool_preview.close::<GeneralFinishPreview>();
            self.exact.live.clear();
            self.selection.clear();
            self.value_box
                .input
                .clone_from(&self.solid_tools.finish_offer);
            self.status_key = "status-ready";
        }
        open
    }

    /// Keeps the picks and their preview over a change of the document that left the part
    /// picked as it was, such as hiding or renaming another one: the edit is planned again for
    /// the document as it is now. A pick that is gone leaves all of them to be dropped.
    pub(crate) fn carry_finish_picks(&mut self, snapshot: &Snapshot) {
        let picks = &self.selection.topological;
        if !self.finish_picks_open() || picks.iter().all(|(_, pick)| pick.is_current(snapshot)) {
            return;
        }
        self.rebind_exact_results(snapshot);
        let carried = (self.selection.topological.iter())
            .map(|(hit, pick)| {
                let pick = pick.carried_to(snapshot, &self.exact.topology_results)?;
                Ok((hit.clone(), pick))
            })
            .collect::<Result<Vec<_>, ketchup_interaction::exact_projection::TopologicalPickError>>(
            );
        match carried {
            Ok(carried) => self.selection.topological = carried,
            Err(error) => {
                ketchup_rejection::log!("the finish picks ended with the edit: {error:?}");
                return;
            }
        }
        if self.tool_preview.get::<GeneralFinishPreview>().is_some() {
            let said = self.digest.clone();
            self.exact.live.follow(snapshot.revision_id());
            self.refresh_general_finish_preview();
            // What the change says of itself stays in the status line.
            self.digest = said;
        }
    }

    /// Goes on after a finish was made: the next picks get the same value.
    pub(crate) fn finish_again(&mut self) {
        self.offer_finish_value(self.value_box.input.clone());
        self.selection.clear_faces();
        self.status_key = "status-ready";
    }

    /// Whether the edit previewed was planned for the document and the picks of now. The value
    /// it was planned for is checked by [`Self::general_finish_preview_is_current`] on Enter.
    pub(crate) fn finish_preview_stands(&self) -> bool {
        let Some(preview) = self.tool_preview.get::<GeneralFinishPreview>() else {
            return true;
        };
        let source = &preview.plan.source;
        let snapshot = self.document.current();
        source.source_document_id == snapshot.document_id()
            && source.source_revision == snapshot.revision_id()
            && Some(source.kind) == self.finish_kind()
            && source.source_primary == self.selection.primary
            && source.source_groups == self.selection.groups
            && source.edit_context == self.selection.edit_context
            && (source.topological_selections.iter()).eq(self
                .selection
                .topological
                .iter()
                .map(|(_, pick)| pick))
    }

    /// Marks the edge a click takes, and the face a click takes where the solid previewed is
    /// drawn instead of the part it belongs to.
    pub(crate) fn paint_hovered_finish_pick(&self, painter: &egui::Painter, rect: Rect) {
        let Some(hit) = self.finish_kind().and_then(|_| self.hovered_finish_pick()) else {
            return;
        };
        if self.picks_solid_edges() {
            let stroke = Stroke::new(3.0_f32, viewport_feedback::HOVERED_OUTLINE);
            for path in self.topological_edge_paths(&[hit], false) {
                let points = path.into_iter().map(|point| self.project(point, rect));
                painter.add(egui::Shape::line(points.collect(), stroke));
            }
            return;
        }
        if self.live_preview_solid().is_none() {
            return;
        }
        let snapshot = self.document.current();
        let projection = self.hover.projection_cache.borrow();
        let part = projection.as_ref().and_then(|cache| {
            (cache.canonical.occurrences().iter())
                .find(|part| part.instance_path == hit.instance_path)
        });
        let package = self.exact.results.get_render(&snapshot, hit.definition_id);
        let (Some(package), Some(part)) = (package, part) else {
            return;
        };
        let forward = self.camera_basis().2;
        let transform = part.canonical_world_transform;
        let placed = self.placed_overlay(part, package, transform, (rect, forward), (false, false));
        let Some((overlay, _)) = placed else {
            return;
        };
        let mut mesh = egui::Mesh::default();
        for index in overlay.triangles(false, &[&hit.element]) {
            let corners = package.triangles()[index].vertex_indices;
            let corners = corners.map(|vertex| overlay.vertices.world_mm[mesh_index(vertex)]);
            if let Some(polygon) = self.section_polygon(&corners, rect) {
                viewport_feedback::add_filled_polygon(
                    &mut mesh,
                    polygon.points(),
                    viewport_feedback::HOVER_FILL,
                );
            }
        }
        if !mesh.indices.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }
    }

    /// The finish that the model cannot hold, whatever the cause.
    fn no_such_finish(&self) -> Rejection {
        let reason = self.catalog.text("error-exact-other");
        (self.catalog).refusal_with(
            "digest-exact-refused",
            &BTreeMap::from([("reason", reason)]),
        )
    }

    /// What a finish of `kind` starts from: the picks and the solid they are of.
    fn general_finish_source_plan(
        &self,
        kind: GeneralFinishKind,
    ) -> Result<GeneralFinishSourcePlan, Rejection> {
        // The picks of a part whose solid is still calculated name nothing yet.
        let pending = || self.catalog.refusal("status-exact-pending");
        let selection = self.selection.primary.as_ref().ok_or_else(pending)?;
        let (definition_id, target_feature_id, topological_selections, _) =
            (self.selected_general_finish_target(picks_of(kind))).ok_or_else(pending)?;
        let snapshot = self.document.current();
        let target = snapshot.feature(target_feature_id).ok_or_else(pending)?;
        let target_feature_kind = target.kind().clone();
        let world_transform = snapshot
            .resolve_instance_path(&selection.instance_path)
            .map_err(|error| self.no_such_finish().caused_by(error))?
            .world_transform;
        let exact_graph =
            ExactBRepGraph::from_snapshot(&snapshot, definition_id, target_feature_id)
                .map_err(|error| self.no_such_finish().caused_by(error))?;
        Ok(GeneralFinishSourcePlan {
            source_document_id: snapshot.document_id(),
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            definition_id,
            target_feature_id,
            target_feature_kind,
            topological_selections,
            kind,
            world_transform,
            exact_graph,
        })
    }

    /// The edit of the document that makes the finish of `source` with the value typed.
    fn derive_general_finish_preview(
        &self,
        source: GeneralFinishSourcePlan,
        amount_input: &str,
    ) -> Result<GeneralFinishPreview, Rejection> {
        let invalid = || (self.catalog).refusal("digest-general-finish-invalid-amount");
        let amount_mm = parse_distance_mm(amount_input, self.window.decimal)
            .filter(|amount| *amount > 0.0)
            .ok_or_else(invalid)?;
        let dimension = Dimension::new(amount_input.to_owned(), amount_mm)
            .map_err(|error| invalid().caused_by(error))?;
        let snapshot = self.document.current();
        let last = snapshot.features().map(|feature| feature.id().0).max();
        let generated_feature_id = (last.unwrap_or(0).checked_add(1))
            .map(FeatureId)
            .ok_or_else(|| self.no_such_finish())?;
        let references = source
            .topological_selections
            .iter()
            .map(|selection| {
                selection
                    .resolve_current(&snapshot, &self.exact.topology_results)
                    .map(|resolved| resolved.reference)
                    .map_err(|error| self.no_such_finish().caused_by(error))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let feature_kind =
            plan_topology_finish_kind(source.kind, source.target_feature_id, references, dimension)
                .ok_or_else(|| self.no_such_finish())?;
        let name_key = match source.kind {
            GeneralFinishKind::Shell => "model-shell-feature",
            GeneralFinishKind::Fillet => "model-fillet-feature",
            GeneralFinishKind::Chamfer => "model-chamfer-feature",
        };
        let command = CanonicalCommand::CreateFeature {
            id: generated_feature_id,
            definition_id: source.definition_id,
            name: self.catalog.text(name_key),
            kind: feature_kind,
        };
        let batch = CommandBatch::new(vec![command.clone()]);
        let preview_snapshot = (self.document.preview_batch(&batch))
            .map_err(|error| self.no_such_finish().caused_by(error))?;
        let exact_graph = ExactBRepGraph::from_snapshot(
            &preview_snapshot,
            source.definition_id,
            generated_feature_id,
        )
        .map_err(|error| self.no_such_finish().caused_by(error))?;
        Ok(GeneralFinishPreview {
            plan: GeneralFinishPreviewPlan {
                source,
                generated_feature_id,
                amount_mm_bits: amount_mm.to_bits(),
                command,
                exact_graph,
            },
            batch,
        })
    }

    /// Previews the finish of what is picked by the value of the value box. When there is
    /// none, the status line says why.
    pub(crate) fn refresh_general_finish_preview(&mut self) -> bool {
        self.tool_preview.close::<GeneralFinishPreview>();
        let Some(kind) = (self.finish_kind()).filter(|_| self.finish_picks_open()) else {
            return false;
        };
        let preview = (self.general_finish_source_plan(kind))
            .and_then(|source| self.derive_general_finish_preview(source, &self.value_box.input));
        match preview {
            Ok(preview) => self.tool_preview.open(preview),
            Err(refusal) => {
                ketchup_rejection::log!("no finish: {}", refusal.causes().join(": "));
                self.digest = refusal.reason_text().to_owned();
                return false;
            }
        }
        self.status_key = "status-general-finish-preview";
        self.preview_changed();
        self.report_previewed_solid();
        true
    }

    #[must_use]
    pub fn general_finish_preview_parameters(
        &self,
    ) -> Option<(FeatureId, TopologicalElementRef, GeneralFinishKind, f64)> {
        let (target, references, kind, amount) =
            self.general_finish_preview_selection_parameters()?;
        Some((target, references.into_iter().next()?, kind, amount))
    }

    /// Whether the edit previewed is the one the picks and the value give now, planned again.
    #[must_use]
    pub fn general_finish_preview_is_current(&self) -> bool {
        let Some(preview) = self.tool_preview.get::<GeneralFinishPreview>() else {
            return false;
        };
        let planned = self.finish_kind().map(|kind| {
            (self.general_finish_source_plan(kind)).and_then(|source| {
                self.derive_general_finish_preview(source, &self.value_box.input)
            })
        });
        matches!(planned, Some(Ok(now)) if now.plan == preview.plan && now.batch == preview.batch)
    }
}
