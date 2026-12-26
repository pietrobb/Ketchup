//! Push/Pull of a closed shape drawn on a face of a part. Pushed into the part
//! it mills a pocket of that shape. It works on any planar face of any part,
//! rotated or not, and the shape may run off the face. On a program part the
//! edit is written into the program as `pocket_shape()`, and pulling out writes
//! a `boss()`, so the program keeps owning the part; on any other part the
//! pocket is added to the part's definition as a tool prism and a cut, so every
//! copy of a component changes, while pulling out leaves a part of its own.
//! The drawn shape is used up in the same Undo step.
//!
//! Outlines drawn inside a face or inside another outline divide it: Push/Pull moves the area
//! between them and leaves what they enclose, a groove, a rim or a part with openings, see
//! `area`.
use super::*;
use crate::app::exact_candidate::ExactCandidate;
use crate::app::new_outline::ShapeRefusal;
use crate::app::profile_extrusion::placed_direction;
use crate::planar_push_pull::{face_ordinal, planar_face};
use crate::program_evaluation::Lookup;
use crate::program_transform::PlannedProgramEdit;
use area::{AreaBorder, DividedFace, PushedArea};
use ketchup_geometry::linalg::{dot, point_segment_distance2};
use ketchup_model::document::{Occurrence, RuleProgramSource, TipReplacementProposalError};
use ketchup_model::exact_face_outline::{FaceOutlineRefusal, face_outline};
use ketchup_model::exact_product::ExactBodyPackage;
use ketchup_model::mitred_path::SweepPath;
use ketchup_model::path_chain::PlaneAxes;
use ketchup_model::sweep_placement::SweepPlacement;
use ketchup_model::tolerance::{APPROXIMATION, PICK_MATCH_MM, ROUNDING};
use ketchup_program::source_edit::{
    append_lines, number_literal, point_literal, quote, written, written_point,
};
use overlap::{FlatArea, FlatShape, PushedPart};
use program_outline::{program_outlines, program_profile};
pub(crate) use ring_mark::HoveredRing;
use tool_bodies::PartEdit;

mod area;
mod flat_loop;
mod overlap;
mod program_outline;
mod ring_mark;
mod tool_bodies;

/// Distance within which the drawn shape counts as lying on a face.
const ON_FACE_MM: f64 = APPROXIMATION;

/// Any closed profile can cut or pocket a solid; the exact evaluator decides
/// whether the result is valid.
pub(crate) fn is_closed_profile(segments: &[ProfileSegment], closed: bool) -> bool {
    closed && !segments.is_empty()
}

/// How a drawn-shape Push/Pull changes the document.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum DrawnShapeChange {
    /// A line appended to the program that owns the part, and the commands
    /// that remove the drawn shape once it is used.
    Program {
        source: RuleProgramSource,
        consumed: Vec<CanonicalCommand>,
        /// The same edit as features of a part, to show its solid before the program makes it.
        shown: Option<PartEdit>,
    },
    /// Features added to the part's definition, removing the drawn shape.
    Definition(PartEdit),
}

/// A Push/Pull made from a drawn shape.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct DrawnShapeEdit {
    pub change: DrawnShapeChange,
    pub part: String,
    pub kind: DrawnShapeKind,
    pub amount_mm: f64,
    /// Other parts the shape lies on, which one cut leaves as they are.
    pub left_uncut: Vec<String>,
    /// Whether outlines inside the area stay, which the edit uses up as well.
    ring: bool,
    /// The text that tells of an outline that does not divide the area.
    note: Option<&'static str>,
}

impl DrawnShapeEdit {
    /// What the status line says of the edit, the parts it leaves uncut included.
    fn digest(&self, catalog: &LocaleCatalog, committed: bool) -> String {
        let said = catalog.format(
            self.kind.digest_key(committed),
            &BTreeMap::from([
                ("amount", format_height(self.amount_mm)),
                ("part", self.part.clone()),
            ]),
        );
        let uncut = (!self.left_uncut.is_empty()).then(|| {
            catalog.format(
                "digest-drawn-shape-left-uncut",
                &BTreeMap::from([("parts", self.left_uncut.join(", "))]),
            )
        });
        let note = self.note.map(|note| catalog.text(note));
        let said = [Some(said), uncut, note];
        said.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
}

/// What a drawn-shape Push/Pull makes of the shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum DrawnShapeKind {
    /// Milled into the part it lies on.
    Pocket,
    /// Standing out of the part it lies on, joined to it.
    Boss,
    /// Milled round what is drawn inside, which stays.
    Groove,
    /// Standing out of the part round what is drawn inside.
    Rim,
    /// A part of its own, standing on no part.
    Part,
}

impl DrawnShapeKind {
    const fn digest_key(self, committed: bool) -> &'static str {
        match (self, committed) {
            (Self::Pocket, false) => "digest-drawn-shape-pocket-live",
            (Self::Boss, false) => "digest-drawn-shape-boss-live",
            (Self::Groove, false) => "digest-drawn-shape-groove-live",
            (Self::Rim, false) => "digest-drawn-shape-rim-live",
            (Self::Part, false) => "digest-drawn-shape-part-live",
            (Self::Pocket, true) => "digest-drawn-shape-pocket-committed",
            (Self::Boss, true) => "digest-drawn-shape-boss-committed",
            (Self::Groove, true) => "digest-drawn-shape-groove-committed",
            (Self::Rim, true) => "digest-drawn-shape-rim-committed",
            (Self::Part, true) => "digest-drawn-shape-part-committed",
        }
    }
}

/// A drawn-shape Push/Pull waiting for Enter. It stays valid only while the
/// document, the selection and the typed distance are what it was made from.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct DrawnShapePreview {
    canonical_digest: String,
    selection: SelectionId,
    distance_mm_bits: u64,
    edit: DrawnShapeEdit,
}

impl DrawnShapePreview {
    /// The part whose shape it changes, unless a program line does it.
    pub(super) fn changed_definition(&self) -> Option<DefinitionId> {
        match &self.edit.change {
            DrawnShapeChange::Definition(edit) => Some(edit.definition_id),
            DrawnShapeChange::Program { .. } => None,
        }
    }

    /// The edit as features of a part, whose solid is shown before Enter.
    fn shown_edit(&self) -> Option<&PartEdit> {
        match &self.edit.change {
            DrawnShapeChange::Definition(edit) => Some(edit),
            DrawnShapeChange::Program { shown, .. } => shown.as_ref(),
        }
    }

    /// The outline that becomes a solid of its own.
    pub(crate) fn grown_outline(&self) -> Option<(OccurrenceId, DefinitionId)> {
        (self.edit.kind == DrawnShapeKind::Part)
            .then(|| self.selection.instance_path.root_occurrence())
            .zip(self.shown_edit().map(|edit| edit.definition_id))
    }

    /// Whether what is drawn inside a groove has to stay one with the part.
    fn mills_a_groove(&self) -> bool {
        self.edit.kind == DrawnShapeKind::Groove
    }
}

/// What a Push/Pull asked for on a shape or a face comes to.
enum DrawnShapePlan {
    Edit(Box<DrawnShapeEdit>),
    /// Nothing is drawn that divides what moves. The text of `note` tells of an outline that
    /// does not because it runs to the edge.
    NoShape {
        note: Option<&'static str>,
    },
}

impl DrawnShapePlan {
    fn edit(edit: DrawnShapeEdit) -> Self {
        Self::Edit(Box::new(edit))
    }
}

/// The part a shape is pushed into.
struct Host {
    part: SceneOccurrence,
    /// The feature that makes its solid.
    target: FeatureId,
    /// Other parts the shape lies on.
    left_uncut: Vec<String>,
}

/// The parts a push would take away whole. One an outline was drawn well around stays as it is;
/// one it is drawn on to its edges is meant.
#[derive(Default)]
struct WholeParts {
    names: Vec<String>,
    /// How much of the area lies on them.
    shared_mm2: f64,
}

impl WholeParts {
    fn add(&mut self, name: &str, shared_mm2: f64) {
        self.names.push(name.to_owned());
        self.shared_mm2 += shared_mm2;
    }

