//! Sweep: a drawn outline, then the path it is carried along, picked from what is drawn and
//! from solids. The solid of the picks is drawn by `live_exact_preview`, and Enter makes it a
//! part of its own; what a path can be is read by `sweep_path` (R1223og-PP-G2).
use super::overlay_edges::seen_points;
use super::profile_source::drawn_outline;
use super::sweep_path::{PathPick, PathSource, SweepRefusal, chain_of};
use super::viewport::face_color_from_normal;
use crate::drawn_shape::{consumed, sweep_line};
use crate::viewport_feedback::HOVERED_OUTLINE;
use crate::*;
use ketchup_model::path_chain::{placed, point_at};
use ketchup_model::sweep_placement::{
    SweepPlacement, SweepPlacementRefusal, SweepSection, place_section,
};

/// What is picked is drawn in this colour, as what is selected is.
pub(crate) const PICKED: Color32 = Color32::from_rgb(255, 199, 68);

/// How near, in points, the pointer has to be to an edge of a solid to mean it and not the
/// face it ends, as in Select.
const EDGE_REACH: f32 = 3.0;

/// Straight pieces an arc or a curve of a path is drawn with.
const CURVE_STEPS: u16 = 48;

/// The document and the open group or component something was picked in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Basis {
    document_id: DocumentId,
    revision: u64,
    canonical_digest: String,
    context: Vec<EditContext>,
}

/// The section and the path picked; the document is unchanged until Enter.
pub(crate) struct SweepPick {
    basis: Basis,
    section_of: InstancePath,
    section: SweepSection,
    path: Vec<PathPick>,
}

/// What a click takes now, and its lines and arcs once they were read.
pub(crate) struct HoveredSweep {
    basis: Basis,
    source: PathSource,
    pieces: Vec<SpatialPathSegment>,
}

/// The part the picks make.
#[derive(Clone, Debug)]
pub(crate) struct SweepPreview {
    pub(crate) batch: CommandBatch,
    pub(crate) definition_id: DefinitionId,
    occurrence_id: OccurrenceId,
    parent: Option<GroupId>,
    placement: SweepPlacement,
    pub(crate) length_mm: f64,
}

/// `path` with `pick` added, taken away when it is there already, or instead of a path it
/// does not go on from.
fn with_pick(path: &[PathPick], pick: PathPick) -> Result<Vec<PathPick>, SweepRefusal> {
    let is_same = |old: &PathPick| {
        old.pieces.len() == pick.pieces.len()
            && old.pieces.iter().all(|piece| pick.pieces.contains(piece))
    };
    if let Some(same) = path.iter().position(is_same) {
        let mut rest = path.to_vec();
        rest.remove(same);
        if !rest.is_empty() {
            chain_of(&rest)?;
        }
        return Ok(rest);
    }
    if !(pick.source.goes_on() && path.iter().all(|old| old.source.goes_on())) {
        return Ok(vec![pick]);
    }
    let mut longer = path.to_vec();
    longer.push(pick.clone());
    match chain_of(&longer) {
        Ok(_) => Ok(longer),
        Err(SweepRefusal::Apart) if matches!(pick.source, PathSource::Lines(_)) => Ok(vec![pick]),
        Err(refusal) => Err(refusal),
    }
}

impl KetchupApp {
    pub(crate) fn pick_basis(&self, snapshot: &Snapshot) -> Basis {
        Basis {
            document_id: snapshot.document_id(),
            revision: snapshot.revision_id(),
            canonical_digest: snapshot.canonical_digest(),
            context: self.selection.edit_context.clone(),
        }
    }

    /// Whether what is picked was picked in the document as it is now.
    pub(crate) fn sweep_pick_stands(&self) -> bool {
        (self.gesture.sweep.as_ref())
            .is_some_and(|pick| pick.basis == self.pick_basis(&self.document.current()))
    }

    /// Whether a click takes a part of the path, such as an edge of a solid.
    pub(crate) fn picks_sweep_path(&self) -> bool {
        self.active_tool == ActiveTool::Sweep && self.gesture.sweep.is_some()
    }

    /// Whether the active tool collects picks until Enter: Shell, Fillet, Chamfer and Sweep.
    pub(crate) fn collects_picks(&self) -> bool {
        self.finish_kind().is_some() || self.active_tool == ActiveTool::Sweep
    }

