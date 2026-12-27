//! Lines and arcs are edges: each one drawn is a part of its own, until one more of them
//! leads back to where it began; then all of them become one outline with a face.

use super::flat_face::ShapePlane;
use super::loose_edges::{Closing, EdgeCurve, LooseEdge, close_with, loose_edges, outline_of};
use super::new_outline::{NewOutlines, ShapeRefusal};
use crate::drawn_shape::consumed;
use crate::gesture::SketchGesture;
use crate::line_geometry::{plane_through, square_to};
use crate::program_evaluation::Lookup;
use crate::*;
use ketchup_program::source_edit::quote;

/// How an edge is named in the model and what is said once it is drawn.
pub(crate) struct EdgeWords {
    pub(crate) default_name_key: &'static str,
    pub(crate) profile_name_key: &'static str,
    pub(crate) digest: String,
}

impl KetchupApp {
    /// The edges one drawn now can close an outline with: the loose ones of the opened group.
    fn edges_to_close_with(&self, snapshot: &Snapshot) -> Vec<LooseEdge> {
        let parent = match self.selection.edit_context.last() {
            Some(EditContext::Group(group)) => Some(*group),
            _ => None,
        };
        let program = self.document.current_rule_program();
        let evaluated =
            program.and_then(|program| match self.program_evaluations.try_get(program) {
                Lookup::Ready(Ok(evaluated)) => Some(evaluated),
                // Until the program has run, its text tells what it names.
                Lookup::Ready(Err(_)) | Lookup::Pending => None,
            });
        loose_edges(snapshot, parent, |name| match (&evaluated, program) {
            (Some(evaluated), _) => evaluated.part_sources.contains_key(name),
            (None, Some(program)) => program.source.contains(&quote(name)),
            (None, None) => false,
        })
    }

    /// Draws `curve` as an edge, or as the outline it closes with the loose edges, in place of
    /// one that runs the same; a chain goes on from its end. An edge that closes no face is
    /// drawn all the same, except back to the first point of its own chain.
    pub(crate) fn draw_edge(
        &mut self,
        curve: EdgeCurve,
        drawn_in: Option<ShapePlane>,
        words: EdgeWords,
    ) -> bool {
        if self.sketch_source_is_stale() {
            return false;
        }
        let snapshot = self.drawing_base();
        let (same, others): (Vec<_>, Vec<_>) = (self.edges_to_close_with(&snapshot).into_iter())
            .partition(|edge| edge.curve.runs_as(&curve));
        let curves = others.iter().map(|edge| edge.curve).collect::<Vec<_>>();
        let sketch = &self.gesture.sketch;
        let own = (curves.iter().enumerate())
            .filter(|(_, edge)| edge.joins_next(&sketch.chain_points))
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let closing = close_with(&curves, &curve, drawn_in.or(sketch.plane), &own);
        let closes_chain = (sketch.chain_origin)
            .is_some_and(|origin| origin.distance(curve.ends[1]) <= limits::MIN_LENGTH_MM);
        let mut used = same
            .iter()
            .map(|edge| edge.occurrence)
            .collect::<BTreeSet<_>>();
        let mut digest = words.digest;
        let (shape, closed) = match closing {
            Closing::Outline(outline) => {
                used.extend(outline.used.iter().map(|index| others[*index].occurrence));
                (Some((outline.world, outline.segments)), true)
            }
            Closing::NoFace(refusal) if closes_chain => return self.refuse_shape(refusal),
            Closing::Open if closes_chain && sketch.chain_points.len() < 3 => {
                return self.refuse_shape(ShapeRefusal::TooFewPoints { needed: 3 });
            }
            Closing::NoFace(refusal) => {
                digest = refusal.beside_edge(&self.catalog, digest);
                (outline_of(&[curve], drawn_in), false)
            }
            Closing::Open => (outline_of(&[curve], drawn_in), false),
        };
        let Some((world, segments)) = shape else {
            return self.refuse_shape(ShapeRefusal::TooSmall);
        };
        let Some((parent, transform)) = self.placed_in_open_group(world) else {
            self.digest = self.catalog.text("error-preview-stale");
            return false;
        };
        let count = segments.len();
        if !self.add_outlines(
            NewOutlines {
                outlines: vec![segments],
                closed,
                transform,
                parent,
                default_name_key: words.default_name_key,
                profile_name_key: words.profile_name_key,
            },
            consumed(&snapshot, &used),
        ) {
            return false;
        }
        self.push_pull.distance_input.clear();
        self.value_box.input.clear();
        if closed {
            self.cancel_rectangle_sketch();
            self.status_key = "status-line-closed";
            self.digest = self.catalog.format(
                "digest-line-closed",
                &BTreeMap::from([("count", count.to_string())]),
            );
        } else {
            self.go_on_from(curve);
            self.digest = digest;
        }
        true
    }

