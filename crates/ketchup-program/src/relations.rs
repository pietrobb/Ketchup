//! A compact map of how parts sit against each other: which faces touch and
//! over what area, how deep parts reach into each other and why that is
//! allowed, and the clearance between nearby parts. It lets a caller check a
//! model against its intent without a picture.

use crate::contact::{ContactFaces, contact};
use crate::exact::{ExactPair, ExactShapes};
use crate::frame::{self, Obb};
use crate::model::{Joint, Part, ProgramBooleanKind, ProgramModel};
use crate::near_pairs::near_pairs;
use crate::play::{self, Play, Solids};
use crate::validate::{self, COLLISION_UNVERIFIED, Issue, PURCHASED_ASSEMBLY_CONTACT};
use ketchup_geometry::linalg::dot;
use ketchup_model::tolerance::CONTACT_FIT_MM;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::num::NonZeroUsize;
use std::ops::ControlFlow;

/// Parts closer than this are listed with their clearance.
pub const GAP_LIMIT_MM: f64 = 20.0;

/// How far beyond [`GAP_LIMIT_MM`] the world bounds of two parts must lie
/// apart before their boxes go unmeasured; every pair nearer than that is
/// measured on its boxes, so rounding never drops a pair at the limit.
const BOUNDS_MARGIN_MM: f64 = 1.0;

type Bounds = ([f64; 3], [f64; 3]);

/// Whether the world bounds of two parts lie further apart than the gap
/// limit and its margin. Each box lies inside its world bounds, so the boxes
/// then lie further apart than the gap limit too.
fn bounds_beyond_gap_limit(a: &Bounds, b: &Bounds) -> bool {
    let distance = (0..3)
        .map(|i| (a.0[i] - b.1[i]).max(b.0[i] - a.1[i]).max(0.0).powi(2))
        .sum::<f64>()
        .sqrt();
    distance > GAP_LIMIT_MM + BOUNDS_MARGIN_MM
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationKind {
    /// Faces touch over a patch of positive area.
    Contact,
    /// The parts touch only along an edge or at a corner.
    Touch,
    /// The parts reach into each other.
    Overlap,
    /// A clearance of at most [`GAP_LIMIT_MM`], or any clearance of a joint.
    Gap,
}

/// Why an overlap exists.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlapStatus {
    /// One part had the other subtracted: a socket, mortise or through hole.
    Subtracted,
    /// A subtract/intersect tool removed the shared volume.
    Removed,
    /// The shared volume lies in a pocket or groove.
    Pocket,
    /// The shared volume lies inside a declared joint volume.
    Joint,
    /// A threaded fastener engages a hole tapped with its thread.
    Thread,
    /// The solids overlap: a collision error.
    Collision,
    /// Only the exact solids can decide.
    Unverified,
    /// The boxes overlap but the exact solids do not.
    BoxesOnly,
    /// Two parts of one bought assembly overlap where its file places them.
    PurchasedAssembly,
    /// The collision check stopped listing pairs before this one, so it is
    /// neither a collision nor cleared (review 2026-11-24 R1124og-PG-904).
    Unchecked,
    /// The two are alternatives of one part (`alternatives()`): only one is
    /// built, so the collision check leaves them out (R1125og-PG-1007).
    Alternatives,
}

/// A joint declared between the two parts, as far as it says how they hold.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct RelationJoint {
    pub name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fastener: Option<String>,
    /// How many places of fasteners it names; absent when it names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fasteners: Option<NonZeroUsize>,
    /// The largest gap it joins across; absent when the parts have to touch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_gap_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bearing: bool,
    /// The direction sliding hardware travels along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<[f64; 3]>,
}

