//! Selecting, deselecting and inverting, selection windows, topological selection and deleting the selection.

use crate::*;
use ketchup_application::copies::CopyRoots;
use ketchup_model::document::{HeldPart, PartHolder};

impl KetchupApp {
    #[cfg(feature = "testing")]
    pub fn headless_select_solid_tool_operand(
        &mut self,
        occurrence_id: OccurrenceId,
        keep_tool: bool,
    ) -> bool {
        if self.active_solid_tool_operation().is_none() {
            return false;
        }
        let Some(definition_id) = self
            .document
            .current()
            .occurrence(occurrence_id)
            .map(|occurrence| occurrence.definition_id())
        else {
            return false;
        };
        let selecting_tool = self.solid_tools.target.is_some();
        self.select_solid_tool_occurrence(
            Some(SelectionId {
                definition_id,
                instance_path: InstancePath::root(occurrence_id),
                element: ElementId::Face {
                    axis: Axis::Z,
                    side: Side::Maximum,
                },
            }),
            keep_tool,
        );
        if selecting_tool {
            self.has_occurrence_operation_preview()
        } else {
            self.solid_tools
                .target
                .as_ref()
                .is_some_and(|selection| selection.instance_path.root_occurrence() == occurrence_id)
        }
    }

    pub(crate) fn selected_instance_paths(&self) -> BTreeSet<InstancePath> {
        let mut paths = self.selection.occurrences.clone();
        if let Some(primary) = &self.selection.primary {
            paths.insert(primary.instance_path.clone());
        }
        paths
    }

    pub(crate) fn select_all_instances_source_plan(&self) -> Option<SelectAllInstancesSourcePlan> {
        if !self.selection.groups.is_empty() {
            return None;
        }
        let source_instance_paths = self.selected_instance_paths();
        let source_count = source_instance_paths.len();
        let source_instance_path = (source_count == 1).then(|| {
            source_instance_paths
                .first()
                .expect("one selected instance exists")
                .clone()
        })?;
        let scene = self.active_scene_query();
        let source = scene
            .iter()
            .find(|item| item.instance_path == source_instance_path)?;
        let definition_id = source.definition_id;
        let definition_name = source.definition_name.clone();
        let target_instance_paths = scene
            .into_iter()
            .filter(|item| item.definition_id == definition_id)
            .map(|item| item.instance_path)
            .collect::<BTreeSet<_>>();
        let target_count = target_instance_paths.len();
        (target_count > 1).then_some(SelectAllInstancesSourcePlan {
            source_revision: self.document_revision(),
            source_instance_paths,
            source_count,
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            source_instance_path,
            definition_id,
            definition_name,
            target_instance_paths,
            target_count,
        })
    }

    /// How many parts are selected, in the selected groups the hidden ones too.
    pub(crate) fn selection_count(&self) -> usize {
        // Inside a component the parts are no parts of the document.
        let shown = self.selected_instance_paths().len();
        shown.max(self.selected_parts().ids.len())
    }

    pub(crate) fn correction_selection_is_current(&self, selection: &CorrectionSelection) -> bool {
        self.selected_objects() == selection.objects
            && selection.primary_occurrence_id.is_none_or(|expected| {
                self.selected_move_reference().is_some_and(|selection| {
                    selection.instance_path.is_root()
                        && selection.instance_path.root_occurrence() == expected
                })
            })
    }

    pub(crate) fn deselect_source_plan(&self) -> Option<DeselectSourcePlan> {
        (!self.selection.is_empty() || self.current_mark().is_some()).then(|| DeselectSourcePlan {
            source_revision: self.document_revision(),
            occurrence_paths: self.selection.occurrences.clone(),
            occurrence_count: self.selection.occurrences.len(),
            primary: self.selection.primary.clone(),
            groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
        })
    }

    pub(crate) fn apply_deselect_source_plan(&mut self, plan: DeselectSourcePlan) -> bool {
        if plan.occurrence_count != plan.occurrence_paths.len()
            || self.deselect_source_plan().as_ref() != Some(&plan)
        {
            return false;
        }
        self.end_transform_correction();
        self.selection.clear();
        self.picked_mark = None;
        self.digest = self.catalog.text("digest-selection-cleared");
        true
    }

    pub(crate) fn clear_selection(&mut self) -> bool {
        let Some(plan) = self.deselect_source_plan() else {
            return false;
        };
        self.apply_deselect_source_plan(plan)
    }

    pub(crate) fn bind_topological_selection(
        &self,
        locator: &TopologicalPickLocator,
    ) -> Option<SnapshotBoundTopologicalSelection> {
        let snapshot = self.document.current();
        let topology_results = self.topology_results_for_snapshot(&snapshot)?;
        self.topology_projection(&snapshot)
            .topological_pick_current(&snapshot, topology_results, locator)
            .ok()
    }

    #[doc(hidden)]
    pub fn select_topological_locator(&mut self, locator: TopologicalPickLocator) -> bool {
        self.select_topological_locator_additive(locator, false)
    }

    #[doc(hidden)]
    pub fn select_topological_locator_additive(
        &mut self,
        locator: TopologicalPickLocator,
        additive: bool,
    ) -> bool {
        let Some(topological) = self.bind_topological_selection(&locator) else {
            return false;
        };
        let target = topological.target();
        let element = match locator.kind {
            TopologicalElementKind::Face => self
                .topological_push_pull_face_element(&self.document.current(), &target.reference)
                .unwrap_or(ElementId::Face {
                    axis: Axis::Z,
                    side: Side::Maximum,
                }),
            TopologicalElementKind::Edge => ElementId::Edge(locator.ordinal),
            TopologicalElementKind::Vertex => {
                let Ok(ordinal) = u8::try_from(locator.ordinal) else {
                    return false;
                };
                ElementId::Endpoint(ordinal)
            }
        };
        self.end_transform_correction();
        self.selection.select_topological(
            SelectionId {
                definition_id: target.reference.definition_id,
                instance_path: target.instance_path.clone(),
                element,
            },
            topological,
            additive,
        )
    }

