use super::*;
use crate::app::directions::Way;
use ketchup_model::tolerance::APPROXIMATION;

pub(super) const HOVER_FILL: Color32 = Color32::from_rgba_premultiplied(24, 94, 120, 120);
pub(super) const HOVERED_OUTLINE: Color32 = Color32::from_rgb(76, 156, 216);
const SELECTED_FILL: Color32 = Color32::from_rgba_premultiplied(128, 66, 18, 140);

impl KetchupApp {
    /// The names of the open groups and components, from the outermost in.
    #[must_use]
    pub fn edit_context_names(&self) -> Vec<String> {
        let contexts = self.selection.edit_context.iter();
        contexts
            .map(|context| {
                self.object_name(&match context {
                    EditContext::Group(id) => PickedObject::Group(*id),
                    EditContext::Definition { instance_path, .. } => {
                        match instance_path.steps().last() {
                            Some(InstancePathStep::Group(_)) => {
                                PickedObject::LocalGroup(instance_path.clone())
                            }
                            _ => PickedObject::Occurrence(instance_path.clone()),
                        }
                    }
                })
            })
            .collect()
    }

    #[must_use]
    pub fn edit_context_readout(&self) -> String {
        let mut path = vec![self.catalog.text("viewport-context-root")];
        path.extend(self.edit_context_names());
        if self.selection.edit_context.is_empty() {
            self.catalog.text("viewport-context-outside")
        } else {
            self.catalog.format(
                "viewport-context-inside",
                &BTreeMap::from([
                    ("path", path.join(" > ")),
                    ("depth", self.selection.edit_context.len().to_string()),
                ]),
            )
        }
    }

    fn edit_context_sharing_readout(&self) -> Option<String> {
        let EditContext::Definition { definition_id, .. } = self.selection.edit_context.last()?
        else {
            return None;
        };
        let count = self
            .document
            .current()
            .scene_query()
            .into_iter()
            .filter(|occurrence| occurrence.definition_id == *definition_id)
            .count();
        Some(self.catalog.format(
            if count > 1 {
                "viewport-context-shared"
            } else {
                "viewport-context-unique"
            },
            &BTreeMap::from([("count", count.to_string())]),
        ))
    }