impl RelationJoint {
    fn of(joint: &Joint) -> Self {
        Self {
            name: joint.name.clone(),
            kind: joint.kind.clone(),
            fastener: joint.fastener.clone(),
            fasteners: NonZeroUsize::new(joint.fasteners_mm.len()),
            max_gap_mm: (joint.max_gap_mm > 0.0).then_some(joint.max_gap_mm),
            bearing: joint.bearing,
            axis: joint.slide_axis,
        }
    }
}

/// The joints of every jointed pair by its part names in name order, each list
/// by name and kind: the order the program declares them in tells nothing.
fn joints_by_pair(model: &ProgramModel) -> HashMap<[&str; 2], Vec<RelationJoint>> {
    let mut pairs: HashMap<[&str; 2], Vec<RelationJoint>> = HashMap::new();
    for joint in &model.joints {
        let mut pair = [joint.parts[0].as_str(), joint.parts[1].as_str()];
        pair.sort_unstable();
        pairs
            .entry(pair)
            .or_default()
            .push(RelationJoint::of(joint));
    }
    for joints in pairs.values_mut() {
        joints.sort_by(|a, b| (&a.name, &a.kind).cmp(&(&b.name, &b.kind)));
    }
    pairs
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Relation {
    pub parts: [String; 2],
    pub kind: RelationKind,
    /// Contact: the touching face of each part, in that part's own frame.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub faces: Option<[String; 2]>,
    /// The area they touch over; of an intended overlap once the solids were
    /// measured, the walls and the floor of its recess together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area_mm2: Option<f64>,
    /// Overlap: the shortest move along `direction` that separates them; for
    /// a socket (`cut_in`), how far the other part reaches into it along its
    /// own axis, which `direction` then gives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<OverlapStatus>,
    /// Subtracted: the part that holds the socket.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut_in: Option<String>,
    /// Gap: the clearance; absent when the exact solids are apart by an
    /// unmeasured amount although their boxes touch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
    /// A part in a recess of the other: the room it has there along each of its
    /// axes with a wall on at least one side.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub play: Vec<Play>,
    /// Not all of that room is in `play`: a solid is not followed there, or a
    /// wall may lie further off than [`GAP_LIMIT_MM`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub play_unmeasured: bool,
    /// World unit vector from the first part towards the second.
    pub direction: [f64; 3],
    /// Every joint the program declares between the two, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints: Vec<RelationJoint>,
    /// Measured on boxes although a part is not exactly its box (profile
    /// body, trim or intersect); the exact solid may differ. A gap is then the
    /// least one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub approx: bool,
}

/// Three decimals, as the measured values of the issues: coarser ones hide
/// from [`crate::changes`] that an edit changed a fit (review run 1826).
fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

fn round_direction(direction: [f64; 3]) -> [f64; 3] {
    direction.map(round3)
}

pub(crate) fn polygon_area(points: &[[f64; 3]]) -> f64 {
    let Some(first) = points.first() else {
        return 0.0;
    };
    let mut sum = [0.0; 3];
    for pair in points[1..].windows(2) {
        let a: [f64; 3] = std::array::from_fn(|i| pair[0][i] - first[i]);
        let b: [f64; 3] = std::array::from_fn(|i| pair[1][i] - first[i]);
        sum = ketchup_geometry::linalg::add(sum, ketchup_geometry::linalg::cross(a, b));
    }
    (sum.iter().map(|value| value * value).sum::<f64>()).sqrt() / 2.0
}

fn approximate(part: &Part) -> bool {
    !validate::is_box(part)
        || part
            .booleans()
            .any(|boolean| boolean.kind == ProgramBooleanKind::Intersect)
}

/// Corners of the volume `a` and `b` share, measured on their boxes, cut
/// down by the intersect tools of either part and by each subtract tool
/// that acts on that volume like a half-space (a trim): it covers the volume
/// except beyond one of its faces. Other subtract tools are ignored.
fn shared_volume(a: &Part, b: &Part) -> Vec<[f64; 3]> {
    let booleans = || a.finished_booleans().chain(b.finished_booleans());
    let mut planes: Vec<([f64; 3], f64)> = [a.obb(), b.obb()]
        .iter()
        .flat_map(Obb::planes)
        .chain(
            booleans()
                .filter(|(boolean, _)| boolean.kind == ProgramBooleanKind::Intersect)
                .flat_map(|(_, finished)| finished.planes()),
        )
        .collect();
    let mut vertices = frame::polytope_vertices(&planes, CONTACT_FIT_MM);
    for (boolean, finished) in booleans() {
        let tool = &boolean.tool;
        if boolean.kind != ProgramBooleanKind::Subtract
            || tool.name == a.name
            || tool.name == b.name
            || !validate::is_box(tool)
            || tool.booleans().next().is_some()
            || vertices.is_empty()
        {
            continue;
        }
        let tool_planes = finished.planes();
        let outside = |plane: &([f64; 3], f64)| {
            vertices
                .iter()
                .any(|point| dot(plane.0, *point) > plane.1 + CONTACT_FIT_MM)
        };
        let mut sticking_out = tool_planes.iter().filter(|plane| outside(plane));
        if let (Some(&(normal, offset)), None) = (sticking_out.next(), sticking_out.next()) {
            planes.push((normal.map(|value| -value), -offset));
            vertices = frame::polytope_vertices(&planes, CONTACT_FIT_MM);
        }
    }
    vertices
}

/// How far `inserted` reaches into the shared volume: the extent of that
/// volume along the local axis of `inserted` it covers the smallest share
/// of, and that axis in world.
fn insertion(inserted: &Part, vertices: &[[f64; 3]]) -> (f64, [f64; 3]) {
    let obb = inserted.obb();
    (0..3)
        .map(|axis| {
            let direction = obb.axes[axis];
            let (low, high) = vertices
                .iter()
                .map(|point| dot(*point, direction))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), along| {
                    (low.min(along), high.max(along))
                });
            let extent = high - low;
            (
                extent / (2.0 * obb.half[axis]).max(CONTACT_FIT_MM),
                extent,
                direction,
            )
        })
        .min_by(|left, right| left.0.total_cmp(&right.0))
        .map_or((0.0, [0.0, 0.0, 1.0]), |(_, extent, direction)| {
            (extent, direction)
        })
}