    /// Why a push of `area` that cuts no other part is none.
    fn refusal(&self, area: &FlatArea) -> Option<DrawnShapeRefusal> {
        (!self.names.is_empty() && area.is_filled_by(self.shared_mm2)).then(|| {
            DrawnShapeRefusal::WholePart {
                parts: self.names.join(", "),
            }
        })
    }
}

/// The features that show what a line of a program will make. Without them the program is asked
/// at Enter alone.
fn shown_or_logged(edit: Result<PartEdit, DrawnShapeRefusal>) -> Option<PartEdit> {
    match edit {
        Ok(edit) => Some(edit),
        Err(refusal) => {
            ketchup_rejection::log!("a program edit is not shown before it is made: {refusal:?}");
            None
        }
    }
}

/// The parts of the scene by the names the program gives them: an instance's copy of `a` is
/// another part than the component's own `a`.
fn program_scene(snapshot: &Snapshot) -> BTreeMap<String, SceneOccurrence> {
    (snapshot.scene_query().into_iter())
        .filter_map(|item| {
            let name = ketchup_application::rule_program_part_name(snapshot, &item.instance_path)?;
            Some((name, item))
        })
        .collect()
}

/// A side of a program part that lies in the plane of what is pushed.
#[derive(Clone)]
struct ProgramSide {
    part: String,
    face: &'static str,
    /// Whether a push goes out of the part here, as 1 or -1 times its distance.
    outwards: f64,
    /// The face coordinates (u, v) of the program.
    axes: PlaneAxes,
    size: [f64; 2],
}

impl ProgramSide {
    /// The sides of `part` in the plane through `point` square to `normal`.
    fn all(part: &ketchup_program::model::Part, point: Vec3, normal: Vec3) -> Vec<Self> {
        let at = Vec3::from(part.at_mm);
        let axes =
            [0, 1, 2].map(|axis| Vec3::from(ketchup_program::frame::axis(&part.rotation, axis)));
        let (min, max) = part.local_bounds();
        let mut sides = Vec::new();
        for (faces, along, u, v) in [
            (["x+", "x-"], 0, 1, 2),
            (["y+", "y-"], 1, 0, 2),
            (["z+", "z-"], 2, 0, 1),
        ] {
            let cosine = dot(normal, axes[along]);
            if cosine.abs() < 1.0 - ROUNDING {
                continue;
            }
            let corner = at + axes[u] * min[u] + axes[v] * min[v];
            for (face, outward, level) in
                [(faces[0], 1.0, max[along]), (faces[1], -1.0, min[along])]
            {
                if (dot(point - at, axes[along]) - level).abs() <= ON_FACE_MM {
                    sides.push(Self {
                        part: part.name.clone(),
                        face,
                        outwards: cosine * outward,
                        axes: PlaneAxes {
                            origin_mm: corner.into(),
                            x_axis: axes[u].into(),
                            y_axis: axes[v].into(),
                        },
                        size: [max[u] - min[u], max[v] - min[v]],
                    });
                }
            }
        }
        sides
    }
}

impl ProgramSide {
    /// `part`, whose side it is, by its box, where `to_shape` takes that from the model.
    fn box_of(
        &self,
        part: &ketchup_program::model::Part,
        to_shape: &Transform,
    ) -> PushedPart<'static> {
        let axes = [0, 1, 2].map(|axis| ketchup_program::frame::axis(&part.rotation, axis));
        let bounds = part.local_bounds();
        let bounds = [bounds.0, bounds.1];
        let corners = std::array::from_fn(|index| {
            let mut corner = Vec3::from(part.at_mm);
            for (axis, along) in axes.iter().enumerate() {
                corner += Vec3::from(*along) * bounds[index >> axis & 1][axis];
            }
            to_shape.transform_point(corner.into())
        });
        let [width, height] = self.size;
        let side = [[0.0, 0.0], [width, 0.0], self.size, [0.0, height]].map(|[u, v]| {
            let axes = &self.axes;
            let corner = Vec3::from(axes.origin_mm)
                + Vec3::from(axes.x_axis) * u
                + Vec3::from(axes.y_axis) * v;
            let [x, y, _] = to_shape.transform_point(corner.into());
            [x, y]
        });
        PushedPart::Box {
            corners,
            side,
            against: self.outwards < 0.0,
        }
    }

    /// The lines and arcs the faces of `solid` in its plane end at, in its axes; without the
    /// solid those of its box. `None` when they are not known.
    fn borders(
        &self,
        solid: Option<(&ExactBodyPackage, &SceneOccurrence)>,
    ) -> Option<Vec<ProfileSegment>> {
        let Some((body, item)) = solid else {
            let [width, height] = self.size;
            let corners = [[0.0, 0.0], [width, 0.0], self.size, [0.0, height]];
            let sides = (corners.iter().zip(corners.iter().cycle().skip(1))).map(|(from, to)| {
                ProfileSegment::Line {
                    start_mm: *from,
                    end_mm: *to,
                }
            });
            return Some(sides.collect());
        };
        let normal = cross(self.axes.x_axis.into(), self.axes.y_axis.into());
        let origin = Vec3::from(self.axes.origin_mm);
        let mut borders = Vec::new();
        for reference in body.topological_references() {
            let lies_here = planar_face(body, reference, item.transform).is_some_and(|face| {
                dot(face.normal, normal).abs() >= 1.0 - APPROXIMATION
                    && dot(face.origin - origin, normal).abs() <= PICK_MATCH_MM
            });
            if !lies_here {
                continue;
            }
            let outline = match face_outline(body, face_ordinal(body, reference)?) {
                Ok(outline) => outline,
                Err(
                    FaceOutlineRefusal::NotPlanar
                    | FaceOutlineRefusal::NotEvaluated
                    | FaceOutlineRefusal::CurvedEdge { .. },
                ) => return None,
            };
            let outline = outline.placed(&item.transform)?;
            let pieces = outline.outer.iter().chain(outline.holes.iter().flatten());
            borders.extend(pieces.map(|piece| self.axes.flattened(piece)));
        }
        Some(borders)
    }
}

/// The first of "`prefix` 1", "`prefix` 2" and so on that is not `taken`.
fn free_name(prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut index = 1_u64;
    loop {
        let name = format!("{prefix} {index}");
        if !taken(&name) {
            return name;
        }
        index += 1;
    }
}

/// `value` rounded to a micrometre, without trailing zeros.
fn number(value: f64) -> String {
    number_literal(written(value))
}

/// The drawn loop of a definition holding a single closed profile, in the
/// definition's own coordinates.
fn drawn_loop(snapshot: &Snapshot, definition_id: DefinitionId) -> Option<Vec<ProfileSegment>> {
    let definition = snapshot.definition(definition_id)?;
    let [feature_id] = definition.feature_ids() else {
        return None;
    };
    match snapshot.feature(*feature_id)?.kind() {
        FeatureKind::Profile { segments, closed } if is_closed_profile(segments, *closed) => {
            Some(segments.clone())
        }
        _ => None,
    }
}

/// The inverse of a placement, which may scale or skew what it places.
fn inverse_of(placement: Transform) -> Option<Transform> {
    placement.rigid_inverse().or_else(|| placement.inverse())
}

/// `placement` without its scale, and the scale it had in every direction; `None` when it
/// scales the axes unevenly or skews them.
pub(crate) fn without_scale(placement: Transform) -> Option<(Transform, f64)> {
    if placement.is_rigid() {
        return Some((placement, 1.0));
    }
    let [x, y, z] = placement.transform_vector([1.0, 0.0, 0.0]);
    let scale = length(Vec3::new(x, y, z));
    let mut matrix = *placement.matrix();
    for row in 0..3 {
        for column in 0..3 {
            matrix[row * 4 + column] /= scale;
        }
    }
    (Transform::from_matrix(matrix).ok())
        .filter(|placed| placed.is_rigid())
        .map(|rigid| (rigid, scale))
}