    pub(super) fn show_edit_context_bar(&mut self, ui: &mut egui::Ui) -> bool {
        let editing = !self.selection.edit_context.is_empty();
        let accent = self.palette().accent;
        let mut cycled = false;
        let response = egui::Frame::new()
            .fill(self.palette().glass())
            .stroke(Stroke::new(
                if editing { 2.0_f32 } else { 1.0_f32 },
                if editing { accent } else { self.palette().line },
            ))
            .inner_margin(6.0)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if let Some((done, total)) = self.exact_geometry_progress() {
                        // Without this a large model looks empty, or frozen, until all
                        // bodies arrive at once. No spinner: it repaints every frame.
                        ui.label(self.catalog.format(
                            "viewport-exact-progress",
                            &BTreeMap::from([
                                ("done", done.to_string()),
                                ("total", total.to_string()),
                            ]),
                        ));
                        // Whole percents convert to f32 without loss.
                        let percent =
                            u16::try_from(done.saturating_mul(100) / total.max(1)).unwrap_or(100);
                        ui.add(
                            egui::ProgressBar::new(f32::from(percent) / 100.0).desired_width(120.0),
                        );
                        ui.separator();
                    }
                    ui.strong(self.edit_context_readout());
                    if let Some(sharing) = self.edit_context_sharing_readout() {
                        ui.label(sharing);
                    }
                    if editing
                        && ui
                            .button(self.catalog.text("viewport-context-up"))
                            .clicked()
                    {
                        self.exit_edit_context();
                    }
                    if let Some((index, count)) = self
                        .hovered_overlap_choice()
                        .filter(|(_, count)| *count > 1)
                    {
                        ui.separator();
                        ui.label(self.catalog.format(
                            "face-workflow-overlap-hint",
                            &BTreeMap::from([
                                ("index", (index + 1).to_string()),
                                ("count", count.to_string()),
                            ]),
                        ));
                        if ui
                            .button(self.catalog.text("viewport-next-target"))
                            .clicked()
                        {
                            cycled = self.cycle_hover_overlap();
                        }
                    }
                });
            })
            .response;
        cycled
            || ui.input(|input| {
                input
                    .pointer
                    .hover_pos()
                    .is_some_and(|point| response.rect.contains(point))
            })
    }

    pub(super) fn origin_snap_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
        plane_z: f64,
    ) -> Option<Vec3> {
        self.datum_snap_at_screen(pointer, rect, None)
            .filter(|(_, axis)| plane_z.abs() < APPROXIMATION && axis.is_none())
            .map(|(point, _)| point)
    }

    pub(super) fn paint_origin_snap(
        &self,
        painter: &egui::Painter,
        pointer: Option<Pos2>,
        rect: Rect,
    ) {
        let Some(pointer) = pointer else { return };
        if !self.draws_shape() {
            return;
        }
        let plane_z = self
            .gesture
            .sketch
            .start
            .map_or_else(|| self.rectangle_plane_z(pointer, rect), |start| start.z);
        let frame = if self.uses_drawing_plane() {
            self.drawing_input_frame(pointer, rect)
        } else {
            WorkplaneFrame {
                origin_mm: [0.0, 0.0, plane_z],
                x_axis: [1.0, 0.0, 0.0],
                y_axis: [0.0, 1.0, 0.0],
                normal: [0.0, 0.0, 1.0],
            }
        };
        let frame = (self.active_tool != ActiveTool::Line
            && (!self.uses_drawing_plane() || self.gesture.sketch.start.is_some()))
        .then_some(frame);
        let Some((origin, axis)) = self.seen_datum_snap_at_screen(pointer, rect, frame) else {
            return;
        };
        if axis.is_some()
            && self
                .scene_snap_at_screen(pointer, rect, 8.0, frame)
                .is_some()
        {
            return;
        }
        // The mark shows the point taken, which a way or a pinned direction may give instead.
        let sketch = &self.gesture.sketch;
        let taken = sketch.cursor.filter(|_| sketch.start.is_some());
        let marked = |point: Vec3| match axis {
            Some(axis) => Way::along(Vec3::ZERO, axis).runs_through(point),
            None => length(point - origin) <= DEFAULT_LINEAR_TOLERANCE_MM,
        };
        if taken.is_some_and(|point| !marked(point)) {
            return;
        }
        let point = self.project(taken.unwrap_or(origin), rect);
        painter.circle_filled(point, 4.0, Color32::from_rgb(80, 230, 190));
        painter.circle_stroke(point, 9.0, Stroke::new(2.0_f32, Color32::WHITE));
        painter.text(
            point + Vec2::new(14.0, -14.0),
            egui::Align2::LEFT_BOTTOM,
            axis.map_or_else(
                || self.catalog.text("viewport-snap-origin"),
                |axis| format!("{axis:?}"),
            ),
            egui::FontId::proportional(13.0),
            Color32::from_rgb(80, 230, 190),
        );
    }

    /// The hovered target as the viewport paints it. Measure and the camera
    /// tools act on points or the view, not on the face under the pointer, so
    /// filling that face would only flicker from face to face while aiming. Fillet and
    /// Chamfer take an edge, and Sweep, Offset and Push/Pull of the area between outlines
    /// mark the lines they take.
    pub(crate) fn painted_hover_target(&self) -> Option<&SelectionId> {
        self.hover.target.as_ref().filter(|target| {
            self.hover.object.is_none()
                && !self.picks_solid_edges()
                && !self.takes_a_ring_of(target)
                && !matches!(
                    self.active_tool,
                    ActiveTool::Measure
                        | ActiveTool::Sweep
                        | ActiveTool::PlanarOffset
                        | ActiveTool::Orbit
                        | ActiveTool::Pan
                        | ActiveTool::ZoomWindow
                )
        })
    }

    /// Outlines the group or component a click would take: filling the one face under the
    /// pointer would promise that face.
    pub(super) fn paint_hovered_object(&self, painter: &egui::Painter, rect: Rect) {
        let Some(object) = self.hover.object.as_ref() else {
            return;
        };
        if self.transform_tool.session.is_some() || self.object_is_selected(object) {
            return;
        }
        let Some([minimum, maximum]) = self.hovered_object_bounds(object) else {
            return;
        };
        let size = maximum - minimum;
        let corners = box_corners(size.x, size.y, size.z).map(|corner| corner + minimum);
        let stroke = Stroke::new(1.6_f32, HOVERED_OUTLINE);
        // Box corners differ in one coordinate along each of the 12 edges.
        for from in 0..8_usize {
            for bit in [1, 2, 4] {
                if from & bit == 0 {
                    let ends = [corners[from], corners[from | bit]];
                    painter.line_segment(ends.map(|corner| self.project(corner, rect)), stroke);
                }
            }
        }
    }

    /// The edge drawn on its own that a click would take.
    pub(super) fn paint_hovered_edge(&self, painter: &egui::Painter, edges: &[ProjectedEdge]) {
        let Some(hovered) = (self.painted_hover_target())
            .filter(|hovered| matches!(hovered.element, ElementId::Edge(_)))
            .filter(|_| self.transform_tool.session.is_none())
        else {
            return;
        };
        let stroke = Stroke::new(3.0_f32, HOVERED_OUTLINE);
        for edge in edges.iter().filter(|edge| edge.selection == *hovered) {
            painter.line_segment(edge.points, stroke);
        }
    }

    pub(super) fn paint_face_feedback<'a>(
        &self,
        painter: &egui::Painter,
        faces: impl Iterator<Item = &'a ProjectedFace>,
    ) {
        let faces = faces.collect::<Vec<_>>();
        let mut mesh = egui::Mesh::default();
        // Cycling to a hidden overlap is an explicit choice that must stay visible.
        let choosing_hidden_target =
            self.face_workflow.xray_preview() || self.hover.overlap_index != 0;
        // Draw the hovered target last, including when it is behind another body.
        for hovered_pass in [false, true] {
            for face in &faces {
                // A solid previewed is neither pointed at nor picked, but dimmed like any other.
                let dimmed = face.out_of_context && !self.selection.edit_context.is_empty();
                if face.previewed && !dimmed {
                    continue;
                }
                let hovered = self.painted_hover_target() == Some(&face.selection);
                if hovered != hovered_pass {
                    continue;
                }
                let selected = self.selection.paints(&face.selection)
                    && !self.takes_a_ring_of(&face.selection);
                let fill = if dimmed {
                    Color32::from_rgba_unmultiplied(190, 195, 205, 95)
                } else if hovered && choosing_hidden_target {
                    HOVER_FILL
                } else if selected {
                    // A click must visibly hold: the selection wins over the
                    // transient hover so pointer movement never masks it.
                    SELECTED_FILL
                } else if hovered {
                    HOVER_FILL
                } else {
                    continue;
                };
                add_filled_polygon(&mut mesh, face.polygon.points(), fill);
            }
        }
        if !mesh.indices.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }
    }
}