fn overlap_status(model: &ProgramModel, a: &Part, b: &Part) -> (OverlapStatus, Option<String>) {
    if a.subtracts(b) {
        return (OverlapStatus::Subtracted, Some(a.name.clone()));
    }
    if b.subtracts(a) {
        return (OverlapStatus::Subtracted, Some(b.name.clone()));
    }
    // The pairs the collision check leaves out on purpose (R1125og-PG-1007).
    if model.are_alternatives(a, b) {
        return (OverlapStatus::Alternatives, None);
    }
    if !validate::booleans_leave_overlap(a, b)
        || !validate::booleans_leave_overlap(b, a)
        || validate::trims_separate(a, b)
    {
        return (OverlapStatus::Removed, None);
    }
    let Some(region) = validate::overlap(a, b) else {
        return (OverlapStatus::BoxesOnly, None);
    };
    if validate::seated_in_pocket(a, b) {
        return (OverlapStatus::Pocket, None);
    }
    let declared = model.joints.iter().any(|joint| {
        joint.parts.contains(&a.name)
            && joint.parts.contains(&b.name)
            && joint
                .volume_mm
                .is_some_and(|volume| validate::contains(volume, region))
    });
    if declared {
        return (OverlapStatus::Joint, None);
    }
    if validate::threaded_into(a, b, region) {
        return (OverlapStatus::Thread, None);
    }
    // Collision or unverified; `sync_with_issues` settles which.
    (OverlapStatus::Collision, None)
}