/// Commands that remove the drawn shapes `used`, with the definitions nothing else shows.
pub(crate) fn consumed(
    snapshot: &Snapshot,
    used: &BTreeSet<OccurrenceId>,
) -> Vec<CanonicalCommand> {
    let placed = snapshot
        .occurrences()
        .filter(|part| used.contains(&part.id()));
    let mut definitions = placed
        .map(Occurrence::definition_id)
        .collect::<BTreeSet<_>>();
    for kept in snapshot
        .occurrences()
        .filter(|part| !used.contains(&part.id()))
    {
        definitions.remove(&kept.definition_id());
    }
    for kept in snapshot.local_occurrences() {
        definitions.remove(&kept.definition_id());
    }
    let parts = used
        .iter()
        .map(|id| CanonicalCommand::DeleteOccurrence { id: *id });
    parts
        .chain((definitions.into_iter()).map(|id| CanonicalCommand::DeleteDefinition { id }))
        .collect()
}

/// How many chords a whole circle is drawn with to tell what lies in it, and a free curve.
const CIRCLE_CHORDS: u32 = 1024;
const CURVE_CHORDS: u32 = 64;

/// An arc of a drawn loop by where it starts and how far it turns, anticlockwise as positive.
struct Arc2 {
    center: [f64; 2],
    radius: f64,
    from: f64,
    sweep: f64,
}

impl Arc2 {
    fn new(start: [f64; 2], end: [f64; 2], center: [f64; 2], clockwise: bool) -> Self {
        use std::f64::consts::TAU;
        let angle = |[x, y]: [f64; 2]| (y - center[1]).atan2(x - center[0]);
        let from = angle(start);
        let ccw = (angle(end) - from).rem_euclid(TAU);
        // An arc ending where it starts is the whole circle.
        let full = ccw < APPROXIMATION || TAU - ccw < APPROXIMATION;
        let sweep = match (full, clockwise) {
            (true, false) => TAU,
            (true, true) => -TAU,
            (false, false) => ccw,
            (false, true) => ccw - TAU,
        };
        Self {
            center,
            radius: (start[0] - center[0]).hypot(start[1] - center[1]),
            from,
            sweep,
        }
    }

    /// How many chords it is drawn with, at least one.
    fn chords(&self) -> u32 {
        let turn = self.sweep.abs() / std::f64::consts::TAU;
        (1..=CIRCLE_CHORDS)
            .find(|chords| f64::from(*chords) >= turn * f64::from(CIRCLE_CHORDS))
            .unwrap_or(CIRCLE_CHORDS)
    }

    /// Where its chords start.
    fn corners(&self) -> impl Iterator<Item = [f64; 2]> {
        let chords = self.chords();
        (0..chords).map(move |chord| {
            let at = self.from + self.sweep * f64::from(chord) / f64::from(chords);
            [
                self.center[0] + self.radius * at.cos(),
                self.center[1] + self.radius * at.sin(),
            ]
        })
    }
}

/// The drawn loop as a polygon in its own plane, fine enough to tell which
/// side of it a point lies on; `None` for a spline.
fn loop_polygon(segments: &[ProfileSegment]) -> Option<Vec<[f64; 2]>> {
    let mut polygon = Vec::new();
    for segment in segments {
        match segment {
            ProfileSegment::Line { start_mm, .. } => polygon.push(*start_mm),
            ProfileSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                clockwise,
            } => {
                polygon.extend(Arc2::new(*start_mm, *end_mm, *center_mm, *clockwise).corners());
            }
            ProfileSegment::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            } => polygon.extend((0..CURVE_CHORDS).map(|step| {
                let t = f64::from(step) / f64::from(CURVE_CHORDS);
                let s = 1.0 - t;
                let weights = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
                let points = [start_mm, control_1_mm, control_2_mm, end_mm];
                [0, 1].map(|axis| (0..4).map(|i| weights[i] * points[i][axis]).sum())
            })),
            ProfileSegment::Spline { .. } => return None,
        }
    }
    (polygon.len() >= 3).then_some(polygon)
}

/// The one of `faces` with most of the area on it, the first of equal ones, and the others.
fn most_covered<T>(mut faces: Vec<T>, area: impl Fn(&T) -> f64) -> Option<(T, Vec<T>)> {
    let most = (0..faces.len()).reduce(|most, next| {
        if area(&faces[next]) > area(&faces[most]) {
            next
        } else {
            most
        }
    })?;
    Some((faces.remove(most), faces))
}

/// Whether `area_mm2` is more of `shape` than a strip `touch_mm` wide along it, which
/// shapes that only touch share.
fn covers(shape: &[[f64; 2]], area_mm2: f64, touch_mm: f64) -> bool {
    let reach = (0..2)
        .map(|i| {
            let along = || shape.iter().map(|p| p[i]);
            along().fold(f64::NEG_INFINITY, f64::max) - along().fold(f64::INFINITY, f64::min)
        })
        .fold(0.0, f64::max);
    area_mm2 > touch_mm * reach
}

/// Whether `p` lies inside `polygon` or within `tolerance` of its boundary.
fn within_loop(polygon: &[[f64; 2]], p: [f64; 2], tolerance: f64) -> bool {
    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for &next in polygon {
        if point_segment_distance2(p, previous, next) <= tolerance {
            return true;
        }
        if (next[1] > p[1]) != (previous[1] > p[1])
            && p[0]
                < previous[0]
                    + (next[0] - previous[0]) * (p[1] - previous[1]) / (next[1] - previous[1])
        {
            inside = !inside;
        }
        previous = next;
    }
    inside
}

/// The corners of the drawn outline `outline`, curves in steps, and where it stands; `None` when
/// it is no outline of known corners.
fn placed_polygon(
    snapshot: &Snapshot,
    outline: &SelectionId,
) -> Option<(Vec<[f64; 2]>, Transform)> {
    let polygon = loop_polygon(&drawn_loop(snapshot, outline.definition_id)?)?;
    let placed = snapshot.resolve_instance_path(&outline.instance_path);
    placed.ok().map(|part| (polygon, part.world_transform))
}

/// Whether `point` of the model is inside the drawn outline `outline`; one that is no outline
/// of known corners is taken to hold it.
pub(crate) fn outline_holds(snapshot: &Snapshot, outline: &SelectionId, point: Vec3) -> bool {
    let placed = placed_polygon(snapshot, outline)
        .and_then(|(polygon, world)| Some((polygon, inverse_of(world)?)));
    placed.is_none_or(|(polygon, to_drawing)| {
        let [x, y, _] = to_drawing.transform_point(point.into());
        within_loop(&polygon, [x, y], PICK_MATCH_MM)
    })
}

/// The corners of the drawn outline `outline` in the model, curves in steps; `None` when it is
/// no outline of known corners.
pub(crate) fn outline_corners(snapshot: &Snapshot, outline: &SelectionId) -> Option<Vec<Vec3>> {
    let (polygon, world) = placed_polygon(snapshot, outline)?;
    let placed = |[x, y]: [f64; 2]| world.transform_point([x, y, 0.0]).into();
    Some(polygon.into_iter().map(placed).collect())
}

/// How far along `ray` it goes through the plane the outline `outline` is drawn in.
pub(crate) fn outline_plane_mm(
    snapshot: &Snapshot,
    outline: &SelectionId,
    ray: Ray,
) -> Option<f64> {
    let placed = snapshot.resolve_instance_path(&outline.instance_path);
    let to_drawing = placed
        .ok()
        .and_then(|part| inverse_of(part.world_transform))?;
    let above = |distance: f64| to_drawing.transform_point(ray.at(distance).into())[2];
    let along = above(0.0) / (above(0.0) - above(1.0));
    (along.is_finite() && along >= 0.0).then_some(along)
}

/// The bounds of a drawn loop in its own plane; an arc counts with its
/// whole circle.
fn loop_bounds(segments: &[ProfileSegment]) -> ([f64; 2], [f64; 2]) {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    let mut include = |p: [f64; 2], reach: f64| {
        for i in 0..2 {
            low[i] = low[i].min(p[i] - reach);
            high[i] = high[i].max(p[i] + reach);
        }
    };
    for segment in segments {
        match segment {
            ProfileSegment::Line { start_mm, end_mm } => {
                include(*start_mm, 0.0);
                include(*end_mm, 0.0);
            }
            ProfileSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                ..
            } => {
                include(*start_mm, 0.0);
                include(*end_mm, 0.0);
                let radius = (start_mm[0] - center_mm[0]).hypot(start_mm[1] - center_mm[1]);
                include(*center_mm, radius);
            }
            ProfileSegment::CubicBezier {
                start_mm,
                control_1_mm,
                control_2_mm,
                end_mm,
            } => {
                for p in [start_mm, control_1_mm, control_2_mm, end_mm] {
                    include(*p, 0.0);
                }
            }
            ProfileSegment::Spline { points_mm } => {
                for p in points_mm {
                    include(*p, 0.0);
                }
            }
        }
    }
    (low, high)
}

