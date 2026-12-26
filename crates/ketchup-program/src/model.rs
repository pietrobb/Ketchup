//! Plain data produced by evaluating a rule program.
//!
//! Every part has a rigid frame: its local origin `at_mm` in world millimetres
//! and a rotation (identity for axis-aligned parts). A panel occupies
//! `0..size_mm` in its own frame. Holes and pockets are operations machined
//! into a named face (see `crate::faces`), kept where the part is when the
//! program writes them.

use crate::frame::{self, Mat3, Obb};
use crate::joint_kind::normalized;
pub use crate::joint_kind::{JointFastening, UNFASTENED_JOINT_KINDS};
use ketchup_geometry::linalg::{CubicBezier, dot};
use ketchup_model::tolerance::ROUNDING;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The part attribute naming the local axis ("x", "y" or "z") a bar's length
/// runs along (library `member()`).
pub const LENGTH_AXIS: &str = "length_axis";
/// The part attribute naming the local axis of a sheet's thickness, or of a
/// bar's section side that is a layer's thickness (library `buildup()`).
pub const THICKNESS_AXIS: &str = "thickness_axis";
/// The part attribute naming the local axis ("x", "y" or "z") a direction of
/// its material runs along, which the cut list keeps square to the blank. The
/// library sets it beside its own attribute for the workshop; namespaced, it
/// is no column of the cut list.
pub const MATERIAL_AXIS: &str = "material:axis";

