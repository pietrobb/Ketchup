//! How far the finished solid of a part reaches: its body less what cuts,
//! booleans and edge finishes take off its end (review run 1753: a post
//! trimmed 100 mm short of its neighbour was level with it by its uncut body).
//!
//! What removes everything beyond one plane (a trim, a split, a step across
//! the whole end) is taken off exactly. For the rest the reach is known when a
//! point of the body as far out as the body goes is left by all of it; else it
//! is only known to lie between the farthest point that is left and the body.

use crate::certain_overlap::{Bounds, bounds_of, hole_bounds};
use crate::faces::FaceKind;
use crate::frame::{self, Obb};
use crate::model::{
    Part, ProgramBooleanKind, ProgramOperation, ProgramPartBody, ProgramProfileSegment, convex_hull,
};
use crate::validate;
use ketchup_geometry::linalg::{add, dot, dot2, scale, sub};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use std::collections::BTreeSet;

type Point = [f64; 3];

// not a tolerance: rounding of coordinates turned into world and back.
const ROUNDING_MM: f64 = 1.0e-6;
// not a tolerance: longer than any part, for a cut through all of it.
pub(crate) const THROUGH_MM: f64 = 1.0e6;
/// Most corners a clipped body keeps; one with more is not clipped further.
const MAX_CORNERS: usize = 96;
/// Points looked at along each line known to lie in the body.
const LINE_STEPS: u32 = 8;
/// Points taken on each curved side of a profile, and turns of a revolved one.
const CURVE_STEPS: u32 = 16;

/// What one operation takes off the part, in world.
enum Taken {
    /// Material within the box; all of it when `whole`.
    Inside { region: Obb, whole: bool },
    /// Material outside the box; when not `whole`, more than that.
    Outside { region: Obb, whole: bool },
    /// The strip along an edge less than `depth` under each of its planes
    /// (a point on each and its outward normal).
    Edge {
        planes: Vec<(Point, Point)>,
        depth: f64,
    },
    /// Something not followed here.
    Unknown,
}

/// The body of a part, or one joined into it, in world.
struct Piece {
    /// Points whose convex hull holds the piece; is the piece when `convex`.
    corners: Vec<Point>,
    convex: bool,
    /// Lines that lie in the piece.
    lines: Vec<[Point; 2]>,
}

/// The least and the most the finished solid of `part` can reach along the
/// unit world `direction`; equal when the reach is known.
pub(crate) fn finished_reach(part: &Part, direction: Point) -> (f64, f64) {
    let body = part.reach(direction);
    if !changed(part) && !import_across(part, direction) {
        return (body, body);
    }
    let (mut least, mut most) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (mut piece, first) in pieces(part, direction) {
        let left = piece.less(taken(part, first));
        let along = |point: &Point| dot(*point, direction);
        most = piece.corners.iter().map(along).fold(most, f64::max);
        let mut points = piece.points();
        points.sort_by(|a, b| along(b).total_cmp(&along(a)));
        if let Some(point) = points
            .iter()
            .find(|point| left.iter().all(|(_, t)| t.spares(**point)))
        {
            least = least.max(along(point));
        }
    }
    let most = most.min(body);
    if most - least <= CONTACT_FIT_MM {
        (most, most)
    } else {
        (least, most)
    }
}

/// The operations of `part`, by index, that take off all of it beyond one
/// plane, as a trim does: what they remove is no recess in the part.
pub(crate) fn ended_by(part: &Part) -> BTreeSet<usize> {
    let mut ends: BTreeSet<usize> = (part.operations.iter().enumerate())
        .filter(|(_, operation)| match operation {
            ProgramOperation::Cut(_) | ProgramOperation::Pocket(_) => true,
            ProgramOperation::Boolean(boolean) => boolean.kind == ProgramBooleanKind::Subtract,
            _ => false,
        })
        .map(|(index, _)| index)
        .collect();
    if ends.is_empty() {
        return ends;
    }
    for (mut piece, first) in pieces(part, [0.0, 0.0, 1.0]) {
        for (index, _) in piece.less(taken(part, first)) {
            ends.remove(&index);
        }
    }
    ends
}