    /// The surface of a definition placed by `transform`: its exact solid, its mesh, or the
    /// box that stands for it.
    fn selection_window_mesh(
        &self,
        snapshot: &Snapshot,
        definition_id: DefinitionId,
        transform: Transform,
        packages: &[Arc<ExactBodyPackage>],
    ) -> Option<(Vec<Vec3>, Vec<[usize; 3]>)> {
        let placed = |[x, y, z]: [f64; 3]| transform_model_point(transform, Vec3::new(x, y, z));
        let corners = |triangle: &[u32; 3]| triangle.map(|index| index as usize);
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        for package in packages {
            let offset = vertices.len();
            vertices.extend((package.vertices().iter()).map(|vertex| placed(vertex.position_mm)));
            triangles.extend(
                (package.triangles().iter())
                    .map(|triangle| corners(&triangle.vertex_indices).map(|index| offset + index)),
            );
        }
        if !vertices.is_empty() && !triangles.is_empty() {
            return Some((vertices, triangles));
        }
        let mesh = snapshot.definition(definition_id).and_then(|definition| {
            definition.feature_ids().iter().find_map(|feature_id| {
                match snapshot.feature(*feature_id)?.kind() {
                    FeatureKind::MeshBody(mesh) => Some(mesh),
                    _ => None,
                }
            })
        });
        if let Some(mesh) = mesh {
            return Some((
                mesh.vertices_mm.iter().copied().map(placed).collect(),
                mesh.triangles.iter().map(corners).collect(),
            ));
        }
        if let Some((vertices, triangles)) =
            renderer::canonical_definition_fallback_mesh(snapshot, definition_id)
        {
            return Some((
                vertices.into_iter().map(placed).collect(),
                triangles.iter().map(corners).collect(),
            ));
        }
        let [minimum, maximum] =
            self.definition_local_bounds(snapshot, definition_id, None, true)?;
        let size = maximum - minimum;
        let vertices = box_corners(size.x, size.y, size.z)
            .map(|corner| transform_model_point(transform, corner + minimum))
            .to_vec();
        let triangles = box_faces()
            .into_iter()
            .flat_map(|face| {
                let [a, b, c, d] = face.corners;
                [[a, b, c], [a, c, d]]
            })
            .collect();
        Some((vertices, triangles))
    }

    /// The objects of the open context a window from `start` to `cursor` takes: drawn to
    /// the right those with every visible part inside it, to the left those it touches.
    pub(crate) fn selection_window_objects(
        &self,
        start: Pos2,
        cursor: Pos2,
        viewport: Rect,
    ) -> BTreeSet<PickedObject> {
        let window = Rect::from_two_pos(start, cursor).intersect(viewport);
        let crossing = cursor.x < start.x;
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = match self.hover.projection_cache.try_borrow() {
            Ok(cache) => cache,
            Err(error) => {
                ketchup_rejection::log!("Selection projection unavailable: {error}");
                return BTreeSet::new();
            }
        };
        let Some(projection) = cache.as_ref() else {
            return BTreeSet::new();
        };
        let exact = &projection.exact;
        let projector = self.screen_projector(viewport);
        let reach = self.pick_reach(&snapshot);
        // `None` for a part with nothing to catch, such as the component around parts or a
        // part the section hides.
        let caught = |occurrence: &SceneOccurrence| {
            let packages = exact.render_packages(occurrence.definition_id);
            // A partial overlap (or a box crossing the eye plane) still needs the mesh.
            if let [package] = packages {
                let [min, max] = package.bounds_mm().map(Vec3::from);
                let size = max - min;
                let corners = box_corners(size.x, size.y, size.z)
                    .map(|p| transform_model_point(occurrence.transform, min + p));
                if corners.iter().all(|corner| self.section_keeps(*corner))
                    && let Some(bounds) = projector.hull_bounds(&corners)
                {
                    if !window.intersects(bounds) {
                        return Some(false);
                    }
                    if window.contains_rect(bounds) {
                        return Some(true);
                    }
                }
            }
            let (vertices, triangles) = self.selection_window_mesh(
                &snapshot,
                occurrence.definition_id,
                occurrence.transform,
                packages,
            )?;
            let (vertices, triangles) = self.section_mesh(vertices, triangles)?;
            let projected = (vertices.into_iter())
                .map(|point| self.project(point, viewport))
                .collect::<Vec<_>>();
            if projected.is_empty() {
                return None;
            }
            if !projected
                .iter()
                .all(|point| point.x.is_finite() && point.y.is_finite())
            {
                return Some(false);
            }
            Some(if crossing {
                triangles.iter().any(|triangle| {
                    let [first, second, third] = triangle.map(|index| projected[index]);
                    triangle_intersects_rect([first, second, third], window)
                })
            } else {
                projected.iter().all(|point| window.contains(*point))
            })
        };
        // An object is decided by its first part outside a window drawn to the right, or
        // the first one a window drawn to the left touches.
        let mut taken = BTreeMap::<PickedObject, bool>::new();
        for part in snapshot.scene_query() {
            if !reach.contains(&part.instance_path) {
                continue;
            }
            let Some(object) = self.object_of(&part.instance_path) else {
                continue;
            };
            if taken.get(&object) == Some(&crossing) {
                continue;
            }
            if let Some(caught) = caught(&part) {
                taken.insert(object, caught);
            }
        }
        taken
            .into_iter()
            .filter_map(|(object, taken)| taken.then_some(object))
            .collect()
    }