/// A part as a bar in its own frame ([`Part::bar_frame`]): its centre, the
/// unit directions of its length and of its section's two sides, and their sizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarFrame {
    pub centre: [f64; 3],
    pub axes: [[f64; 3]; 3],
    pub sizes: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Param {
    pub name: String,
    pub value: f64,
    pub default: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub doc: String,
    /// Declared with `unit=""`: a count, a factor or an angle, which the
    /// window reads without a length unit; else millimetres (review
    /// 2026-10-24 WB-27).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
    /// Declared with `whole=True`: a count or a switch, which takes whole numbers only
    /// (review 2026-10-26 WB-42).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
    /// The override given outside the range, which the program did not use:
    /// `value` is the default (review 2026-11-06 P3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused_override: Option<f64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramFeatureKind {
    Transform,
    Workplane,
    Sketch,
    Pad,
    Cut,
    Revolve,
    Sweep,
    Loft,
    Fillet,
    Chamfer,
    FaceOffset,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramParameterValueType {
    Length,
    Angle,
    Scalar,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramFeatureParameter {
    pub path: String,
    pub value_type: ProgramParameterValueType,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramFeature {
    /// Stable identity inside one part. Reordering program statements does not change it.
    pub name: String,
    pub kind: ProgramFeatureKind,
    pub parameters: Vec<ProgramFeatureParameter>,
}

/// A cylindrical hole drilled into a face along its inward normal at face
/// coordinates `at_mm` (u, v on a plane; angle in degrees, v on a cylinder).
/// `entry_mm` and `inward` are in the part's frame as the operations written
/// before the hole left it; the operations after it carry it on.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Hole {
    pub id: String,
    pub face: String,
    pub at_mm: [f64; 2],
    pub entry_mm: [f64; 3],
    pub inward: [f64; 3],
    pub diameter_mm: f64,
    pub depth_mm: f64,
    /// Explicit drilling intent; depth alone never turns a blind bore into a through bore.
    pub through: bool,
    /// The ISO metric thread tapped into the hole, at most as deep as the hole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<ketchup_model::document::HoleThread>,
}

/// A rectangular pocket milled into a flat face (grooves, rabbets, notches):
/// `rect_mm` = (u_min, v_min, u_max, v_max) in face coordinates, which may run
/// off the face edges. `corner_mm` (the rectangle's (u_min, v_min) corner),
/// `u`, `v` and `inward` are in the part's frame as the operations written
/// before the pocket left it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Pocket {
    pub id: String,
    pub face: String,
    pub rect_mm: [f64; 4],
    pub corner_mm: [f64; 3],
    pub u: [f64; 3],
    pub v: [f64; 3],
    pub inward: [f64; 3],
    pub depth_mm: f64,
}

impl Pocket {
    /// Width and height of the rectangle along `u` and `v`.
    #[must_use]
    pub fn extent_mm(&self) -> [f64; 2] {
        [
            self.rect_mm[2] - self.rect_mm[0],
            self.rect_mm[3] - self.rect_mm[1],
        ]
    }

    /// The eight corners of the removed block, in the body's frame.
    #[must_use]
    pub fn corners(&self) -> [[f64; 3]; 8] {
        let [du, dv] = self.extent_mm();
        std::array::from_fn(|index| {
            let along = |axis: [f64; 3], bit: usize, length: f64| {
                if index >> bit & 1 == 1 {
                    axis.map(|value| value * length)
                } else {
                    [0.0; 3]
                }
            };
            let (a, b, c) = (
                along(self.u, 0, du),
                along(self.v, 1, dv),
                along(self.inward, 2, self.depth_mm),
            );
            std::array::from_fn(|i| self.corner_mm[i] + a[i] + b[i] + c[i])
        })
    }

    /// Bounds of the removed block in the body's frame as (min, max); the
    /// block itself on a box's faces, which lie along its axes.
    #[must_use]
    pub fn local_box(&self) -> ([f64; 3], [f64; 3]) {
        self.corners().iter().fold(
            ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
            |(min, max), point| {
                (
                    std::array::from_fn(|i| min[i].min(point[i])),
                    std::array::from_fn(|i| max[i].max(point[i])),
                )
            },
        )
    }
}

/// One named edge of a closed profile: a straight line, a circular arc
/// around `arc.center_mm` from `start_mm` to `end_mm`, or a cubic Bezier
/// curve with the two inner control points `bezier`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramProfileSegment {
    pub name: String,
    pub start_mm: [f64; 2],
    pub end_mm: [f64; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arc: Option<ProgramArc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bezier: Option<[[f64; 2]; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramArc {
    pub center_mm: [f64; 2],
    pub clockwise: bool,
}

/// The label of the one face a full circle of two half arcs has.
pub(crate) const FULL_CIRCLE: &str = "face";

/// The exact kernel's label of profile segment `index`. A full circle drawn
/// as two half arcs becomes one cylindrical face, `face`, so both halves
/// name it.
pub(crate) fn segment_label(segments: &[ProgramProfileSegment], index: usize) -> String {
    if let [first, second] = segments
        && let (Some(a), Some(b)) = (first.arc, second.arc)
        && a == b
        && first.start_mm == second.end_mm
        && first.end_mm == second.start_mm
    {
        let start = [
            first.start_mm[0] - a.center_mm[0],
            first.start_mm[1] - a.center_mm[1],
        ];
        let end = [
            first.end_mm[0] - a.center_mm[0],
            first.end_mm[1] - a.center_mm[1],
        ];
        let radius = start[0].hypot(start[1]);
        if (start[0] + end[0]).hypot(start[1] + end[1]) <= ROUNDING * radius.max(1.0) {
            return FULL_CIRCLE.to_owned();
        }
    }
    format!("segment_{}", index + 1)
}

impl ProgramProfileSegment {
    #[must_use]
    pub fn line(name: impl Into<String>, start_mm: [f64; 2], end_mm: [f64; 2]) -> Self {
        Self {
            name: name.into(),
            start_mm,
            end_mm,
            arc: None,
            bezier: None,
        }
    }

    #[must_use]
    pub fn is_line(&self) -> bool {
        self.arc.is_none() && self.bezier.is_none()
    }

    /// Twice the signed area of a closed loop of segments: positive when it runs
    /// counter-clockwise. Arcs add the circular segment beyond their chord and
    /// Bezier curves their flattened bulge, so a loop whose chords enclose
    /// nothing (a half disc, a circle of two arcs) still has its true turn.
    #[must_use]
    pub fn doubled_signed_area(segments: &[Self]) -> f64 {
        const BEZIER_STEPS: u32 = 32;
        let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - b[0] * a[1];
        segments
            .iter()
            .map(|s| {
                if s.bezier.is_some() {
                    let points: Vec<[f64; 2]> = (0..=BEZIER_STEPS)
                        .map(|i| s.bezier_point(f64::from(i) / f64::from(BEZIER_STEPS)))
                        .collect();
                    return points.windows(2).map(|w| cross(w[0], w[1])).sum();
                }
                let chord = cross(s.start_mm, s.end_mm);
                let Some(arc) = s.arc else {
                    return chord;
                };
                let c = arc.center_mm;
                let radius = (s.start_mm[0] - c[0]).hypot(s.start_mm[1] - c[1]);
                let angle = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
                let ccw = (angle(s.end_mm) - angle(s.start_mm)).rem_euclid(std::f64::consts::TAU);
                let sweep = match (arc.clockwise, ccw <= ROUNDING) {
                    (false, true) => std::f64::consts::TAU,
                    (true, true) => -std::f64::consts::TAU,
                    (false, false) => ccw,
                    (true, false) => ccw - std::f64::consts::TAU,
                };
                chord + radius * radius * (sweep - sweep.sin())
            })
            .sum()
    }

    /// The point at `t` in 0..=1 of a Bezier segment (or of the chord).
    #[must_use]
    pub fn bezier_point(&self, t: f64) -> [f64; 2] {
        let [c1, c2] = self.bezier.unwrap_or([self.start_mm, self.end_mm]);
        CubicBezier::new([self.start_mm, c1, c2, self.end_mm]).eval(t)
    }

    /// The point at `t` in 0..=1 along the segment: on its line, arc or curve.
    #[must_use]
    pub fn point_at(&self, t: f64) -> [f64; 2] {
        if self.bezier.is_some() {
            return self.bezier_point(t);
        }
        let Some(arc) = self.arc else {
            return std::array::from_fn(|i| {
                self.start_mm[i] + t * (self.end_mm[i] - self.start_mm[i])
            });
        };
        let c = arc.center_mm;
        let radius = (self.start_mm[0] - c[0]).hypot(self.start_mm[1] - c[1]);
        let angle = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
        let ccw = (angle(self.end_mm) - angle(self.start_mm)).rem_euclid(std::f64::consts::TAU);
        let sweep = match (arc.clockwise, ccw <= ROUNDING) {
            (false, true) => std::f64::consts::TAU,
            (true, true) => -std::f64::consts::TAU,
            (false, false) => ccw,
            (true, false) => ccw - std::f64::consts::TAU,
        };
        let at = angle(self.start_mm) + t * sweep;
        [c[0] + radius * at.cos(), c[1] + radius * at.sin()]
    }

    /// The largest `direction · p` over the segment's points.
    #[must_use]
    pub fn support(&self, direction: [f64; 2]) -> f64 {
        let dot = |p: [f64; 2]| ketchup_geometry::linalg::dot2(p, direction);
        let ends = dot(self.start_mm).max(dot(self.end_mm));
        if let Some([c1, c2]) = self.bezier {
            // d/dt of the cubic's projection is a t^2 + b t + c; its roots
            // in (0, 1) are the only other candidates.
            let (p0, p1, p2, p3) = (dot(self.start_mm), dot(c1), dot(c2), dot(self.end_mm));
            let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
            let b = 2.0 * (p0 - 2.0 * p1 + p2);
            let c = p1 - p0;
            let mut roots = Vec::new();
            if a.abs() <= ROUNDING {
                if b.abs() > ROUNDING {
                    roots.push(-c / b);
                }
            } else {
                let discriminant = b * b - 4.0 * a * c;
                if discriminant >= 0.0 {
                    let root = discriminant.sqrt();
                    roots.extend([(-b + root) / (2.0 * a), (-b - root) / (2.0 * a)]);
                }
            }
            return roots
                .into_iter()
                .filter(|t| (0.0..=1.0).contains(t))
                .map(|t| dot(self.bezier_point(t)))
                .fold(ends, f64::max);
        }
        let Some(arc) = self.arc else {
            return ends;
        };
        let length = direction[0].hypot(direction[1]);
        if length <= f64::EPSILON {
            return ends;
        }
        let c = arc.center_mm;
        let radius = (self.start_mm[0] - c[0]).hypot(self.start_mm[1] - c[1]);
        let angle = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
        let turn = |from: f64, to: f64| (to - from).rem_euclid(std::f64::consts::TAU);
        let (start, end, target) = (
            angle(self.start_mm),
            angle(self.end_mm),
            direction[1].atan2(direction[0]),
        );
        // Counter-clockwise sweep from `from` to `to` covering the arc.
        let (from, to) = if arc.clockwise {
            (end, start)
        } else {
            (start, end)
        };
        let sweep = match turn(from, to) {
            0.0 => std::f64::consts::TAU,
            sweep => sweep,
        };
        if turn(from, target) <= sweep {
            ends.max(dot(c) + radius * length)
        } else {
            ends
        }
    }
}

/// `(min, max)` of a closed profile in its plane.
#[must_use]
pub fn profile_bounds(segments: &[ProgramProfileSegment]) -> ([f64; 2], [f64; 2]) {
    let reach = |direction: [f64; 2]| {
        segments
            .iter()
            .map(|segment| segment.support(direction))
            .fold(f64::NEG_INFINITY, f64::max)
    };
    (
        [-reach([-1.0, 0.0]), -reach([0.0, -1.0])],
        [reach([1.0, 0.0]), reach([0.0, 1.0])],
    )
}

/// The smallest rectangle around a closed profile: the unit direction of one
/// of its sides and the profile's widths along and across it. One side of
/// the smallest rectangle lies along an edge of the profile's convex hull
/// (curves are sampled to find the hull, the widths are exact); the
/// profile's own axes win a tie.
#[must_use]
pub fn smallest_enclosing_rectangle(segments: &[ProgramProfileSegment]) -> ([f64; 2], [f64; 2]) {
    const STEPS: u32 = 16;
    let reach = |direction: [f64; 2]| {
        segments
            .iter()
            .map(|segment| segment.support(direction))
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let width = |d: [f64; 2]| reach(d) + reach([-d[0], -d[1]]);
    let mut points = Vec::new();
    for segment in segments {
        let steps = if segment.is_line() { 1 } else { STEPS };
        points.extend((0..steps).map(|i| segment.point_at(f64::from(i) / f64::from(steps))));
    }
    let mut best = ([1.0, 0.0], [width([1.0, 0.0]), width([0.0, 1.0])]);
    let hull = convex_hull(points);
    for (index, a) in hull.iter().enumerate() {
        let b = hull[(index + 1) % hull.len()];
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length <= ROUNDING {
            continue;
        }
        let along = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        let widths = [width(along), width([-along[1], along[0]])];
        let [w, h] = best.1;
        if widths[0] * widths[1] < w * h - ROUNDING * (w + h) {
            best = (along, widths);
        }
    }
    best
}

/// The convex hull of `points`, counter-clockwise (Andrew's monotone chain).
pub(crate) fn convex_hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let turn = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut hull: Vec<[f64; 2]> = Vec::with_capacity(2 * points.len());
    for pass in [points.clone(), points.into_iter().rev().collect()] {
        let start = hull.len();
        for point in pass {
            while hull.len() >= start + 2
                && turn(hull[hull.len() - 2], hull[hull.len() - 1], point) <= 0.0
            {
                hull.pop();
            }
            hull.push(point);
        }
        hull.pop();
    }
    hull
}

/// Ends of the straight side `index` of a closed profile after it moves by
/// `shift` along its right normal (outward for a counter-clockwise loop),
/// where its straight neighbours, extended, meet the moved line. `None` next
/// to an arc or a parallel neighbour.
fn moved_side(
    segments: &[ProgramProfileSegment],
    index: usize,
    shift: f64,
) -> Option<[[f64; 2]; 2]> {
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let minus = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let count = segments.len();
    let side = &segments[index];
    let direction = minus(side.end_mm, side.start_mm);
    let length = direction[0].hypot(direction[1]);
    if !side.is_line() || length <= f64::EPSILON {
        return None;
    }
    let normal = [direction[1] / length, -direction[0] / length];
    let moved_start = [
        side.start_mm[0] + normal[0] * shift,
        side.start_mm[1] + normal[1] * shift,
    ];
    // The neighbour's line through `vertex` meets the moved line where
    // `vertex + along * t` lies on it.
    let meet = |neighbour: &ProgramProfileSegment, vertex: [f64; 2]| {
        let along = minus(neighbour.end_mm, neighbour.start_mm);
        let denominator = cross(along, direction);
        if !neighbour.is_line() || denominator.abs() <= ROUNDING * length * along[0].hypot(along[1])
        {
            return None;
        }
        let t = cross(minus(moved_start, vertex), direction) / denominator;
        Some([vertex[0] + along[0] * t, vertex[1] + along[1] * t])
    };
    Some([
        meet(&segments[(index + count - 1) % count], side.start_mm)?,
        meet(&segments[(index + 1) % count], side.end_mm)?,
    ])
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramEdgeFinishKind {
    Fillet,
    Chamfer,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramEdgeFillet {
    pub name: String,
    pub kind: ProgramEdgeFinishKind,
    pub edges: Vec<[String; 2]>,
    pub radius_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramCut {
    pub name: String,
    pub segments: Vec<ProgramProfileSegment>,
    /// Blind depth down from the top; `None` cuts through the whole part.
    pub depth_mm: Option<f64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramBooleanKind {
    /// Removes the tool's volume from the part.
    Subtract,
    /// Keeps only the volume the part shares with the tool.
    Intersect,
    /// Adds the tool's volume to the part, making one solid.
    Union,
}

/// A boolean between a part and another body (a tool or a real part). The
/// tool is recorded as it was when the operation was declared: its body shape
/// and its own booleans; its holes, pockets, cuts and finishes are not part of
/// the removed or kept volume.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramBoolean {
    pub name: String,
    pub kind: ProgramBooleanKind,
    pub tool: Part,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramFaceOffset {
    pub name: String,
    pub face: String,
    pub distance_mm: f64,
}

/// The solid reflected in its own frame across the plane where coordinate
/// `axis` equals `center_mm`. Every face keeps the name of the face it mirrors.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramMirror {
    pub name: String,
    pub axis: usize,
    pub center_mm: f64,
}

impl ProgramMirror {
    /// Row-major 4 x 4 matrix of the reflection in the part's frame.
    #[must_use]
    pub fn matrix(&self) -> [f64; 16] {
        let mut matrix = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ];
        matrix[self.axis * 5] = -1.0;
        matrix[self.axis * 4 + 3] = 2.0 * self.center_mm;
        matrix
    }
}

/// The solid hollowed to walls `thickness_mm` thick, measured inwards; the
/// `open` faces are removed so the hollow opens there (none: a closed void).
/// The inner walls are "<name>.<face they follow>".
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramShell {
    pub name: String,
    pub thickness_mm: f64,
    pub open: Vec<String>,
}

/// One shaping step on a part's solid. A part applies its operations in the
/// order the program wrote them, each to the result of the one before.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum ProgramOperation {
    Cut(ProgramCut),
    Finish(ProgramEdgeFillet),
    FaceOffset(ProgramFaceOffset),
    Boolean(Box<ProgramBoolean>),
    Mirror(ProgramMirror),
    Shell(ProgramShell),
    /// Drilled where the part is when the program writes it.
    Hole(Hole),
    /// Milled where the part is when the program writes it.
    Pocket(Pocket),
}

impl ProgramOperation {
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Hole(hole) => &hole.id,
            Self::Pocket(pocket) => &pocket.id,
            Self::Cut(cut) => &cut.name,
            Self::Finish(finish) => &finish.name,
            Self::FaceOffset(offset) => &offset.name,
            Self::Boolean(boolean) => &boolean.name,
            Self::Mirror(mirror) => &mirror.name,
            Self::Shell(shell) => &shell.name,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProgramPartBody {
    /// A connected planar wire, without thickness or a solid body.
    Profile {
        segments: Vec<ProgramProfileSegment>,
        closed: bool,
    },
    /// The closed profile padded along local +z by `distance_mm`; `caps`
    /// name the faces at z = 0 and z = distance.
    Extrusion {
        segments: Vec<ProgramProfileSegment>,
        distance_mm: f64,
        caps: [String; 2],
    },
    Revolve {
        segments: Vec<ProgramProfileSegment>,
        axis_start_mm: [f64; 2],
        axis_end_mm: [f64; 2],
        angle_degrees: f64,
    },
    /// The closed profile carried along a tangent-continuous path; see
    /// `crate::path` for the section frame.
    Sweep {
        segments: Vec<ProgramProfileSegment>,
        path: Vec<ProgramPathSegment>,
        /// A fixed unit direction the profile's v keeps; see `crate::path`.
        up: Option<[f64; 3]>,
    },
    /// A solid through closed profiles lying in local XY planes at strictly
    /// increasing heights.
    Loft { sections: Vec<ProgramLoftSection> },
    /// The body a STEP file holds, read by the host (`crate::imported`).
    Imported(Box<crate::imported::ProgramImport>),
}

impl ProgramPartBody {
    /// A profile extruded from its "start" cap to its "end" cap.
    #[must_use]
    pub fn extrusion(segments: Vec<ProgramProfileSegment>, distance_mm: f64) -> Self {
        Self::Extrusion {
            segments,
            distance_mm,
            caps: ["start".to_owned(), "end".to_owned()],
        }
    }

    /// The cuboid `0..size_mm`: the rectangle y-, x+, y+, x- extruded from
    /// cap z- to cap z+, so every face is named by its outward axis.
    #[must_use]
    pub fn cuboid(size_mm: [f64; 3]) -> Self {
        let [x, y, z] = size_mm;
        Self::Extrusion {
            segments: vec![
                ProgramProfileSegment::line("y-", [0.0, 0.0], [x, 0.0]),
                ProgramProfileSegment::line("x+", [x, 0.0], [x, y]),
                ProgramProfileSegment::line("y+", [x, y], [0.0, y]),
                ProgramProfileSegment::line("x-", [0.0, y], [0.0, 0.0]),
            ],
            distance_mm: z,
            caps: ["z-".to_owned(), "z+".to_owned()],
        }
    }

    /// The size of the cuboid this body is: the rectangle of `cuboid(size)`,
    /// corner for corner, extruded by its distance (under any face names).
    #[must_use]
    pub fn cuboid_size(&self) -> Option<[f64; 3]> {
        let Self::Extrusion {
            segments,
            distance_mm,
            ..
        } = self
        else {
            return None;
        };
        let size = [
            segments.first()?.end_mm[0],
            segments.get(2)?.start_mm[1],
            *distance_mm,
        ];
        let Self::Extrusion { segments: own, .. } = Self::cuboid(size) else {
            unreachable!("a cuboid is an extrusion")
        };
        (segments.len() == own.len()
            && segments.iter().zip(&own).all(|(segment, corner)| {
                segment.is_line()
                    && segment.start_mm == corner.start_mm
                    && segment.end_mm == corner.end_mm
            }))
        .then_some(size)
    }
}

/// A circular path arc, counter-clockwise about `normal` seen from its tip.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramPathArc {
    pub center_mm: [f64; 3],
    pub normal: [f64; 3],
}

/// One piece of a sweep path in the part's frame: a line, an arc, or a
/// cubic Bezier curve with the two inner control points `bezier`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramPathSegment {
    pub start_mm: [f64; 3],
    pub end_mm: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arc: Option<ProgramPathArc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bezier: Option<[[f64; 3]; 2]>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramLoftSection {
    pub segments: Vec<ProgramProfileSegment>,
    pub elevation_mm: f64,
}

/// The finish a `fillet(a,b)` or `chamfer(a,b)` face name comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishKind {
    Fillet,
    Chamfer,
}

impl FinishKind {
    /// The name prefix up to the opening parenthesis.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Fillet => "fillet(",
            Self::Chamfer => "chamfer(",
        }
    }
}

/// Why a program face name names no face of a part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FaceNameError {
    /// `<face>#<n>` without a number after `#`.
    SplitSuffix { name: String },
    /// A finish face name without its closing parenthesis.
    FinishForm { name: String, kind: FinishKind },
    UnknownCutFace {
        name: String,
        cut: String,
        faces: Vec<String>,
    },
    /// The tool face of a boolean does not exist.
    ToolFace {
        name: String,
        operation: String,
        cause: Box<FaceNameError>,
    },
    /// The face a shell's inner wall follows does not exist.
    InnerWall {
        name: String,
        cause: Box<FaceNameError>,
    },
    /// `<operation>.<face>` names an operation that leaves no faces of its own.
    NotAFaceOperation {
        name: String,
        operation: String,
        part: String,
    },
    /// The part is swept: its own faces have no names.
    Unnamed { part: String },
    Unknown {
        name: String,
        part: String,
        faces: Vec<String>,
    },
    /// The part has no flat or cylindrical named face to take a frame of.
    NoFramedFaces { part: String },
    /// The face exists but is neither flat nor cylindrical.
    NotFramed {
        name: String,
        part: String,
        faces: Vec<String>,
    },
}