    /// A click of one of those tools.
    pub(crate) fn press_collecting_tool(&mut self, pointer: Pos2, rect: Rect) {
        if self.active_tool == ActiveTool::Sweep {
            self.press_sweep(pointer, rect);
        } else {
            self.press_finish_tool(pointer, rect);
        }
    }

    /// Marks what is picked in one of those tools and what a click takes.
    pub(crate) fn paint_collected_picks(&self, painter: &egui::Painter, rect: Rect) {
        self.paint_hovered_finish_pick(painter, rect);
        if self.active_tool == ActiveTool::Sweep {
            self.paint_sweep(painter, rect);
        }
    }

    /// Starts the tool just chosen with the outline selected, or asks for one.
    pub(crate) fn begin_sweep_tool(&mut self) {
        self.ask_for_the_next_sweep_pick();
        let snapshot = self.document.current();
        let selected = self.selected_outline_face().filter(|face| {
            drawn_outline(&snapshot, face.definition_id).is_some_and(|(_, closed)| closed)
        });
        if let Some(face) = selected {
            self.take_sweep_section(face.instance_path);
            if self.gesture.sweep.is_none() {
                self.ask_for_the_next_sweep_pick();
            }
        }
    }

    /// Says what to click next.
    fn ask_for_the_next_sweep_pick(&mut self) {
        self.status_key = match &self.gesture.sweep {
            None => "status-sweep-section",
            Some(pick) if pick.path.is_empty() => "status-sweep-path",
            Some(_) => "status-sweep-confirm",
        };
        self.digest = self.catalog.text(self.status_key);
    }

    fn refuse_sweep(&mut self, refusal: &SweepRefusal) {
        let refusal = refusal.rejection(&self.catalog);
        self.report_exact_refusal(&refusal);
    }

    /// Takes the section, then the path piece by piece. A click that takes nothing says why
    /// and leaves what is picked.
    fn press_sweep(&mut self, pointer: Pos2, rect: Rect) {
        if !self.sweep_pick_stands() {
            self.drop_sweep_pick();
        }
        let source = self.sweep_source_at(pointer, rect);
        self.end_transform_correction();
        match source {
            Some(source) if self.gesture.sweep.is_none() => match source {
                PathSource::Outline(part) => self.take_sweep_section(part),
                PathSource::Lines(_) => self.refuse_sweep(&SweepRefusal::OpenSection),
                PathSource::Edge(_) | PathSource::Face(_) => self.ask_for_the_next_sweep_pick(),
            },
            Some(source) => self.take_path_pick(source),
            None => {
                self.ask_for_the_next_sweep_pick();
                if let Some(key) = (self.hover.target.as_ref())
                    .filter(|_| self.gesture.sweep.is_some())
                    .and_then(|hit| self.unpickable_key(hit))
                {
                    self.digest = self.catalog.text(key);
                }
            }
        }
    }

    fn take_sweep_section(&mut self, part: InstancePath) {
        let snapshot = self.document.current();
        match self.read_sweep_section(&snapshot, &part) {
            Ok(section) => {
                self.gesture.sweep = Some(SweepPick {
                    basis: self.pick_basis(&snapshot),
                    section_of: part,
                    section,
                    path: Vec::new(),
                });
                self.selection.clear();
                self.ask_for_the_next_sweep_pick();
            }
            Err(refusal) => self.refuse_sweep(&refusal),
        }
    }

    fn take_path_pick(&mut self, source: PathSource) {
        let snapshot = self.document.current();
        let Some(pick) = &self.gesture.sweep else {
            return;
        };
        let taken = if source.part() == &pick.section_of {
            Err(SweepRefusal::SameShape)
        } else {
            self.read_sweep_path(&snapshot, &source)
                .and_then(|pieces| with_pick(&pick.path, PathPick { source, pieces }))
        };
        match taken {
            Ok(path) => self.show_sweep_along(path),
            Err(refusal) => self.refuse_sweep(&refusal),
        }
    }

