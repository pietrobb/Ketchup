//! The Offset tool: new outlines at a distance from a drawn one, or from the border of a flat
//! face of a solid; what they are offset from stays (R1223og-PP-9, PP-15, PP-G5).
use super::picked_face::plane_of_outline;
use super::profile_extrusion::placed_direction;
use super::profile_source::{drawn_outline, holds_spline};
use super::push_pull_gesture::lands_again;
use super::sweep_path::{PathSource, SweepRefusal};
use super::sweep_tool::{Basis, PICKED};
use super::tool_snaps::holds_a_solid;
use crate::app::new_outline::NewOutlines;
use crate::*;
use ketchup_interaction::exact_projection::TopologicalPickError;
use ketchup_model::exact_face_outline::face_outline;
use ketchup_model::profile_offset::{ProfileOffsetRefusal, offset_profile};

/// The outline to offset, as the document has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OffsetSource {
    basis: Basis,
    of: PathSource,
    segments: Vec<ProfileSegment>,
    /// Where the outline stands in the model, and in its group.
    world: Transform,
    transform: Transform,
    parent: Option<GroupId>,
}

/// What was clicked in the tool, and when and where: a double click only takes it.
pub(crate) struct OffsetPick {
    source: OffsetSource,
    pressed: Option<(f64, Pos2)>,
}

/// The outlines the tool draws when it is confirmed, the largest first: several where the
/// drawn one falls apart or a gap closes round a hole.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlanarOffsetPreview {
    pub(crate) source: OffsetSource,
    distance_mm: f64,
    outlines: Vec<Vec<ProfileSegment>>,
}

/// Why Offset draws no outline.
enum OffsetRefusal {
    ZeroDistance,
    /// A group stretches the outline, so one distance is not the same all round.
    Stretched,
    Outline(ProfileOffsetRefusal),
}

impl OffsetRefusal {
    fn text(&self, catalog: &LocaleCatalog) -> String {
        let key = match self {
            Self::ZeroDistance => "digest-planar-offset-zero",
            Self::Stretched => "digest-planar-offset-stretched",
            Self::Outline(ProfileOffsetRefusal::NotAnOutline) => "digest-shape-no-area",
            Self::Outline(ProfileOffsetRefusal::Collapses) => "digest-planar-offset-collapses",
            Self::Outline(ProfileOffsetRefusal::TooManySides) => {
                let most = limits::PLANAR_PROFILE_SEGMENTS.to_string();
                return catalog.format(
                    "digest-planar-offset-too-many",
                    &BTreeMap::from([("count", most)]),
                );
            }
        };
        catalog.text(key)
    }
}

impl OffsetSource {
    /// The plane of the outline in the model and the scale it stands at there, `None` when
    /// it is stretched more along one direction than along another.
    fn plane(&self) -> Option<(WorkplaneFrame, f64)> {
        let (x, scale) = placed_direction(self.world, [1.0, 0.0, 0.0])?;
        let (y, other) = placed_direction(self.world, [0.0, 1.0, 0.0])?;
        let even = (scale - other).abs() <= ROUNDING * scale && dot(x, y).abs() <= ROUNDING;
        let frame = WorkplaneFrame {
            origin_mm: self.world.transform_point([0.0; 3]),
            x_axis: x.into(),
            y_axis: y.into(),
            normal: cross(x, y).into(),
        };
        even.then_some((frame, scale))
    }

    fn placed(&self, [x, y]: [f64; 2]) -> Vec3 {
        Vec3::from(self.world.transform_point([x, y, 0.0]))
    }

    fn offset(&self, distance_mm: f64) -> Result<Vec<Vec<ProfileSegment>>, OffsetRefusal> {
        if distance_mm.abs() <= APPROXIMATION {
            return Err(OffsetRefusal::ZeroDistance);
        }
        let (_, scale) = self.plane().ok_or(OffsetRefusal::Stretched)?;
        offset_profile(&self.segments, distance_mm / scale).map_err(OffsetRefusal::Outline)
    }
}