impl std::fmt::Display for FaceNameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SplitSuffix { name } => write!(
                f,
                "face {name:?}: a split face is <face>#<number>, e.g. \"z+#2\""
            ),
            Self::FinishForm { name, kind } => {
                write!(f, "face {name:?}: a finish face is {}a,b)", kind.prefix())
            }
            Self::UnknownCutFace { name, cut, faces } => write!(
                f,
                "face {name:?}: cut {cut:?} has faces start, end, {}",
                faces.join(", ")
            ),
            Self::ToolFace {
                name,
                operation,
                cause,
            } => write!(f, "face {name:?}: tool of {operation:?}: {cause}"),
            Self::InnerWall { name, cause } => write!(f, "inner wall {name:?}: {cause}"),
            Self::NotAFaceOperation {
                name,
                operation,
                part,
            } => write!(
                f,
                "face {name:?}: {operation:?} is not a cut, boolean or shell on {part:?}; faces an operation leaves are <operation name>.<tool face>"
            ),
            Self::Unnamed { part } => write!(
                f,
                "{part:?} is swept and its faces have no names; faces left by subtract()/intersect() are <operation name>.<tool face>"
            ),
            Self::Unknown { name, part, faces } => write!(
                f,
                "face {name:?} does not exist on {part:?}; faces are: {}",
                faces.join(", ")
            ),
            Self::NoFramedFaces { part } => write!(
                f,
                "{part:?} has no flat or cylindrical faces with names (swept and lofted bodies have none, nor does a body read from a STEP file, which takes no operations)"
            ),
            Self::NotFramed { name, part, faces } => write!(
                f,
                "face {name:?} is not a flat or cylindrical face on {part:?}; its faces are: {}",
                faces.join(", ")
            ),
        }
    }
}

impl std::error::Error for FaceNameError {}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Part {
    /// Stable identity: the path given in the program, e.g. `korpus/bok_lavy`.
    pub name: String,
    pub size_mm: [f64; 3],
    pub grounded: bool,
    /// World position of the local origin.
    pub at_mm: [f64; 3],
    /// Row-major local frame; columns are world axes. Profiles may use an affine frame.
    #[serde(
        default = "frame::identity",
        skip_serializing_if = "frame::is_exact_identity"
    )]
    pub rotation: Mat3,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// Free named attributes the program attaches for its own use, e.g. a
    /// library's direction of a material's texture.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, String>,
    /// Names of the document tags (layers) the part belongs to.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub tags: BTreeSet<String>,
    pub body: ProgramPartBody,
    /// Cuts, finishes, moved faces, booleans, holes and pockets in program order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<ProgramOperation>,
    /// Stable, operation-class-level source tree used by incremental reconciliation.
    pub features: Vec<ProgramFeature>,
}

impl Part {
    #[must_use]
    pub fn is_solid(&self) -> bool {
        !matches!(self.body, ProgramPartBody::Profile { .. })
    }
    /// The designation a bought part is ordered by (attribute `designation`,
    /// e.g. a library fastener's "ISO 4017 M8x40"): it belongs to the hardware
    /// list, not to the cut list of made parts, unless it is a bar.
    #[must_use]
    pub fn designation(&self) -> Option<&str> {
        self.attributes.get("designation").map(String::as_str)
    }

    /// The one bought item a designated part is a piece of (attribute
    /// `bought_item`, e.g. a library window's frame and pane): pieces of the
    /// same item and designation are counted once in the hardware list.
    #[must_use]
    pub fn bought_item(&self) -> Option<&str> {
        self.attributes.get("bought_item").map(String::as_str)
    }

    /// The length a bar is cut to (attribute `cut_length_mm`, the developed
    /// length of a bent one, e.g. a library `rebar()`): it is ordered as
    /// pieces of that length and shape, in the bar schedule, neither bought
    /// as hardware nor in the cut list.
    #[must_use]
    pub fn cut_length_mm(&self) -> Option<f64> {
        self.attributes.get("cut_length_mm")?.parse().ok()
    }

    /// A part made in the workshop of the cut list: neither bought by its
    /// designation, cut from bar stock nor read from a file.
    #[must_use]
    pub fn made(&self) -> bool {
        self.is_solid()
            && self.designation().is_none()
            && self.cut_length_mm().is_none()
            && self.imported().is_none()
    }

    pub fn holes(&self) -> impl Iterator<Item = &Hole> {
        self.operations
            .iter()
            .filter_map(|operation| match operation {
                ProgramOperation::Hole(hole) => Some(hole),
                _ => None,
            })
    }

    pub fn pockets(&self) -> impl Iterator<Item = &Pocket> {
        self.operations
            .iter()
            .filter_map(|operation| match operation {
                ProgramOperation::Pocket(pocket) => Some(pocket),
                _ => None,
            })
    }

    /// How many operations a cuboid's document panel drills itself: the holes
    /// and pockets written before any other operation (`crate::cad`). The
    /// rest, and all of a profile body's, are subtracted in program order.
    #[must_use]
    pub fn panel_machining(&self) -> usize {
        if self.body.cuboid_size().is_none() {
            return 0;
        }
        self.operations
            .iter()
            .take_while(|operation| {
                matches!(
                    operation,
                    ProgramOperation::Hole(_) | ProgramOperation::Pocket(_)
                )
            })
            .count()
    }

    pub fn cuts(&self) -> impl Iterator<Item = &ProgramCut> {
        self.operations
            .iter()
            .filter_map(|operation| match operation {
                ProgramOperation::Cut(cut) => Some(cut),
                _ => None,
            })
    }

    pub fn finishes(&self) -> impl Iterator<Item = &ProgramEdgeFillet> {
        self.operations
            .iter()
            .filter_map(|operation| match operation {
                ProgramOperation::Finish(finish) => Some(finish),
                _ => None,
            })
    }

    pub fn face_offsets(&self) -> impl Iterator<Item = &ProgramFaceOffset> {
        self.operations
            .iter()
            .filter_map(|operation| match operation {
                ProgramOperation::FaceOffset(offset) => Some(offset),
                _ => None,
            })
    }