/// A name for a part drawn into `program` that it does not use yet.
fn free_part_name(evaluated: &ketchup_program::Evaluated, program: &RuleProgramSource) -> String {
    free_name("shape", |name| {
        evaluated.part_sources.contains_key(name) || program.source.contains(&quote(name))
    })
}

/// Drawn in a group of the program, the part belongs to that group (R1223og-MV-16).
fn join_program_group(
    program: &mut RuleProgramSource,
    evaluated: &ketchup_program::Evaluated,
    snapshot: &Snapshot,
    group: Option<GroupId>,
    part: &str,
) {
    let group = group.and_then(|id| snapshot.group(id)).filter(|group| {
        let made = &evaluated.model.groups;
        made.iter().any(|made| made.name == group.name())
    });
    if let Some(group) = group {
        let line = format!("add_to_group({}, [{}])\n", quote(group.name()), quote(part));
        append_lines(&mut program.source, &line);
    }
}

/// `program` with the line that carries a drawn outline along a path as a part of its own
/// in `group`, and the name of the part; `None` for an outline no program can hold.
pub(crate) fn sweep_line(
    mut program: RuleProgramSource,
    evaluated: &ketchup_program::Evaluated,
    snapshot: &Snapshot,
    group: Option<GroupId>,
    placement: &SweepPlacement,
) -> Option<(RuleProgramSource, String)> {
    let profile = program_profile(&placement.profile, Some(&[]))?;
    let origin = placement.path.first()?.start_mm();
    // Seen from its start. Six decimals are easier to read; where they would break the
    // touch of an arc and a line, which the kernel takes exactly, every digit is kept.
    let from_start = |tidy: bool| {
        let point = |point: [f64; 3]| {
            let point = [0, 1, 2].map(|axis| point[axis] - origin[axis]);
            if tidy { written_point(point) } else { point }
        };
        let turned = |piece: &SpatialPathSegment| match *piece {
            SpatialPathSegment::Line { start_mm, end_mm } => Some(SpatialPathSegment::Line {
                start_mm: point(start_mm),
                end_mm: point(end_mm),
            }),
            // The arcs of a program run anticlockwise about their normal.
            SpatialPathSegment::CircularArc {
                start_mm,
                end_mm,
                center_mm,
                normal,
                clockwise,
            } => {
                let normal = normal.map(|value| if clockwise { -value } else { value });
                Some(SpatialPathSegment::CircularArc {
                    start_mm: point(start_mm),
                    end_mm: point(end_mm),
                    center_mm: point(center_mm),
                    normal: if tidy { written_point(normal) } else { normal },
                    clockwise: false,
                })
            }
            SpatialPathSegment::CubicBezier { .. } => None,
        };
        placement
            .path
            .iter()
            .map(turned)
            .collect::<Option<Vec<_>>>()
    };
    let tolerance_mm = snapshot.tolerance().linear_mm();
    // Rounding may not turn a smooth join into a corner.
    let corners = |path: &[SpatialPathSegment]| {
        SweepPath::new(path, placement.up, tolerance_mm).map(|path| path.corners().len())
    };
    let path = from_start(true)
        .filter(|path| corners(path).is_ok_and(|count| corners(&placement.path) == Ok(count)))
        .or_else(|| from_start(false))?;
    let pieces = path.iter().map(|piece| {
        let [start, end] = [piece.start_mm(), piece.end_mm()].map(point_literal);
        match *piece {
            SpatialPathSegment::CircularArc {
                center_mm, normal, ..
            } => format!(
                "[{start}, {end}, {{\"center\": {}, \"normal\": {}}}]",
                point_literal(center_mm),
                point_literal(normal)
            ),
            _ => format!("[{start}, {end}]"),
        }
    });
    let pieces = pieces.collect::<Vec<_>>().join(", ");
    let up = placement.up.map_or_else(String::new, |up| {
        let tidy = written_point(up);
        let kept = (0..3).all(|axis| (tidy[axis] - up[axis]).abs() <= f64::EPSILON);
        format!(", up = {}", point_literal(if kept { tidy } else { up }))
    });
    let name = free_part_name(evaluated, &program);
    let line = format!(
        "place(sweep({}, profile = {profile}, path = [{pieces}]{up}), origin = {}, \
         z = (0, 0, 1), x = (1, 0, 0))\n",
        quote(&name),
        point_literal(written_point(origin)),
    );
    append_lines(&mut program.source, &line);
    join_program_group(&mut program, evaluated, snapshot, group, &name);
    Some((program, name))
}

/// The program lines that extrude the outline `drawn` lying on no part into a part of its own,
/// `distance_mm` along the drawing's normal, with what stays in `area` left open.
fn free_shape_program_edit(
    mut program: RuleProgramSource,
    evaluated: &ketchup_program::Evaluated,
    snapshot: &Snapshot,
    (area, drawn, transform): (&PushedArea, &Occurrence, Transform),
    distance_mm: f64,
) -> Result<DrawnShapeEdit, DrawnShapeRefusal> {
    let stretched = || DrawnShapeRefusal::PartStretched {
        part: drawn.name().to_owned(),
    };
    let origin = Vec3::from(transform.transform_point([0.0; 3]));
    let z = area.normal;
    let (x, _) = placed_direction(transform, [1.0, 0.0, 0.0]).ok_or_else(stretched)?;
    let axes = PlaneAxes {
        origin_mm: origin.into(),
        x_axis: x.into(),
        y_axis: cross(z, x).into(),
    };
    let (profile, openings) = program_outlines(area, &axes, Some(&[])).ok_or_else(stretched)?;
    // The part rises from the drawing along its normal, or sinks below it.
    let amount_mm = distance_mm.abs();
    let base = origin + z * distance_mm.min(0.0);
    let name = free_part_name(evaluated, &program);
    let part = quote(&name);
    let triple = |v: Vec3| point_literal(written_point([v.x, v.y, v.z]));
    let place = format!(
        "origin = {}, z = {}, x = {})\n",
        triple(base),
        triple(z),
        triple(x)
    );
    let solid = format!(
        "extrude({part}, profile = {profile}, distance = {})",
        number(amount_mm)
    );
    if openings.is_empty() {
        append_lines(&mut program.source, &format!("place({solid}, {place}"));
    } else {
        let mut lines = format!("{solid}\n");
        for (index, opening) in openings.iter().enumerate() {
            let tool = format!("opening {}", index + 1);
            lines += &format!(
                "subtract({part}, place(extrude({}, profile = {opening}, distance = {}, \
                 tool = True), origin = (0, 0, -1), z = (0, 0, 1), x = (1, 0, 0)), name = {})\n",
                quote(&format!("{name}/{tool}")),
                number(amount_mm + 2.0),
                quote(&tool),
            );
        }
        append_lines(
            &mut program.source,
            &format!("{lines}place({part}, {place}"),
        );
    }
    join_program_group(&mut program, evaluated, snapshot, drawn.parent(), &name);
    Ok(DrawnShapeEdit {
        change: DrawnShapeChange::Program {
            source: program,
            consumed: consumed(snapshot, &area.used),
            shown: None,
        },
        part: name,
        kind: DrawnShapeKind::Part,
        amount_mm,
        left_uncut: Vec::new(),
        ring: area.is_ring(),
        note: area.note(),
    })
}