    /// Previews the section carried along `path`. A path not square to it yet is kept, as the
    /// next edge may be; any other the section does not fit is not taken.
    fn show_sweep_along(&mut self, path: Vec<PathPick>) {
        let Some(pick) = &mut self.gesture.sweep else {
            return;
        };
        if path.is_empty() {
            pick.path = path;
            self.tool_preview.close::<SweepPreview>();
            self.exact.live.clear();
            return self.ask_for_the_next_sweep_pick();
        }
        let chain = match chain_of(&path) {
            Ok(chain) => chain,
            Err(refusal) => return self.refuse_sweep(&refusal),
        };
        match place_section(&pick.section, &chain) {
            Ok(placement) => {
                pick.path = path;
                let part = pick.section_of.root_occurrence();
                match self.plan_sweep(part, placement, chain.length_mm()) {
                    Ok(preview) => self.tool_preview.open(preview),
                    Err(refusal) => return self.report_exact_refusal(&refusal),
                }
                self.ask_for_the_next_sweep_pick();
                self.preview_changed();
                self.report_previewed_solid();
            }
            Err(refusal) => {
                let goes_on = !chain.closed && path.iter().all(|pick| pick.source.goes_on());
                if goes_on && refusal == SweepPlacementRefusal::NotSquare {
                    pick.path = path;
                    self.tool_preview.close::<SweepPreview>();
                    self.exact.live.clear();
                }
                self.refuse_sweep(&SweepRefusal::Placement(refusal));
            }
        }
    }

    /// The edit that makes the section, drawn as `section`, a solid along the path. The part
    /// stands where its path starts and goes into the opened group.
    fn plan_sweep(
        &self,
        section: OccurrenceId,
        placement: SweepPlacement,
        length_mm: f64,
    ) -> Result<SweepPreview, Rejection> {
        let snapshot = self.document.current();
        let stale = || self.catalog.refusal("error-preview-stale");
        let start = placement.path.first().ok_or_else(stale)?.start_mm();
        let from_start = start.map(|value| -value);
        let [to_start, world] = [from_start, start].map(|[x, y, z]| {
            Transform::from_translation(x, y, z).map_err(|error| stale().caused_by(error))
        });
        let (to_start, world) = (to_start?, world?);
        let (parent, transform) = self.placed_in_open_group(world).ok_or_else(stale)?;
        let path = (placement.path.iter())
            .map(|piece| placed(piece, &to_start))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(stale)?;
        // An id space used up is refused by the document as an id already taken.
        let next = |last: Option<u64>| last.unwrap_or(0).saturating_add(1);
        let number = next(snapshot.definitions().map(|d| d.id().0).max());
        let definition_id = DefinitionId(number);
        let occurrence_id = OccurrenceId(next(snapshot.occurrences().map(|o| o.id().0).max()));
        let profile_id = FeatureId(next(snapshot.features().map(|f| f.id().0).max()));
        let path_id = FeatureId(next(Some(profile_id.0)));
        let name = self.catalog.format(
            "model-sweep-definition",
            &BTreeMap::from([("number", number.to_string())]),
        );
        let feature = |id, name_key, kind| CanonicalCommand::CreateFeature {
            id,
            definition_id,
            name: self.catalog.text(name_key),
            kind,
        };
        let mut commands = consumed(&snapshot, &BTreeSet::from([section]));
        commands.extend([
            CanonicalCommand::CreateDefinition {
                id: definition_id,
                name: name.clone(),
            },
            feature(
                profile_id,
                "model-default-profile",
                FeatureKind::Profile {
                    segments: placement.profile.clone(),
                    closed: true,
                },
            ),
            feature(
                path_id,
                "model-sweep-path",
                FeatureKind::SpatialPath { segments: path },
            ),
            feature(
                FeatureId(next(Some(path_id.0))),
                "model-sweep-feature",
                FeatureKind::Sweep {
                    profile: profile_id,
                    path: path_id,
                    up: placement.up,
                },
            ),
            CanonicalCommand::CreateOccurrence {
                id: occurrence_id,
                definition_id,
                name: self.catalog.format(
                    "model-default-occurrence",
                    &BTreeMap::from([("name", name)]),
                ),
                transform,
                parent,
                tags: Default::default(),
                visible: true,
            },
        ]);
        let batch = CommandBatch::new(commands);
        (self.document.preview_batch(&batch))
            .map_err(|error| self.catalog.refusal("error-exact-sweep").caused_by(error))?;
        Ok(SweepPreview {
            batch,
            definition_id,
            occurrence_id,
            parent,
            placement,
            length_mm,
        })
    }