    pub fn booleans(&self) -> impl Iterator<Item = &ProgramBoolean> {
        self.operations
            .iter()
            .filter_map(|operation| match operation {
                ProgramOperation::Boolean(boolean) => Some(&**boolean),
                _ => None,
            })
    }

    pub fn booleans_mut(&mut self) -> impl Iterator<Item = &mut ProgramBoolean> {
        self.operations
            .iter_mut()
            .filter_map(|operation| match operation {
                ProgramOperation::Boolean(boolean) => Some(&mut **boolean),
                _ => None,
            })
    }

    /// Names of the faces of the body before any operation: the caps and the
    /// segment names of an extruded profile ("z-", "z+", "y-", "x+", "y+",
    /// "x-" on a box); "start", "end" and the segment names of a revolved
    /// one; "start" and "end", its first and last section, of a lofted one.
    /// Swept bodies have none.
    #[must_use]
    pub fn body_face_names(&self) -> Vec<String> {
        match &self.body {
            ProgramPartBody::Extrusion { segments, caps, .. } => caps
                .iter()
                .cloned()
                .chain(segments.iter().map(|segment| segment.name.clone()))
                .collect(),
            ProgramPartBody::Revolve { segments, .. } => ["start", "end"]
                .into_iter()
                .map(str::to_owned)
                .chain(segments.iter().map(|segment| segment.name.clone()))
                .collect(),
            ProgramPartBody::Loft { .. } => vec!["start".to_owned(), "end".to_owned()],
            ProgramPartBody::Profile { .. }
            | ProgramPartBody::Sweep { .. }
            | ProgramPartBody::Imported(_) => Vec::new(),
        }
    }