    pub(crate) fn complete_selection_window(&mut self, drag: SelectionWindowDrag, viewport: Rect) {
        if !drag.is_drawn() {
            if drag.pressed.is_some() {
                // The press picked already what lay under it.
                return;
            }
            // A click on a text or inside a hatch of a drawing, where no line is.
            if let Some((underlay, object)) = self.underlay_object_at_screen(drag.start, viewport) {
                self.pick_underlay_object_id(underlay, object, drag.additive);
                return;
            }
            if !drag.additive {
                self.clear_selection();
            }
            return;
        }
        let drawing = self.underlay_objects_in_window(drag.start, drag.cursor, viewport);
        let parts = self.selection_window_objects(drag.start, drag.cursor, viewport);
        let lines = drawing.as_ref().map_or(0, |(_, objects)| objects.len());
        let (takes_drawing, reason) = self.window_takes_drawing(drag.additive, lines, parts.len());
        let left_out = if takes_drawing { parts.len() } else { lines };
        // Shift over parts alone adds nothing to what is picked in a drawing.
        let none = || Some((self.selected_underlay()?, Vec::new()));
        if takes_drawing && let Some((underlay, objects)) = drawing.or_else(none) {
            self.end_transform_correction();
            self.pick_underlay_objects(underlay, &objects, drag.additive);
        } else {
            self.select_objects(parts, drag.additive);
            self.digest = self.catalog.format(
                "digest-selected-all",
                &BTreeMap::from([("count", self.selection_count().to_string())]),
            );
        }
        if left_out > 0 {
            let count = BTreeMap::from([("count", left_out.to_string())]);
            let left_out = self.catalog.format(reason, &count);
            self.digest = format!("{} · {left_out}", self.digest);
        }
    }

    /// Whether a window that caught `lines` objects of a drawing and `parts` parts, groups
    /// and components takes those of the drawing, and the text that says why the others were
    /// left out. Shift adds to what is selected its own kind; otherwise parts go first, unless
    /// the user works in the drawing (review 2026-12-23 SE-7).
    fn window_takes_drawing(
        &self,
        additive: bool,
        lines: usize,
        parts: usize,
    ) -> (bool, &'static str) {
        let brush = self.selection.underlay_brush().is_some() || self.gesture.brush_awaits_source;
        if !brush && additive && !self.selection.occurrences.is_empty() {
            return (false, "digest-window-left-other-kind");
        }
        if !brush && additive && !self.selection.underlay_objects().is_empty() {
            return (true, "digest-window-left-other-kind");
        }
        // What keeps the user in the drawing, and how to leave it.
        let in_drawing = if brush {
            Some("digest-window-left-parts-brush")
        } else if self.selection.open_underlay_group().is_some() {
            Some("digest-window-left-parts-group")
        } else {
            (self.gesture.underlay_draw.is_some()).then_some("digest-window-left-parts")
        };
        match in_drawing {
            Some(reason) if lines > 0 => (true, reason),
            _ => (lines > 0 && parts == 0, "digest-window-left-drawing"),
        }
    }

    /// Esc while a window is drawn, or before the press it began with is let go: the
    /// selection is again what it was.
    pub(crate) fn drop_selection_window(&mut self) -> bool {
        let Some(drag) = self.gesture.drag.remove::<SelectionWindowDrag>() else {
            return false;
        };
        if let Some(pressed) = drag.pressed
            && !pressed.window_drawn
            && pressed.revision == self.document_revision()
        {
            self.selection = pressed.other;
        }
        true
    }

    pub(crate) fn apply_select_all_instances_source_plan(
        &mut self,
        plan: SelectAllInstancesSourcePlan,
    ) -> bool {
        if plan.source_revision != self.document_revision()
            || plan.source_count != plan.source_instance_paths.len()
            || plan.target_count != plan.target_instance_paths.len()
            || !plan
                .target_instance_paths
                .contains(&plan.source_instance_path)
            || self.select_all_instances_source_plan().as_ref() != Some(&plan)
        {
            return false;
        }
        self.end_transform_correction();
        self.selection.clear();
        self.selection.occurrences = plan.target_instance_paths;
        self.digest = self.catalog.format(
            "digest-selected-definition",
            &BTreeMap::from([
                ("name", plan.definition_name),
                ("count", plan.target_count.to_string()),
            ]),
        );
        true
    }

    pub(crate) fn select_all_instances(&mut self) -> bool {
        let Some(plan) = self.select_all_instances_source_plan() else {
            return false;
        };
        self.apply_select_all_instances_source_plan(plan)
    }

    pub(crate) fn select_all_source_plan(&self) -> Option<SelectAllSourcePlan> {
        let target_objects = self.context_objects();
        let target_count = target_objects.len();
        let selected = |object| self.object_is_selected(object);
        (target_count > 0
            && (self.selection.primary.is_some() || !target_objects.iter().all(selected)))
        .then_some(SelectAllSourcePlan {
            source_revision: self.document_revision(),
            source_occurrence_paths: self.selection.occurrences.clone(),
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            target_objects,
            target_count,
        })
    }

    pub(crate) fn apply_select_all_source_plan(&mut self, plan: SelectAllSourcePlan) -> bool {
        if plan.target_count != plan.target_objects.len()
            || self.select_all_source_plan().as_ref() != Some(&plan)
        {
            return false;
        }
        self.select_objects(plan.target_objects, false);
        self.digest = self.catalog.format(
            "digest-selected-all",
            &BTreeMap::from([("count", self.selection_count().to_string())]),
        );
        true
    }

    pub(crate) fn select_all(&mut self) -> bool {
        let Some(plan) = self.select_all_source_plan() else {
            return false;
        };
        self.apply_select_all_source_plan(plan)
    }