/// Appends a convex polygon to an unfeathered fill mesh. Tessellated faces
/// with holes contain long sliver triangles; feathering each of them as its
/// own polygon shoots anti-aliasing spikes far past the face.
pub(super) fn add_filled_polygon(mesh: &mut egui::Mesh, points: &[Pos2], color: Color32) {
    let base = u32::try_from(mesh.vertices.len()).expect("a viewport fill mesh must fit in u32");
    for point in points {
        mesh.colored_vertex(*point, color);
    }
    for index in 1..u32::try_from(points.len()).expect("a face vertex count must fit in u32") - 1 {
        mesh.add_triangle(base, base + index, base + index + 1);
    }
}

/// Whether the output fills `points` (in order, as one polygon of a fill
/// mesh) with a colour accepted by `color`; empty `points` matches any fill.
#[cfg(test)]
pub(crate) fn output_has_fill(
    shapes: &[egui::epaint::ClippedShape],
    points: &[Pos2],
    color: impl Fn(Color32) -> bool,
) -> bool {
    shapes.iter().any(|shape| {
        let egui::Shape::Mesh(mesh) = &shape.shape else {
            return false;
        };
        if points.is_empty() {
            return mesh.vertices.iter().any(|vertex| color(vertex.color));
        }
        mesh.vertices.windows(points.len()).any(|window| {
            window
                .iter()
                .zip(points)
                .all(|(vertex, point)| vertex.pos == *point && color(vertex.color))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_snap_works_in_empty_document_at_multiple_zooms_and_respects_plane_and_toggle() {
        let mut app = KetchupApp::new();
        app.new_document();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
        let origin = Vec3::new(0.0, 0.0, 0.0);
        for zoom in [0.5, 1.0, 4.0] {
            app.camera.zoom = zoom;
            let pointer = app.project(origin, rect) + Vec2::new(5.0, 2.0);
            assert_eq!(
                app.viewport_point_at_screen(pointer, rect, 0.0),
                Some(origin)
            );
            assert_eq!(app.drawing_input_point(pointer, rect), Some(origin));
            assert_eq!(app.origin_snap_at_screen(pointer, rect, 20.0), None);
            assert_eq!(
                app.origin_snap_at_screen(pointer + Vec2::new(10.0, 0.0), rect, 0.0),
                None
            );
            app.face_workflow.set_snaps_enabled(false);
            assert_ne!(
                app.viewport_point_at_screen(pointer, rect, 0.0),
                Some(origin)
            );
            app.face_workflow.set_snaps_enabled(true);
        }
    }

    #[test]
    fn context_readout_tracks_nested_groups_and_return_to_model() {
        let mut app = KetchupApp::new();
        app.document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::CreateGroup {
                    id: GroupId(100),
                    name: "Outer".into(),
                    transform: Transform::identity(),
                    parent: None,
                },
                CanonicalCommand::CreateGroup {
                    id: GroupId(101),
                    name: "Inner".into(),
                    transform: Transform::identity(),
                    parent: Some(GroupId(100)),
                },
            ]))
            .unwrap();
        let outside = app.edit_context_readout();
        assert!(app.enter_group_context(GroupId(100)));
        assert!(app.enter_group_context(GroupId(101)));
        let inside = app.edit_context_readout();
        assert!(inside.contains("Outer > Inner"));
        assert!(inside.contains('2'));
        assert!(app.exit_edit_context());
        assert!(!app.edit_context_readout().contains("Inner"));
        assert!(app.exit_edit_context());
        assert_eq!(app.edit_context_readout(), outside);
        assert!(app.enter_group_context(GroupId(100)));
        let label = app.catalog.text("viewport-context-up");
        let mut harness = egui_kittest::Harness::builder()
            .with_size(Vec2::new(1600.0, 1000.0))
            .build_state(|context, app: &mut KetchupApp| app.ui(context), app);
        use egui_kittest::kittest::Queryable as _;
        harness.run();
        harness.get_by_label(&label).click();
        harness.run();
        assert_eq!(harness.state().edit_context_depth(), 0);
        assert_eq!(harness.state().edit_context_readout(), outside);
    }

    #[test]
    fn active_context_dims_outside_geometry_with_a_visible_overlay() {
        let mut app = KetchupApp::new();
        app.document
            .apply_batch(&CommandBatch::new(vec![CanonicalCommand::CreateGroup {
                id: GroupId(100),
                name: "Editing".into(),
                transform: Transform::identity(),
                parent: None,
            }]))
            .unwrap();
        assert!(app.enter_group_context(GroupId(100)));
        let outside = ProjectedFace {
            selection: SelectionId {
                definition_id: INITIAL_BOX_DEFINITION,
                instance_path: InstancePath::root(OccurrenceId(1)),
                element: ElementId::Face {
                    axis: Axis::Z,
                    side: Side::Maximum,
                },
            },
            polygon: ProjectedPolygon::Triangle([
                Pos2::new(10.0, 10.0),
                Pos2::new(110.0, 10.0),
                Pos2::new(10.0, 110.0),
            ]),
            color: Color32::WHITE,
            depth: 0.0,
            previewed: false,
            out_of_context: true,
        };
        let context = egui::Context::default();
        let output = context.run(egui::RawInput::default(), |context| {
            app.paint_face_feedback(
                &context.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("outside-context-dimming"),
                )),
                std::iter::once(&outside),
            );
        });
        assert!(output_has_fill(&output.shapes, &[], |fill| fill
            == Color32::from_rgba_unmultiplied(190, 195, 205, 95)));
    }

    #[test]
    fn hovered_sliver_triangles_do_not_spike_past_the_face() {
        let mut app = KetchupApp::new();
        let selection = SelectionId {
            definition_id: INITIAL_BOX_DEFINITION,
            instance_path: InstancePath::root(OccurrenceId(1)),
            element: ElementId::Face {
                axis: Axis::X,
                side: Side::Maximum,
            },
        };
        app.hover.target = Some(selection.clone());
        // A face with pin holes tessellates into long slivers like this one.
        let sliver = [
            Pos2::new(300.0, 100.0),
            Pos2::new(300.4, 900.0),
            Pos2::new(300.0, 900.0),
        ];
        let face = ProjectedFace {
            selection,
            polygon: ProjectedPolygon::Triangle(sliver),
            color: Color32::WHITE,
            depth: 0.0,
            previewed: false,
            out_of_context: false,
        };
        let context = egui::Context::default();
        let output = context.run(egui::RawInput::default(), |context| {
            app.paint_face_feedback(
                &context.layer_painter(egui::LayerId::background()),
                std::iter::once(&face),
            );
        });
        let bounds = Rect::from_points(&sliver).expand(1.0);
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        assert!(!primitives.is_empty());
        for primitive in primitives {
            let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive else {
                continue;
            };
            for vertex in &mesh.vertices {
                assert!(
                    bounds.contains(vertex.pos),
                    "fill vertex {:?} escapes the face {bounds:?}",
                    vertex.pos
                );
            }
        }
    }

    #[test]
    fn measure_leaves_the_face_under_the_pointer_unfilled() {
        let mut app = KetchupApp::new();
        app.exact.worker_attempted = true;
        app.render.wgpu_target_format = Some(eframe::wgpu::TextureFormat::Rgba8Unorm);
        let context = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
            ..Default::default()
        };
        crate::tests::run_frame(&context, input(), |context| app.ui(context));
        let pointer = app.viewport_position(Vec3::new(50.0, 30.0, 20.0)).unwrap();
        for (tool, filled) in [(ActiveTool::Select, true), (ActiveTool::Measure, false)] {
            app.active_tool = tool;
            let mut raw = input();
            raw.events.push(egui::Event::PointerMoved(pointer));
            let output = context.run(raw, |context| app.ui(context));
            // The right-click menu still acts on what is under the pointer.
            assert!(app.hover.target.is_some(), "{tool:?}");
            assert_eq!(
                output_has_fill(&output.shapes, &[], |fill| fill == HOVER_FILL),
                filled,
                "{tool:?}"
            );
        }
    }

    #[test]
    fn native_viewport_emits_filled_hover_overlay_after_gpu_callback() {
        let mut app = KetchupApp::new();
        // Box faces throughout: an exact body arriving mid-test would rename
        // the hovered face, which this test of hover and Alt fills does not cover.
        app.exact.worker_attempted = true;
        app.render.wgpu_target_format = Some(eframe::wgpu::TextureFormat::Rgba8Unorm);
        let context = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
            ..Default::default()
        };
        crate::tests::run_frame(&context, input(), |context| app.ui(context));
        let pointer = app.viewport_position(Vec3::new(50.0, 30.0, 20.0)).unwrap();
        let mut raw = input();
        raw.events.push(egui::Event::PointerMoved(pointer));
        let output = context.run(raw, |context| app.ui(context));
        assert!(app.hover.target.is_some());
        let callback = output
            .shapes
            .iter()
            .position(|shape| matches!(shape.shape, egui::Shape::Callback(_)))
            .expect("native GPU scene");
        let overlay = output
            .shapes
            .iter()
            .position(|shape| {
                output_has_fill(std::slice::from_ref(shape), &[], |fill| fill == HOVER_FILL)
            })
            .expect("visible face fill, not just internal hover state");
        assert!(overlay > callback);

        app.select_from_viewport(app.hover.target.clone(), false);
        let mut raw = input();
        raw.events.push(egui::Event::PointerGone);
        let output = context.run(raw, |context| app.ui(context));
        assert!(output_has_fill(&output.shapes, &[], |fill| fill == SELECTED_FILL));

        assert!(app.copy_selected(Vec3::new(10.0, 0.0, 0.0)));
        app.active_tool = ActiveTool::PushPull;
        let mut raw = input();
        raw.events.push(egui::Event::PointerMoved(pointer));
        crate::tests::run_frame(&context, raw, |context| app.ui(context));
        let before = app.hover.target.clone();
        let revision = app.document_revision();
        let mut raw = input();
        raw.modifiers.alt = true;
        let output = context.run(raw, |context| app.ui(context));
        assert_ne!(app.hover.target, before);
        assert!(app.face_workflow.xray_preview());
        assert!(
            !app.view.contains(ViewFlag::Xray),
            "Alt must not change the persistent view setting"
        );
        assert!(
            output_has_fill(&output.shapes, &[], |fill| fill.a() == 72),
            "Alt must render translucent faces"
        );
        assert!(
            output_has_fill(&output.shapes, &[], |fill| fill == HOVER_FILL),
            "cycled target must have a filled highlight"
        );
        let chosen = app.hover.target.clone();
        let output = context.run(input(), |context| app.ui(context));
        assert_eq!(app.hover.target, chosen);
        assert!(!app.face_workflow.xray_preview());
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| matches!(shape.shape, egui::Shape::Callback(_)))
        );
        assert_eq!(app.document_revision(), revision);
    }

    #[test]
    fn an_alt_choice_ends_when_the_pointer_moves_after_alt_is_released() {
        let mut app = KetchupApp::new();
        // Box faces throughout: an exact body arriving mid-test would rename
        // the hovered face, which this test of Alt cycling does not cover.
        app.exact.worker_attempted = true;
        app.render.wgpu_target_format = Some(eframe::wgpu::TextureFormat::Rgba8Unorm);
        let context = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
            ..Default::default()
        };
        crate::tests::run_frame(&context, input(), |context| app.ui(context));
        let pointer = app.viewport_position(Vec3::new(50.0, 30.0, 20.0)).unwrap();
        let mut raw = input();
        raw.events.push(egui::Event::PointerMoved(pointer));
        crate::tests::run_frame(&context, raw, |context| app.ui(context));
        let front = app.hover.target.clone();
        assert!(front.is_some());

        let mut raw = input();
        raw.modifiers.alt = true;
        crate::tests::run_frame(&context, raw, |context| app.ui(context));
        assert_ne!(app.hover.target, front, "Alt chooses the part behind");
        let mut raw = input();
        raw.modifiers.alt = true;
        raw.events
            .push(egui::Event::PointerMoved(pointer + Vec2::new(1.0, 1.0)));
        crate::tests::run_frame(&context, raw, |context| app.ui(context));
        assert_ne!(app.hover.overlap_index, 0, "moving with Alt held keeps it");

        crate::tests::run_frame(&context, input(), |context| app.ui(context));
        assert_ne!(
            app.hover.overlap_index, 0,
            "released Alt keeps the choice for a click on the spot"
        );
        let mut raw = input();
        raw.events.push(egui::Event::PointerMoved(pointer));
        crate::tests::run_frame(&context, raw, |context| app.ui(context));
        assert_eq!(app.hover.overlap_index, 0);
        assert_eq!(
            app.hover.target, front,
            "moving on picks the front part again"
        );
    }

    #[test]
    fn clicked_selection_stays_visible_while_the_pointer_keeps_moving() {
        let mut app = KetchupApp::new();
        app.render.wgpu_target_format = Some(eframe::wgpu::TextureFormat::Rgba8Unorm);
        let context = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
            ..Default::default()
        };
        crate::tests::run_frame(&context, input(), |context| app.ui(context));
        let pointer = app.viewport_position(Vec3::new(50.0, 30.0, 20.0)).unwrap();
        let mut raw = input();
        raw.events.push(egui::Event::PointerMoved(pointer));
        crate::tests::run_frame(&context, raw, |context| app.ui(context));
        for pressed in [true, false] {
            let mut raw = input();
            raw.events.push(egui::Event::PointerButton {
                pos: pointer,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            crate::tests::run_frame(&context, raw, |context| app.ui(context));
        }
        let selected = app.selection.primary.clone().expect("click selects");
        let selection_stroke = Color32::from_rgb(240, 78, 35);
        for offset in [
            Vec2::new(3.0, 2.0),
            Vec2::new(-4.0, 3.0),
            Vec2::splat(600.0),
        ] {
            let mut raw = input();
            raw.events.push(egui::Event::PointerMoved(pointer + offset));
            let output = context.run(raw, |context| app.ui(context));
            // The box face clicked before its exact body arrived moves to the
            // exact face on that side once it does (TST-3); it stays selected.
            let primary = app.selection.primary.clone().expect("selection stays");
            assert!(
                primary == selected
                    || (primary.instance_path == selected.instance_path
                        && matches!(primary.element, ElementId::TopologicalFace(_))),
                "{primary:?} replaced {selected:?}"
            );
            let fills = |fill| output_has_fill(&output.shapes, &[], |color| color == fill);
            assert!(
                fills(SELECTED_FILL),
                "selected face lost its fill at {offset:?}"
            );
            assert!(
                !fills(HOVER_FILL),
                "hover masked the selection at {offset:?}"
            );
            assert!(
                output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::LineSegment { stroke, .. } if stroke.color == selection_stroke)),
                "selected part outline missing in the Select tool at {offset:?}"
            );
        }
    }

    /// Review TST-3: a face clicked while the exact body was still being
    /// evaluated named the box side; once the exact faces were drawn nothing
    /// matched it, so the face lost its fill and Push/Pull its exact face.
    #[test]
    fn a_face_clicked_before_the_exact_body_arrives_moves_to_the_exact_face() {
        use std::time::{Duration, Instant};
        let mut app = KetchupApp::new();
        app.render.wgpu_target_format = Some(eframe::wgpu::TextureFormat::Rgba8Unorm);
        // The evaluation has not started yet: the click lands on the box.
        app.exact.retry_at = Some(Instant::now() + Duration::from_secs(3600));
        let context = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
            ..Default::default()
        };
        crate::tests::run_frame(&context, input(), |context| app.ui(context));
        let pointer = app.viewport_position(Vec3::new(50.0, 30.0, 20.0)).unwrap();
        let mut raw = input();
        raw.events.push(egui::Event::PointerMoved(pointer));
        crate::tests::run_frame(&context, raw, |context| app.ui(context));
        for pressed in [true, false] {
            let mut raw = input();
            raw.events.push(egui::Event::PointerButton {
                pos: pointer,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            crate::tests::run_frame(&context, raw, |context| app.ui(context));
        }
        assert!(app.exact.task.is_none() && app.exact.source.is_none());
        let clicked = app.selection.primary.clone().expect("click selects");
        assert_eq!(
            clicked.element,
            ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum
            }
        );

        app.exact.retry_at = None;
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.exact.task.is_some() || app.exact.source.is_none() {
            assert!(Instant::now() < deadline, "the exact body never arrived");
            crate::tests::run_frame(&context, input(), |context| app.ui(context));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        let selected = app.selection.primary.clone().expect("selection kept");
        assert!(
            matches!(selected.element, ElementId::TopologicalFace(_)),
            "{selected:?}"
        );
        assert_eq!(selected.instance_path, clicked.instance_path);
        let face = app.selected_planar_face(&selected).expect("exact face");
        assert_eq!(face.normal, Vec3::new(0.0, 0.0, 1.0));
        for offset in [Vec2::ZERO, Vec2::new(3.0, 2.0), Vec2::splat(600.0)] {
            let mut raw = input();
            raw.events.push(egui::Event::PointerMoved(pointer + offset));
            let output = context.run(raw, |context| app.ui(context));
            assert_eq!(app.selection.primary.as_ref(), Some(&selected));
            assert!(
                output_has_fill(&output.shapes, &[], |color| color == SELECTED_FILL),
                "selected face lost its fill at {offset:?}"
            );
        }
    }

    #[test]
    fn cycled_back_face_emits_a_filled_hover_overlay() {
        let mut app = KetchupApp::new();
        // Box faces throughout: an exact body arriving mid-test would rename
        // the cycled face, which this test of the back-face fill does not cover.
        app.exact.worker_attempted = true;
        app.render.wgpu_target_format = Some(eframe::wgpu::TextureFormat::Rgba8Unorm);
        let context = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
            ..Default::default()
        };
        crate::tests::run_frame(&context, input(), |context| app.ui(context));
        let pointer = app.viewport_position(Vec3::new(50.0, 30.0, 20.0)).unwrap();
        let mut raw = input();
        raw.events.push(egui::Event::PointerMoved(pointer));
        crate::tests::run_frame(&context, raw, |context| app.ui(context));

        let forward = Vec3::new(
            -f64::from(app.camera.yaw.sin() * app.camera.pitch.sin()),
            -f64::from(app.camera.yaw.cos() * app.camera.pitch.sin()),
            -f64::from(app.camera.pitch.cos()),
        );
        let (hidden_index, hidden) = app
            .hover
            .pick
            .as_ref()
            .expect("the box must be pickable")
            .overlapping
            .iter()
            .enumerate()
            .find(|(_, hit)| !face_is_visible(&hit.reference.element, forward))
            .map(|(index, hit)| (index, hit.reference.clone()))
            .expect("the ray must expose a back face for overlap cycling");
        app.hover.overlap_index = hidden_index;
        app.refresh_hover_choice();
        assert_eq!(app.hover.target.as_ref(), Some(&hidden));

        let output = context.run(input(), |context| app.ui(context));
        assert_eq!(app.hover.target.as_ref(), Some(&hidden));
        assert!(
            output_has_fill(&output.shapes, &[], |fill| fill == HOVER_FILL),
            "a cycled back face must remain visibly highlighted"
        );
    }

    #[test]
    fn locked_vertical_line_preview_is_blue_and_keeps_its_spatial_length() {
        let mut app = KetchupApp::new();
        app.active_tool = ActiveTool::Line;
        app.gesture.sketch.start = Some(Vec3::new(0.0, 0.0, 20.0));
        app.gesture.sketch.cursor = Some(Vec3::new(0.0, 0.0, 55.0));
        app.gesture.sketch.axis_lock = Some(Axis::Z);
        let context = egui::Context::default();
        let output = context.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600.0, 1000.0))),
                ..Default::default()
            },
            |context| app.ui(context),
        );
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::LineSegment { stroke, .. }
                if stroke.width == 2.5 && stroke.color == Color32::from_rgb(80, 145, 255)
        )));
    }
}