    /// The exact kernel's label of a program face name. Body faces are
    /// `start`, `end` and `segment_<n>` (a box is the rectangle y-, x+, y+, x-
    /// padded from z- to z+); a face an operation left is `<operation>.<face>`
    /// with the tool's own label; a finish face is `fillet(a,b)` or
    /// `chamfer(a,b)`; a face an operation split keeps its `#<n>` suffix.
    ///
    /// # Errors
    /// Names the unknown face and lists the names that exist.
    pub fn exact_face_label(&self, name: &str) -> Result<String, FaceNameError> {
        if let Some((base, suffix)) = name.rsplit_once('#') {
            if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(FaceNameError::SplitSuffix {
                    name: name.to_owned(),
                });
            }
            return Ok(format!("{}#{suffix}", self.exact_face_label(base)?));
        }
        if let Some((kind, rest)) = [FinishKind::Fillet, FinishKind::Chamfer]
            .into_iter()
            .find_map(|kind| name.strip_prefix(kind.prefix()).map(|rest| (kind, rest)))
        {
            let faces = rest
                .strip_suffix(')')
                .ok_or_else(|| FaceNameError::FinishForm {
                    name: name.to_owned(),
                    kind,
                })?;
            let mut labels = faces
                .split(',')
                .map(|face| self.exact_face_label(face.trim()))
                .collect::<Result<Vec<_>, _>>()?;
            labels.sort();
            return Ok(format!("{}{})", kind.prefix(), labels.join(",")));
        }
        if let Some((operation, face)) = name.split_once('.') {
            return match self.operations.iter().find(|op| op.name() == operation) {
                Some(ProgramOperation::Cut(cut)) => match face {
                    "start" | "end" => Ok(name.to_owned()),
                    _ => cut
                        .segments
                        .iter()
                        .position(|segment| segment.name == face)
                        .map(|index| format!("{operation}.{}", segment_label(&cut.segments, index)))
                        .ok_or_else(|| FaceNameError::UnknownCutFace {
                            name: name.to_owned(),
                            cut: operation.to_owned(),
                            faces: cut
                                .segments
                                .iter()
                                .map(|segment| segment.name.clone())
                                .collect(),
                        }),
                },
                Some(ProgramOperation::Boolean(boolean)) => Ok(format!(
                    "{operation}.{}",
                    boolean.tool.body_face_label(face).map_err(|cause| {
                        FaceNameError::ToolFace {
                            name: name.to_owned(),
                            operation: operation.to_owned(),
                            cause: Box::new(cause),
                        }
                    })?
                )),
                Some(ProgramOperation::Shell(_)) => Ok(format!(
                    "{operation}.{}",
                    self.exact_face_label(face)
                        .map_err(|cause| FaceNameError::InnerWall {
                            name: name.to_owned(),
                            cause: Box::new(cause),
                        })?
                )),
                _ => Err(FaceNameError::NotAFaceOperation {
                    name: name.to_owned(),
                    operation: operation.to_owned(),
                    part: self.name.clone(),
                }),
            };
        }
        self.body_face_label(name)
    }

    fn body_face_label(&self, name: &str) -> Result<String, FaceNameError> {
        let unknown = || {
            let faces = self.body_face_names();
            if faces.is_empty() {
                FaceNameError::Unnamed {
                    part: self.name.clone(),
                }
            } else {
                FaceNameError::Unknown {
                    name: name.to_owned(),
                    part: self.name.clone(),
                    faces,
                }
            }
        };
        match &self.body {
            ProgramPartBody::Extrusion { segments, caps, .. } => {
                if let Some(index) = caps.iter().position(|cap| cap == name) {
                    return Ok(["start", "end"][index].to_owned());
                }
                segments
                    .iter()
                    .position(|segment| segment.name == name)
                    .map(|index| segment_label(segments, index))
                    .ok_or_else(unknown)
            }
            ProgramPartBody::Revolve { segments, .. } => {
                if name == "start" || name == "end" {
                    return Ok(name.to_owned());
                }
                segments
                    .iter()
                    .position(|segment| segment.name == name)
                    .map(|index| segment_label(segments, index))
                    .ok_or_else(unknown)
            }
            ProgramPartBody::Loft { .. } if name == "start" || name == "end" => Ok(name.to_owned()),
            ProgramPartBody::Profile { .. }
            | ProgramPartBody::Sweep { .. }
            | ProgramPartBody::Loft { .. }
            | ProgramPartBody::Imported(_) => Err(unknown()),
        }
    }

    /// Whether any operation other than a boolean, hole or pocket shapes the body.
    #[must_use]
    pub fn has_shaping(&self) -> bool {
        self.operations.iter().any(|operation| {
            !matches!(
                operation,
                ProgramOperation::Boolean(_)
                    | ProgramOperation::Hole(_)
                    | ProgramOperation::Pocket(_)
            )
        })
    }

    /// Bounds of the body in its own frame, before cuts and finishes, grown
    /// by every face a push_pull moves outward and every body joined in.
    #[must_use]
    pub fn local_bounds(&self) -> ([f64; 3], [f64; 3]) {
        self.piece_bounds()
            .reduce(|(min, max), (piece_min, piece_max)| {
                (
                    std::array::from_fn(|axis| min[axis].min(piece_min[axis])),
                    std::array::from_fn(|axis| max[axis].max(piece_max[axis])),
                )
            })
            .unwrap_or_else(|| self.body_bounds())
    }

    /// The sizes of the part's blank, the box it is cut from, by the local
    /// axis each lies nearest: an extrusion's in its profile's plane are
    /// those of the smallest rectangle around its profile (review 2026-11-01
    /// PG-101: a sloping plate is cut from a plank along its slope, not from
    /// its box in the wall's axes); other parts', and those of a part whose
    /// material axis ([`MATERIAL_AXIS`]) runs in its profile's plane, are
    /// their [`Self::local_bounds`].
    #[must_use]
    pub fn blank_size(&self) -> [f64; 3] {
        self.blank_size_along(MATERIAL_AXIS)
    }

    /// [`Self::blank_size`] keeping the axis the attribute `along` names
    /// square to the blank: the one a sheet stock keeps along its sheets.
    #[must_use]
    pub fn blank_size_along(&self, along: &str) -> [f64; 3] {
        if let ProgramPartBody::Extrusion {
            segments,
            distance_mm,
            caps,
        } = &self.body
            && self.joined().next().is_none()
            && !self.ties_a_profile_axis(along)
        {
            let (profile, span, grow) = self.pulled_profile(segments, *distance_mm, caps);
            let (along, widths) = smallest_enclosing_rectangle(&profile);
            let [u, v] = widths.map(|width| width + 2.0 * grow);
            let depth = span[1] - span[0] + 2.0 * grow;
            // Review 2026-11-02 PG-121: a rectangle turned from the profile's
            // axes is a bar cut along its long side, which goes on the axis the
            // part names its length (the short one on its thickness), whatever
            // the slope; an unturned one keeps its sides on its own axes (a stub
            // shorter than its section is wide, PG-61).
            let turned = 1.0 - along[0].abs().max(along[1].abs()) > ROUNDING;
            let (long, short) = (u.max(v), u.min(v));
            let named = |attribute: &str| match self.attributes.get(attribute).map(String::as_str) {
                Some("x" | "X") => Some(0),
                Some("y" | "Y") => Some(1),
                _ => None,
            };
            return match (turned, named(LENGTH_AXIS), named(THICKNESS_AXIS)) {
                (true, Some(0), _) | (true, None, Some(1)) => [long, short, depth],
                (true, Some(_), _) | (true, None, Some(_)) => [short, long, depth],
                _ if along[0].abs() >= along[1].abs() => [u, v, depth],
                _ => [v, u, depth],
            };
        }
        let (min, max) = self.local_bounds();
        std::array::from_fn(|axis| max[axis] - min[axis])
    }

    /// The part as a bar in its own frame: its centre, the unit direction its
    /// length runs along and those of its section's two sides, each with its
    /// size. The length runs along the axis [`LENGTH_AXIS`] names, else the
    /// longest; an extrusion's sides in its profile's plane are those of the
    /// smallest rectangle around its profile (review 2026-11-08 PG-141(b): a
    /// member extruded at a slope ran along its level projection, so its top
    /// and bottom edges were taken for each other).
    #[must_use]
    pub fn bar_frame(&self) -> BarFrame {
        if let Some(bar) = self.extruded_bar() {
            return bar;
        }
        let (min, max) = self.local_bounds();
        let size: [f64; 3] = std::array::from_fn(|axis| max[axis] - min[axis]);
        let long = self.load_axis();
        let [a, b] = [(long + 1) % 3, (long + 2) % 3];
        let unit = |axis: usize| std::array::from_fn(|i| if i == axis { 1.0 } else { 0.0 });
        BarFrame {
            centre: std::array::from_fn(|i| (min[i] + max[i]) / 2.0),
            axes: [unit(long), unit(a), unit(b)],
            sizes: [size[long], size[a], size[b]],
        }
    }

    /// [`Part::bar_frame`] of an extrusion no boolean changed, from its profile.
    fn extruded_bar(&self) -> Option<BarFrame> {
        let named = self.named_length_axis();
        let ProgramPartBody::Extrusion {
            segments,
            distance_mm,
            caps,
        } = &self.body
        else {
            return None;
        };
        if self.joined().next().is_some() {
            return None;
        }
        let (profile, span, grow) = self.pulled_profile(segments, *distance_mm, caps);
        let (along, widths) = smallest_enclosing_rectangle(&profile);
        let across = [-along[1], along[0]];
        let reach = |d: [f64; 2]| {
            profile
                .iter()
                .map(|segment| segment.support(d))
                .fold(f64::NEG_INFINITY, f64::max)
        };
        let middle = |d: [f64; 2]| (reach(d) - reach([-d[0], -d[1]])) / 2.0;
        let (along_mid, across_mid) = (middle(along), middle(across));
        let centre = [
            along[0] * along_mid + across[0] * across_mid,
            along[1] * along_mid + across[1] * across_mid,
            (span[0] + span[1]) / 2.0,
        ];
        let [long, short] = if widths[0] >= widths[1] {
            [(along, widths[0]), (across, widths[1])]
        } else {
            [(across, widths[1]), (along, widths[0])]
        }
        .map(|(d, width)| ([d[0], d[1], 0.0], width + 2.0 * grow));
        let pulled = ([0.0, 0.0, 1.0], span[1] - span[0] + 2.0 * grow);
        let lengthwise = match named {
            Some(2) => true,
            Some(_) => false,
            None => pulled.1 > long.1,
        };
        let [axis, a, b] = if lengthwise {
            [pulled, long, short]
        } else {
            [long, short, pulled]
        };
        Some(BarFrame {
            centre,
            axes: [axis.0, a.0, b.0],
            sizes: [axis.1, a.1, b.1],
        })
    }

    /// The local axis a member's loads are placed along: the one
    /// [`LENGTH_AXIS`] names (review 2026-11-08 PG-243: a 29 mm long upright
    /// piece in a 140 mm wall was checked as bending across the wall). An
    /// extrusion drawn from its side, its length in its profile's plane, runs
    /// along the axis of that plane its length follows most nearly level while
    /// it lies (bends), most nearly plumb while it stands: a bar extruded at
    /// 40 degrees or more, its rise and plumb cut taller than its run, ran up
    /// its vertical axis, so nothing braced it (review 2026-11-03 PG-141(b)).
    /// Else the longest.
    #[must_use]
    pub fn load_axis(&self) -> usize {
        if let Some(named) = self.named_length_axis() {
            return named;
        }
        let side_view = self.extruded_bar().filter(|bar| bar.axes[0][2] == 0.0);
        let Some(bar) = side_view else {
            let (min, max) = self.local_bounds();
            return (0..3)
                .max_by(|a, b| (max[*a] - min[*a]).total_cmp(&(max[*b] - min[*b])))
                .unwrap_or(0);
        };
        let world = |local: [f64; 3]| {
            let v = frame::apply(&self.rotation, local);
            ketchup_geometry::linalg::normalize(v).unwrap_or(v)
        };
        let level = |v: [f64; 3]| v[0].hypot(v[1]);
        let lies = level(world(bar.axes[0])) >= crate::member_check::COLUMN_COS;
        let follows = |axis: usize| {
            let direction = world(std::array::from_fn(|i| f64::from(u8::from(i == axis))));
            let lie = if lies {
                level(direction)
            } else {
                direction[2].abs()
            };
            bar.axes[0][axis].abs() * lie
        };
        usize::from(follows(1) > follows(0))
    }

    /// The local axis the part's [`LENGTH_AXIS`] names, if it names one.
    #[must_use]
    pub fn named_length_axis(&self) -> Option<usize> {
        match self.attributes.get(LENGTH_AXIS).map(String::as_str) {
            Some("x" | "X") => Some(0),
            Some("y" | "Y") => Some(1),
            Some("z" | "Z") => Some(2),
            _ => None,
        }
    }

    /// Whether the attribute `along` names a local axis in the profile's
    /// plane: it ties a direction of the material to that axis, which the cut
    /// list writes as a side of the blank, so the blank stays square to it
    /// (review 2026-11-02 PG-125: it followed the turned rectangle). Only that
    /// attribute does: any other that happens to be "x" or "y" (`grid='X'`)
    /// left a sloping bar its box, a 6 m length at 2 % (review 2026-11-04 PG-143).
    fn ties_a_profile_axis(&self, along: &str) -> bool {
        self.attributes
            .get(along)
            .is_some_and(|value| matches!(value.as_str(), "x" | "X" | "y" | "Y"))
    }

    /// Bounds in this part's frame of its own body and of each body joined in,
    /// one by one (a bolt's head and its shank), where they are on the
    /// finished part.
    pub(crate) fn piece_bounds(&self) -> impl Iterator<Item = ([f64; 3], [f64; 3])> + '_ {
        std::iter::once(self.bounds_after(0, self.body_bounds())).chain(self.joined().map(
            |(after, tool)| {
                let (tool_min, tool_max) = tool.local_bounds();
                let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                for corner in 0..8 {
                    let local: [f64; 3] = std::array::from_fn(|axis| {
                        if corner >> axis & 1 == 0 {
                            tool_min[axis]
                        } else {
                            tool_max[axis]
                        }
                    });
                    let point = self.to_local(tool.to_world(local));
                    for axis in 0..3 {
                        min[axis] = min[axis].min(point[axis]);
                        max[axis] = max[axis].max(point[axis]);
                    }
                }
                self.bounds_after(after, (min, max))
            },
        ))
    }

    /// Bodies union() joined into this part, each with the index after its union.
    fn joined(&self) -> impl Iterator<Item = (usize, &Part)> {
        let unions = self.operations.iter().zip(1..);
        unions.filter_map(|(operation, after)| match operation {
            ProgramOperation::Boolean(boolean) if boolean.kind == ProgramBooleanKind::Union => {
                Some((after, &boolean.tool))
            }
            _ => None,
        })
    }

    pub(crate) fn body_bounds(&self) -> ([f64; 3], [f64; 3]) {
        match &self.body {
            ProgramPartBody::Profile { segments, .. } => {
                let (min, max) = profile_bounds(segments);
                ([min[0], min[1], 0.0], [max[0], max[1], 0.0])
            }
            ProgramPartBody::Extrusion {
                segments,
                distance_mm,
                caps,
            } => {
                let (profile, span, grow) = self.pulled_profile(segments, *distance_mm, caps);
                let (min, max) = profile_bounds(&profile);
                (
                    [min[0] - grow, min[1] - grow, span[0] - grow],
                    [max[0] + grow, max[1] + grow, span[1] + grow],
                )
            }
            ProgramPartBody::Revolve { .. } => {
                // A face of a revolved body moved out grows it on every side.
                let grow = self.pushed_out();
                let reach = |axis: usize, sign: f64| {
                    let direction = std::array::from_fn(|i| if i == axis { sign } else { 0.0 });
                    self.revolve_support(direction) + grow
                };
                (
                    std::array::from_fn(|i| -reach(i, -1.0)),
                    std::array::from_fn(|i| reach(i, 1.0)),
                )
            }
            ProgramPartBody::Sweep { .. } | ProgramPartBody::Loft { .. } => {
                let axis = |index: usize, sign: f64| {
                    let mut direction = [0.0; 3];
                    direction[index] = sign;
                    sign * self.local_reach(direction)
                };
                (
                    std::array::from_fn(|index| axis(index, -1.0)),
                    std::array::from_fn(|index| axis(index, 1.0)),
                )
            }
            ProgramPartBody::Imported(import) => import.bounds(),
        }
    }

    /// Exact support of the swept profile, including offset axes and partial turns.
    /// For each signed radial coordinate only the extrema of A cos(t) + B sin(t)
    /// matter. The remaining maximization is the profile's existing support query.
    fn revolve_support(&self, direction: [f64; 3]) -> f64 {
        let ProgramPartBody::Revolve {
            segments,
            axis_start_mm: origin,
            axis_end_mm: end,
            angle_degrees,
        } = &self.body
        else {
            return f64::NEG_INFINITY;
        };
        let delta = [end[0] - origin[0], end[1] - origin[1]];
        let length = delta[0].hypot(delta[1]);
        let axis = delta.map(|v| v / length);
        let radial = [-axis[1], axis[0]];
        let axial = dot(direction, [axis[0], axis[1], 0.0]);
        let a = dot(direction, [radial[0], radial[1], 0.0]);
        let b = direction[2]; // axis × radial = +Z
        let sweep = angle_degrees.to_radians().min(std::f64::consts::TAU);
        let mut values = vec![a, a * sweep.cos() + b * sweep.sin()];
        let extremum = b.atan2(a).rem_euclid(std::f64::consts::TAU);
        for angle in [
            extremum,
            (extremum + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU),
        ] {
            if angle <= sweep {
                values.push(a * angle.cos() + b * angle.sin());
            }
        }
        values
            .into_iter()
            .map(|radial_support| {
                let d = std::array::from_fn(|i| axial * axis[i] + radial_support * radial[i]);
                let translation = dot(
                    [direction[0] - d[0], direction[1] - d[1], 0.0],
                    [origin[0], origin[1], 0.0],
                );
                segments
                    .iter()
                    .map(|segment| segment.support(d) + translation)
                    .fold(f64::NEG_INFINITY, f64::max)
            })
            .fold(f64::NEG_INFINITY, f64::max)
    }

    /// How far the faces moved outward reach out together.
    fn pushed_out(&self) -> f64 {
        self.face_offsets()
            .map(|offset| offset.distance_mm.max(0.0))
            .sum()
    }

    /// An extrusion's profile and its span along z after every Push/Pull,
    /// out or in: a cap moves along z; a straight profile side moves to its
    /// offset line, which its straight neighbours extend to meet. Any other
    /// face (a cut face, a side next to an arc) moved outward grows the body
    /// by its distance on every side, the last value; moved in, it leaves the
    /// bounds, which still hold the part. A face pulled in shrinks them
    /// (review 2026-10-24 WB-28), a part of a split face (`z+#2`) does not.
    pub(crate) fn pulled_profile(
        &self,
        segments: &[ProgramProfileSegment],
        distance_mm: f64,
        caps: &[String; 2],
    ) -> (Vec<ProgramProfileSegment>, [f64; 2], f64) {
        let doubled_area = ProgramProfileSegment::doubled_signed_area(segments);
        let turn = if doubled_area < 0.0 { -1.0 } else { 1.0 };
        let mut profile = segments.to_vec();
        let mut span = [0.0, distance_mm];
        let mut grow = 0.0;
        for offset in self.face_offsets() {
            let d = offset.distance_mm;
            let (face, split) = match offset.face.split_once('#') {
                Some((face, _)) => (face, true),
                None => (offset.face.as_str(), false),
            };
            // A part of a split face pulled in leaves the rest where it was, so
            // the bounds do not shrink with it (review 2026-10-26 WB-40).
            if split && d < 0.0 {
                continue;
            }
            match caps.iter().position(|cap| cap == face) {
                Some(0) => span[0] -= d,
                Some(_) => span[1] += d,
                None => {
                    let count = profile.len();
                    let moved = (profile.iter().position(|s| s.name == face))
                        .and_then(|index| Some((index, moved_side(&profile, index, d * turn)?)));
                    let Some((index, [start, end])) = moved else {
                        grow += d.max(0.0);
                        continue;
                    };
                    profile[index].start_mm = start;
                    profile[index].end_mm = end;
                    profile[(index + count - 1) % count].end_mm = start;
                    profile[(index + 1) % count].start_mm = end;
                }
            }
        }
        (profile, [span[0].min(span[1]), span[0].max(span[1])], grow)
    }

    /// `reach` of a swept or lofted body along a direction in its own frame.
    fn local_reach(&self, local: [f64; 3]) -> f64 {
        match &self.body {
            ProgramPartBody::Sweep { segments, path, up } => {
                crate::path::sweep_support(segments, path, *up, local)
            }
            ProgramPartBody::Loft { sections } => sections
                .iter()
                .map(|section| {
                    section
                        .segments
                        .iter()
                        .map(|segment| segment.support([local[0], local[1]]))
                        .fold(f64::NEG_INFINITY, f64::max)
                        + local[2] * section.elevation_mm
                })
                .fold(f64::NEG_INFINITY, f64::max),
            _ => unreachable!("only swept and lofted bodies have a local reach"),
        }
    }

    /// How far the body (before cuts, finishes and booleans) reaches along a
    /// world `direction`: the largest `direction · p` over its points. Exact
    /// for boxes, extruded profiles, sweeps and revolutions about any in-plane
    /// axis, including partial turns. Lofts use their sections (exact for two;
    /// a smooth loft through more may bulge slightly past them).
    #[must_use]
    pub fn reach(&self, direction: [f64; 3]) -> f64 {
        let finished = frame::apply_transposed(&self.rotation, direction);
        let (local, mirrored) = self.reach_before(0, finished);
        let bounds_reach = || {
            let (min, max) = self.body_bounds();
            (0..3)
                .map(|i| (local[i] * min[i]).max(local[i] * max[i]))
                .sum::<f64>()
        };
        let largest =
            |values: &mut dyn Iterator<Item = f64>| values.fold(f64::NEG_INFINITY, f64::max);
        let body = match &self.body {
            ProgramPartBody::Profile { segments, .. } => {
                largest(&mut segments.iter().map(|s| s.support([local[0], local[1]])))
            }
            ProgramPartBody::Extrusion {
                segments,
                distance_mm,
                caps,
            } => {
                let (profile, span, grow) = self.pulled_profile(segments, *distance_mm, caps);
                if grow > 0.0 {
                    bounds_reach()
                } else {
                    largest(&mut profile.iter().map(|s| s.support([local[0], local[1]])))
                        + (local[2] * span[0]).max(local[2] * span[1])
                }
            }
            ProgramPartBody::Revolve { .. } if self.pushed_out() > 0.0 => bounds_reach(),
            ProgramPartBody::Revolve { .. } => self.revolve_support(local),
            ProgramPartBody::Sweep { .. } | ProgramPartBody::Loft { .. } => self.local_reach(local),
            ProgramPartBody::Imported(_) => bounds_reach(),
        };
        let joined = self.joined().map(|(after, tool)| {
            let (local, mirrored) = self.reach_before(after, finished);
            let turned = frame::apply(&self.rotation, local);
            tool.reach(turned) - dot(self.at_mm, turned) + mirrored
        });
        joined.fold(body + mirrored, f64::max) + dot(self.at_mm, direction)
    }

    /// A finished local `direction` as one before operation `first`, plus what later mirrors add.
    fn reach_before(&self, first: usize, mut direction: [f64; 3]) -> ([f64; 3], f64) {
        let mut mirrored = 0.0;
        for operation in self.operations[first..].iter().rev() {
            if let ProgramOperation::Mirror(mirror) = operation {
                mirrored += 2.0 * mirror.center_mm * direction[mirror.axis];
                direction[mirror.axis] = -direction[mirror.axis];
            }
        }
        (direction, mirrored)
    }

    #[must_use]
    pub fn obb(&self) -> Obb {
        if !self.is_solid() {
            let (min, max) = self.world_bounds();
            return Obb::new([0.0; 3], &frame::IDENTITY, min, max);
        }
        let (min, max) = self.local_bounds();
        Obb::new(self.at_mm, &self.rotation, min, max)
    }

    /// World axis-aligned bounds as (min, max).
    #[must_use]
    pub fn world_bounds(&self) -> ([f64; 3], [f64; 3]) {
        if !self.is_solid() {
            let reach = |axis: usize, sign: f64| {
                sign * self.reach(std::array::from_fn(|i| if i == axis { sign } else { 0.0 }))
            };
            return (
                std::array::from_fn(|i| reach(i, -1.0)),
                std::array::from_fn(|i| reach(i, 1.0)),
            );
        }
        self.obb().world_bounds()
    }

    #[must_use]
    pub fn is_rotated(&self) -> bool {
        !frame::is_identity(&self.rotation)
    }

    /// Row-major 4x4 local-to-world matrix.
    #[must_use]
    pub fn transform_matrix(&self) -> [f64; 16] {
        let mut matrix = [0.0; 16];
        for row in 0..3 {
            matrix[row * 4..row * 4 + 3].copy_from_slice(&self.rotation[row]);
            matrix[row * 4 + 3] = self.at_mm[row];
        }
        matrix[15] = 1.0;
        matrix
    }

    /// Row-major 4x4 matrix placing `other`'s frame inside this part's frame.
    #[must_use]
    pub fn frame_of(&self, other: &Self) -> [f64; 16] {
        let rotation = frame::multiply(&frame::transposed(&self.rotation), &other.rotation);
        let origin = self.to_local(other.at_mm);
        let mut matrix = [0.0; 16];
        for row in 0..3 {
            matrix[row * 4..row * 4 + 3].copy_from_slice(&rotation[row]);
            matrix[row * 4 + 3] = origin[row];
        }
        matrix[15] = 1.0;
        matrix
    }

    /// Whether the volume `other` occupies now was already subtracted from this part.
    #[must_use]
    pub fn subtracts(&self, other: &Self) -> bool {
        // A mirror after the boolean moved the removed volume off `other`.
        self.finished_booleans().any(|(boolean, finished)| {
            finished == boolean.tool.obb()
                && boolean.kind == ProgramBooleanKind::Subtract
                && boolean.tool.name == other.name
                && boolean.tool.body == other.body
                && boolean.tool.size_mm == other.size_mm
                && boolean.tool.transform_matrix() == other.transform_matrix()
        })
    }

    /// World point for a part-local point.
    #[must_use]
    pub fn to_world(&self, local: [f64; 3]) -> [f64; 3] {
        let rotated = frame::apply(&self.rotation, local);
        std::array::from_fn(|axis| self.at_mm[axis] + rotated[axis])
    }

    /// Part-local point for a world point.
    #[must_use]
    pub fn to_local(&self, world: [f64; 3]) -> [f64; 3] {
        if !self.is_solid() {
            let [a, b, c] = self.rotation;
            let cross = ketchup_geometry::linalg::cross;
            let determinant = dot(a, cross(b, c));
            let inverse = frame::transposed(&[
                cross(b, c).map(|v| v / determinant),
                cross(c, a).map(|v| v / determinant),
                cross(a, b).map(|v| v / determinant),
            ]);
            return frame::apply(
                &inverse,
                std::array::from_fn(|axis| world[axis] - self.at_mm[axis]),
            );
        }
        frame::apply_transposed(
            &self.rotation,
            std::array::from_fn(|axis| world[axis] - self.at_mm[axis]),
        )
    }

    pub fn refresh_feature_tree(&mut self) {
        if matches!(self.body, ProgramPartBody::Revolve { .. }) {
            self.size_mm = std::array::from_fn(|i| {
                let axis = std::array::from_fn(|j| if i == j { 1.0 } else { 0.0 });
                self.revolve_support(axis) + self.revolve_support(axis.map(|v| -v))
            });
        }
        let mut features = self.body_features();
        features.extend(self.operations.iter().flat_map(operation_features));
        features.extend(self.holes().flat_map(|hole| self.hole_features(hole)));
        features.extend(
            self.pockets()
                .flat_map(|pocket| self.pocket_features(pocket)),
        );
        self.features = features;
    }

    /// Appends `operation` and puts its entries where
    /// [`Self::refresh_feature_tree`] lists them, without rebuilding the
    /// entries already there, so a part drilled n times costs O(n), not O(n²).
    pub fn push_operation(&mut self, operation: ProgramOperation) {
        if self.features.is_empty() {
            // Never listed yet: a listed tree always names the transform.
            self.operations.push(operation);
            self.refresh_feature_tree();
            return;
        }
        let (entries, after) = match &operation {
            ProgramOperation::Hole(hole) => (
                self.hole_features(hole).to_vec(),
                POCKET_FEATURES * self.pockets().count(),
            ),
            ProgramOperation::Pocket(pocket) => (self.pocket_features(pocket).to_vec(), 0),
            other => (
                operation_features(other),
                HOLE_FEATURES * self.holes().count() + POCKET_FEATURES * self.pockets().count(),
            ),
        };
        let at = self.features.len() - after;
        self.features.splice(at..at, entries);
        self.operations.push(operation);
    }

    fn body_features(&self) -> Vec<ProgramFeature> {
        let mut features = vec![feature(
            format!("{} transform", self.name),
            ProgramFeatureKind::Transform,
            ["translation.x", "translation.y", "translation.z"]
                .into_iter()
                .zip(self.at_mm)
                .map(|(path, value)| length(path, value))
                .collect(),
        )];
        match &self.body {
            ProgramPartBody::Extrusion {
                segments,
                distance_mm,
                ..
            } => {
                // A cuboid's sketch is the document's rectangle (`crate::cad`).
                let sketch = match self.body.cuboid_size() {
                    Some([width, height, _]) => vec![
                        length("bounds.width", width),
                        length("bounds.height", height),
                    ],
                    None => profile_parameters(segments),
                };
                features.push(feature(
                    format!("{} sketch", self.name),
                    ProgramFeatureKind::Sketch,
                    sketch,
                ));
                features.push(feature(
                    format!("{} feature", self.name),
                    ProgramFeatureKind::Pad,
                    vec![length("extent.distance", *distance_mm)],
                ));
            }
            ProgramPartBody::Revolve {
                segments,
                axis_start_mm,
                axis_end_mm,
                angle_degrees,
            } => {
                features.push(feature(
                    format!("{} sketch", self.name),
                    ProgramFeatureKind::Sketch,
                    profile_parameters(segments),
                ));
                let mut parameters = vec![
                    length("axis_start.x", axis_start_mm[0]),
                    length("axis_start.y", axis_start_mm[1]),
                    length("axis_end.x", axis_end_mm[0]),
                    length("axis_end.y", axis_end_mm[1]),
                ];
                parameters.push(ProgramFeatureParameter {
                    path: "angle".to_owned(),
                    value_type: ProgramParameterValueType::Angle,
                    value: *angle_degrees,
                });
                features.push(feature(
                    format!("{} feature", self.name),
                    ProgramFeatureKind::Revolve,
                    parameters,
                ));
            }
            ProgramPartBody::Profile { .. } => features.push(feature(
                format!("{} profile", self.name),
                ProgramFeatureKind::Sketch,
                Vec::new(),
            )),
            // Any change rebuilds a swept or lofted part, so its tree names
            // the body only.
            ProgramPartBody::Sweep { .. } => features.push(feature(
                format!("{} feature", self.name),
                ProgramFeatureKind::Sweep,
                Vec::new(),
            )),
            ProgramPartBody::Loft { .. } => features.push(feature(
                format!("{} feature", self.name),
                ProgramFeatureKind::Loft,
                Vec::new(),
            )),
            // The file holds the body: only its placement is the program's.
            ProgramPartBody::Imported(_) => {}
        }
        features
    }

    fn hole_features(&self, hole: &Hole) -> [ProgramFeature; HOLE_FEATURES] {
        let prefix = format!("{} hole {}", self.name, hole.id);
        let origin = hole.entry_mm;
        [
            feature(
                format!("{prefix} workplane"),
                ProgramFeatureKind::Workplane,
                ["frame.origin.x", "frame.origin.y", "frame.origin.z"]
                    .into_iter()
                    .zip(origin)
                    .map(|(path, value)| length(path, value))
                    .collect(),
            ),
            feature(
                prefix.clone(),
                ProgramFeatureKind::Sketch,
                vec![length("entities.1.radius", hole.diameter_mm * 0.5)],
            ),
            feature(
                format!("{prefix} pocket"),
                ProgramFeatureKind::Cut,
                vec![length("extent.distance", hole.depth_mm)],
            ),
        ]
    }

    fn pocket_features(&self, pocket: &Pocket) -> [ProgramFeature; POCKET_FEATURES] {
        let prefix = format!("{} pocket {}", self.name, pocket.id);
        let [du, dv] = pocket.extent_mm();
        let origin: [f64; 3] = std::array::from_fn(|i| {
            pocket.corner_mm[i] + 0.5 * (pocket.u[i] * du + pocket.v[i] * dv)
        });
        // The planner's sketch x axis follows the next axis after the
        // face normal's (x -> y -> z -> x); on a y face that is v.
        let (u, v) = (du * 0.5, dv * 0.5);
        let (x, y) = if pocket.inward[1].abs() > 0.5 {
            (v, u)
        } else {
            (u, v)
        };
        let corners = [[-x, -y], [x, -y], [x, y], [-x, y]];
        let mut parameters = Vec::new();
        for index in 0..4 {
            for (point, corner) in [("start", corners[index]), ("end", corners[(index + 1) % 4])] {
                parameters.push(length(
                    &format!("entities.{}.{point}.x", index + 1),
                    corner[0],
                ));
                parameters.push(length(
                    &format!("entities.{}.{point}.y", index + 1),
                    corner[1],
                ));
            }
        }
        [
            feature(
                format!("{prefix} workplane"),
                ProgramFeatureKind::Workplane,
                ["frame.origin.x", "frame.origin.y", "frame.origin.z"]
                    .into_iter()
                    .zip(origin)
                    .map(|(path, value)| length(path, value))
                    .collect(),
            ),
            feature(prefix.clone(), ProgramFeatureKind::Sketch, parameters),
            feature(
                format!("{prefix} cut"),
                ProgramFeatureKind::Cut,
                vec![length("extent.distance", pocket.depth_mm)],
            ),
        ]
    }
}