    pub(crate) fn invert_selection_source_plan(&self) -> Option<InvertSelectionSourcePlan> {
        let active_objects = self.context_objects();
        if active_objects.is_empty() {
            return None;
        }
        // A group with one part selected keeps its place: only untouched objects are taken.
        let touched: BTreeSet<_> = (self.selected_instance_paths().iter())
            .filter_map(|path| self.object_of(path))
            .collect();
        let target_objects = active_objects
            .difference(&touched)
            .cloned()
            .collect::<BTreeSet<_>>();
        let target_count = target_objects.len();
        Some(InvertSelectionSourcePlan {
            source_revision: self.document_revision(),
            source_occurrence_paths: self.selection.occurrences.clone(),
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            active_objects,
            target_objects,
            target_count,
        })
    }

    pub(crate) fn apply_invert_selection_source_plan(
        &mut self,
        plan: InvertSelectionSourcePlan,
    ) -> bool {
        if plan.target_count != plan.target_objects.len()
            || self.invert_selection_source_plan().as_ref() != Some(&plan)
        {
            return false;
        }
        self.select_objects(plan.target_objects, false);
        self.digest = self.catalog.format(
            "digest-inverted-selection",
            &BTreeMap::from([("count", self.selection_count().to_string())]),
        );
        true
    }

    pub(crate) fn invert_selection(&mut self) -> bool {
        let Some(plan) = self.invert_selection_source_plan() else {
            return false;
        };
        self.apply_invert_selection_source_plan(plan)
    }

    pub(crate) fn selected_revolve_profile(&self) -> Option<RevolveToolState> {
        let selection = self.selected_outline_face()?;
        let item = self
            .active_boxes()
            .into_iter()
            .find(|item| item.instance_path == selection.instance_path)?;
        if item.extrusion_feature_id.is_some() || !item.instance_path.is_root() {
            return None;
        }
        let snapshot = self.document.current();
        let profile = snapshot.feature(item.profile_feature_id)?;
        if self.profile_unavailable_key().is_some()
            || profile.definition_id() != selection.definition_id
        {
            return None;
        }
        let resolved = snapshot.resolve_instance_path(&item.instance_path).ok()?;
        let world_transform = resolved.world_transform;
        Some(RevolveToolState {
            source: RevolveSourcePlan {
                source_document_id: snapshot.document_id(),
                source_revision: snapshot.revision_id(),
                source_digest: snapshot.canonical_digest(),
                source_primary: self.selection.primary.clone(),
                source_groups: self.selection.groups.clone(),
                edit_context: self.selection.edit_context.clone(),
                definition_id: selection.definition_id,
                profile_feature_id: item.profile_feature_id,
                profile_kind: profile.kind().clone(),
                world_transform,
            },
            axis_start_mm: None,
            axis_end_mm: None,
        })
    }

    pub(crate) fn selected_general_finish_target(
        &self,
        kind: TopologicalElementKind,
    ) -> Option<(
        DefinitionId,
        FeatureId,
        Vec<SnapshotBoundTopologicalSelection>,
        Vec<TopologicalElementRef>,
    )> {
        let selection = self.selection.primary.as_ref()?;
        if !(1..=ketchup_model::tolerance::limits::FEATURE_REFERENCES)
            .contains(&self.selection.topological.len())
        {
            return None;
        }
        let snapshot = self.document.current();
        let mut references = Vec::with_capacity(self.selection.topological.len());
        for (_, topological) in &self.selection.topological {
            let resolved = topological
                .resolve_current(&snapshot, &self.exact.topology_results)
                .ok()?;
            if resolved.instance_path != selection.instance_path
                || resolved.reference.definition_id != selection.definition_id
                || resolved.reference.kind != kind
            {
                return None;
            }
            references.push(resolved.reference);
        }
        let target_feature_id = references.first()?.producer_feature_id;
        let target = snapshot.feature(target_feature_id)?;
        if target.definition_id() != selection.definition_id || !target.kind().produces_body() {
            return None;
        }
        let package = self
            .exact
            .results
            .get_render(&snapshot, selection.definition_id)?;
        if package.producer_feature_id() != target_feature_id {
            return None;
        }
        ExactBRepGraph::from_snapshot(&snapshot, selection.definition_id, target_feature_id)
            .ok()?;
        references = match kind {
            TopologicalElementKind::Face => plan_topology_finish_kind(
                GeneralFinishKind::Shell,
                target_feature_id,
                references,
                Dimension::new("1".to_owned(), 1.0).ok()?,
            ),
            TopologicalElementKind::Edge => plan_topology_finish_kind(
                GeneralFinishKind::Fillet,
                target_feature_id,
                references,
                Dimension::new("1".to_owned(), 1.0).ok()?,
            ),
            TopologicalElementKind::Vertex => None,
        }
        .and_then(|feature| {
            feature
                .topological_picks()
                .map(|(_, picks)| picks.into_iter().cloned().collect())
        })?;
        Some((
            selection.definition_id,
            target_feature_id,
            self.selection
                .topological
                .iter()
                .map(|(_, topological)| topological.clone())
                .collect(),
            references,
        ))
    }

    #[must_use]
    pub fn general_finish_preview_selection_parameters(
        &self,
    ) -> Option<(
        FeatureId,
        Vec<TopologicalElementRef>,
        GeneralFinishKind,
        f64,
    )> {
        let preview = self.tool_preview.get::<GeneralFinishPreview>()?;
        self.general_finish_preview_is_current().then(|| {
            (
                preview.plan.source.target_feature_id,
                preview
                    .plan
                    .source
                    .topological_selections
                    .iter()
                    .map(|selection| selection.target().reference.clone())
                    .collect(),
                preview.plan.source.kind,
                f64::from_bits(preview.plan.amount_mm_bits),
            )
        })
    }