/// The corners of `segments`, curves in steps.
fn traced(segments: &[ProfileSegment]) -> Option<Vec<[f64; 2]>> {
    let lines = segments
        .iter()
        .map(|segment| profile_segment_polyline(segment, PROFILE_CURVE_STEPS));
    Some(lines.collect::<Option<Vec<_>>>()?.concat())
}

/// Why nothing can be offset from what was clicked, in the user's language.
fn pick_refusal(refusal: &SweepRefusal, catalog: &LocaleCatalog) -> Rejection {
    catalog.refusal(match refusal {
        SweepRefusal::OpenSection => "error-offset-open",
        SweepRefusal::Spline => "error-offset-spline",
        SweepRefusal::FaceNotFlat => "error-offset-face-curved",
        SweepRefusal::CurvedPath => "error-offset-face-edge",
        _ => return refusal.rejection(catalog),
    })
}

impl KetchupApp {
    /// What is offset: the face or outline clicked, else the outline selected.
    pub(crate) fn planar_offset_source(&self) -> Option<OffsetSource> {
        let snapshot = self.document.current();
        if let Some(pick) = &self.gesture.offset {
            let stands = pick.source.basis == self.pick_basis(&snapshot);
            return stands.then(|| pick.source.clone());
        }
        let selection = self.selected_outline_face()?;
        if !selection.instance_path.is_root() || (self.profile_unavailable_key()).is_some() {
            return None;
        }
        let (segments, _) = drawn_outline(&snapshot, selection.definition_id)?;
        let occurrence = snapshot.occurrence(selection.instance_path.root_occurrence())?;
        Some(OffsetSource {
            basis: self.pick_basis(&snapshot),
            segments: segments.to_vec(),
            world: snapshot.world_transform_for_occurrence(occurrence.id())?,
            transform: occurrence.transform(),
            parent: occurrence.parent(),
            of: PathSource::Outline(selection.instance_path),
        })
    }

    /// Whether there is an outline or a face to offset. What is drawn in an opened component
    /// would stand outside of it, where nothing in it can be pushed or pulled with it.
    pub(crate) fn holds_an_offset_source(&self, snapshot: &Snapshot) -> bool {
        self.component_is_closed()
            && (holds_a_solid(snapshot)
                || self.holds_a_sweep_section()
                || self.planar_offset_source().is_some())
    }

    /// Whether a click takes what is offset.
    fn picks_offset(&self) -> bool {
        self.active_tool == ActiveTool::PlanarOffset && self.planar_offset_source().is_none()
    }

    /// Starts the tool just chosen with the outline or the one face selected, or asks for one.
    pub(crate) fn begin_offset_tool(&mut self) {
        if self.picks_offset()
            && let [(_, face)] = &self.selection.topological[..]
            && face.target().reference.kind == TopologicalElementKind::Face
        {
            let source = PathSource::Face(Box::new(face.clone()));
            match self.read_offset_source(&self.document.current(), source) {
                Ok(source) => self.take_offset_source(source, None),
                // Another face may be clicked instead.
                Err(refusal) => {
                    ketchup_rejection::log!("the selected face is not offset: {refusal:?}");
                }
            }
        }
        self.refresh_planar_offset_preview();
    }

    fn ask_for_the_offset_pick(&mut self) {
        self.status_key = "status-planar-offset-pick";
        self.digest = self.catalog.text(self.status_key);
    }