/// The body of `part` and those joined into it, each with the index of the
/// first operation after it was; `direction` is one they are looked along.
fn pieces(part: &Part, direction: Point) -> Vec<(Piece, usize)> {
    let own = piece(part, direction_before(part, 0, local(part, direction)));
    let mut pieces = vec![(own, 0)];
    for (index, operation) in part.operations.iter().enumerate() {
        if let ProgramOperation::Boolean(boolean) = operation
            && boolean.kind == ProgramBooleanKind::Union
        {
            let after = index + 1;
            let turned = direction_before(part, after, local(part, direction));
            let world = frame::apply(&part.rotation, turned);
            let tool = &boolean.tool;
            let mut joined = piece(tool, direction_before(tool, 0, local(tool, world)));
            if tool.booleans().next().is_some() {
                joined.corners = tool.obb().corners().to_vec();
                joined.convex = false;
                if tool_changed(tool) {
                    joined.lines.clear();
                }
            }
            joined.carry(|point| carried(part, after, part.to_local(point)));
            pieces.push((joined, after));
        }
    }
    pieces
}

fn local(part: &Part, direction: Point) -> Point {
    frame::apply_transposed(&part.rotation, direction)
}

/// Whether the part can end elsewhere than its body: something takes material
/// off it, or moves a face [`Part::reach`] does not follow.
fn changed(part: &Part) -> bool {
    part.operations.iter().any(|operation| match operation {
        ProgramOperation::Mirror(_) => false,
        ProgramOperation::Boolean(boolean) => {
            boolean.kind != ProgramBooleanKind::Union || tool_changed(&boolean.tool)
        }
        ProgramOperation::FaceOffset(offset) => !follows(part, &offset.face),
        // The walls of a shell open at one face end where its body does.
        ProgramOperation::Shell(shell) => shell.open.len() > 1,
        _ => true,
    })
}

/// As [`changed`], for a tool: only its booleans shape what it adds.
fn tool_changed(tool: &Part) -> bool {
    tool.booleans()
        .any(|b| b.kind != ProgramBooleanKind::Union || tool_changed(&b.tool))
        || tool.face_offsets().any(|o| !follows(tool, &o.face))
}

/// Whether the body's bounds follow a push or pull of `face` exactly: a cap
/// or a side of a straight-sided extrusion.
pub(crate) fn follows(part: &Part, face: &str) -> bool {
    matches!(&part.body, ProgramPartBody::Extrusion { segments, caps, .. }
        if caps.iter().any(|cap| cap == face)
            || (segments.iter().all(ProgramProfileSegment::is_line)
                && segments.iter().any(|segment| segment.name == face)))
}

/// An imported body is known by its box: across the box's sides it can end
/// before the box's corner does.
fn import_across(part: &Part, direction: Point) -> bool {
    matches!(part.body, ProgramPartBody::Imported(_))
        && local(part, direction)
            .iter()
            .all(|share| share.abs() < 1.0 - ROUNDING_MM)
}

/// A direction in the part's finished frame as one before operation `first`.
fn direction_before(part: &Part, first: usize, mut direction: Point) -> Point {
    for operation in &part.operations[first..] {
        if let ProgramOperation::Mirror(mirror) = operation {
            direction[mirror.axis] = -direction[mirror.axis];
        }
    }
    direction
}

/// Where a point in the part's frame before operation `first` ends up in world.
fn carried(part: &Part, first: usize, point: Point) -> Point {
    part.to_world(part.bounds_after(first, (point, point)).0)
}