    pub(crate) fn selection_visibility_source_plan(
        &self,
        target_visible: bool,
    ) -> Option<SelectionVisibilitySourcePlan> {
        let occurrence_paths = self.selected_instance_paths();
        let occurrence_count = occurrence_paths.len();
        let occurrence_ids = self.selected_occurrence_ids();
        if occurrence_ids.is_empty() {
            return None;
        }
        let snapshot = self.document.current();
        let source_visibility = occurrence_ids
            .iter()
            .map(|id| Some((*id, snapshot.occurrence(*id)?.visible())))
            .collect::<Option<BTreeMap<_, _>>>()?;
        let mut changed_occurrence_ids = source_visibility
            .iter()
            .filter_map(|(id, visible)| (*visible != target_visible).then_some(*id))
            .collect::<BTreeSet<_>>();
        // A part hidden while it was selected still is: Unhide takes that Hide back first and
        // reaches what was hidden in a selected group before only when nothing else is left.
        let just_hidden: BTreeSet<_> = (occurrence_paths.iter())
            .map(InstancePath::root_occurrence)
            .filter(|id| changed_occurrence_ids.contains(id))
            .collect();
        if target_visible && !just_hidden.is_empty() {
            changed_occurrence_ids = just_hidden;
        }
        let commands = changed_occurrence_ids
            .iter()
            .map(|id| CanonicalCommand::SetOccurrenceVisibility {
                id: *id,
                visible: target_visible,
            })
            .collect::<Vec<_>>();
        (!changed_occurrence_ids.is_empty()).then_some(SelectionVisibilitySourcePlan {
            source_revision: snapshot.revision_id(),
            source_digest: snapshot.canonical_digest(),
            occurrence_paths,
            occurrence_count,
            source_primary: self.selection.primary.clone(),
            source_groups: self.selection.groups.clone(),
            edit_context: self.selection.edit_context.clone(),
            source_visibility,
            changed_occurrence_ids,
            target_visible,
            commands,
        })
    }

    pub(crate) fn apply_selection_visibility_source_plan(
        &mut self,
        plan: SelectionVisibilitySourcePlan,
    ) -> bool {
        if plan.source_revision != self.document.current().revision_id()
            || plan.source_digest != self.document.current().canonical_digest()
            || plan.occurrence_count != plan.occurrence_paths.len()
            || self
                .selection_visibility_source_plan(plan.target_visible)
                .as_ref()
                != Some(&plan)
        {
            return false;
        }
        let count = plan.changed_occurrence_ids.len();
        if !self.commit_batch(&CommandBatch::new(plan.commands)) {
            return false;
        }
        if !plan.target_visible {
            // What a layer kept out of sight and this Hide took too comes back with Unhide.
            let hidden = plan.changed_occurrence_ids.into_iter();
            let hidden = hidden.map(InstancePath::root);
            self.selection.occurrences.extend(hidden);
            self.refresh_selected_groups(&self.document.current());
        }
        self.digest = self.catalog.format(
            if plan.target_visible {
                "digest-unhidden"
            } else {
                "digest-hidden"
            },
            &BTreeMap::from([("count", count.to_string())]),
        );
        true
    }

    /// Commit the visibility of every selected occurrence as one undo step.
    pub fn set_selection_visibility(&mut self, visible: bool) -> bool {
        let Some(plan) = self.selection_visibility_source_plan(visible) else {
            return false;
        };
        self.apply_selection_visibility_source_plan(plan)
    }

    /// The corners of the box around `part` along its own axes, where it stands.
    pub(crate) fn own_box_corners(
        &self,
        snapshot: &Snapshot,
        part: &ketchup_interaction::projection::ProjectedOccurrence,
    ) -> Option<[Vec3; 8]> {
        let [minimum, maximum] =
            self.definition_local_bounds(snapshot, part.body.definition_id, part.local_box, true)?;
        let size = maximum - minimum;
        Some(
            box_corners(size.x, size.y, size.z).map(|corner| {
                transform_model_point(part.canonical_world_transform, corner + minimum)
            }),
        )
    }

    /// [`Self::own_box_corners`] of every selected part in view.
    pub(crate) fn selected_box_corners(&self) -> Vec<[Vec3; 8]> {
        let selected = self.selected_instance_paths();
        let snapshot = self.document.current();
        self.refresh_interaction_projection_cache(&snapshot);
        let cache = self.hover.projection_cache.borrow();
        (cache.iter())
            .flat_map(|cache| cache.canonical.occurrences())
            .filter(|part| {
                part.visible
                    && (selected.contains(&part.instance_path)
                        || self.selection.contains(&part.instance_path))
            })
            .filter_map(|part| self.own_box_corners(&snapshot, part))
            .collect()
    }

    pub(crate) fn selected_active_boxes(&self) -> Vec<RenderBox> {
        let selected = self.selected_instance_paths();
        self.active_boxes()
            .into_iter()
            .filter(|item| {
                selected.contains(&item.instance_path)
                    || self.selection.contains(&item.instance_path)
            })
            .collect()
    }

    /// Center visible selected occurrences without changing magnification or view direction.
    pub fn center_selection(&mut self) {
        let boxes = self.selected_active_boxes();
        let count = boxes.len();
        let Some(rect) = self.camera.viewport_rect else {
            return;
        };
        let corners = boxes
            .iter()
            .flat_map(|item| {
                box_corners(item.size_mm.x, item.size_mm.y, item.size_mm.z)
                    .map(|point| point + item.origin_mm)
            })
            .collect::<Vec<_>>();
        let Some([minimum, maximum]) = bounds_of(corners.iter().copied()) else {
            return;
        };
        let centre = (minimum + maximum) * 0.5;
        self.camera.target_z = centre.z;
        self.camera.pan = Vec2::ZERO;
        self.camera.pan = rect.center() - self.project(centre, rect);
        self.digest = self.catalog.format(
            "digest-center-selection",
            &BTreeMap::from([("count", count.to_string())]),
        );
    }