    /// The outline of `of`, which may be drawn on a face of a part in a component: what is
    /// made of it belongs where something drawn there does.
    fn read_offset_source(
        &self,
        snapshot: &Snapshot,
        of: PathSource,
    ) -> Result<OffsetSource, SweepRefusal> {
        let part = self.part_in_reach(snapshot, of.part())?;
        let gone = SweepRefusal::Gone(TopologicalPickError::OccurrenceUnavailable);
        let (segments, world) = match &of {
            PathSource::Face(pick) => {
                let (body, ordinal) = self.picked_body(snapshot, part.definition_id, pick)?;
                let outline = face_outline(&body, ordinal)?
                    .placed(&part.transform)
                    .ok_or(SweepRefusal::PartStretched {
                        part: part.occurrence_name,
                    })?;
                let (axes, world) = plane_of_outline(&outline).ok_or(SweepRefusal::FaceNotFlat)?;
                let segments = outline.outer.iter().map(|piece| axes.flattened(piece));
                (segments.collect(), world)
            }
            PathSource::Outline(_) => {
                let (segments, closed) =
                    drawn_outline(snapshot, part.definition_id).ok_or_else(|| gone.clone())?;
                if !closed {
                    return Err(SweepRefusal::OpenSection);
                }
                if holds_spline(segments) {
                    return Err(SweepRefusal::Spline);
                }
                (segments.to_vec(), part.transform)
            }
            PathSource::Lines(_) | PathSource::Edge(_) => return Err(SweepRefusal::OpenSection),
        };
        let own = (of.part().is_root() && matches!(of, PathSource::Outline(_)))
            .then(|| snapshot.occurrence(of.part().root_occurrence()))
            .flatten();
        let (parent, transform) = match own {
            Some(outline) => (outline.parent(), outline.transform()),
            None => self.placed_in_open_group(world).ok_or(gone)?,
        };
        Ok(OffsetSource {
            basis: self.pick_basis(snapshot),
            of,
            segments,
            world,
            transform,
            parent,
        })
    }

    /// Takes what is under the pointer. A click that takes nothing says why.
    fn press_offset_source(&mut self, pressed: Option<(f64, Pos2)>, pointer: Pos2, rect: Rect) {
        self.drop_offset_pick();
        self.end_transform_correction();
        // Opened from the list of parts while the tool was on.
        if !self.component_is_closed() {
            self.digest = self.command_unavailable_reason(AppCommand::PlanarOffset);
            return;
        }
        let source = self.closed_border_at(pointer, rect).or_else(|| {
            let line = self.open_edge_at_screen(pointer, rect)?;
            Some(PathSource::Lines(line.instance_path))
        });
        let Some(source) = source else {
            self.ask_for_the_offset_pick();
            if let Some(key) = (self.hover.target.as_ref()).and_then(|hit| self.unpickable_key(hit))
            {
                self.digest = self.catalog.text(key);
            }
            return;
        };
        match self.read_offset_source(&self.document.current(), source) {
            Ok(source) if source.plane().is_none() => {
                self.digest = OffsetRefusal::Stretched.text(&self.catalog);
            }
            Ok(source) => {
                self.take_offset_source(source, pressed);
                self.gesture.planar_offset_mm =
                    self.planar_offset_distance_at_screen(pointer, rect);
                self.refresh_planar_offset_preview();
            }
            Err(refusal) => {
                let refusal = pick_refusal(&refusal, &self.catalog);
                self.report_exact_refusal(&refusal);
            }
        }
    }

    fn take_offset_source(&mut self, source: OffsetSource, pressed: Option<(f64, Pos2)>) {
        self.gesture.offset = Some(OffsetPick { source, pressed });
        self.selection.clear();
        self.status_key = "status-planar-offset-preview";
    }

    /// Drops what was clicked and its preview; false when nothing was. The tool asks for
    /// another face or outline.
    pub(crate) fn drop_offset_pick(&mut self) -> bool {
        let picked = self.gesture.offset.take().is_some();
        if picked {
            self.gesture.planar_offset_mm = None;
            self.tool_preview.close::<PlanarOffsetPreview>();
            if self.active_tool == ActiveTool::PlanarOffset {
                self.ask_for_the_offset_pick();
            }
        }
        picked
    }