/// Why a drawn shape cannot be pushed or pulled into the part it lies on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DrawnShapeRefusal {
    /// The shape is a spline from an older file, which no solid can be made from.
    Spline,
    /// The tool the distance asks for has no valid height.
    ToolLength { length_mm: f64 },
    /// The exact evaluator cannot build the cut into this part.
    NotBuildable { part: String },
    /// The document's program is still being evaluated in the background.
    ProgramPlanning,
    /// The exact solid of a part the shape may lie on is still being evaluated.
    ExactPending,
    /// The document's program does not evaluate.
    ProgramFails(String),
    /// The shape lies only on a part outside the opened group.
    PartOutsideContext { part: String },
    /// The push would take the parts away with everything the outline is drawn on.
    WholePart { parts: String },
    /// The part is placed with a different scale along different axes, or skewed.
    PartStretched { part: String },
    /// Two outlines inside the area cross each other.
    OutlinesCross,
    /// The face an outline lies on ends at a curve that is neither a line nor an arc.
    FaceCurved,
    /// A program names only the six outer sides of its parts.
    ProgramFace,
}

impl DrawnShapeRefusal {
    /// The refusal in the user's language; its code is the catalog key.
    pub(crate) fn rejection(&self, catalog: &LocaleCatalog) -> Rejection {
        match self {
            Self::Spline => catalog.refusal("error-drawn-shape-spline"),
            Self::ToolLength { length_mm } => catalog.refusal_with(
                "error-drawn-shape-tool-length",
                &BTreeMap::from([("length", format_height(*length_mm))]),
            ),
            Self::NotBuildable { part } => catalog.refusal_with(
                "error-drawn-shape-not-buildable",
                &BTreeMap::from([("part", part.clone())]),
            ),
            Self::ProgramPlanning => catalog.refusal("status-program-planning"),
            Self::ExactPending => catalog.refusal("status-exact-pending"),
            Self::ProgramFails(reason) => catalog.refusal_with(
                "error-drawn-shape-program-fails",
                &BTreeMap::from([("reason", reason.clone())]),
            ),
            Self::PartOutsideContext { part } => catalog.refusal_with(
                "error-drawn-shape-part-outside-context",
                &BTreeMap::from([("part", part.clone())]),
            ),
            Self::WholePart { parts } => catalog.refusal_with(
                "error-drawn-shape-whole-part",
                &BTreeMap::from([("parts", parts.clone())]),
            ),
            Self::PartStretched { part } => catalog.refusal_with(
                "error-drawn-shape-part-stretched",
                &BTreeMap::from([("part", part.clone())]),
            ),
            Self::OutlinesCross => catalog.refusal("error-ring-outlines-cross"),
            Self::FaceCurved => catalog.refusal("error-ring-face-curved"),
            Self::ProgramFace => catalog.refusal("error-ring-program-face"),
        }
    }
}

impl KetchupApp {
    /// Commits a batch that only adds a drawn shape, in place of the last step while a typed
    /// size corrects the shape that step drew. With `keeps_program` a program that owns the
    /// document keeps owning it: the shape is construction, not a part, and
    /// is used up by the Push/Pull that writes it into the program.
    pub(super) fn apply_drawing_batch(
        &mut self,
        batch: &CommandBatch,
        keeps_program: bool,
    ) -> bool {
        let replaces_last = self.gesture.sketch.replaces_last;
        let applied = self.complete_mutation_with_work_recovery(|document| {
            if replaces_last {
                document.tip_replacement_parent()?;
                document.undo();
            }
            let program = document.current_rule_program().filter(|_| keeps_program);
            let program = program.cloned();
            (document.apply_batch(batch)).map_err(TipReplacementProposalError::Canonical)?;
            if let Some(program) = program {
                (document.bind_rule_program(program))
                    .map_err(TipReplacementProposalError::Canonical)?;
            }
            Ok(())
        });
        match applied {
            Ok(()) => true,
            // The window already says that the recovery copy could not be written.
            Err(WorkRecoveryMutationError::Recovery(_)) => false,
            Err(WorkRecoveryMutationError::Mutation(TipReplacementProposalError::Canonical(
                CanonicalError::InvalidProfile,
            ))) => self.refuse_shape(ShapeRefusal::Crosses),
            Err(refused) => {
                self.digest = failed("drawing.shape", refused).reason_text().to_owned();
                false
            }
        }
    }

    /// What `program` makes, once it was evaluated in the background.
    pub(crate) fn evaluated_program(
        &self,
        program: &RuleProgramSource,
    ) -> Result<Arc<ketchup_program::Evaluated>, DrawnShapeRefusal> {
        match self.program_evaluations.try_get(program) {
            Lookup::Pending => Err(DrawnShapeRefusal::ProgramPlanning),
            Lookup::Ready(Err(error)) => Err(DrawnShapeRefusal::ProgramFails(error.to_string())),
            Lookup::Ready(Ok(evaluated)) => Ok(evaluated),
        }
    }

    /// The edit a Push/Pull of `distance_mm` on the drawn shape or the face `selection`
    /// makes, or `None` when `selection` is neither a closed shape nor a face with one drawn
    /// inside it. Errors name what cannot be done.
    pub(super) fn drawn_shape_edit(
        &self,
        selection: &SelectionId,
        distance_mm: f64,
    ) -> Option<Result<DrawnShapeEdit, DrawnShapeRefusal>> {
        match self.plan_drawn_shape(selection, distance_mm) {
            Ok(DrawnShapePlan::Edit(edit)) => Some(Ok(*edit)),
            Ok(DrawnShapePlan::NoShape { .. }) => None,
            Err(refusal) => Some(Err(refusal)),
        }
    }

    fn plan_drawn_shape(
        &self,
        selection: &SelectionId,
        distance_mm: f64,
    ) -> Result<DrawnShapePlan, DrawnShapeRefusal> {
        const NO_SHAPE: DrawnShapePlan = DrawnShapePlan::NoShape { note: None };
        if distance_mm.abs() < 0.01 {
            return Ok(NO_SHAPE);
        }
        // A typed correction of the last Push/Pull replans from the document
        // as it was before that step.
        let snapshot = self.push_pull_planning_snapshot();
        let correcting = matches!(
            self.push_pull.smart_planning,
            Some(SmartPushPullPlanning::TipReplacement(_))
        );
        let drawn = (selection.instance_path.is_root())
            .then(|| snapshot.occurrence(selection.instance_path.root_occurrence()))
            .flatten()
            .and_then(|drawn| Some((drawn, drawn_loop(&snapshot, drawn.definition_id())?)));
        let Some((drawn, segments)) = drawn else {
            if correcting {
                return Ok(NO_SHAPE);
            }
            return match self.divided_face(&snapshot, selection)? {
                DividedFace::Area(area) => {
                    (self.push_face_area(&snapshot, &area, distance_mm)).map(DrawnShapePlan::edit)
                }
                divided => Ok(DrawnShapePlan::NoShape {
                    note: matches!(divided, DividedFace::ReachedByOutline)
                        .then_some("digest-ring-reaches-edge"),
                }),
            };
        };
        if crate::app::profile_source::holds_spline(&segments) {
            return Err(DrawnShapeRefusal::Spline);
        }
        let program = self.document.current_rule_program();
        // A Push/Pull drag asks on every pointer move and a house program
        // takes a second: until the background evaluation is ready the
        // tool says it is planning, and a failing program says why.
        let program = (program.filter(|_| !correcting))
            .map(|program| Ok((program, self.evaluated_program(program)?)))
            .transpose()?;
        if (program.as_ref())
            .is_some_and(|(_, evaluated)| evaluated.part_sources.contains_key(drawn.name()))
        {
            return Ok(NO_SHAPE);
        }
        let Some(world) = snapshot.world_transform_for_occurrence(drawn.id()) else {
            return Ok(NO_SHAPE);
        };
        let placed = (segments.as_slice(), world);
        let Some(area) = self.outlined_area(&snapshot, drawn.id(), placed, correcting)? else {
            return Ok(NO_SHAPE);
        };
        if let Some((program, evaluated)) = &program {
            let program_part =
                self.program_side_under(evaluated, &snapshot, (&area, world), distance_mm);
            if let Some((side, left_uncut)) = program_part? {
                let program = (*program).clone();
                return self
                    .push_program_side(program, &snapshot, &area, (side, left_uncut), distance_mm)
                    .map(DrawnShapePlan::edit);
            }
        }
        if let Some(host) = self.part_under(&snapshot, drawn, &area, distance_mm)? {
            return (self.push_into_part(&snapshot, &area, host, distance_mm))
                .map(DrawnShapePlan::edit);
        }
        if let Some((program, evaluated)) = program {
            // A shape on no part becomes a part of the program, which keeps
            // owning the document.
            let drawn_area = (&area, drawn, world);
            let mut edit = free_shape_program_edit(
                program.clone(),
                &evaluated,
                &snapshot,
                drawn_area,
                distance_mm,
            )?;
            if let DrawnShapeChange::Program { shown, .. } = &mut edit.change {
                *shown = shown_or_logged(self.grown_outline(&snapshot, &area, drawn, distance_mm));
            }
            return Ok(DrawnShapePlan::edit(edit));
        }
        if !area.is_ring() {
            // Without anything inside it the outline is pulled as any profile is.
            return Ok(DrawnShapePlan::NoShape { note: area.note() });
        }
        let grown = self.grown_outline(&snapshot, &area, drawn, distance_mm)?;
        if !self.builds_a_body(&grown) {
            return Err(DrawnShapeRefusal::NotBuildable {
                part: drawn.name().to_owned(),
            });
        }
        Ok(DrawnShapePlan::edit(DrawnShapeEdit {
            change: DrawnShapeChange::Definition(grown),
            part: drawn.name().to_owned(),
            kind: DrawnShapeKind::Part,
            amount_mm: distance_mm.abs(),
            left_uncut: Vec::new(),
            ring: true,
            note: area.note(),
        }))
    }