/// The body of `part` where its own mirrors leave it; `toward` is a direction
/// in the body's frame, whose farthest points a curved body is asked for.
fn piece(part: &Part, toward: Point) -> Piece {
    let (min, max) = part.body_bounds();
    let mut corners = Obb::new([0.0; 3], &frame::IDENTITY, min, max)
        .corners()
        .to_vec();
    let mut lines = Vec::new();
    let mut convex = false;
    match &part.body {
        ProgramPartBody::Extrusion {
            segments,
            distance_mm,
            caps,
        } => {
            let (profile, span, grown) = part.pulled_profile(segments, *distance_mm, caps);
            let at = |[x, y]: [f64; 2], z: f64| [x, y, z];
            let straight = profile.iter().all(ProgramProfileSegment::is_line);
            for side in &profile {
                for point in side_points(side, [toward[0], toward[1]]) {
                    lines.push([at(point, span[0]), at(point, span[1])]);
                }
                if side.is_line() {
                    lines.extend(span.map(|z| [at(side.start_mm, z), at(side.end_mm, z)]));
                }
            }
            if straight && grown == 0.0 {
                let outline: Vec<_> = profile.iter().map(|side| side.start_mm).collect();
                corners = (outline.iter())
                    .flat_map(|point| span.map(|z| at(*point, z)))
                    .collect();
                let hull = convex_hull(outline);
                let doubled: f64 = (0..hull.len())
                    .map(|i| (hull[i], hull[(i + 1) % hull.len()]))
                    .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                    .sum();
                let area = ProgramProfileSegment::doubled_signed_area(&profile).abs();
                convex = (doubled.abs() - area).abs() <= ROUNDING_MM * area;
            }
        }
        ProgramPartBody::Revolve {
            segments,
            axis_start_mm,
            axis_end_mm,
            angle_degrees,
        } => {
            let delta = [
                axis_end_mm[0] - axis_start_mm[0],
                axis_end_mm[1] - axis_start_mm[1],
            ];
            let length = delta[0].hypot(delta[1]);
            let axis = delta.map(|v| v / length);
            let out = [-axis[1], axis[0]];
            let sweep = angle_degrees.to_radians().min(std::f64::consts::TAU);
            let turned = |point: [f64; 2], angle: f64| {
                let from = [point[0] - axis_start_mm[0], point[1] - axis_start_mm[1]];
                let (axial, radial) = (dot2(from, axis), dot2(from, out));
                let level = radial * angle.cos();
                [
                    axis_start_mm[0] + axial * axis[0] + level * out[0],
                    axis_start_mm[1] + axial * axis[1] + level * out[1],
                    radial * angle.sin(),
                ]
            };
            let farthest = toward[2].atan2(dot2([toward[0], toward[1]], out));
            let angles = (0..=CURVE_STEPS)
                .map(|i| sweep * f64::from(i) / f64::from(CURVE_STEPS))
                .chain(
                    [farthest, farthest + std::f64::consts::PI]
                        .map(|a| a.rem_euclid(std::f64::consts::TAU).min(sweep)),
                );
            for angle in angles {
                for side in segments {
                    if side.is_line() {
                        lines.push([turned(side.start_mm, angle), turned(side.end_mm, angle)]);
                    } else {
                        let points = side_points(side, axis).chain(side_points(side, out));
                        lines.extend(points.map(|point| [turned(point, angle); 2]));
                    }
                }
            }
        }
        ProgramPartBody::Loft { sections } => {
            for section in sections {
                for side in &section.segments {
                    let [x, y] = side.start_mm;
                    lines.push([[x, y, section.elevation_mm]; 2]);
                }
            }
        }
        ProgramPartBody::Profile { .. }
        | ProgramPartBody::Sweep { .. }
        | ProgramPartBody::Imported(_) => {}
    }
    let mut piece = Piece {
        corners,
        convex,
        lines,
    };
    piece.carry(|point| carried(part, 0, point));
    piece
}

/// Points of a side of a profile: along a curve, and where it goes farthest
/// both ways along `toward`.
fn side_points(
    side: &ProgramProfileSegment,
    toward: [f64; 2],
) -> impl Iterator<Item = [f64; 2]> + '_ {
    let steps = if side.is_line() { 1 } else { CURVE_STEPS };
    let size = toward[0].hypot(toward[1]);
    let ends = side.arc.filter(|_| size > ROUNDING_MM).map(|arc| {
        let c = arc.center_mm;
        let radius = (side.start_mm[0] - c[0]).hypot(side.start_mm[1] - c[1]);
        [1.0, -1.0].map(|sign| {
            let unit = toward.map(|v| sign * v / size);
            let point = [c[0] + radius * unit[0], c[1] + radius * unit[1]];
            ((side.support(unit) - dot2(point, unit)).abs() <= ROUNDING_MM).then_some(point)
        })
    });
    (0..=steps)
        .map(move |i| side.point_at(f64::from(i) / f64::from(steps)))
        .chain(ends.into_iter().flatten().flatten())
}