    /// Keeps what was clicked over a change of the document that left it as it was, and drops
    /// it otherwise.
    pub(crate) fn carry_offset_pick(&mut self, snapshot: &Snapshot) {
        let basis = self.pick_basis(snapshot);
        let Some(pick) = (self.gesture.offset.as_ref()).filter(|pick| pick.source.basis != basis)
        else {
            return;
        };
        let (was, pressed) = (pick.source.clone(), pick.pressed);
        self.rebind_exact_results(snapshot);
        let results =
            (self.topology_results_for_snapshot(snapshot)).unwrap_or(&self.exact.topology_results);
        let now = (was.of.carried_to(snapshot, results))
            .map_err(SweepRefusal::Gone)
            .and_then(|of| self.read_offset_source(snapshot, of));
        // What the change says of itself stays in the status line.
        let said = self.digest.clone();
        match now {
            Ok(source) if source.segments == was.segments && source.world == was.world => {
                self.gesture.offset = Some(OffsetPick { source, pressed });
                if self.tool_preview.get::<PlanarOffsetPreview>().is_some() {
                    self.refresh_planar_offset_preview();
                }
            }
            Ok(_) => {
                self.drop_offset_pick();
            }
            Err(refusal) => {
                ketchup_rejection::log!("what is offset ended with the edit: {refusal:?}");
                self.drop_offset_pick();
            }
        }
        self.digest = said;
    }

