//! What the pointer and keyboard are in the middle of: the drawing in
//! progress, a measurement, the transform modifiers, and at most one pointer
//! drag. Pointer drags share one [`crate::slot::Slot`], so starting a zoom
//! window, a selection window or a push/pull ends whichever drag was running.
//! Also the Move, Rotate and Scale sessions and the corrections a finished
//! transform, push/pull or drawn shape leaves open to a typed value.

use std::sync::Arc;

use super::{
    Axis, BodyId, DefinitionId, DocumentId, FeatureId, InstancePath, ObjectSet, OccurrenceId, Pos2,
    PushPullSourcePlan, SelectionId, SnapshotBoundTopologicalSelection, Vec2, Vec3,
    planar_push_pull,
};
use crate::app::copy_selection::Copied;
use crate::app::flat_face::ShapePlane;
use crate::app::underlay_dimension_tool::DimensionChain;
use crate::app::underlay_grips::UnderlayGripDrag;
use crate::selection_state::SelectionState;
use crate::slot::slot_variants;
use ketchup_model::underlay::UnderlayId;

#[derive(Default)]
pub(crate) struct Gesture {
    pub(crate) sketch: SketchGesture,
    pub(crate) measure: MeasureGesture,
    pub(crate) transform: TransformModifiers,
    pub(crate) directions: crate::app::directions::Directions,
    /// The face plane under the pointer while the Mirror tool is active.
    pub(crate) mirror: Option<MirrorPlane>,
    /// While the Offset tool is active: the pointer's distance from the outline
    /// that is offset, in its plane, negative inside.
    pub(crate) planar_offset_mm: Option<f64>,
    /// The face or outline clicked in Offset.
    pub(crate) offset: Option<crate::app::outline_offset::OffsetPick>,
    /// The section and the path picked in Sweep.
    pub(crate) sweep: Option<crate::app::sweep_tool::SweepPick>,
    pub(crate) drag: Option<PointerDrag>,
    pub(crate) underlay_fit: crate::app::underlay_fit_tool::UnderlayFitGesture,
    /// The drawing and layer the Line, Rectangle, Circle and Arc tools draw into instead
    /// of the model, while on.
    pub(crate) underlay_draw: Option<crate::app::underlay_draw::UnderlayDrawTarget>,
    /// Draw into drawing turned off by hand: the drawing tools no longer start into the
    /// drawing of a document that is only a drawing.
    pub(crate) underlay_draw_declined: bool,
    /// The drawing and its line the Offset line tool picked, until the side is clicked.
    pub(crate) underlay_offset: Option<(ketchup_model::underlay::UnderlayId, u32)>,
    pub(crate) trim_cutting: bool,
    pub(crate) trim_boundaries:
        std::collections::BTreeSet<(ketchup_model::underlay::UnderlayId, u32)>,
    /// The first point, in document XY, of the line Mirror flips objects picked in a
    /// drawing across.
    pub(crate) underlay_mirror_from: Option<[f64; 2]>,
    /// The brush started with nothing picked (Peťo #16414 k44413): the next object of a
    /// drawing clicked becomes its source.
    pub(crate) brush_awaits_source: bool,
    /// Where the text the Text into drawing tool places starts, and the text, until its
    /// height is clicked or typed.
    pub(crate) underlay_text: Option<(Vec3, String)>,
    /// The points the Dimension tool measures, as clicked in the document, until the
    /// third click places its line.
    pub(crate) underlay_dimension: Vec<Vec3>,
    /// The part each of those points was clicked on.
    pub(crate) dimension_parts: Vec<Option<InstancePath>>,
    /// The first of those points was clicked on a part, so the dimension is the model's.
    pub(crate) dimensions_model: bool,
    /// The Dimension tool, not the user, began drawing into a drawing.
    pub(crate) dimension_began_drawing: bool,
    /// The straight pieces of a drawing the Angular dimension tool measures the angle of,
    /// in the millimetres of its lines, until the click that places its arc.
    pub(crate) underlay_angle_lines: Vec<[[f64; 2]; 2]>,
    /// The centre and radius of the circle or arc of a drawing the Radius or Diameter
    /// dimension tool measures, in the millimetres of its lines, until its text is placed.
    pub(crate) underlay_circle: Option<([f64; 2], f64)>,
    /// The ±0,000 level the Elevation mark tool measures from, once it is clicked.
    pub(crate) underlay_elevation_datum: Option<ElevationDatum>,
    /// The point a leader points at and its bends, in the millimetres of the lines of the
    /// drawing drawn into, as the Leader tool clicked them, until Enter draws it.
    pub(crate) underlay_leader: Vec<[f64; 2]>,
    /// The drawing of the objects the Quick dimension tool measures and their corners, ends
    /// and centres, in the millimetres of its lines, until the click that places the chain.
    pub(crate) underlay_quick_points: Option<(ketchup_model::underlay::UnderlayId, Vec<[f64; 2]>)>,
    /// The first corner the Print window tool marked, in the document, until the second.
    pub(crate) print_window_from: Option<Vec3>,
    /// The dimensions drawn into a drawing, the last of which the Continued dimension tool
    /// goes on from; kept when a tool is left.
    pub(crate) underlay_dimension_chain: Vec<DimensionLink>,
}