    /// The edit that moves `area` of a face by `distance_mm` out of its part.
    fn push_face_area(
        &self,
        snapshot: &Snapshot,
        area: &PushedArea,
        distance_mm: f64,
    ) -> Result<DrawnShapeEdit, DrawnShapeRefusal> {
        let AreaBorder::Face { part, target } = &area.border else {
            return Err(DrawnShapeRefusal::ProgramFace);
        };
        let host = Host {
            part: part.as_ref().clone(),
            target: *target,
            left_uncut: Vec::new(),
        };
        let Some(program) = self.document.current_rule_program() else {
            return self.push_into_part(snapshot, area, host, distance_mm);
        };
        let evaluated = self.evaluated_program(program)?;
        let side = ketchup_application::rule_program_part_name(snapshot, &part.instance_path)
            .filter(|name| evaluated.part_sources.contains_key(name))
            .and_then(|name| evaluated.model.parts.iter().find(|part| part.name == name))
            .and_then(|made| {
                let outlines = area.outlines(&Transform::identity())?;
                let point = Vec3::from(outlines.outer.first()?.start_mm());
                (ProgramSide::all(made, point, area.normal).into_iter())
                    .find(|side| side.outwards > 0.0)
            })
            .ok_or(DrawnShapeRefusal::ProgramFace)?;
        self.push_program_side(
            program.clone(),
            snapshot,
            area,
            (side, Vec::new()),
            distance_mm,
        )
    }

    /// The side of a program part `area`, drawn at `transform`, is pushed into or stands out of,
    /// and the parts the push leaves uncut; `None` when it lies on no program part.
    fn program_side_under(
        &self,
        evaluated: &ketchup_program::Evaluated,
        snapshot: &Snapshot,
        (area, transform): (&PushedArea, Transform),
        distance_mm: f64,
    ) -> Result<Option<(ProgramSide, Vec<String>)>, DrawnShapeRefusal> {
        let Some(to_drawing) = inverse_of(transform) else {
            return Ok(None);
        };
        let Some(area) = area.flat(&to_drawing, snapshot.tolerance().linear_mm()) else {
            return Ok(None);
        };
        let origin = Vec3::from(transform.transform_point([0.0; 3]));
        let Some((normal, scale)) = placed_direction(transform, [0.0, 0.0, 1.0]) else {
            return Ok(None);
        };
        let reach = self.push_pull_reach(snapshot);
        let scene = program_scene(snapshot);
        let rendered = self.exact.topology_results.render_by_definition(snapshot);
        let mut outside = None;
        let mut whole = WholeParts::default();
        let mut candidates = Vec::new();
        for part in &evaluated.model.parts {
            let placed = scene.get(&part.name);
            if !evaluated.part_sources.contains_key(&part.name)
                || placed.is_some_and(|item| !item.visible)
            {
                continue;
            }
            let sides = ProgramSide::all(part, origin, normal);
            if sides.is_empty() {
                continue;
            }
            // The part's own faces, once it is evaluated; its box stands in until then.
            let solid = placed.and_then(|item| {
                let package = rendered.get(&item.definition_id)?;
                Some((*package, to_drawing.compose(item.transform)))
            });
            for side in sides {
                let pushed = match solid {
                    Some((package, to_shape)) => PushedPart::Solid(package, to_shape),
                    None => side.box_of(part, &to_drawing),
                };
                let area_mm2 = area.shared_with(&pushed)[usize::from(side.outwards < 0.0)];
                if area_mm2 <= 0.0 {
                    continue;
                }
                if area.takes_all_of(&pushed, distance_mm / scale) {
                    whole.add(&part.name, area_mm2);
                    continue;
                }
                if placed.is_none_or(|item| reach.holds(&item.instance_path)) {
                    candidates.push((side, area_mm2));
                } else {
                    outside.get_or_insert_with(|| part.name.clone());
                }
            }
        }
        // Pushing into a part mills it; otherwise the shape stands out of the
        // part it lies on. Of several parts it is the one with most of the shape.
        let into = |side: &ProgramSide| distance_mm * side.outwards < 0.0;
        let pushes = candidates.iter().any(|(side, _)| into(side));
        if let Some(refusal) = whole.refusal(&area).filter(|_| !pushes) {
            return Err(refusal);
        }
        candidates.retain(|(side, _)| into(side) || !pushes);
        match (most_covered(candidates, |(_, area_mm2)| *area_mm2), outside) {
            (Some(((side, _), others)), _) => Ok(Some((
                side,
                (others.into_iter())
                    .map(|(other, _)| other.part)
                    .chain(whole.names)
                    .filter(|_| pushes)
                    .collect(),
            ))),
            (None, Some(part)) => Err(DrawnShapeRefusal::PartOutsideContext { part }),
            (None, None) => Ok(None),
        }
    }

    /// The program line that moves `area` on a side of a program part by `distance_mm` along
    /// the normal of the area.
    fn push_program_side(
        &self,
        mut program: RuleProgramSource,
        snapshot: &Snapshot,
        area: &PushedArea,
        (side, left_uncut): (ProgramSide, Vec<String>),
        distance_mm: f64,
    ) -> Result<DrawnShapeEdit, DrawnShapeRefusal> {
        let host = program_scene(snapshot).remove(&side.part);
        let evaluated = host.and_then(|item| {
            let results = &self.exact.topology_results;
            Some((results.get_render(snapshot, item.definition_id)?, item))
        });
        let borders = side.borders((evaluated.as_ref()).map(|(body, item)| (&***body, item)));
        let (profile, kept) =
            program_outlines(area, &side.axes, borders.as_deref()).ok_or_else(|| {
                DrawnShapeRefusal::PartStretched {
                    part: side.part.clone(),
                }
            })?;
        let into = distance_mm * side.outwards < 0.0;
        let kind = match (into, area.is_ring()) {
            (true, false) => DrawnShapeKind::Pocket,
            (true, true) => DrawnShapeKind::Groove,
            (false, false) => DrawnShapeKind::Boss,
            (false, true) => DrawnShapeKind::Rim,
        };
        let (call, prefix) = if into {
            ("pocket_shape", "pocket")
        } else {
            ("boss", "boss")
        };
        let name = free_name(prefix, |name| {
            program.source.contains(&format!("name={}", quote(name)))
        });
        let keep = if kept.is_empty() {
            String::new()
        } else {
            format!("keep=[{}], ", kept.join(", "))
        };
        let amount_mm = distance_mm.abs();
        let line = format!(
            "{call}({}, {}, {profile}, {}, {keep}name={})\n",
            quote(&side.part),
            quote(side.face),
            number(amount_mm),
            quote(&name)
        );
        append_lines(&mut program.source, &line);
        // Before the part is evaluated there is nothing to show the edit on.
        let shown = match evaluated {
            Some((body, item)) => {
                let operation = if into {
                    BooleanOperation::Cut
                } else {
                    BooleanOperation::Union
                };
                let host = (&item, body.producer_feature_id());
                shown_or_logged(self.moved_area(snapshot, area, host, distance_mm, operation))
            }
            None => None,
        };
        Ok(DrawnShapeEdit {
            change: DrawnShapeChange::Program {
                source: program,
                consumed: consumed(snapshot, &area.used),
                shown,
            },
            part: side.part,
            kind,
            amount_mm,
            left_uncut,
            ring: area.is_ring(),
            note: area.note(),
        })
    }