/// What the operations of `part` from `first` on take off it, by their index.
fn taken(part: &Part, first: usize) -> Vec<(usize, Taken)> {
    let (min, max) = part.body_bounds();
    let mut z = [min[2], max[2]];
    let placed = |(min, max): Bounds| Obb::new(part.at_mm, &part.rotation, min, max);
    let (low, high) = part.local_bounds();
    let across: f64 = (0..3).map(|i| high[i] - low[i]).sum();
    let mut all: Vec<(usize, Taken)> = Vec::new();
    for (index, operation) in part.operations.iter().enumerate() {
        if let ProgramOperation::Mirror(mirror) = operation
            && mirror.axis == 2
        {
            z = [2.0 * mirror.center_mm - z[1], 2.0 * mirror.center_mm - z[0]];
        }
        if index < first {
            continue;
        }
        let taken_off = !all.is_empty();
        let mut take = |taken| all.push((index, taken));
        match operation {
            ProgramOperation::Mirror(_) => {}
            ProgramOperation::Hole(hole) => {
                let entry = part.after_operation(index, (hole.entry_mm, hole.inward));
                // A drill's point reaches past the depth by less than its diameter.
                let length = if hole.through {
                    across
                } else {
                    hole.depth_mm + hole.diameter_mm
                };
                take(hole_bounds(hole.diameter_mm / 2.0, entry, length).map_or(
                    Taken::Unknown,
                    |bounds| Taken::Inside {
                        region: placed(bounds),
                        whole: false,
                    },
                ));
            }
            ProgramOperation::Pocket(pocket) => {
                let corners = pocket
                    .corners()
                    .map(|corner| part.after_operation(index, (corner, [0.0; 3])).0);
                let bounds = bounds_of(corners);
                let [du, dv] = pocket.extent_mm();
                let size: f64 = (0..3).map(|i| bounds.1[i] - bounds.0[i]).product();
                let volume = (du * dv * pocket.depth_mm).abs();
                take(Taken::Inside {
                    region: placed(bounds),
                    whole: (size - volume).abs() <= ROUNDING_MM * size,
                });
            }
            ProgramOperation::Cut(cut) => {
                let reach = |d: [f64; 2]| {
                    (cut.segments.iter())
                        .map(|side| side.support(d))
                        .fold(f64::NEG_INFINITY, f64::max)
                };
                let (x, y) = (
                    [-reach([-1.0, 0.0]), reach([1.0, 0.0])],
                    [-reach([0.0, -1.0]), reach([0.0, 1.0])],
                );
                let [bottom, top] = cut
                    .depth_mm
                    .map_or([-THROUGH_MM, THROUGH_MM], |depth| [z[1] - depth, z[1]]);
                let size = (x[1] - x[0]) * (y[1] - y[0]);
                let area = ProgramProfileSegment::doubled_signed_area(&cut.segments).abs() / 2.0;
                take(Taken::Inside {
                    region: placed(
                        part.bounds_after(index + 1, ([x[0], y[0], bottom], [x[1], y[1], top])),
                    ),
                    whole: cut.segments.iter().all(ProgramProfileSegment::is_line)
                        && (size - area).abs() <= ROUNDING_MM * size,
                });
            }
            ProgramOperation::Boolean(boolean) => {
                let region = part.obb_after_operation(index, boolean.tool.obb());
                let whole =
                    validate::is_box(&boolean.tool) && boolean.tool.booleans().next().is_none();
                match boolean.kind {
                    ProgramBooleanKind::Union => {}
                    ProgramBooleanKind::Subtract => take(Taken::Inside { region, whole }),
                    ProgramBooleanKind::Intersect => take(Taken::Outside { region, whole }),
                }
            }
            ProgramOperation::Finish(finish) => {
                for edge in &finish.edges {
                    take(edge_strip(part, edge, finish.radius_mm));
                }
            }
            ProgramOperation::FaceOffset(offset) => {
                // Moved after something was taken off, a face may no longer be
                // where the body's bounds put it.
                if taken_off || !follows(part, &offset.face) {
                    take(Taken::Unknown);
                }
            }
            // Where a trim crosses the hollow there is nothing left.
            ProgramOperation::Shell(_) => take(Taken::Unknown),
        }
    }
    all
}

/// The strip a rounding or chamfer of `size` takes along the edge of two faces.
fn edge_strip(part: &Part, edge: &[String; 2], size: f64) -> Taken {
    let planes: Vec<_> = edge
        .iter()
        .filter_map(|face| part.face_frame(face).ok())
        .filter(|face| face.kind == FaceKind::Planar)
        .map(|face| part.world_face(&face))
        .map(|face| (face.origin_mm, face.normal))
        .collect();
    // A rounding meets each face r·(1 + cos θ) under the other one, θ the
    // angle of the material between them.
    let depth = match planes[..] {
        [] => return Taken::Unknown,
        [(_, a), (_, b)] => size * (1.0 - dot(a, b)).max(1.0),
        _ => 2.0 * size,
    };
    Taken::Edge { planes, depth }
}