/// The ±0,000 level clicked with the Elevation mark tool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ElevationDatum {
    pub(crate) underlay: ketchup_model::underlay::UnderlayId,
    /// A point of it, in the millimetres of the lines of that drawing.
    pub(crate) at: [f64; 2],
    /// The Undo steps there were when it was clicked: with no more of them no mark is
    /// drawn from it.
    pub(crate) undo_steps: usize,
}

/// A dimension the next one can go on from, and the revision that drew it: once Undo
/// takes it back, the one before it is gone on from.
pub(crate) struct DimensionLink {
    pub(crate) revision: u64,
    pub(crate) chain: DimensionChain,
}

/// A point on a picked face and the face's outward normal; the Mirror tool
/// reflects across this plane, shifted along the normal by the typed offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MirrorPlane {
    pub(crate) point_mm: Vec3,
    pub(crate) normal: Vec3,
    /// The document and revision the face was read from.
    pub(crate) source: (DocumentId, u64),
}

/// A line, rectangle, circle, arc, polygon or ellipse being drawn.
#[derive(Clone, Default)]
pub(crate) struct SketchGesture {
    pub(crate) start: Option<Vec3>,
    /// The plane the shape begun at `start` is drawn in; the pinned one or the ground
    /// without it. Left over from the last shape while there is no `start`.
    pub(crate) plane: Option<ShapePlane>,
    /// `start` was taken from an edge, a corner or the like, not freely on a face.
    pub(crate) start_on_edge: bool,
    /// The document and revision `start` was placed on; a commit against any
    /// other is refused, like a stale transform preview.
    pub(crate) source: Option<(DocumentId, u64)>,
    pub(crate) end: Option<Vec3>,
    pub(crate) cursor: Option<Vec3>,
    pub(crate) chain_origin: Option<Vec3>,
    pub(crate) chain_points: Vec<Vec3>,
    pub(crate) axis_lock: Option<Axis>,
    /// Corners of the next polygon, typed before its centre is placed; kept
    /// between polygons like the rest of the tool's settings.
    pub(crate) polygon_sides: Option<usize>,
    /// The held press placed the first point; releasing it after a drag
    /// places the next point where the pointer is let go.
    pub(crate) dragging_first_point: bool,
    /// The start point and pointer reading last written into the value box;
    /// an unchanged reading of the same shape leaves the box alone, so a
    /// refused typed value stays readable.
    pub(crate) shown_reading: Option<(Vec3, String)>,
    /// The shape in progress takes the place of the last step instead of adding one.
    pub(crate) replaces_last: bool,
}

/// Corners of a polygon until the user types another count.
const DEFAULT_POLYGON_SIDES: usize = 6;

impl SketchGesture {
    pub(crate) fn polygon_sides(&self) -> usize {
        self.polygon_sides.unwrap_or(DEFAULT_POLYGON_SIDES)
    }
}