    /// The edit that moves `area` of the part `host` by `distance_mm`. A component's
    /// definition is shared, so all its copies change.
    fn push_into_part(
        &self,
        snapshot: &Snapshot,
        area: &PushedArea,
        host: Host,
        distance_mm: f64,
    ) -> Result<DrawnShapeEdit, DrawnShapeRefusal> {
        let out_of_face = matches!(area.border, AreaBorder::Face { .. }) && distance_mm > 0.0;
        let (operation, kind) = match (out_of_face, area.is_ring()) {
            (true, _) => (BooleanOperation::Union, DrawnShapeKind::Rim),
            (false, true) => (BooleanOperation::Cut, DrawnShapeKind::Groove),
            (false, false) => (BooleanOperation::Cut, DrawnShapeKind::Pocket),
        };
        let into = (&host.part, host.target);
        let moved = self.moved_area(snapshot, area, into, distance_mm, operation)?;
        if !self.builds_a_body(&moved) {
            return Err(DrawnShapeRefusal::NotBuildable {
                part: host.part.occurrence_name,
            });
        }
        Ok(DrawnShapeEdit {
            change: DrawnShapeChange::Definition(moved),
            part: host.part.occurrence_name,
            kind,
            amount_mm: distance_mm.abs(),
            left_uncut: host.left_uncut,
            ring: area.is_ring(),
            note: area.note(),
        })
    }

    /// The part whose flat face `area`, bordered by the shape `drawn`, lies on and is pushed
    /// into, or `None` when it is on no evaluated part.
    fn part_under(
        &self,
        snapshot: &Snapshot,
        drawn: &Occurrence,
        area: &PushedArea,
        distance_mm: f64,
    ) -> Result<Option<Host>, DrawnShapeRefusal> {
        let placed = snapshot
            .world_transform_for_occurrence(drawn.id())
            .and_then(|world| {
                let to_drawing = inverse_of(world)?;
                let area = area.flat(&to_drawing, snapshot.tolerance().linear_mm())?;
                Some((area, world, to_drawing))
            });
        let Some((area, drawn_world, to_drawing)) = placed else {
            return Ok(None);
        };
        // Hosts with a face in the drawing plane that the area is pushed into, with how much
        // of it lies there.
        let mut hosts = Vec::new();
        let mut whole = WholeParts::default();
        // That face looks against the push: along the drawing's normal or against it.
        let facing = -distance_mm.signum();
        let reach = self.push_pull_reach(snapshot);
        let mut pending = false;
        let current = self.document.current();
        // Looked up per host, so indexed once rather than scanned per host.
        let rendered = self.exact.topology_results.render_by_definition(snapshot);
        let rendered_current = self.exact.topology_results.render_by_definition(&current);
        // The push measured in the drawing, which a scaled group scales.
        let [x, y, z] = drawn_world.transform_vector([0.0, 0.0, 1.0]);
        let drawn_distance = distance_mm / length(Vec3::new(x, y, z));
        // Parts of groups and components stand where these put them, so the
        // placements compared are those in the model (review R1223og-PP-3).
        for host in snapshot.scene_query() {
            let definition_id = host.definition_id;
            if definition_id == drawn.definition_id() || !host.visible {
                continue;
            }
            // A correction plans against an earlier revision: the host the last step
            // cut is taken as it was before, and one that step left alone keeps the
            // solid evaluated for the current one.
            let Some(package) = rendered.get(&definition_id).copied().or_else(|| {
                if let Some(package) = self.uncut_solid(definition_id) {
                    return Some(package);
                }
                let package = *rendered_current.get(&definition_id)?;
                let producer = package.producer_feature_id();
                let input = |snapshot: &Snapshot| {
                    snapshot
                        .exact_brep_graph(definition_id, producer)
                        .map(|graph| graph.canonical_input_digest.clone())
                };
                (input(snapshot)? == input(&current)?).then_some(package)
            }) else {
                // Its solid may still be on its way; without it the shape
                // would wrongly become a part of its own.
                pending |= self.exact.task.is_some();
                continue;
            };
            let pushed = PushedPart::Solid(package, to_drawing.compose(host.transform));
            let area_mm2 = area.shared_with(&pushed)[usize::from(facing < 0.0)];
            if area_mm2 <= 0.0 {
                continue;
            }
            if area.takes_all_of(&pushed, drawn_distance) {
                whole.add(&host.occurrence_name, area_mm2);
            } else {
                hosts.push((host, area_mm2, package.producer_feature_id()));
            }
        }
        // Pushing into a part mills it. Pulled out of a plain part the shape
        // stays a part of its own (the other Push/Pull paths make it), as
        // assembled parts are separate bodies, not bosses on each other.
        // While a group is open, only its parts are worked on.
        let (inside, outside): (Vec<_>, Vec<_>) = hosts
            .into_iter()
            .partition(|(host, ..)| reach.holds(&host.instance_path));
        let Some(((part, _, target), others)) = most_covered(inside, |(_, area, _)| *area) else {
            if let Some(refusal) = whole.refusal(&area).filter(|_| !pending) {
                return Err(refusal);
            }
            return match outside.first() {
                _ if pending => Err(DrawnShapeRefusal::ExactPending),
                Some((host, ..)) => Err(DrawnShapeRefusal::PartOutsideContext {
                    part: host.occurrence_name.clone(),
                }),
                None => Ok(None),
            };
        };
        let evenly_scaled = inverse_of(part.transform)
            .and_then(|inverse| without_scale(inverse.compose(drawn_world)));
        if evenly_scaled.is_none() {
            return Err(DrawnShapeRefusal::PartStretched {
                part: part.occurrence_name,
            });
        }
        Ok(Some(Host {
            part,
            target,
            left_uncut: (others.into_iter())
                .map(|(other, ..)| other.occurrence_name)
                .chain(whole.names)
                .collect(),
        }))
    }

    /// While a typed value corrects a cut made with a drawn outline, the solid of the cut
    /// part `definition_id` before that cut.
    fn uncut_solid(&self, definition_id: DefinitionId) -> Option<&Arc<ExactBodyPackage>> {
        if !matches!(
            self.push_pull.smart_planning,
            Some(SmartPushPullPlanning::TipReplacement(_))
        ) {
            return None;
        }
        let uncut = self.current_last_push_pull()?.uncut.as_ref()?;
        (uncut.definition_id() == definition_id).then_some(uncut)
    }

    /// Commits `edit` once the exact worker has built the part it changes; the
    /// outer error is the worker's refusal, and then nothing was committed.
    fn commit_drawn_shape(
        &mut self,
        edit: &DrawnShapeEdit,
    ) -> Result<Result<(), Rejection>, Rejection> {
        match &edit.change {
            DrawnShapeChange::Program {
                source, consumed, ..
            } => self.publish_program_line(source, &edit.part, consumed.clone()),
            DrawnShapeChange::Definition(PartEdit {
                definition_id,
                batch,
                ..
            }) => {
                let proposal = match self.prepare_manual_push_pull_proposal(batch.clone()) {
                    Ok(proposal) => proposal,
                    Err(refusal) => return Ok(Err(refusal.rejection(&self.catalog))),
                };
                let Some(snapshot) = proposal.preview(&self.document) else {
                    return Ok(Err(self.catalog.refusal("error-preview-stale")));
                };
                let candidate = self.evaluate_candidate(snapshot.clone(), *definition_id)?;
                Ok(self
                    .commit_candidate(&snapshot, candidate.as_deref(), |document| {
                        proposal
                            .commit(document)
                            .map_err(|error| failed("drawn_shape.commit", error))
                    })
                    .map_err(|error| self.catalog.refusal_because("error-preview-stale", error)))
            }
        }
    }