    /// How far the pointer is from the outline that is offset, in its plane:
    /// negative inside, positive outside.
    pub(crate) fn planar_offset_distance_at_screen(
        &self,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<f64> {
        let source = self.planar_offset_source()?;
        let (frame, scale) = source.plane()?;
        let hit = crate::drawing_plane::local_point(
            frame,
            self.screen_to_workplane(pointer, rect, frame)?,
        );
        signed_outline_distance(&traced(&source.segments)?, [hit.x / scale, hit.y / scale])
            .map(|distance| distance * scale)
    }

    /// The offset the Offset tool applies: the typed distance, else the one the
    /// pointer asks for, rounded as it is shown.
    fn planar_offset_request(&self) -> Option<f64> {
        if self.value_box.input.trim().is_empty() {
            let shown = format_height(self.gesture.planar_offset_mm?);
            return parse_distance_mm(&shown, self.window.decimal);
        }
        parse_distance_mm(&self.value_box.input, self.window.decimal)
    }

    /// Previews the outline through the pointer until a distance is typed.
    pub(crate) fn follow_offset_pointer(&mut self, ui: &egui::Ui, response: &egui::Response) {
        if self.active_tool == ActiveTool::PlanarOffset
            && self.value_box.input.trim().is_empty()
            && response.hovered()
            && let Some(pointer) = ui.input(|input| input.pointer.hover_pos())
        {
            let distance_mm = self.planar_offset_distance_at_screen(pointer, response.rect);
            if distance_mm != self.gesture.planar_offset_mm {
                self.gesture.planar_offset_mm = distance_mm;
                self.refresh_planar_offset_preview();
            }
        }
    }

    /// Takes what is offset; then draws the outline at the typed distance, else through the
    /// clicked point.
    pub(crate) fn click_planar_offset(&mut self, ui: &egui::Ui, pointer: Pos2, rect: Rect) {
        if self.picks_offset() {
            let pressed = Some((ui.input(|input| input.time), pointer));
            return self.press_offset_source(pressed, pointer, rect);
        }
        let pressed = self.gesture.offset.as_ref().and_then(|pick| pick.pressed);
        if lands_again(ui, pressed, pointer) {
            return;
        }
        if self.value_box.input.trim().is_empty() {
            self.gesture.planar_offset_mm = self.planar_offset_distance_at_screen(pointer, rect);
        }
        if self.refresh_planar_offset_preview() {
            self.confirm_planar_offset_preview();
        }
    }

    pub(crate) fn refresh_planar_offset_preview(&mut self) -> bool {
        self.tool_preview.close::<PlanarOffsetPreview>();
        let Some(source) = self.planar_offset_source() else {
            self.ask_for_the_offset_pick();
            return false;
        };
        let distance_mm = self.planar_offset_request().unwrap_or(0.0);
        let outlines = match source.offset(distance_mm) {
            Ok(outlines) => outlines,
            Err(refusal) => {
                self.digest = refusal.text(&self.catalog);
                return false;
            }
        };
        self.tool_preview.open(PlanarOffsetPreview {
            source,
            distance_mm,
            outlines,
        });
        self.status_key = "status-planar-offset-preview";
        self.digest = self.catalog.format(
            "digest-planar-offset-live",
            &BTreeMap::from([("distance", format_height(distance_mm))]),
        );
        true
    }

    /// The distance of the offset shown, for tests.
    #[must_use]
    pub fn planar_offset_preview_mm(&self) -> Option<f64> {
        let preview = self.tool_preview.get::<PlanarOffsetPreview>()?;
        (self.planar_offset_preview_is_current()).then_some(preview.distance_mm)
    }

    /// Whether the outline shown is still the one asked for.
    #[must_use]
    pub fn planar_offset_preview_is_current(&self) -> bool {
        (self.tool_preview.get::<PlanarOffsetPreview>()).is_some_and(|preview| {
            self.planar_offset_request() == Some(preview.distance_mm)
                && self.planar_offset_source().as_ref() == Some(&preview.source)
        })
    }

    /// The outlines shown, in the model.
    pub(crate) fn planar_offset_preview_outlines(&self) -> Option<Vec<Vec<Vec3>>> {
        let preview = self.tool_preview.get::<PlanarOffsetPreview>()?;
        let place = |point| preview.source.placed(point);
        (preview.outlines.iter())
            .map(|outline| Some(traced(outline)?.into_iter().map(place).collect()))
            .collect()
    }

    /// Draws what a click takes, or what was clicked and the outlines offset from it.
    pub(crate) fn paint_planar_offset_preview(&self, painter: &egui::Painter, rect: Rect) {
        if self.picks_offset() {
            let source =
                (self.hover.pointer).and_then(|pointer| self.closed_border_at(pointer, rect));
            self.paint_what_a_click_takes(painter, rect, source);
        }
        let taken = self.gesture.offset.as_ref().and_then(|pick| {
            let outline = traced(&pick.source.segments)?.into_iter();
            Some(outline.map(|point| pick.source.placed(point)).collect())
        });
        let stroke = Stroke::new(2.0_f32, PICKED);
        for outline in
            (taken.into_iter()).chain(self.planar_offset_preview_outlines().into_iter().flatten())
        {
            let points = (outline.into_iter())
                .map(|point: Vec3| self.project(point, rect))
                .collect();
            painter.add(egui::Shape::line(points, stroke));
        }
    }

    pub(crate) fn confirm_planar_offset_preview(&mut self) -> bool {
        let current = self.planar_offset_preview_is_current();
        let taken = self.tool_preview.remove::<PlanarOffsetPreview>();
        let Some(preview) = taken.filter(|_| current) else {
            self.status_key = "error-preview-stale";
            return false;
        };
        let new = NewOutlines {
            outlines: preview.outlines,
            closed: true,
            transform: preview.source.transform,
            parent: preview.source.parent,
            default_name_key: "model-default-offset",
            profile_name_key: "model-planar-offset-feature",
        };
        if !self.add_outlines(new, Vec::new()) {
            return false;
        }
        self.gesture.offset = None;
        self.gesture.planar_offset_mm = None;
        self.active_tool = ActiveTool::Select;
        self.value_box.input.clear();
        self.status_key = "status-ready";
        self.digest = self.catalog.format(
            "digest-planar-offset-committed",
            &BTreeMap::from([("distance", format_height(preview.distance_mm))]),
        );
        true
    }
}