/// Two picked points; clicking them never changes the document, a drag from an edge or a
/// corner leaves a guide.
#[derive(Default)]
pub(crate) struct MeasureGesture {
    pub(crate) start: Option<Vec3>,
    pub(crate) cursor: Option<Vec3>,
    pub(crate) end: Option<Vec3>,
    /// While Ctrl is held: the whole edge under the pointer and its length in mm.
    pub(crate) edge: Option<(Vec<Vec3>, f64)>,
    /// The axis the arrow keys pinned the second point to, through the first.
    pub(crate) axis_lock: Option<Axis>,
    /// What the first point is on, for a guide to be set out from it.
    pub(crate) from: Option<crate::app::guide_tool::GuideFrom>,
    /// The button that placed the first point is still held.
    pub(crate) dragging: bool,
    /// A distance is being typed over the reading.
    pub(crate) typing: bool,
    /// The reading as the value box was given it.
    pub(crate) reading: String,
    /// The guide just placed, whose distance a typed value corrects.
    pub(crate) placed: Option<crate::app::guide_tool::PlacedGuide>,
}

/// Copy and axis-lock modifiers of the transform tools. Axis locks are kept
/// across gestures, so a locked axis survives releasing and re-grabbing.
#[derive(Default)]
pub(crate) struct TransformModifiers {
    pub(crate) move_copy: bool,
    pub(crate) move_axis_lock: Option<Axis>,
    pub(crate) rotate_copy: bool,
    pub(crate) rotate_axis_lock: Option<Axis>,
    pub(crate) scale_axis_lock: Option<Axis>,
}

#[derive(Clone)]
pub(crate) enum PointerDrag {
    ZoomWindow(Box<ZoomWindowDrag>),
    SelectionWindow(Box<SelectionWindowDrag>),
    PushPull(Box<PushPullDrag>),
    PushPullAnchor(Box<PushPullAnchor>),
    UnderlayGrip(Box<UnderlayGripDrag>),
}

/// A zoom window being dragged, in screen points.
#[derive(Clone, Copy)]
pub(crate) struct ZoomWindowDrag {
    pub(crate) start: Pos2,
    pub(crate) cursor: Pos2,
}

/// A push/pull started by a click that waits for the second click.
#[derive(Clone)]
pub(crate) struct PushPullAnchor(pub(crate) PushPullDrag);

slot_variants!(PointerDrag {
    ZoomWindowDrag => ZoomWindow,
    SelectionWindowDrag => SelectionWindow,
    PushPullDrag => PushPull,
    PushPullAnchor => PushPullAnchor,
    UnderlayGripDrag => UnderlayGrip,
});

#[derive(Clone)]
pub(crate) struct PushPullDrag {
    pub(crate) source_document_id: DocumentId,
    pub(crate) source_revision: u64,
    pub(crate) source_digest: String,
    pub(crate) selection: SelectionId,
    pub(crate) pointer_start: Pos2,
    pub(crate) extent_start_mm: f64,
    pub(crate) screen_normal: Vec2,
    pub(crate) pixels_per_mm: f32,
}

#[derive(Clone)]
pub(crate) struct LastPushPull {
    pub(crate) selection: SelectionId,
    /// The exact face it pushed, empty for a box face. An exact-face Push/Pull
    /// clears the selection, so a correction restores the face from here.
    pub(crate) topological: Vec<(SelectionId, SnapshotBoundTopologicalSelection)>,
    /// That exact face as planned against the Push/Pull's parent revision.
    pub(crate) face: Option<(PushPullSourcePlan, planar_push_pull::PlanarFace)>,
    /// Document revision produced by that Push/Pull. A typed value is treated as
    /// a correction of this operation only while the document still sits on it.
    pub(crate) revision: u64,
    pub(crate) canonical_digest: String,
    /// The solid of the part a drawn outline was cut into, as it was before the cut: a
    /// typed depth cuts it again, and the current exact results hold only the cut one.
    pub(crate) uncut: Option<Arc<ketchup_model::exact_product::ExactBodyPackage>>,
}

#[derive(Clone)]
pub(crate) struct MoveProfileTarget {
    pub(crate) definition_id: DefinitionId,
    pub(crate) body_id: BodyId,
    pub(crate) profile_id: FeatureId,
    pub(crate) world_origin: Vec3,
    pub(crate) world_x_axis: Vec3,
    pub(crate) world_y_axis: Vec3,
}

/// A selection window, from an empty place or from the solid pressed at its start.
#[derive(Clone)]
pub(crate) struct SelectionWindowDrag {
    pub(crate) start: Pos2,
    pub(crate) cursor: Pos2,
    pub(crate) additive: bool,
    /// What the press picked under the pointer; none on an empty place.
    pub(crate) pressed: Option<PressedSelection>,
}