    /// Makes the part previewed, as one Undo step, once the exact worker has built it; the
    /// tool stays on for the next section.
    pub(crate) fn confirm_sweep(&mut self) -> bool {
        if !self.sweep_pick_stands() {
            let picked = self.drop_sweep_pick();
            self.ask_for_the_next_sweep_pick();
            if picked {
                self.digest = self.catalog.text("error-preview-stale");
            }
            return false;
        }
        let Some(preview) = self.tool_preview.get::<SweepPreview>().cloned() else {
            // A path that does not fit yet has said so.
            if (self.gesture.sweep.as_ref()).is_some_and(|pick| pick.path.is_empty()) {
                self.ask_for_the_next_sweep_pick();
            }
            return false;
        };
        // The program names the part and may still be evaluated: the picks stay and Enter is
        // done again once it is ready.
        if self.program_is_planning() {
            self.status_key = "status-program-planning";
            self.digest = self.catalog.text(self.status_key);
            self.await_program_if_planning();
            return false;
        }
        let made = match self.write_sweep_into_program(&preview) {
            Some(Err(refusal)) => {
                self.report_exact_refusal(&refusal);
                return false;
            }
            Some(Ok(name)) => (self.document.current().occurrences())
                .find(|part| part.name() == name)
                .map(|part| (part.definition_id(), part.id())),
            None => {
                if !self.commit_solid_batch(&preview.batch, preview.definition_id) {
                    return false;
                }
                Some((preview.definition_id, preview.occurrence_id))
            }
        };
        self.clear_ephemeral_edit_state();
        self.reconcile_selection();
        if let Some((definition_id, occurrence_id)) = made {
            let part = SelectionId {
                definition_id,
                instance_path: InstancePath::root(occurrence_id),
                element: ElementId::Face {
                    axis: Axis::Z,
                    side: Side::Maximum,
                },
            };
            self.selection.select_exact(part, false);
        }
        self.ask_for_the_next_sweep_pick();
        self.digest = self.sweep_digest("digest-sweep-committed", preview.length_mm);
        true
    }

    /// Writes the part into the program that owns the document and gives its name; `None`
    /// when none does.
    fn write_sweep_into_program(
        &mut self,
        preview: &SweepPreview,
    ) -> Option<Result<String, Rejection>> {
        let program = self.document.current_rule_program()?.clone();
        let evaluated = match self.evaluated_program(&program) {
            Ok(evaluated) => evaluated,
            Err(refusal) => return Some(Err(refusal.rejection(&self.catalog))),
        };
        let snapshot = self.document.current();
        let section = self.gesture.sweep.as_ref()?.section_of.root_occurrence();
        let Some((source, name)) = sweep_line(
            program,
            &evaluated,
            &snapshot,
            preview.parent,
            &preview.placement,
        ) else {
            return Some(Err(SweepRefusal::CurvedPath.rejection(&self.catalog)));
        };
        let consumed = consumed(&snapshot, &BTreeSet::from([section]));
        let published = self.publish_program_line(&source, &name, consumed);
        Some(published.and_then(|published| published).map(|()| name))
    }

    /// What is said of a sweep along a path this long.
    pub(crate) fn sweep_digest(&self, key: &str, length_mm: f64) -> String {
        self.catalog
            .format(key, &BTreeMap::from([("length", format_height(length_mm))]))
    }

    /// Drops the section and the path with their preview; false when nothing was picked.
    pub(crate) fn drop_sweep_pick(&mut self) -> bool {
        let picked = self.gesture.sweep.take().is_some();
        if picked {
            self.tool_preview.close::<SweepPreview>();
            self.exact.live.clear();
        }
        picked
    }

    /// Takes the path back, or the section when there is none; false when nothing is picked.
    pub(crate) fn step_back_in_sweep(&mut self) -> bool {
        let Some(pick) = &mut self.gesture.sweep else {
            return false;
        };
        if pick.path.is_empty() {
            self.drop_sweep_pick();
            self.ask_for_the_next_sweep_pick();
        } else {
            self.show_sweep_along(Vec::new());
        }
        true
    }