    /// Publishes `source`, the document's program with a line that makes or changes `part`,
    /// once the exact worker has built that part, and uses up the drawn shapes `consumed`.
    /// The outer refusal is the worker's or that it still builds the part.
    pub(crate) fn publish_program_line(
        &mut self,
        source: &RuleProgramSource,
        part: &str,
        consumed: Vec<CanonicalCommand>,
    ) -> Result<Result<(), Rejection>, Rejection> {
        let calculated =
            (self.exact.confirmed_plan.take()).filter(|planned| planned.source == *source);
        let planned = match calculated {
            Some(planned) => planned,
            None => match ketchup_application::plan_rule_program(&self.document, source) {
                Ok(plan) => PlannedProgramEdit {
                    changes: Vec::new(),
                    source: source.clone(),
                    plan,
                },
                Err(error) => return Ok(Err(self.program_refusal(error.rejection()))),
            },
        };
        let planned = self.check_program_part(planned, part)?;
        Ok(self.publish_planned(planned, consumed))
    }

    /// Starts the Push/Pull of a drawn shape into or out of a part. `None`
    /// when the selection is not such a shape, so the other Push/Pull paths
    /// run.
    pub(super) fn prepare_drawn_shape_preview(
        &mut self,
        selection: &SelectionId,
        distance_mm: f64,
    ) -> Option<bool> {
        self.push_pull.note = None;
        let edit = match self.plan_drawn_shape(selection, distance_mm) {
            Ok(DrawnShapePlan::Edit(edit)) => *edit,
            Ok(DrawnShapePlan::NoShape { note }) => {
                self.push_pull.note = note;
                return None;
            }
            Err(DrawnShapeRefusal::ProgramPlanning) => {
                // The held drag asks again every frame and the finished
                // evaluation repaints the window.
                self.clear_push_pull_preview();
                self.status_key = "status-program-planning";
                self.digest = self.catalog.text("status-program-planning");
                return Some(false);
            }
            Err(DrawnShapeRefusal::ExactPending) => {
                // Enter waits for the solid; the published result repaints.
                self.clear_push_pull_preview();
                self.status_key = "status-exact-pending";
                self.digest = self.catalog.text("status-exact-pending");
                return Some(false);
            }
            Err(error) => {
                self.clear_push_pull_preview();
                self.status_key = "error-preview-stale";
                self.digest = error.rejection(&self.catalog).reason_text().to_owned();
                return Some(false);
            }
        };
        self.push_pull.smart_proposal = None;
        self.status_key = "status-preview";
        self.digest = edit.digest(&self.catalog, false);
        let changed = (self.tool_preview.get::<DrawnShapePreview>())
            .is_none_or(|preview| preview.edit != edit);
        self.tool_preview.open(DrawnShapePreview {
            canonical_digest: self.canonical_digest(),
            selection: selection.clone(),
            distance_mm_bits: distance_mm.to_bits(),
            edit,
        });
        if changed {
            self.preview_changed();
        }
        Some(true)
    }

    #[must_use]
    pub fn has_drawn_shape_preview(&self) -> bool {
        self.tool_preview.get::<DrawnShapePreview>().is_some()
    }

    /// The document as `preview` makes it and the shape it changes; `None` for a program edit
    /// that no solid stands for yet.
    pub(crate) fn previewed_drawn_shape(
        &self,
        preview: &DrawnShapePreview,
    ) -> Result<Option<(Snapshot, DefinitionId)>, Rejection> {
        let Some(edit) = preview.shown_edit() else {
            return Ok(None);
        };
        // Without a worker the edit is applied unchecked.
        if self.exact.worker_path.is_none() {
            return Ok(None);
        }
        let proposal = (self.prepare_manual_push_pull_proposal(edit.batch.clone()))
            .map_err(|refusal| refusal.rejection(&self.catalog))?;
        Ok((proposal.preview(&self.document)).map(|snapshot| (snapshot, edit.definition_id)))
    }

    /// Why the groove `candidate` was made for cannot be milled: what is drawn inside it would
    /// be a piece of its own.
    pub(crate) fn loose_groove_refusal(&self, candidate: &ExactCandidate) -> Option<Rejection> {
        let preview = self.tool_preview.get::<DrawnShapePreview>()?;
        if !preview.mills_a_groove() {
            return None;
        }
        let made = candidate.changed_package()?;
        let current = self.document.current();
        // A program gives the part it changes another definition.
        let definition_id = match &preview.edit.change {
            DrawnShapeChange::Definition(edit) => edit.definition_id,
            DrawnShapeChange::Program { .. } => {
                (program_scene(&current).get(&preview.edit.part)?).definition_id
            }
        };
        let before = (self.exact.topology_results).get_render(&current, definition_id)?;
        (made.solid_count() > before.solid_count())
            .then(|| self.catalog.refusal("error-ring-comes-loose"))
    }

    /// Commits the previewed drawn-shape Push/Pull and removes the drawn shape,
    /// as one Undo step. `None` when no such preview is open.
    pub(super) fn confirm_drawn_shape_preview(&mut self) -> Option<bool> {
        let preview = self.tool_preview.get::<DrawnShapePreview>()?.clone();
        let current = self.canonical_digest() == preview.canonical_digest
            && self.selection.primary.as_ref() == Some(&preview.selection)
            && parse_distance_mm(&self.push_pull.distance_input, self.window.decimal)
                .map(f64::to_bits)
                == Some(preview.distance_mm_bits);
        let fresh = self
            .drawn_shape_edit(&preview.selection, f64::from_bits(preview.distance_mm_bits))
            .and_then(Result::ok);
        if !current || fresh.as_ref() != Some(&preview.edit) {
            self.tool_preview.close::<DrawnShapePreview>();
            self.status_key = "error-preview-stale";
            self.digest = self.catalog.text("error-preview-stale");
            return Some(false);
        }
        let uncut = match &preview.edit.change {
            DrawnShapeChange::Definition(PartEdit { definition_id, .. }) => {
                self.uncut_solid(*definition_id).cloned().or_else(|| {
                    let current = self.document.current();
                    let results = &self.exact.topology_results;
                    results.get_render(&current, *definition_id).cloned()
                })
            }
            DrawnShapeChange::Program { .. } => None,
        };
        let applied = match self.commit_drawn_shape(&preview.edit) {
            Ok(applied) => applied,
            Err(refusal) => {
                // The tool, its preview and its value stay, so another depth can be typed.
                self.report_exact_refusal(&refusal);
                return Some(false);
            }
        };
        self.tool_preview.close::<DrawnShapePreview>();
        let edit = preview.edit;
        if let Err(error) = applied {
            self.status_key = "error-preview-stale";
            self.digest = error.reason_text().to_owned();
            return Some(false);
        }
        self.push_pull.smart_planning = None;
        let distance_mm = f64::from_bits(preview.distance_mm_bits);
        self.push_pull.repeats_mm = Some(distance_mm);
        if edit.ring {
            // The outlines that made the area are used up; a value typed next corrects nothing.
            self.push_pull.last = None;
            self.selection.clear();
        } else if matches!(edit.change, DrawnShapeChange::Definition(_)) {
            // The shape is used up; a value typed next plans it again from the step before.
            // A program's line is edited in the program.
            self.remember_push_pull(preview.selection, None, distance_mm);
            if let Some(last) = self.push_pull.last.as_mut() {
                last.uncut = uncut;
            }
        }
        self.status_key = "status-ready";
        self.digest = edit.digest(&self.catalog, true);
        if let DrawnShapeChange::Definition(edit) = &edit.change {
            self.note_changed_copies_of([&edit.definition_id]);
        }
        Some(true)
    }
}

#[cfg(test)]
#[path = "drawn_shape_tests.rs"]
pub(crate) mod tests;