/// A press picks at once, as a click does; a window drawn on from it chooses anew.
#[derive(Clone)]
pub(crate) struct PressedSelection {
    /// The document both selections are of.
    pub(crate) revision: u64,
    /// The selection before the press; while the window is drawn, the one the press made.
    pub(crate) other: SelectionState,
    pub(crate) window_drawn: bool,
}

impl SelectionWindowDrag {
    /// Whether it is longer than the way a hand shakes during a click, as egui counts it: a
    /// movement is a click or a window, never both.
    pub(crate) fn is_drawn(&self) -> bool {
        self.start.distance(self.cursor) > eframe::egui::InputOptions::default().max_click_dist
    }
}

#[derive(Clone)]
pub(crate) struct MoveDrag {
    pub(crate) source_document_id: DocumentId,
    pub(crate) source_revision: u64,
    pub(crate) selection: SelectionId,
    pub(crate) objects: ObjectSet,
    pub(crate) profile_target: Option<MoveProfileTarget>,
    pub(crate) pointer_start_world: Vec3,
    pub(crate) plane_z: f64,
    /// The axis the arrow keys pinned this gesture to, if any. Without a pin
    /// the pointer stays on the horizontal plane it started on.
    pub(crate) axis: Option<Axis>,
    /// Where along the pinned axis the gesture started, established from the
    /// first pointer sample after the pin so the body never jumps.
    pub(crate) axis_reference: Option<f64>,
    /// The way along the axis pinned mid-drag that the drag had gone, a
    /// typed distance's way until the pointer moves along the axis.
    pub(crate) pinned_way: Option<Vec3>,
    pub(crate) delta_mm: Vec3,
    pub(crate) copy: bool,
}

/// One in-progress Scale gesture about the pivot `centre_mm`.
///
/// The pointer drives one factor: from a grip, along the screen line from the
/// pivot to the grip; elsewhere, by its distance from the pivot. `drives`
/// names the world axes that factor stretches, the others stay at 1; a typed
/// `x;y;z` sets each axis on its own. `extent_mm` is the selection's world
/// size, which turns a typed length into a factor.
#[derive(Clone)]
pub(crate) struct ScaleDrag {
    pub(crate) source_document_id: DocumentId,
    pub(crate) source_revision: u64,
    pub(crate) selection: SelectionId,
    pub(crate) objects: ObjectSet,
    pub(crate) centre_mm: Vec3,
    pub(crate) reference: ScaleReference,
    pub(crate) drives: [bool; 3],
    pub(crate) factors: [f64; 3],
    pub(crate) extent_mm: [f64; 3],
}

/// What the pointer of a Scale gesture is held against.
#[derive(Clone, Copy)]
pub(crate) enum ScaleReference {
    /// The way from the centre to the grip, which stays under the pointer.
    Grip(Vec3),
    /// How far from the centre the pointer began, in points on the screen.
    Free(f32),
}