    /// Keeps what is picked over a change of the document that left it as it was, such as
    /// hiding another part, and drops it otherwise.
    pub(crate) fn carry_sweep_pick(&mut self, snapshot: &Snapshot) {
        let basis = self.pick_basis(snapshot);
        let Some(pick) = (self.gesture.sweep.as_ref()).filter(|pick| pick.basis != basis) else {
            return;
        };
        let (section_of, section) = (pick.section_of.clone(), pick.section.clone());
        let path = pick.path.clone();
        self.rebind_exact_results(snapshot);
        let stands = match self.read_sweep_section(snapshot, &section_of) {
            Ok(now) => now == section,
            Err(refusal) => {
                ketchup_rejection::log!("the sweep section ended with the edit: {refusal:?}");
                false
            }
        };
        let Some(path) = stands.then(|| self.carried_path(snapshot, &path)).flatten() else {
            self.drop_sweep_pick();
            if self.active_tool == ActiveTool::Sweep {
                self.status_key = "status-sweep-section";
            }
            return;
        };
        let said = self.digest.clone();
        self.gesture.sweep = Some(SweepPick {
            basis,
            section_of,
            section,
            path: Vec::new(),
        });
        self.exact.live.follow(snapshot.revision_id());
        if !path.is_empty() {
            self.show_sweep_along(path);
        }
        // What the change says of itself stays in the status line.
        self.digest = said;
    }

    /// The drawn closed outlines under the pointer with no part in front of them, the
    /// nearest first.
    fn outlines_at(&self, pointer: Pos2, rect: Rect) -> Vec<InstancePath> {
        let snapshot = self.document.current();
        let hits = (self.hover.pick.as_ref()).map_or(&[][..], |pick| &pick.overlapping);
        hits.iter()
            .filter(|hit| {
                drawn_outline(&snapshot, hit.reference.definition_id)
                    .is_some_and(|(_, closed)| closed)
                    && !self.behind_a_part(hit.position_mm, pointer, rect)
            })
            .map(|hit| hit.reference.instance_path.clone())
            .collect()
    }

    /// The outline or the face Tab chose of those under the pointer.
    fn chosen_border_at(&self, pointer: Pos2, rect: Rect) -> Option<PathSource> {
        let chosen = self.hover.target.as_ref()?;
        if drawn_outline(&self.document.current(), chosen.definition_id).is_some() {
            return Some(PathSource::Outline(chosen.instance_path.clone()));
        }
        (self.topological_selection_at_screen(pointer, rect, chosen))
            .map(|face| PathSource::Face(Box::new(face)))
    }

    fn face_border_at(&self, pointer: Pos2, rect: Rect) -> Option<PathSource> {
        let hit = self.surface_hit_at_screen(pointer, rect)?;
        Some(PathSource::Face(Box::new(hit.exact_face()?.clone())))
    }

    /// The drawn closed outline under the pointer, else the face of a solid; Tab chooses
    /// another of them.
    pub(crate) fn closed_border_at(&self, pointer: Pos2, rect: Rect) -> Option<PathSource> {
        if self.hover.overlap_index != 0 {
            return self.chosen_border_at(pointer, rect);
        }
        let outline = self.outlines_at(pointer, rect).into_iter().next();
        (outline.map(PathSource::Outline)).or_else(|| self.face_border_at(pointer, rect))
    }

    /// What a click at `pointer` takes: a drawn line, an outline, an edge of a solid the
    /// pointer is at, then the face it is over; Tab chooses another of the faces.
    fn sweep_source_at(&self, pointer: Pos2, rect: Rect) -> Option<PathSource> {
        if self.hover.overlap_index != 0 {
            return self.chosen_border_at(pointer, rect);
        }
        let mut outlines = self.outlines_at(pointer, rect);
        let section = self.gesture.sweep.as_ref().map(|pick| &pick.section_of);
        // Only an outline can be the section, however near a line runs to it.
        if section.is_none() && !outlines.is_empty() {
            return Some(PathSource::Outline(outlines.swap_remove(0)));
        }
        if let Some(line) = self.open_edge_at_screen(pointer, rect) {
            return Some(PathSource::Lines(line.instance_path));
        }
        if let Some(outline) = outlines.iter().position(|part| Some(part) != section) {
            return Some(PathSource::Outline(outlines.swap_remove(outline)));
        }
        if let Some(edge) = (self.hover.snap.as_ref()).filter(|snap| snap.kind == SnapKind::Edge)
            && let Some(edge) = self.topological_selection_at_screen(pointer, rect, &edge.reference)
        {
            return Some(PathSource::Edge(Box::new(edge)));
        }
        if let Some(section) = outlines.pop() {
            return Some(PathSource::Outline(section));
        }
        self.face_border_at(pointer, rect)
    }