/// Feature tree entries of one hole and of one pocket.
const HOLE_FEATURES: usize = 3;
const POCKET_FEATURES: usize = 3;

/// The entries an operation adds in program order; holes and pockets are
/// listed after all operations, as the document panel drills them.
fn operation_features(operation: &ProgramOperation) -> Vec<ProgramFeature> {
    match operation {
        ProgramOperation::Cut(cut) => vec![
            feature(
                format!("{} sketch", cut.name),
                ProgramFeatureKind::Sketch,
                profile_parameters(&cut.segments)
                    .into_iter()
                    .map(|mut parameter| {
                        parameter.path = parameter.path.replacen("entities.", "segments.", 1);
                        let index = parameter.path["segments.".len()..]
                            .split('.')
                            .next()
                            .and_then(|index| index.parse::<usize>().ok())
                            .expect("generated segment path");
                        parameter.path = parameter.path.replacen(
                            &format!("segments.{index}."),
                            &format!("segments.{}.", index - 1),
                            1,
                        );
                        parameter
                    })
                    .collect(),
            ),
            feature(
                cut.name.clone(),
                ProgramFeatureKind::Cut,
                cut.depth_mm
                    .map(|depth| vec![length("extent.distance", depth)])
                    .unwrap_or_default(),
            ),
        ],
        ProgramOperation::Finish(fillet) => vec![feature(
            fillet.name.clone(),
            match fillet.kind {
                ProgramEdgeFinishKind::Fillet => ProgramFeatureKind::Fillet,
                ProgramEdgeFinishKind::Chamfer => ProgramFeatureKind::Chamfer,
            },
            vec![length("radius", fillet.radius_mm)],
        )],
        ProgramOperation::FaceOffset(offset) => vec![feature(
            offset.name.clone(),
            ProgramFeatureKind::FaceOffset,
            vec![length("distance", offset.distance_mm)],
        )],
        // A changed boolean, mirror or shell rebuilds the part; they have no
        // parameters here.
        ProgramOperation::Boolean(_) | ProgramOperation::Mirror(_) | ProgramOperation::Shell(_) => {
            Vec::new()
        }
        ProgramOperation::Hole(_) | ProgramOperation::Pocket(_) => Vec::new(),
    }
}