/// The six planes of a box: outward normal and offset along it.
fn planes(region: &Obb) -> [(Point, f64); 6] {
    std::array::from_fn(|i| {
        let axis = i / 2;
        let normal = scale(region.axes[axis], if i % 2 == 0 { 1.0 } else { -1.0 });
        (normal, dot(normal, region.centre) + region.half[axis])
    })
}

impl Taken {
    /// Whether what this takes away stays clear of `point`.
    fn spares(&self, point: Point) -> bool {
        match self {
            Self::Inside { region, .. } => (planes(region).iter())
                .any(|(normal, offset)| dot(*normal, point) > offset + ROUNDING_MM),
            Self::Edge { planes, depth } => (planes.iter()).any(|(origin, normal)| {
                dot(sub(*origin, point), *normal) >= depth - CONTACT_FIT_MM
            }),
            Self::Outside { .. } | Self::Unknown => false,
        }
    }
}

impl Piece {
    fn carry(&mut self, place: impl Fn(Point) -> Point) {
        for point in &mut self.corners {
            *point = place(*point);
        }
        for line in &mut self.lines {
            *line = line.map(&place);
        }
    }

    /// Takes off what ends the piece at a plane; gives back the rest.
    fn less(&mut self, taken: Vec<(usize, Taken)>) -> Vec<(usize, Taken)> {
        let mut open = Vec::new();
        for (index, item) in taken {
            if let Taken::Outside { region, whole } = &item {
                for (normal, offset) in planes(region) {
                    self.keep(scale(normal, -1.0), -offset);
                }
                if *whole {
                    continue;
                }
            }
            open.push((index, item));
        }
        // A box that did not span the piece may, once another one cut it.
        loop {
            let before = open.len();
            open.retain(|(_, item)| {
                let Taken::Inside {
                    region,
                    whole: true,
                } = item
                else {
                    return true;
                };
                let beyond: Vec<_> = planes(region)
                    .into_iter()
                    .filter(|(normal, offset)| {
                        (self.corners.iter()).any(|p| dot(*normal, *p) > offset + ROUNDING_MM)
                    })
                    .collect();
                match beyond[..] {
                    [] => {
                        self.corners.clear();
                        self.lines.clear();
                        false
                    }
                    [(normal, offset)] => !self.keep(normal, offset),
                    _ => true,
                }
            });
            if open.len() == before {
                return open;
            }
        }
    }

    /// Keeps the side of the plane its `normal` points to; `false` when the
    /// piece has too many corners to be clipped.
    fn keep(&mut self, normal: Point, offset: f64) -> bool {
        let over = |point: Point| dot(normal, point) - offset;
        let cross = |a: Point, b: Point| {
            let t = over(a) / (over(a) - over(b));
            add(a, scale(sub(b, a), t))
        };
        let (kept, lost): (Vec<_>, Vec<_>) =
            (self.corners.iter().copied()).partition(|point| over(*point) >= -ROUNDING_MM);
        if lost.is_empty() {
            return true;
        }
        let mut corners = kept.clone();
        for a in &kept {
            for b in &lost {
                let point = cross(*a, *b);
                let known = |p: &Point| (0..3).all(|i| (p[i] - point[i]).abs() <= ROUNDING_MM);
                if over(*a) > ROUNDING_MM && !corners.iter().any(known) {
                    corners.push(point);
                }
            }
            if corners.len() > MAX_CORNERS {
                self.convex = false;
                self.lines.clear();
                return false;
            }
        }
        self.corners = corners;
        self.lines = (self.lines.iter())
            .filter_map(|&[a, b]| {
                let [in_a, in_b] = [a, b].map(|point| over(point) >= -ROUNDING_MM);
                match (in_a, in_b) {
                    (true, true) => Some([a, b]),
                    (true, false) => Some([a, cross(a, b)]),
                    (false, true) => Some([cross(b, a), b]),
                    (false, false) => None,
                }
            })
            .collect();
        true
    }

    /// Points that lie in the piece.
    fn points(&self) -> Vec<Point> {
        let mut lines = self.lines.clone();
        if self.convex && self.corners.len() <= MAX_CORNERS {
            for (index, a) in self.corners.iter().enumerate() {
                lines.extend(self.corners[index..].iter().map(|b| [*a, *b]));
            }
        }
        (lines.iter())
            .flat_map(|[a, b]| {
                (0..=LINE_STEPS)
                    .map(|i| add(*a, scale(sub(*b, *a), f64::from(i) / f64::from(LINE_STEPS))))
            })
            .collect()
    }
}