fn relate<'a>(
    model: &ProgramModel,
    exact: &ExactShapes,
    a: &'a Part,
    b: &'a Part,
    joints: &[RelationJoint],
    bounds: Option<[&Bounds; 2]>,
    faces: &mut ContactFaces<'a>,
) -> Option<Relation> {
    let (oa, ob) = (a.obb(), b.obb());
    let (direction, separation) = oa.separating_axis(&ob);
    // Apart boxes without a joint further than the gap limit are dropped
    // below before anything reads the pair's exact answer; bounds that far
    // apart settle that without measuring the boxes.
    if separation > CONTACT_FIT_MM
        && joints.is_empty()
        && bounds.is_some_and(|[ba, bb]| bounds_beyond_gap_limit(ba, bb))
    {
        return None;
    }
    let mut relation = Relation {
        parts: [a.name.clone(), b.name.clone()],
        kind: RelationKind::Gap,
        faces: None,
        area_mm2: None,
        depth_mm: None,
        status: None,
        cut_in: None,
        gap_mm: None,
        play: Vec::new(),
        play_unmeasured: false,
        direction: round_direction(direction),
        joints: joints.to_vec(),
        approx: approximate(a) || approximate(b),
    };
    if separation > CONTACT_FIT_MM {
        let gap = oa.distance(&ob);
        if gap > GAP_LIMIT_MM && joints.is_empty() {
            return None;
        }
        relation.gap_mm = Some(round3(gap));
        relation.approx = !validate::boxes_settle(a, b);
    } else if separation >= -CONTACT_FIT_MM {
        match faces.contact(a, b) {
            Some(patch) => {
                relation.kind = RelationKind::Contact;
                relation.faces = Some([patch.face_a.clone(), patch.face_b.clone()]);
                relation.area_mm2 = Some(polygon_area(&patch.points_mm).round());
                relation.direction = round_direction(patch.normal);
            }
            None => relation.kind = RelationKind::Touch,
        }
    } else {
        let (status, cut_in) = overlap_status(model, a, b);
        let vertices = shared_volume(a, b);
        relation.kind = RelationKind::Overlap;
        relation.status = Some(status);
        if vertices.is_empty() {
            relation.status = Some(OverlapStatus::Removed);
        } else if let Some(cut_in) = &cut_in {
            // A socket: report how far the other part reaches into it.
            let inserted = if *cut_in == a.name { b } else { a };
            let (depth, axis) = insertion(inserted, &vertices);
            let towards: [f64; 3] = std::array::from_fn(|i| ob.centre[i] - oa.centre[i]);
            let sign = if dot(axis, towards) < 0.0 { -1.0 } else { 1.0 };
            relation.depth_mm = Some(round3(depth));
            relation.direction = round_direction(axis.map(|value| value * sign));
        } else {
            relation.depth_mm = Some(round3(-separation));
        }
        relation.cut_in = cut_in;
    }
    match exact.decides(a, b) {
        Some(pair)
            if !pair.penetrating()
                && (!intended_overlap(&relation)
                    || pair.gap_mm().is_some_and(|gap| gap > CONTACT_FIT_MM)) =>
        {
            Some(exact_relation(a, b, relation, pair))
        }
        Some(pair) if intended_overlap(&relation) => {
            relation.area_mm2 = contact_area(pair);
            Some(relation)
        }
        _ => Some(relation),
    }
}

/// An overlap the program meant: a socket, a removed volume, a pocket or a
/// joint volume.
fn intended_overlap(relation: &Relation) -> bool {
    matches!(
        relation.status,
        Some(
            OverlapStatus::Subtracted
                | OverlapStatus::Removed
                | OverlapStatus::Pocket
                | OverlapStatus::Joint
        )
    )
}