/// One in-progress Rotate gesture.
///
/// The rotation happens in the plane through `centre_mm` whose normal is
/// `axis`, so the live angle is read from where the pointer meets that plane
/// rather than from raw screen motion.
#[derive(Clone)]
pub(crate) struct RotateDrag {
    pub(crate) source_document_id: DocumentId,
    pub(crate) source_revision: u64,
    pub(crate) selection: SelectionId,
    pub(crate) objects: ObjectSet,
    pub(crate) centre_mm: Vec3,
    pub(crate) axis: Axis,
    /// The starting arm, measured from `centre_mm` inside the rotation plane.
    ///
    /// The first click chooses the pivot; a second click establishes this arm.
    /// Until then the gesture reads zero and accepts a typed angle.
    pub(crate) reference_mm: Option<Vec3>,
    pub(crate) angle_degrees: f64,
    pub(crate) copy: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ToolSessionPhase {
    Gesture,
    Anchor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TransformInputEvent {
    ToggleCopy,
    CopyRequested,
}

#[derive(Default)]
pub(crate) struct TransformInputInterpreter {
    pub(crate) command_down: bool,
    pub(crate) command_chord_seen: bool,
}

impl TransformInputInterpreter {
    pub(crate) fn interpret_command(
        &mut self,
        enabled: bool,
        command_down: bool,
        command_chord: bool,
    ) -> Option<TransformInputEvent> {
        if !enabled {
            self.command_down = command_down;
            self.command_chord_seen = true;
            return None;
        }
        if command_down {
            if !self.command_down {
                self.command_chord_seen = command_chord;
            } else {
                self.command_chord_seen |= command_chord;
            }
            self.command_down = true;
            return None;
        }

        let event = (self.command_down && !self.command_chord_seen)
            .then_some(TransformInputEvent::ToggleCopy);
        self.command_down = false;
        self.command_chord_seen = false;
        event
    }

    pub(crate) fn interpret_pointer_copy(command_down: bool) -> Option<TransformInputEvent> {
        command_down.then_some(TransformInputEvent::CopyRequested)
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone)]
pub(crate) enum ToolSession {
    Move {
        phase: ToolSessionPhase,
        drag: MoveDrag,
    },
    Rotate {
        phase: ToolSessionPhase,
        drag: RotateDrag,
    },
    Scale {
        phase: ToolSessionPhase,
        drag: ScaleDrag,
    },
}

/// The on-screen protractor a frame draws for the Rotate tool.
#[derive(Clone, Copy)]
pub(crate) struct RotationGuide {
    pub(crate) centre_mm: Vec3,
    pub(crate) axis: Axis,
    pub(crate) radius_mm: f64,
    /// Where the starting arm points inside the rotation plane, once a gesture
    /// has established one. `None` means the tool is merely armed.
    pub(crate) start_degrees: Option<f64>,
    pub(crate) angle_degrees: f64,
}

/// What was selected after the edit a typed value corrects.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct CorrectionSelection {
    pub(crate) objects: ObjectSet,
    pub(crate) primary_occurrence_id: Option<OccurrenceId>,
}

#[derive(Clone)]
pub(crate) struct MoveCorrection {
    pub(crate) direction: Vec3,
    pub(crate) applied_distance_mm: f64,
    pub(crate) accepts_vector_correction: bool,
}

#[derive(Clone)]
pub(crate) struct MoveCopyCorrection {
    pub(crate) copied: Copied,
    pub(crate) delta_mm: Vec3,
}

/// Objects of a drawing a Move copied, for a typed value that makes the copies again.
#[derive(Clone)]
pub(crate) struct DrawingCopyCorrection {
    /// The document with the copies, which a typed value is for.
    pub(crate) revision: u64,
    pub(crate) canonical_digest: String,
    pub(crate) underlay: UnderlayId,
    /// The objects copied, which stay picked.
    pub(crate) ids: Vec<u32>,
    pub(crate) delta_mm: Vec3,
    pub(crate) array: crate::app::copy_selection::CopyArray,
}

#[derive(Clone)]
pub(crate) enum CorrectionOperation {
    Move(MoveCorrection),
    MoveCopy(MoveCopyCorrection),
    Rotate(RotateCorrection),
    Scale(ScaleCorrection),
    Shape(Box<ShapeCorrection>),
}

/// The shape just drawn, for a typed value that draws it again in another size.
#[derive(Clone)]
pub(crate) struct ShapeCorrection {
    /// The shape as it was just before the click or the value that finished it, with the
    /// pointer at the point clicked.
    pub(crate) drawn: SketchGesture,
    /// Of a line of a chain: where the pointer rested after the click, once it was seen.
    pub(crate) resting: Option<Pos2>,
}

#[derive(Clone)]
pub(crate) struct CorrectionSession {
    pub(crate) revision: u64,
    pub(crate) canonical_digest: String,
    pub(crate) selection: CorrectionSelection,
    pub(crate) operation: CorrectionOperation,
}

#[derive(Clone)]
pub(crate) struct RotateCorrection {
    /// What was copied, when the turn left a copy.
    pub(crate) copied: Option<Copied>,
    pub(crate) centre_mm: Vec3,
    pub(crate) axis: Axis,
    /// Signed angle of the turn, so a typed correction keeps its direction.
    pub(crate) angle_degrees: f64,
}

#[derive(Clone)]
pub(crate) struct ScaleCorrection {
    pub(crate) centre_mm: Vec3,
    pub(crate) drives: [bool; 3],
    pub(crate) extent_mm: [f64; 3],
}