fn length(path: &str, value: f64) -> ProgramFeatureParameter {
    ProgramFeatureParameter {
        path: path.to_owned(),
        value_type: ProgramParameterValueType::Length,
        value,
    }
}

fn feature(
    name: String,
    kind: ProgramFeatureKind,
    parameters: Vec<ProgramFeatureParameter>,
) -> ProgramFeature {
    ProgramFeature {
        name,
        kind,
        parameters,
    }
}

fn profile_parameters(segments: &[ProgramProfileSegment]) -> Vec<ProgramFeatureParameter> {
    let mut parameters = Vec::new();
    for (index, segment) in segments.iter().enumerate() {
        let center = segment.arc.map(|arc| ("center", arc.center_mm));
        let controls = segment
            .bezier
            .into_iter()
            .flat_map(|[c1, c2]| [("control_1", c1), ("control_2", c2)]);
        for (point, coordinates) in [("start", segment.start_mm), ("end", segment.end_mm)]
            .into_iter()
            .chain(center)
            .chain(controls)
        {
            parameters.push(length(
                &format!("entities.{}.{point}.x", index + 1),
                coordinates[0],
            ));
            parameters.push(length(
                &format!("entities.{}.{point}.y", index + 1),
                coordinates[1],
            ));
        }
    }
    parameters
}

/// An explicit operation identity, local to a part (never a geometric match).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct JointOperationRef {
    pub part: String,
    pub id: String,
}

/// One declared machining/hardware association, such as a pair of mating bores.
/// Empty hardware means metadata only; no physical body is inferred or created.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct JointLink {
    pub operations: Vec<JointOperationRef>,
    pub hardware_parts: Vec<String>,
}

/// A declared connection between two parts. Overlap inside `volume` is
/// expected; a joint whose parts do not touch is an error.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Joint {
    pub name: String,
    pub kind: String,
    pub parts: [String; 2],
    /// Sole authority for operation ownership and physical hardware association.
    pub links: Vec<JointLink>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_mm: Option<([f64; 3], [f64; 3])>,
    /// World positions of fasteners (dowel centres, screws, ...).
    pub fasteners_mm: Vec<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fastener: Option<String>,
    /// Largest gap between the parts that still counts as connected (shelf
    /// pins, clearance fits). Zero means the parts must touch.
    pub max_gap_mm: f64,
    /// The connector carries one part's weight onto the other (a joist
    /// hanger, structural screws), so the load path may hang on it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bearing: bool,
    /// The load the connection may carry, as its maker publishes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<JointRating>,
    /// What one connection is bought as when no rating counts it, e.g. a catalogued
    /// connector whose rating was refused, with its nails (review 2026-11-01 PG-107).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hardware: BTreeMap<String, usize>,
    /// The world direction sliding hardware travels along (`axis=`); none for
    /// other kinds, and a runner without it holds no part up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide_axis: Option<[f64; 3]>,
}

/// The most a runner's axis of travel may rise or fall, as the sine of its
/// angle to the horizontal, while it still holds a part up: half a degree.
const LEVEL_SLIDE_SINE: f64 = 0.008_726_535_498_373_935;