/// Whether one of the parts lies in a recess of the other, where it may have
/// play. A socket cut by the part itself has none of its own. Solids that only
/// touch or stand apart though their boxes reach into each other sit in one an
/// outline or a cut left (review run 1906).
fn in_recess(relation: &Relation, a: &Part, b: &Part) -> bool {
    match relation.status {
        None => {
            !(crate::exact::box_is_solid(a) && crate::exact::box_is_solid(b))
                && a.obb().separation(&b.obb()) < -CONTACT_FIT_MM
        }
        Some(status) => matches!(
            status,
            OverlapStatus::Pocket
                | OverlapStatus::Removed
                | OverlapStatus::Joint
                | OverlapStatus::BoxesOnly
        ),
    }
}

/// The area the solids touch over, unless it is none or not known.
fn contact_area(pair: ExactPair) -> Option<f64> {
    (pair.contact_area_mm2 > CONTACT_FIT_MM * CONTACT_FIT_MM).then(|| pair.contact_area_mm2.round())
}

/// The relation of two solids that do not overlap, from the exact answer. One
/// that only says they are apart leaves the gap of their boxes standing.
fn exact_relation(a: &Part, b: &Part, mut relation: Relation, pair: ExactPair) -> Relation {
    let on_boxes = (relation.gap_mm, relation.approx);
    relation.approx = false;
    relation.faces = None;
    relation.area_mm2 = contact_area(pair);
    relation.depth_mm = None;
    relation.status = None;
    relation.cut_in = None;
    relation.gap_mm = None;
    if relation.area_mm2.is_some() {
        relation.kind = RelationKind::Contact;
        if let Some(patch) = contact(a, b) {
            relation.faces = Some([patch.face_a.clone(), patch.face_b.clone()]);
            relation.direction = round_direction(patch.normal);
        }
    } else if pair.touching() {
        relation.kind = RelationKind::Touch;
    } else {
        relation.kind = RelationKind::Gap;
        relation.gap_mm = pair.distance_mm.map(round3);
        if let (None, (Some(_), _)) = (relation.gap_mm, on_boxes) {
            (relation.gap_mm, relation.approx) = on_boxes;
        }
    }
    relation
}

/// Most pairs [`gaps_to_measure`] asks for: the largest example has some 330;
/// past them a relation keeps the gap of the boxes and says so.
const MAX_MEASURED_GAPS: usize = 1_000;