    pub(crate) fn selected_box(&self) -> Option<RenderBox> {
        let instance_path = self.selected_instance_paths().into_iter().next()?;
        self.active_boxes()
            .into_iter()
            .find(|item| item.instance_path == instance_path)
    }

    pub(crate) fn select_drawn_profile(
        &mut self,
        definition_id: DefinitionId,
        occurrence_id: OccurrenceId,
    ) {
        let selection = self.drawn_profile_face(definition_id, InstancePath::root(occurrence_id));
        self.selection.select_exact(selection.clone(), false);
        self.hover.drawn_profile = Some((self.document.current().revision_id(), selection));
    }

    /// The parts Delete takes, with the selected groups whole, or why it takes none of them.
    pub(crate) fn delete_source(&self) -> Result<Arc<object_pick::SelectedParts>, Rejection> {
        let parts = self.selected_parts();
        if !self.component_is_closed() {
            return Err(self.catalog.refusal("command-unavailable-open-component"));
        }
        // Nobody deletes what they cannot see.
        if parts.hidden > 0 {
            return Err(self.catalog.refusal_with(
                "digest-delete-hidden-selected",
                &BTreeMap::from([("count", parts.hidden.to_string())]),
            ));
        }
        let snapshot = self.document.current();
        let reached = |id: &OccurrenceId| {
            snapshot
                .occurrence(*id)
                .is_some_and(|part| self.lies_in_open(&snapshot, &InstancePath::root(part.id())))
        };
        if parts.ids.is_empty() || !parts.ids.iter().all(reached) {
            return Err(self.catalog.refusal("command-unavailable-pick-object"));
        }
        // A collection and a mate are taken apart by hand first; joints go with the parts.
        let kept = snapshot.collections().any(|collection| {
            collection
                .occurrence_ids()
                .any(|id| parts.ids.contains(&id))
        }) || snapshot.assembly_mates().any(|mate| {
            [mate.endpoint_a(), mate.endpoint_b()]
                .iter()
                .any(|end| parts.ids.contains(&end.occurrence_id()))
        });
        if kept {
            let held = snapshot.held_parts(|path| parts.ids.contains(&path.root_occurrence()));
            let holds = |held: &&HeldPart| {
                matches!(
                    held.holder,
                    PartHolder::Collection(_) | PartHolder::AssemblyMate(_)
                )
            };
            if let Some(held) = held.iter().find(holds) {
                return Err(Rejection::new("delete.part_held", RejectionPhase::Planning)
                    .target(format!("occurrence:{}", held.path.root_occurrence().0))
                    .reason(self.held_part_text(held)));
            }
        }
        Ok(parts)
    }

    /// Deletes `parts` with the selected groups and every joint and spring that holds one of
    /// them, as one undo step; a refusal is in the status line.
    fn delete_parts(&mut self, parts: &BTreeSet<OccurrenceId>) -> bool {
        let roots = CopyRoots {
            parts: parts.clone(),
            groups: self.selection.groups.clone(),
        };
        let in_program = if roots.groups.is_empty() {
            let deleted = parts.iter().copied();
            let deleted = deleted.map(|id| CanonicalCommand::DeleteOccurrence { id });
            self.publish_commands(&deleted.collect::<Vec<_>>())
        } else {
            self.delete_groups_in_program(roots.clone())
        };
        if let Some(deleted) = in_program {
            return self.refused(deleted).is_some();
        }
        let planned = ketchup_application::plan_delete_selected(&self.document.current(), roots)
            .map_err(|diagnostic| Rejection::from(*diagnostic));
        self.refused(planned)
            .is_some_and(|batch| self.commit_batch(&batch))
    }

    fn delete_selected_parts(&mut self, parts: &BTreeSet<OccurrenceId>) -> bool {
        if !self.delete_parts(parts) {
            return false;
        }
        self.selection.clear();
        // A pick the deleted parts took over stays gone, so the next Delete
        // does not remove it unseen.
        self.picked_space = None;
        self.picked_dimension = None;
        self.picked_joint = None;
        self.picked_mark = None;
        self.tool_preview.close::<EphemeralBoxPreview>();
        self.status_key = "status-object-deleted";
        self.digest = self.catalog.format(
            "digest-deleted",
            &BTreeMap::from([("count", parts.len().to_string())]),
        );
        true
    }

    pub fn delete_selected(&mut self) -> bool {
        let refusal = match self.delete_source() {
            Ok(parts) => return self.delete_selected_parts(&parts.ids),
            Err(refusal) => refusal,
        };
        if self.has_local_parts_selected() {
            return self.apply_local_edit(LocalEdit::Delete);
        }
        if let Some((row, _)) = self.picked_space_row() {
            return self.delete_picked_space_row(row);
        }
        if let Some(id) = self.picked_dimension_id() {
            return self.delete_picked_dimension(id);
        }
        if let Some(id) = self.picked_joint_id() {
            return self.delete_picked_joint(id);
        }
        if self.picked_underlay_objects().is_some() {
            return self.delete_picked_underlay_objects();
        }
        if let Some(mark) = self.current_mark().cloned() {
            return self.delete_mark(&mark);
        }
        if !self.selected_instance_paths().is_empty() {
            self.digest = refusal.reason_text().to_owned();
        }
        false
    }

    #[must_use]
    pub fn selected_reference(&self) -> Option<SelectionId> {
        self.selection.primary.clone()
    }