    /// The edge of a solid the pointer is at, of the edges and faces offered as snaps.
    pub(crate) fn sweep_edge_snap(
        &self,
        snap: Option<SnapResult>,
        pointer: Pos2,
        rect: Rect,
    ) -> Option<SnapResult> {
        snap.filter(|snap| {
            snap.kind == SnapKind::Edge
                && self.project(snap.position_mm, rect).distance(pointer) <= EDGE_REACH
        })
    }

    /// Draws lines and arcs of the model over it.
    fn paint_pieces(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        pieces: &[SpatialPathSegment],
        stroke: Stroke,
    ) {
        let projector = self.screen_projector(rect);
        for piece in pieces {
            let steps = match piece {
                SpatialPathSegment::Line { .. } => 1,
                _ => CURVE_STEPS,
            };
            let points = (0..=steps)
                .filter_map(|step| point_at(piece, f64::from(step) / f64::from(steps)))
                .map(|point| {
                    let point = Vec3::from(point);
                    (point, projector.project(point))
                });
            let points = seen_points(points, rect);
            let points = points.into_iter().map(|(_, at)| at).collect();
            painter.add(egui::Shape::line(points, stroke));
        }
    }

    /// Draws what is picked and what a click takes now.
    fn paint_sweep(&self, painter: &egui::Painter, rect: Rect) {
        let paint = |pieces: &[SpatialPathSegment], stroke: Stroke| {
            self.paint_pieces(painter, rect, pieces, stroke);
        };
        if let Some(pick) = &self.gesture.sweep {
            paint(&pick.section.outline, Stroke::new(2.0_f32, PICKED));
            for part in &pick.path {
                paint(&part.pieces, Stroke::new(3.0_f32, PICKED));
            }
        }
        self.paint_what_a_click_takes(painter, rect, self.hovered_sweep_source(rect));
    }

    fn hovered_sweep_source(&self, rect: Rect) -> Option<PathSource> {
        (self.hover.pointer)
            .and_then(|pointer| self.sweep_source_at(pointer, rect))
            .filter(|source| match &self.gesture.sweep {
                None => matches!(source, PathSource::Outline(_)),
                Some(pick) => source.part() != &pick.section_of,
            })
    }

    /// Marks the lines and arcs of `source`, read again only for something else under the
    /// pointer or another document: a chain asks every drawn line.
    pub(crate) fn paint_what_a_click_takes(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        source: Option<PathSource>,
    ) {
        let Some(source) = source else {
            return;
        };
        let snapshot = self.document.current();
        let basis = self.pick_basis(&snapshot);
        let mut known = self.hover.sweep.borrow_mut();
        known.take_if(|known| known.basis != basis || known.source != source);
        let known = known.get_or_insert_with(|| HoveredSweep {
            // Something that is no path is not marked; a click on it says why.
            pieces: match self.read_sweep_path(&snapshot, &source) {
                Ok(pieces) => pieces,
                Err(refusal) => {
                    ketchup_rejection::log!("no path under the pointer: {refusal:?}");
                    Vec::new()
                }
            },
            basis,
            source,
        });
        let stroke = Stroke::new(3.0_f32, HOVERED_OUTLINE);
        self.paint_pieces(painter, rect, &known.pieces, stroke);
    }

    /// The solid previewed for the scene painted without the GPU, which draws the parts of
    /// the document and this one is none yet.
    pub(crate) fn project_previewed_sweep(
        &self,
        rect: Rect,
        forward: Vec3,
        faces: &mut Vec<ProjectedFace>,
    ) {
        let Some((preview, solid)) =
            (self.tool_preview.get::<SweepPreview>()).zip(self.live_preview_solid())
        else {
            return;
        };
        let placed = (solid.document.current())
            .world_transform_for_occurrence(preview.occurrence_id)
            .zip(solid.package(preview.definition_id));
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
                    definition_id: preview.definition_id,
                    instance_path: InstancePath::root(preview.occurrence_id),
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
}

/// What the tests read of the tool.
impl KetchupApp {
    /// How many things are picked for the path; `None` before the section is.
    #[must_use]
    pub fn sweep_path_picks(&self) -> Option<usize> {
        self.gesture.sweep.as_ref().map(|pick| pick.path.len())
    }

    /// The length of the path previewed.
    #[must_use]
    pub fn sweep_preview_length_mm(&self) -> Option<f64> {
        (self.tool_preview.get::<SweepPreview>()).map(|preview| preview.length_mm)
    }
}

#[cfg(test)]
#[path = "sweep_tool_tests.rs"]
mod tests;