/// The fewest letters a kind has before it is taken for a slip of "none":
/// "cone", "node", "bone" and "one" are words (review 2026-11-06 r23 P3), but
/// "rest" is a slip of "rests", which fastened unsaid (review 2026-11-07 P3).
const NONE_SLIP_LETTERS: usize = 5;

impl Joint {
    /// What the joint's kind says of how its parts join ([`crate::joint_kind`]).
    #[must_use]
    pub fn fastening(&self) -> JointFastening {
        crate::joint_kind::fastening(&self.kind)
    }

    /// Whether the checks take the joint to fasten its parts to each other: a
    /// fastening of the catalogue, or a kind it does not know, which also
    /// leaves every check standing on it not verified (review 2026-11-08 PG-241).
    /// Sliding hardware never does: it braces nothing (R1202ac §4).
    #[must_use]
    pub fn fastens(&self) -> bool {
        matches!(
            self.fastening(),
            JointFastening::Fastens | JointFastening::Unknown
        )
    }

    /// Whether one of the joint's parts may hang on the other under gravity
    /// (GRAV-1): a fastening of the catalogue, or sliding hardware whose
    /// declared axis of travel lies level, across gravity. A runner standing
    /// upright, or one whose axis is not declared, lets its part slide down
    /// (R1202ac §4).
    #[must_use]
    pub fn holds_against_gravity(&self) -> bool {
        match self.fastening() {
            JointFastening::Fastens => true,
            JointFastening::Slides => self.slide_axis.is_some_and(|[x, y, z]| {
                let length = (x * x + y * y + z * z).sqrt();
                length > 0.0 && z.abs() <= LEVEL_SLIDE_SINE * length
            }),
            JointFastening::Unfastened | JointFastening::Unknown => false,
        }
    }

    /// The kind of [`UNFASTENED_JOINT_KINDS`] this joint's kind, one the catalogue
    /// does not know, is likely a misspelling of ("contcat", "contacts") (review
    /// 2026-11-06 P3); a kind of fewer than [`NONE_SLIP_LETTERS`] not of a word as
    /// short ("none", "lose", "nic"), as "nose" is no slip of "lose".
    #[must_use]
    pub fn misspelt_unfastened_kind(&self) -> Option<&'static str> {
        if self.fastening() != JointFastening::Unknown {
            return None;
        }
        let kind: Vec<char> = normalized(&self.kind).chars().collect();
        UNFASTENED_JOINT_KINDS.iter().copied().find(|unfastened| {
            let base: Vec<char> = unfastened.chars().collect();
            (base.len() >= NONE_SLIP_LETTERS || kind.len() >= NONE_SLIP_LETTERS)
                && kind != base
                && one_slip(&kind, &base)
        })
    }
}

/// Whether `typed` is `meant` with one letter changed or two neighbours
/// swapped, or one letter left out or added.
fn one_slip(typed: &[char], meant: &[char]) -> bool {
    let (shorter, longer) = if typed.len() <= meant.len() {
        (typed, meant)
    } else {
        (meant, typed)
    };
    let start = shorter
        .iter()
        .zip(longer)
        .take_while(|(a, b)| a == b)
        .count();
    if typed.len() == meant.len() {
        let differ: Vec<usize> = (0..typed.len())
            .filter(|i| typed[*i] != meant[*i])
            .collect();
        return match differ[..] {
            [_] => true,
            [i, j] => j == i + 1 && typed[i] == meant[j] && typed[j] == meant[i],
            _ => false,
        };
    }
    longer.len() == shorter.len() + 1 && shorter[start..] == longer[start + 1..]
}

/// A published load rating of one connection, with where it comes from.
/// Never derived from geometry or names; absent means not verified.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct JointRating {
    /// Load the whole connection carries, in newtons; none for a connector
    /// that only holds a part down (an angle bracket against lifting).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_n: Option<f64>,
    /// "allowable" (permissible load), "characteristic" (R_k) or "design" (R_d).
    pub basis: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Pull the connection may take holding the carried part down, newtons,
    /// on the same basis; none published: a pull on it is not verified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tension_n: Option<f64>,
    /// Characteristic material density, kg/m³, the published values hold for;
    /// a joined part of lower or unknown density is not verified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_kg_m3: Option<f64>,
    /// EN 1995 service classes the published values hold in; empty: any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub service_classes: Vec<u8>,
    /// What one connection is bought as for the values to hold (the
    /// connector and the nails it counts), by item; empty: the joint's fastener.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hardware: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramGroup {
    pub name: String,
    pub grounded: bool,
    /// Direct members: parts or previously declared groups, each with one parent.
    pub members: Vec<String>,
    /// Grouped to be found, shown and hidden together, not as an assembly,
    /// so never checked for contact (Měchenice MECH-8).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub logical: bool,
}

/// One shared assembly definition; its original group is also its first instance.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramComponent {
    pub name: String,
    pub parts: Vec<Part>,
    pub groups: Vec<ProgramGroup>,
    pub joints: Vec<Joint>,
    pub motions: Vec<crate::motion::ProgramMotion>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramInstance {
    pub name: String,
    pub component: String,
    pub at_mm: [f64; 3],
    pub rotation: Mat3,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct ProgramModel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floor_z_mm: Option<f64>,
    pub params: Vec<Param>,
    pub parts: Vec<Part>,
    /// Explicit new-name to previous-name identity claims, independent of geometry.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub continuations: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<ProgramGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ProgramComponent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<ProgramInstance>,
    /// Auxiliary bodies for booleans or declared access checks; never physical parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<Part>,
    pub joints: Vec<Joint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub motions: Vec<crate::motion::ProgramMotion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assembly_steps: Vec<crate::motion::ProgramAssemblyStep>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_access: Vec<crate::motion::ProgramToolAccess>,
    /// Conditions the program states about its geometry (`expect()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expectations: Vec<crate::expect::Expectation>,
    /// Conditions the program states about its motions (`expect_motion()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub motion_conditions: Vec<crate::motion::MotionCondition>,
    /// Spaces parts must stay out of (`keep_clear()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free_spaces: Vec<crate::clearance::FreeSpace>,
    /// Members that must pass their weight down (`load_path()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub load_paths: Vec<crate::load_path::LoadPath>,
    /// Weights of materials (`material_weight()`), by material name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub material_weights: BTreeMap<String, crate::loads::MaterialWeight>,
    /// The hatch of the library each material's cut is drawn with (`material_hatch()`),
    /// by material name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub material_hatches: BTreeMap<String, String>,
    /// Tags of the parts whose own weight loads the members (`weight_scope()`).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub weight_scope: BTreeSet<String>,
    /// Own weight left out on purpose (`weight_left_out()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weights_left_out: Vec<crate::loads::WeightLeftOut>,
    /// Tags of the parts that are made (`production()`): the cut list, the
    /// hardware, the machining plan and the takeoff count only parts with one
    /// of them. Empty: every part is made.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub production_scope: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area_loads: Vec<crate::loads::AreaLoad>,
    /// Parts declared to hold members' edges sideways (`brace()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declared_braces: Vec<crate::loads::DeclaredBrace>,
    /// Sheets declared one plane anchored to grounded parts (`diaphragm()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diaphragms: Vec<crate::loads::Diaphragm>,
    /// Strength classes of timber materials (`timber_strength()`), by material name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub strength_classes: BTreeMap<String, crate::member_check::TimberClass>,
    /// Stock the made parts of a material are cut from (`stock()`), by material name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stock: BTreeMap<String, crate::cutting::Stock>,
    /// The tools that make the parts (`workshop()`), per material or for all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workshops: Vec<crate::workshop::Workshop>,
    /// Misses of a workshop's limits that are meant (`accept_limit()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepted_limits: Vec<crate::workshop::AcceptedLimit>,
    /// Unit prices (`price()`) of materials, bought items, bar grades and
    /// machining operations, by their name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prices: BTreeMap<String, crate::quote::Price>,
    /// The one currency of the prices, when a `price()` names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// The building site (`site()`): its snow load and the altitude snow's psi depend on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<crate::site::Site>,
    /// The build-ups `thermal_check()` checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thermal: Vec<crate::thermal::Buildup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub declared_issues: Vec<crate::validate::Issue>,
    /// Sets of tags that are alternative representations (`alternatives()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternative_tags: Vec<BTreeSet<String>>,
    /// Texts, dimensions, leaders and lines of the drawing; no parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<ProgramAnnotation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drawing_sheets: Vec<crate::sheet::ProgramSheet>,
}

/// A drawing annotation the program declares, shown by the tags it names.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct ProgramAnnotation {
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub tags: BTreeSet<String>,
    pub mark: ketchup_model::annotation::AnnotationMark,
}

impl ProgramModel {
    #[must_use]
    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|part| part.name == name)
    }

    /// Every part by name, for callers that look up many parts: [`Self::part`]
    /// scans the list on every call.
    #[must_use]
    pub fn parts_by_name(&self) -> BTreeMap<&str, &Part> {
        self.parts
            .iter()
            .map(|part| (part.name.as_str(), part))
            .collect()
    }

    /// Whether the part is made: it carries a tag of `production()`, or the
    /// program declares no production scope.
    #[must_use]
    pub fn in_production(&self, part: &Part) -> bool {
        self.production_scope.is_empty() || !part.tags.is_disjoint(&self.production_scope)
    }

    /// Whether the joint's hardware is bought: one of its parts is made (a
    /// name that is not a part, e.g. a group, counts as made).
    #[must_use]
    pub fn joint_in_production(&self, joint: &Joint) -> bool {
        self.production_scope.is_empty()
            || joint
                .parts
                .iter()
                .any(|name| self.part(name).is_none_or(|part| self.in_production(part)))
    }

    /// Whether two parts belong to different alternative representations, so they
    /// may occupy the same space: each carries a tag of one declared set and they
    /// share none of that set's tags.
    #[must_use]
    pub fn are_alternatives(&self, a: &Part, b: &Part) -> bool {
        self.alternative_tags.iter().any(|set| {
            let of = |part: &Part| {
                part.tags
                    .intersection(set)
                    .cloned()
                    .collect::<BTreeSet<_>>()
            };
            let (left, right) = (of(a), of(b));
            !left.is_empty() && !right.is_empty() && left.is_disjoint(&right)
        })
    }

    #[must_use]
    pub fn tool(&self, name: &str) -> Option<&Part> {
        self.tools.iter().find(|part| part.name == name)
    }
}