    /// The next edge of the chain begins at the end of `edge`. An arc that began no chain is
    /// done.
    fn go_on_from(&mut self, edge: EdgeCurve) {
        if self.gesture.sketch.chain_origin.is_none() {
            self.cancel_rectangle_sketch();
            self.status_key = "status-arc-created";
            return;
        }
        let end = edge.ends[1];
        let sketch = &mut self.gesture.sketch;
        sketch.chain_points.push(end);
        sketch.start = Some(end);
        sketch.end = None;
        sketch.cursor = Some(end);
        self.mark_sketch_source();
        self.ways_go_on_from(edge);
        self.ask_for_next_edge();
    }

    /// The next edge finds its ways from `edge`, just drawn.
    pub(crate) fn ways_go_on_from(&mut self, edge: EdgeCurve) {
        if let Some(document) = self.gesture.sketch.source {
            self.gesture.directions.go_on_from(edge, document);
        }
    }

    /// The end of the next edge of the chain is asked for, an arc in the plane it lies in.
    fn ask_for_next_edge(&mut self) {
        if self.active_tool == ActiveTool::Arc {
            if let Some(start) = self.gesture.sketch.start {
                self.gesture.sketch.plane = self.plane_of_next_arc(start);
            }
            self.status_key = "status-arc-end";
        } else {
            self.status_key = "status-line-end";
        }
    }

    /// The chain being drawn, for `tool` to go on with: a line and an arc go on from each
    /// other; any other tool, and the same one chosen again, begins anew.
    pub(crate) fn chain_to_carry(&self, tool: ActiveTool) -> Option<SketchGesture> {
        let changes = matches!(
            (self.active_tool, tool),
            (ActiveTool::Line, ActiveTool::Arc) | (ActiveTool::Arc, ActiveTool::Line)
        );
        let sketch = &self.gesture.sketch;
        (changes && self.gesture.underlay_draw.is_none() && sketch.chain_points.len() > 1).then(
            || SketchGesture {
                end: None,
                cursor: sketch.start,
                axis_lock: None,
                shown_reading: None,
                ..sketch.clone()
            },
        )
    }

    pub(crate) fn carry_on_chain(&mut self, chain: Option<SketchGesture>) {
        if let Some(chain) = chain {
            self.gesture.sketch = chain;
            self.gesture.directions.go_on_with(self.active_tool);
            self.ask_for_next_edge();
        }
    }

    /// The plane of the shape in progress, or of the arc that goes on from a chain at
    /// `start`: a pinned one, that of the chain, or as for a shape begun there.
    pub(crate) fn plane_of_next_arc(&self, start: Vec3) -> Option<ShapePlane> {
        let sketch = &self.gesture.sketch;
        let points = &sketch.chain_points;
        if self.active_tool == ActiveTool::Arc
            && self.pinned_drawing_plane().is_none()
            && let Some(frame) = plane_through(points, sketch.plane)
        {
            let along = |plane: &ShapePlane| plane.frame.normal == frame.normal;
            if let Some(drawn_in) = sketch.plane.filter(along) {
                return Some(drawn_in);
            }
            if square_to(points).is_some() {
                return Some(ShapePlane {
                    frame,
                    on_face: false,
                });
            }
        }
        self.automatic_plane_through(start)
    }
}