/// The pairs related by a gap that their boxes do not settle: only the exact
/// solids tell how far apart they are, and whether an edit changed it (review
/// run 1759). An intersect() can leave a gap inside boxes that meet.
pub(crate) fn gaps_to_measure(model: &ProgramModel) -> Vec<(&Part, &Part)> {
    let parts = &model.parts;
    let bounds: Vec<_> = parts.iter().map(Part::world_bounds).collect();
    let boxes: Vec<_> = parts.iter().map(Part::obb).collect();
    let boxed: Vec<bool> = parts.iter().map(crate::exact::box_is_solid).collect();
    let intersected: Vec<bool> = (parts.iter())
        .map(|part| (part.booleans()).any(|boolean| boolean.kind == ProgramBooleanKind::Intersect))
        .collect();
    let solids = (0..parts.len())
        .filter(|index| parts[*index].is_solid() && parts[*index].unread_import().is_none())
        .collect();
    let mut found = Vec::new();
    near_pairs(&bounds, solids, GAP_LIMIT_MM, |left, right| {
        if boxed[left] && boxed[right] {
            return ControlFlow::Continue(());
        }
        let apart = boxes[left].separation(&boxes[right]);
        let open = if apart > CONTACT_FIT_MM {
            apart <= GAP_LIMIT_MM && boxes[left].distance(&boxes[right]) <= GAP_LIMIT_MM
        } else {
            intersected[left] || intersected[right]
        };
        if open && !validate::boxes_settle(&parts[left], &parts[right]) {
            found.push((&parts[left], &parts[right]));
        }
        if found.len() == MAX_MEASURED_GAPS {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    found
}

/// Every pair of parts that touch, overlap or lie within [`GAP_LIMIT_MM`],
/// plus every jointed pair; in model order, the first part first.
#[must_use]
pub fn relations(model: &ProgramModel, issues: &[Issue]) -> Vec<Relation> {
    relations_with(model, issues, &ExactShapes::default())
}

/// [`relations`], taking the exact answer wherever the boxes of a pair
/// misstate its solids.
#[must_use]
pub fn relations_with(
    model: &ProgramModel,
    issues: &[Issue],
    exact: &ExactShapes,
) -> Vec<Relation> {
    relations_with_faces(model, issues, exact, &mut ContactFaces::default()).0
}

/// [`relations_with`] on the faces the checks already took of each part, with
/// the issue saying that relations were left out when more than
/// [`MAX_OVERLAPPING_PAIRS`] pairs overlap (review 2026-11-24 R1124og-PG-904:
/// they were dropped without a word).
pub(crate) fn relations_with_faces<'a>(
    model: &'a ProgramModel,
    issues: &[Issue],
    exact: &ExactShapes,
    faces: &mut ContactFaces<'a>,
) -> (Vec<Relation>, Option<Issue>) {
    let (relations, truncated) = relations_by_bounds(model, issues, exact, true, faces);
    let issue = truncated.then(|| Issue {
        measured: None,
        source_lines: Vec::new(),
        subject: None,
        severity: crate::Severity::Warning,
        kind: RELATIONS_TRUNCATED,
        parts: Vec::new(),
        message: format!(
            "more than {MAX_OVERLAPPING_PAIRS} pairs of parts overlap; relations list the first \
             {MAX_OVERLAPPING_PAIRS} and leave the rest out"
        ),
        where_mm: None,
        hint: "Parts placed in a loop that does not move them lie on top of each other: give \
               each its own place, then check again."
            .to_owned(),
    });
    (relations, issue)
}

/// The kind of the issue saying relations were left out past
/// [`MAX_OVERLAPPING_PAIRS`].
pub const RELATIONS_TRUNCATED: &str = "relations_truncated";

/// How many pairs whose bounds overlap [`relations_by_bounds`] relates, the
/// jointed besides: each costs the volume they share, and parts a loop placed
/// at one spot overlap each with every other (review 2026-11-22
/// R1122ac-PG-1102: 1 000 parts at the origin, 499 500 overlaps measured).
/// Far more than a model's sockets and pockets (the large example project
/// has some 3 000 overlaps of turned members seated on others; a cap of 2 000
/// cut its relations short and changed which it listed); past them the model's
/// collisions are its news ([`crate::validate`] lists the first of them).
const MAX_OVERLAPPING_PAIRS: usize = 20_000;

/// Whether bounds `a` and `b` overlap by more than the contact fit every way.
fn boxes_overlap(a: &Bounds, b: &Bounds) -> bool {
    (0..3).all(|axis| a.1[axis].min(b.1[axis]) - a.0[axis].max(b.0[axis]) > CONTACT_FIT_MM)
}

/// [`relations_with`]; without `skip_by_bounds` every candidate pair apart
/// is measured on its boxes, as a reference for tests.
fn relations_by_bounds<'a>(
    model: &'a ProgramModel,
    issues: &[Issue],
    exact: &ExactShapes,
    skip_by_bounds: bool,
    faces: &mut ContactFaces<'a>,
) -> (Vec<Relation>, bool) {
    let parts = &model.parts;
    let bounds: Vec<_> = parts.iter().map(Part::world_bounds).collect();
    let joints = joints_by_pair(model);
    let joints_of = |a: &'a Part, b: &'a Part| {
        let mut pair = [a.name.as_str(), b.name.as_str()];
        pair.sort_unstable();
        joints.get(&pair).map_or(&[][..], Vec::as_slice)
    };
    let mut pairs = Vec::new();
    let (mut overlapping, mut truncated) = (0_usize, false);
    // Bounds further apart than the limit and its margin on one axis are
    // further apart than the limit, and so are the boxes inside them.
    let reach = GAP_LIMIT_MM + BOUNDS_MARGIN_MM;
    near_pairs(&bounds, (0..parts.len()).collect(), reach, |left, right| {
        if boxes_overlap(&bounds[left], &bounds[right]) {
            if overlapping == MAX_OVERLAPPING_PAIRS {
                truncated = true;
                return ControlFlow::Continue(());
            }
            overlapping += 1;
        }
        pairs.push((left.min(right), left.max(right)));
        ControlFlow::Continue(())
    });
    for joint in &model.joints {
        let index = |name: &str| parts.iter().position(|part| part.name == name);
        if let (Some(a), Some(b)) = (index(&joint.parts[0]), index(&joint.parts[1])) {
            pairs.push((a.min(b), a.max(b)));
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    // A part read from a file not read yet is a point: how it relates to
    // another is not known ([`crate::validate::IMPORT_UNREAD`] says so).
    let unread = |index: usize| parts[index].unread_import().is_some();
    let finished = play::finished(parts);
    let solids = Solids::new(&finished);
    let mut relations: Vec<Relation> = pairs
        .into_iter()
        .filter(|(a, b)| a != b && !unread(*a) && !unread(*b))
        .filter_map(|(a, b)| {
            let pair_bounds = skip_by_bounds.then(|| [&bounds[a], &bounds[b]]);
            let (first, second) = (&parts[a], &parts[b]);
            let joints = joints_of(first, second);
            let mut relation = relate(model, exact, first, second, joints, pair_bounds, faces)?;
            if in_recess(&relation, first, second) {
                let room = solids.room(a, b);
                (relation.play, relation.play_unmeasured) = (room.play, room.unmeasured);
            }
            Some(relation)
        })
        .collect();
    sync_with_issues(&mut relations, issues);
    (relations, truncated)
}

/// Settles collision/unverified/boxes-only overlaps from the current issues,
/// e.g. after the exact solids decided an unverified pair.
pub fn sync_with_issues(relations: &mut [Relation], issues: &[Issue]) {
    const COLLISION: &str = "collision";
    fn pair<'a>(kind: &'a str, a: &'a str, b: &'a str) -> (&'a str, &'a str, &'a str) {
        (kind, a.min(b), a.max(b))
    }
    let flagged: HashSet<(&str, &str, &str)> = issues
        .iter()
        .filter(|issue| issue.parts.len() == 2)
        .map(|issue| pair(issue.kind, &issue.parts[0], &issue.parts[1]))
        .collect();
    let issue_for = |parts: &[String; 2], kind| flagged.contains(&pair(kind, &parts[0], &parts[1]));
    // An issue of these kinds naming no parts says the check stopped listing
    // them: a pair it does not name may be one it never listed.
    let capped = issues.iter().any(|issue| {
        issue.parts.is_empty() && [COLLISION, COLLISION_UNVERIFIED].contains(&issue.kind)
    });
    for relation in relations {
        let unsettled = match relation.status {
            Some(
                OverlapStatus::Collision | OverlapStatus::Unverified | OverlapStatus::Unchecked,
            ) => true,
            Some(OverlapStatus::BoxesOnly | OverlapStatus::PurchasedAssembly) => false,
            _ => continue,
        };
        relation.status = Some(if issue_for(&relation.parts, COLLISION) {
            OverlapStatus::Collision
        } else if issue_for(&relation.parts, COLLISION_UNVERIFIED) {
            OverlapStatus::Unverified
        } else if issue_for(&relation.parts, PURCHASED_ASSEMBLY_CONTACT) {
            OverlapStatus::PurchasedAssembly
        } else if unsettled && capped {
            OverlapStatus::Unchecked
        } else {
            OverlapStatus::BoxesOnly
        });
    }
}

#[cfg(test)]
#[path = "relations_tests.rs"]
mod tests;