    /// How many selected parts the current document does not show (a layer, a
    /// scene, Hide). They stay selected so Unhide and Show selection reach them,
    /// but Delete and Cut refuse: nobody removes parts they cannot see.
    pub(crate) fn hidden_selected_count(&self) -> usize {
        self.selected_parts().hidden
    }

    pub(crate) fn reconcile_selection(&mut self) {
        let snapshot = self.document.current();
        self.selection
            .occurrences
            .retain(|path| snapshot.resolve_instance_path(path).is_ok());
        if self.selection.primary.as_ref().is_some_and(|selection| {
            snapshot
                .resolve_instance_path(&selection.instance_path)
                .is_err()
        }) {
            self.selection.primary = None;
        }
        // An id picked in a drawing names the next object added once Undo takes its own
        // out: only objects still in the drawing stay picked (review 2026-10-29 UI-65).
        if let Some(id) = self.selection.underlay() {
            let lines = snapshot
                .underlay(id)
                .and_then(|underlay| self.cached_underlay_lines(underlay));
            self.selection.retain_underlay_objects(|object| {
                lines.as_ref().is_some_and(|lines| {
                    usize::try_from(object)
                        .ok()
                        .and_then(|object| lines.objects().objects.get(object))
                        .is_some_and(|object| !object.removed)
                })
            });
        }
        // A level the document no longer has closes with everything opened inside it.
        let lost = |context: &EditContext| match context {
            EditContext::Group(group_id) => snapshot.group(*group_id).is_none(),
            EditContext::Definition {
                definition_id,
                instance_path,
            } => snapshot
                .bind_scene_query(SceneQueryContext::Definition {
                    definition_id: *definition_id,
                    instance_path: instance_path.clone(),
                })
                .is_err(),
        };
        if let Some(depth) = self.selection.edit_context.iter().position(lost) {
            self.selection.edit_context.truncate(depth);
        }
        let mut selected = std::mem::take(&mut self.selection.occurrences);
        selected.retain(|path| self.lies_in_open(&snapshot, path));
        self.selection.occurrences = selected;
        if (self.selection.primary.as_ref())
            .is_some_and(|part| !self.lies_in_open(&snapshot, &part.instance_path))
        {
            self.selection.primary = None;
        }
        self.refresh_selected_groups(&snapshot);
        self.carry_finish_picks(&snapshot);
        self.carry_sweep_pick(&snapshot);
        self.carry_offset_pick(&snapshot);
        if self.selection.primary.is_none()
            || self
                .selection
                .topological
                .iter()
                .any(|(_, selection)| !selection.is_current(&snapshot))
        {
            self.selection.topological.clear();
        }
        self.end_stale_transform_correction();
        self.push_pull.distance_input.clear();
    }

    pub(crate) fn selected_face_extent_mm(&self) -> Option<f64> {
        let selection = self.selection.primary.as_ref()?;
        if matches!(selection.element, ElementId::TopologicalFace(_))
            || self
                .drawn_profile(&self.document.current(), selection)
                .is_some()
        {
            return Some(0.0);
        }
        self.selected_box()
            .and_then(|item| face_extent(&item, Some(&selection.element)))
    }

    pub(crate) fn selected_pocket(&self) -> Option<(FeatureId, Dimension)> {
        let definition_id = self.selection.primary.as_ref()?.definition_id;
        let snapshot = self.document.current();
        snapshot
            .definition(definition_id)?
            .feature_ids()
            .iter()
            .rev()
            .find_map(|feature_id| {
                let feature = snapshot.feature(*feature_id)?;
                let FeatureKind::Pad(PadSpec {
                    profile: PadProfile::Feature(_),
                    extent: FeatureExtent::Blind(depth),
                    operation: PadOperation::Cut { .. },
                    ..
                }) = feature.kind()
                else {
                    return None;
                };
                Some((*feature_id, depth.clone()))
            })
    }

    pub(crate) fn set_selected_pocket_depth(&mut self, depth_mm: f64) -> bool {
        let Some((feature_id, _)) = self.selected_pocket() else {
            return false;
        };
        let Ok(dimension) = Dimension::new(format_height(depth_mm), depth_mm) else {
            return false;
        };
        if !self.commit_batch(&CommandBatch::new(vec![
            CanonicalCommand::SetFeatureDimension {
                id: feature_id,
                dimension,
            },
        ])) {
            self.digest = self.catalog.text("digest-pocket-invalid-depth");
            return false;
        }
        self.value_box.input = format_height(depth_mm);
        self.status_key = "status-pocket-created";
        self.digest = self.catalog.format(
            "digest-pocket-depth-edited",
            &BTreeMap::from([("depth", format_height(depth_mm))]),
        );
        true
    }

    /// Sets the typed depth; its field shows it as the document has it.
    pub(crate) fn apply_pocket_depth(&mut self, depth_mm: f64) {
        if self.set_selected_pocket_depth(depth_mm) {
            self.solid_tools.pocket_depth_input = format_height(depth_mm);
            self.solid_tools.pocket_depth_source = format_height(depth_mm);
        }
    }

    pub(crate) fn cancel_or_deselect(&mut self, typing_value: bool) {
        if self.drawings.preview.cancel_drag() || self.drop_selection_window() {
            self.digest = self.catalog.text("digest-cancelled");
            return;
        }
        if self.cancel_confirmation() {
            return;
        }
        // Esc in a coordinate of the selection puts it back; the selection stays.
        if self.dock.position_draft.take().is_some() {
            return;
        }
        if self.clipboard.pending.take().is_some() {
            self.status_key = "status-ready";
            self.digest.clear();
            return;
        }
        // A value being typed or waiting for the evaluation is in progress
        // too: Esc drops it, and with nothing else to cancel keeps the
        // selection it was typed for.
        let dropped_value = self.value_input_awaits_program.take().is_some() || typing_value;
        if typing_value {
            self.value_box.input.clear();
        }
        // So is a hole, draft or pattern still being checked, and those
        // confirmed after it: none of them is published.
        let cancelled_edit = self.live.edits.cancel();
        if self.draws_shape()
            || matches!(
                self.active_tool,
                ActiveTool::Move | ActiveTool::Rotate | ActiveTool::Scale
            )
        {
            self.end_transform_correction();
        }
        self.gesture.measure.placed = None;
        self.face_workflow.set_xray_preview(false);
        if self.feature_history_preview_pending() || self.feature_history_exact_running() {
            self.cancel_feature_history_preview();
        } else if self.drop_finish_picks() || self.step_back_in_sweep() || self.drop_offset_pick() {
            self.digest = self.catalog.text("digest-cancelled");
        } else if matches!(
            self.active_tool,
            ActiveTool::Helix
                | ActiveTool::Shell
                | ActiveTool::Fillet
                | ActiveTool::Chamfer
                | ActiveTool::Sweep
                | ActiveTool::PlanarOffset
                | ActiveTool::Hole
                | ActiveTool::Draft
                | ActiveTool::FitUnderlay
                | ActiveTool::TrimUnderlayLine
                | ActiveTool::ExtendUnderlayLine
                | ActiveTool::OffsetUnderlayLine
                | ActiveTool::UnderlayText
                | ActiveTool::UnderlayDimension
                | ActiveTool::UnderlayAlignedDimension
                | ActiveTool::UnderlayContinuedDimension
                | ActiveTool::UnderlayBaselineDimension
                | ActiveTool::UnderlayAngularDimension
                | ActiveTool::UnderlayRadiusDimension
                | ActiveTool::UnderlayDiameterDimension
                | ActiveTool::UnderlayElevationMark
                | ActiveTool::UnderlayQuickDimension
                | ActiveTool::UnderlayLeader
                | ActiveTool::UnderlayHatch
                | ActiveTool::ExtrudeUnderlayArea
        ) {
            self.clear_ephemeral_edit_state();
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            self.digest = self.catalog.text("digest-cancelled");
        } else if self.active_tool == ActiveTool::Mirror {
            self.gesture.mirror = None;
            self.gesture.underlay_mirror_from = None;
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            self.digest = self.catalog.text("digest-cancelled");
        } else if self.active_tool == ActiveTool::PrintWindow {
            self.gesture.print_window_from = None;
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            self.digest = self.catalog.text("digest-cancelled");
        } else if self.active_tool == ActiveTool::ZoomWindow {
            self.gesture.drag.close::<ZoomWindowDrag>();
            self.active_tool = ActiveTool::Select;
            self.status_key = "status-ready";
            self.digest = self.catalog.text("digest-cancelled");
        } else if self.gesture.measure.start.is_some() {
            self.clear_measurement();
            self.digest = self.catalog.text("digest-measure-cleared");
            self.status_key = "status-measure-first-point";
        } else if self.has_preview()
            || self.has_occurrence_operation_preview()
            || self.solid_tools.target.is_some()
            || self.gesture_open()
        {
            self.clear_ephemeral_edit_state();
            self.cancel_rectangle_sketch();
            // The value box showed the cancelled operation's distance or
            // angle; it has nothing left to stand for.
            self.value_box.input.clear();
            self.digest = self.catalog.text("digest-cancelled");
        } else if dropped_value || cancelled_edit {
            self.status_key = "status-ready";
            self.digest = self.catalog.text("digest-cancelled");
        } else if self.end_underlay_brush() {
            // The brush, or its wait for the source, was in progress.
        } else if self.selection_count() > 0
            || self.selection.underlay.is_some()
            || self.current_mark().is_some()
        {
            self.dispatch_command(AppCommand::Deselect);
        } else {
            self.exit_edit_context();
        }
    }

    /// Which validators the panel will run on the next manual request.
    #[must_use]
    pub fn validator_panel_selection(&self) -> Vec<&'static str> {
        ASSISTANT_VALIDATOR_IDS
            .into_iter()
            .filter(|validator| self.validator_panel.selection.contains(validator))
            .collect()
    }
}

fn triangle_intersects_rect(triangle: [Pos2; 3], rect: Rect) -> bool {
    if triangle.iter().any(|point| rect.contains(*point)) {
        return true;
    }
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    if corners
        .iter()
        .any(|point| screen_triangle_contains_point(triangle, *point))
    {
        return true;
    }
    let triangle_edges = [
        [triangle[0], triangle[1]],
        [triangle[1], triangle[2]],
        [triangle[2], triangle[0]],
    ];
    let rectangle_edges = [
        [corners[0], corners[1]],
        [corners[1], corners[2]],
        [corners[2], corners[3]],
        [corners[3], corners[0]],
    ];
    triangle_edges.into_iter().any(|triangle_edge| {
        rectangle_edges
            .into_iter()
            .any(|rectangle_edge| screen_segments_intersect(triangle_edge, rectangle_edge))
    })
}

/// Deletes `parts` and then `groups`, which hold nothing else, the inner groups first.
pub(crate) fn delete_commands(
    snapshot: &Snapshot,
    parts: impl Iterator<Item = OccurrenceId>,
    groups: impl Iterator<Item = GroupId>,
) -> Vec<CanonicalCommand> {
    let mut groups = groups.collect::<Vec<_>>();
    groups.sort_by_key(|id| (std::cmp::Reverse(snapshot.group_lineage(*id).len()), *id));
    parts
        .map(|id| CanonicalCommand::DeleteOccurrence { id })
        .chain(
            groups
                .into_iter()
                .map(|id| CanonicalCommand::DeleteGroup { id }),
        )
        .collect()
}
